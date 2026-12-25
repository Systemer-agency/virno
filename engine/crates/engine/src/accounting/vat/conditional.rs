//! The conditional supply of п. 198.5 ПКУ: VAT liabilities on goods whose input VAT was included in
//! the tax credit and that are then used outside taxable supplies — stock written off beyond the
//! norms (`mod-inventory`, `mod-retail`), fuel consumed above the norm (`mod-fuel`), goods sold or
//! handed over in a supply that is exempt from VAT or not an object of it (`mod-trade`,
//! `mod-inventory`).
//!
//! **Basis.** п. 198.5 ПКУ: when goods bought with VAT are used «а) в операціях, що не є об'єктом
//! оподаткування …», «б) в операціях, звільнених від оподаткування …» or «г) в операціях, що не є
//! господарською діяльністю платника податку», a VAT payer charges tax liabilities as on a supply
//! and draws up a consolidated tax invoice by the end of the month. [`Use`] is the kind of use. The
//! consolidated tax invoice has reason type 08, 09 or 13 and code 1, and its recipient is the payer
//! itself (Порядок заповнення ПН, наказ МФУ від 31.12.2015 № 1307, п. 8, 11). The base is not lower
//! than the purchase price of the goods (п. 189.1 ПКУ).
//!
//! [`liability`] computes the liabilities of a row. For each kind of use and VAT rate, the producer
//! writes one [`event`] of `vat_events` (`direction = OUT`, `event` from [`Use::event`]) without a
//! counterparty or contract. It is the event of the consolidated tax invoice that `mod-vat` draws
//! up on the last day of the month (lines 4.1–4.3 of the VAT return). Items at the zero rate or
//! exempt from VAT carry no liabilities.
//!
//! **Any document, any valued register** ([`ConditionalSupply`]). A document whose goods leave at
//! cost marks the costing request of a row that bears the liabilities with [`attrs`] (or
//! [`attrs_of`] for a use other than «г» and a debit other than the request's). A module registers
//! the calculator [`ConditionalSupply`] under its own code. The calculator reads the cost that the
//! provider of the costing protocol wrote off for that request in the valued registers it watches
//! (`stock` for warehouse write-offs, `consignment.stock_at_agents` for a shortage at a commission
//! agent or a processor). It then books Dt <the debit of the request, or the debit of the mark> Ct
//! 641 and the event of the rate. The document type does not matter: the request carries all the
//! calculator needs.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Amount, Date, Exact, Id, Moment, MomentBound, Qty, Rounding};
use serde_json::Value;

use super::attrs::VatEventAttrs;
use super::event::VatEvent;
use super::rates::VatRate;
use crate::accounting::chart::acc;
use crate::accounting::registers::vat_events::VatEventKind;
use crate::accounting::stock::register::StockRecord;
use crate::accounting::stock::{COSTING, COVER_COST, COVER_OF, ValuedLayout};
use crate::gl::GlEntry;
use crate::platform::app::App;
use crate::platform::document::{CostingRequest, Document, MovementSet};
use crate::platform::error::{Error, Result};
use crate::platform::ledger::calc::{Calculator, DimKey, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::platform::ledger::registers::{Recorder, RegMovement};
use crate::platform::meta::fields::Row;

/// The accounts the calculator writes: Дт <write-off> Кт 641, or 643 in the earlier scheme, and
/// 949, the debit of the compensating liabilities of a sale ([`attrs_of`]).
const WRITTEN_ACCOUNTS: &[&str] = &[
    acc::TAXES.code(),
    acc::TAX_LIABILITIES.code(),
    acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
];

/// Code of the expense item for compensating liabilities (account 949; пп. «а», «б» п. 198.5,
/// ст. 199 ПКУ). It is the debit of the liabilities of a purchase used in untaxed supplies
/// (`mod-vat`) and of a sale exempt from VAT or not an object of it (`mod-assets`, `mod-trade`).
/// `mod-vat` seeds it.
pub const COMPENSATING_ITEM: &str = "vat_compensating";

/// `event` of the `vat_events` movement of a use not in the business activity ([`Use::NonBusiness`]).
pub const EVENT: &str = "CONDITIONAL";

/// The kind of use of goods bought with VAT that gives rise to the п. 198.5 ПКУ liabilities. It
/// determines the subparagraph, the `vat_events` event and therefore the reason type of the
/// consolidated tax invoice that `mod-vat` draws up (Порядок № 1307, п. 8, 11).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum Use {
    /// пп. «г»: use outside the business activity, such as a shortage beyond the norms or fuel
    /// above the norm (`CONDITIONAL`, type 13).
    #[default]
    NonBusiness,
    /// пп. «а»: use in a supply that is not an object of VAT, such as goods sold where they lie
    /// outside the customs territory (`NOT_OBJECT_USE`, type 08).
    NotObject,
    /// пп. «б»: use in a supply exempt from VAT, such as a sale at the rate «Звільнено» or a free
    /// transfer to a charitable organization (`EXEMPT_USE`, type 09).
    Exempt,
}

/// A [`Mark`] stores a use as its code (the contract п. 1); an unknown code fails to deserialize.
impl serde::Serialize for Use {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

impl<'de> serde::Deserialize<'de> for Use {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let code = std::borrow::Cow::<'de, str>::deserialize(d)?;
        Use::parse(&code)
            .ok_or_else(|| serde::de::Error::custom(format!("невідомий вид використання «{code}»")))
    }
}

impl Use {
    /// The code of the use in the mark of a costing request (`use`); a mark without one means
    /// [`Use::NonBusiness`].
    pub const fn code(self) -> &'static str {
        match self {
            Use::NonBusiness => "NON_BUSINESS",
            Use::NotObject => "NOT_OBJECT",
            Use::Exempt => "EXEMPT",
        }
    }

    /// Returns the use for a mark's code, or `None` if the code is unknown.
    pub fn parse(code: &str) -> Option<Use> {
        [Use::NonBusiness, Use::NotObject, Use::Exempt]
            .into_iter()
            .find(|u| u.code() == code)
    }

    /// Returns the п. 198.5 ПКУ use that a supply at a rate without VAT gives: «б» for the rate
    /// «Звільнено», «а» for «Не є об'єктом оподаткування». Returns `None` for other rates (a zero
    /// rate is a taxable supply, п. 199.1 ПКУ; a non-payer has no tax credit to compensate).
    pub fn of_supply_rate(rate: Option<VatRate>) -> Option<Use> {
        match rate {
            Some(VatRate::Exempt) => Some(Use::Exempt),
            Some(VatRate::NotObject) => Some(Use::NotObject),
            Some(
                VatRate::Twenty
                | VatRate::Seven
                | VatRate::Fourteen
                | VatRate::ZeroExport
                | VatRate::ZeroDomestic
                | VatRate::NonPayer,
            )
            | None => None,
        }
    }

    /// The `vat_events` event for this use.
    pub const fn event(self) -> VatEventKind {
        match self {
            Use::NonBusiness => VatEventKind::Conditional,
            Use::NotObject => VatEventKind::NotObjectUse,
            Use::Exempt => VatEventKind::ExemptUse,
        }
    }

    /// The norm behind this use, quoted in the entry texts.
    pub const fn norm(self) -> &'static str {
        match self {
            Use::NonBusiness => "п. 198.5 ПКУ",
            Use::NotObject => "пп. «а» п. 198.5 ПКУ",
            Use::Exempt => "пп. «б» п. 198.5 ПКУ",
        }
    }
}

/// The kind of item sold where it lies outside the customs territory ([`goods_abroad_warning`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoodsAbroad {
    /// A non-current asset of «Вибуття необоротних активів» (`mod-assets`).
    Asset,
    /// Goods of «Реалізація товарів» (`mod-trade`).
    Goods,
}

/// Returns the warning for a row at the rate «Не є об'єктом оподаткування» where goods (or a
/// non-current asset) are sold while lying outside the customs territory (пп. «а» п. 185.1, пп. «а»
/// п. 186.1 ПКУ). The VAT return does not show such a sale: not in line 5 (Порядок № 21, розд. V
/// п. 3 пп. 6 names the supplies that are not an object under ст. 196 and the services abroad, not
/// goods abroad), not in Д4 and not in the share of ст. 199. The tax service says the same: ЗІР
/// 101.24 № 42881 («операції з придбання та продажу товару за межами митної території України у
/// податковій декларації з ПДВ не відображаються») and № 43591, both in force and read directly
/// 24–25.11.2026. Goods bought with VAT give the compensating liabilities of пп. «а» п. 198.5 ПКУ
/// either way. Goods taken out of Ukraine under the customs regime of temporary export and sold
/// abroad without coming back may need that regime changed to export. It is then an export at the
/// zero rate (пп. 195.1.1 ПКУ, the Customs Code; unverified), and the warning names this
/// (`engine.goods_abroad_not_object`). `at` turns the text into a field error at the row's place in
/// the document: its path and the label of the row.
pub fn goods_abroad_warning(
    what: GoodsAbroad,
    at: impl FnOnce(String) -> crate::error::FieldError,
) -> crate::notice::Notice {
    let (sale, bought) = match what {
        GoodsAbroad::Asset => ("продаж об'єкта", "Об'єкт"),
        GoodsAbroad::Goods => ("продаж товару", "Товар"),
    };
    let text = format!(
        "{sale}, що перебуває за межами митної території, не є об'єктом оподаткування (пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ) і в декларації з ПДВ не показується — ні в рядку 5, ні в додатку Д4, ні в частці ст. 199 (так само ДПС — ЗІР, категорія 101.24, № 42881 і № 43591). {bought}, придбаний з ПДВ, дає ПЗ за пп. «а» п. 198.5 ПКУ. Якщо його вивезено з України в митному режимі тимчасового вивезення і продано без повернення, режим, імовірно, треба змінити на експорт — тоді це експорт за нульовою ставкою з МД (пп. 195.1.1 ПКУ, Митний кодекс; перевірити)"
    );
    crate::notice::Notice::on(
        crate::notice::EngineVatNotice::GoodsAbroadNotObject,
        at(text),
    )
}

/// The attribute of the costing request of a row that bears the liabilities: `{"conditionalSupply":
/// {"rate": "<VAT rate code>", "base": "<the base entered>" | null, "use": "<Use::code>" (absent —
/// «г»), "debit": "<account>" | absent, "debitSub": [<subconto>…], "compensated": <thousandths of
/// the quantity> | absent, "withoutVat": <thousandths> | absent}}`. `compensated` is the part of
/// the row whose input VAT the п. 198.5 ПКУ liabilities compensated at the purchase, and
/// `withoutVat` is the part bought without VAT ([`with_covered`]).
pub const ATTR: &str = "conditionalSupply";

/// Returns the costing request mark of a row whose liabilities come from a use outside the business
/// activity ([`ATTR`], [`Use::NonBusiness`]); the debit is the request's.
pub fn attrs(rate: VatRate, min_base: Option<Amount>) -> Mark {
    Mark::new(rate, min_base)
}

/// Where the liabilities of a marked row are declared: a use of п. 198.5 ПКУ ([`Use`]: the
/// consolidated tax invoice of type 13, the default, 08 or 09) or a free supply to a recipient
/// (пп. 14.1.191, п. 188.1 ПКУ). For a free supply the base is not lower than the purchase price.
/// It is recorded as the minimum base event with the recipient and without a contract, and there
/// are two tax invoices: one of type 15 and one for the recipient at the zero price (Порядок № 1307
/// п. 15).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConditionalTarget {
    Use(Use),
    FreeSupply(Id),
}

impl Default for ConditionalTarget {
    fn default() -> Self {
        ConditionalTarget::Use(Use::NonBusiness)
    }
}

/// Reason type 09, which databases of an earlier release stored in `attrs.reasonType` of a
/// `CONDITIONAL` event to mean an exempt use, before the event `EXEMPT_USE` ([`Use::Exempt`])
/// existed. It is only read: [`mark_of`] and `mod-vat` treat such an event as an exempt use.
pub const EXEMPT_REASON: &str = "09";

/// Returns the attributes of the costing request of a row with the liabilities of the use `use_`,
/// booked on `debit` with its subconto when given. For the liabilities of an exempt sale, the cost
/// of the goods is on 902 and the liabilities are on 949, while the request keeps its own debit.
pub fn attrs_of(
    rate: VatRate,
    min_base: Option<Amount>,
    use_: Use,
    debit: Option<(&str, Vec<String>)>,
) -> Mark {
    let (debit, debit_sub) = match debit {
        Some((account, subs)) => (Some(account.to_string()), subs),
        None => (None, Vec::new()),
    };
    Mark {
        use_: Some(use_),
        debit,
        debit_sub,
        ..Mark::new(rate, min_base)
    }
}

/// Returns the attributes of the costing request of a row with the liabilities of a
/// [`ConditionalTarget`] on the request's debit (for a use outside the business activity, see
/// [`attrs`]).
pub fn attrs_for(rate: VatRate, min_base: Option<Amount>, target: ConditionalTarget) -> Mark {
    match target {
        ConditionalTarget::Use(Use::NonBusiness) => attrs(rate, min_base),
        ConditionalTarget::Use(use_) => attrs_of(rate, min_base, use_, None),
        ConditionalTarget::FreeSupply(recipient) => Mark {
            recipient: Some(recipient),
            ..Mark::new(rate, min_base)
        },
    }
}

/// Returns the mark from [`attrs_of`] or [`attrs_for`] with the part of the row that charges no
/// п. 198.5 ПКУ liabilities at this use ([`super::compensated`]): goods whose input VAT those
/// liabilities already compensated at the purchase, and goods bought without VAT. The calculator
/// charges the liabilities on the rest of the cost written off. A zero part is not stored: a mark
/// without it reads the same ([`super::compensated::Compensated::uses`]), and a document of goods
/// bought with the whole credit keeps the mark it had.
pub fn with_covered(mut mark: Mark, covered: Covered) -> Mark {
    let positive = |q: Qty| q.is_positive().then(|| q.to_scaled());
    mark.compensated = positive(covered.compensated).or(mark.compensated);
    mark.without_vat = positive(covered.without_vat).or(mark.without_vat);
    let mixed: Vec<StoredMixed> = covered
        .mixed
        .iter()
        .filter(|m| m.qty.is_positive())
        .map(StoredMixed::of)
        .collect();
    if !mixed.is_empty() {
        mark.mixed = mixed;
    }
    let pending: Vec<StoredPending> = covered
        .pending
        .iter()
        .filter(|p| p.qty.is_positive())
        .map(StoredPending::of)
        .collect();
    if !pending.is_empty() {
        mark.pending = pending;
    }
    // The batches charged at the use matter only alongside a covered part: a row without one
    // charges the whole cost written off.
    if !covered.is_empty() {
        let taxed: Vec<StoredTaxed> = covered
            .taxed
            .iter()
            .filter(|t| t.qty.is_positive())
            .map(StoredTaxed::of)
            .collect();
        if !taxed.is_empty() {
            mark.taxed = taxed;
        }
    }
    if let Some(costs) = &covered.costs {
        mark.costs = Some(StoredCosts::of(costs));
    }
    mark
}

/// The part of an untaxed use of goods that charges no liabilities of п. 198.5 ПКУ at the use
/// ([`with_covered`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covered {
    /// Bought with the input VAT the liabilities compensated at the purchase (a tax invoice
    /// marked «Лише у звільнених…» or «Лише в операціях, що не є об'єктом…»).
    pub compensated: Qty,
    /// Bought without VAT: no tax credit to compensate (п. 198.5 ПКУ — «придбаними … з податком
    /// на додану вартість»).
    pub without_vat: Qty,
    /// Bought with the use of ст. 199 ПКУ (a tax invoice marked «Частково в оподатковуваних
    /// операціях»): the п. 199.1 liabilities compensated the untaxed share at the purchase, and the
    /// use charges the liabilities on the rest (a provisional decision).
    pub mixed: Vec<MixedPart>,
    /// Bought with VAT, but the right to the tax credit had not arisen by the period of the use,
    /// because there was no registered tax invoice of the supplier (п. 198.6 ПКУ). The liabilities
    /// wait for the period of its registration, and there are none while it is not registered (the
    /// option `CREDIT_RIGHT` of `vat.compensatingLiabilityTiming`).
    pub pending: Vec<PendingPart>,
    /// Under FIFO: the batches of the units that charge the liabilities at the use, as the layers
    /// of the stock issue them. The purchase cost of exactly those batches is the base (п. 189.1
    /// ПКУ: «за товарами/послугами - виходячи з вартості їх придбання»), not a share of the cost of
    /// the row by the quantity. Empty if not known: under the average cost the base comes from the
    /// purchase prices in `costs`, and for a mark written by an earlier version it is in proportion
    /// to the quantity.
    pub taxed: Vec<TaxedLayer>,
    /// The purchase price of the parts of the row (п. 189.1 ПКУ — «за товарами/послугами - виходячи
    /// з вартості їх придбання»; `engine::stock::vat_parts`): under the weighted average cost, and
    /// under FIFO when a part is charged or pending. `None` if not known (a mark written by an
    /// earlier version): the base of a part is in proportion to the cost written off.
    pub costs: Option<PartCosts>,
}

/// The purchase price of the parts of an untaxed use under the weighted average cost
/// ([`Covered::costs`]): the units bought with the whole credit that charge the liabilities at the
/// use, with their price; the price of the parts of ст. 199 (per invoice); and the price of the
/// parts whose credit is pending (per purchase).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartCosts {
    pub charged_qty: Qty,
    pub charged: Amount,
    pub mixed: Vec<(Id, Amount)>,
    pub pending: Vec<(Id, Amount)>,
    /// Under FIFO: the purchase price of the units of each batch charged at the use
    /// ([`Covered::taxed`]). It is the batch's price with only the costs bought with the credit,
    /// not the cost of the batch that the costing wrote off. `None` under the average cost.
    pub layers: Option<Vec<(Id, Amount)>>,
}

impl PartCosts {
    fn plus(mut self, other: &PartCosts) -> PartCosts {
        self.charged_qty += other.charged_qty;
        self.charged += other.charged;
        self.layers = match (self.layers.take(), &other.layers) {
            (Some(mut a), Some(b)) => {
                for (id, cost) in b {
                    match a.iter_mut().find(|(x, _)| x == id) {
                        Some(e) => e.1 += *cost,
                        None => a.push((*id, *cost)),
                    }
                }
                Some(a)
            }
            (Some(a), None) => Some(a),
            (None, b) => b.clone(),
        };
        for (list, more) in [
            (&mut self.mixed, &other.mixed),
            (&mut self.pending, &other.pending),
        ] {
            for (id, cost) in more {
                match list.iter_mut().find(|(x, _)| x == id) {
                    Some(e) => e.1 += *cost,
                    None => list.push((*id, *cost)),
                }
            }
        }
        self
    }

    /// The price of the part of ст. 199 of `invoice`.
    fn mixed_of(&self, invoice: &Id) -> Option<Amount> {
        self.mixed
            .iter()
            .find(|(i, _)| i == invoice)
            .map(|(_, c)| *c)
    }

    /// The price of the part of `purchase` whose credit is pending.
    fn pending_of(&self, purchase: &Id) -> Option<Amount> {
        self.pending
            .iter()
            .find(|(p, _)| p == purchase)
            .map(|(_, c)| *c)
    }
}

/// The units of one batch in an untaxed use that charge the liabilities at the use
/// ([`Covered::taxed`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaxedLayer {
    /// The batch (the purchase).
    pub batch: Id,
    pub qty: Qty,
    /// For a purchase with the use of ст. 199 ПКУ, the share of its taxable supplies: the use
    /// charges the cost × the share. `None` means the whole cost.
    pub share: Option<kernel::VatCreditCoef>,
}

/// Goods of one purchase with VAT used untaxed before the right to its tax credit arose
/// ([`Covered::pending`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPart {
    /// The purchase (the batch of the goods).
    pub purchase: Id,
    pub qty: Qty,
    /// The date the tax invoice of the purchase was registered, later than the period of the use;
    /// the liabilities of the part are charged on that date. `None` if it is not registered, so
    /// there are none.
    pub credit: Option<kernel::Date>,
}

/// Goods of one purchase with the use of ст. 199 ПКУ in an untaxed use ([`Covered::mixed`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MixedPart {
    /// The incoming tax invoice.
    pub invoice: Id,
    pub qty: Qty,
    /// The purchase's share of taxable supplies. At 60 %, the п. 199.1 liabilities compensated 40 %
    /// at the purchase, and the use charges them on 60 % of the cost.
    pub taxable_share: kernel::VatCreditCoef,
}

impl Covered {
    /// Nothing covered.
    pub const NONE: Covered = Covered {
        compensated: Qty::ZERO,
        without_vat: Qty::ZERO,
        mixed: Vec::new(),
        pending: Vec::new(),
        taxed: Vec::new(),
        costs: None,
    };

    /// The quantity covered in full: compensated at the purchase or bought without VAT.
    pub fn whole(&self) -> Qty {
        self.compensated + self.without_vat
    }

    /// The sum of two parts (the parts of one invoice add up).
    pub fn plus(mut self, other: &Covered) -> Covered {
        self.compensated += other.compensated;
        self.without_vat += other.without_vat;
        for m in &other.mixed {
            match self.mixed.iter_mut().find(|x| x.invoice == m.invoice) {
                Some(x) => x.qty += m.qty,
                None => self.mixed.push(m.clone()),
            }
        }
        for p in &other.pending {
            match self.pending.iter_mut().find(|x| x.purchase == p.purchase) {
                Some(x) => x.qty += p.qty,
                None => self.pending.push(p.clone()),
            }
        }
        self.costs = match (self.costs.take(), &other.costs) {
            (Some(a), Some(b)) => Some(a.plus(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b.clone()),
            (None, None) => None,
        };
        for t in &other.taxed {
            match self
                .taxed
                .iter_mut()
                .find(|x| x.batch == t.batch && x.share == t.share)
            {
                Some(x) => x.qty += t.qty,
                None => self.taxed.push(t.clone()),
            }
        }
        self
    }

    /// Returns whether the parts match those of `due` ([`super::compensated::Compensated::stale`]).
    /// The batches charged at the use ([`Covered::taxed`]) count only if this mark stores them, so
    /// an older mark without them is not stale because of them.
    pub fn same_parts(&self, due: &Covered) -> bool {
        self.compensated == due.compensated
            && self.without_vat == due.without_vat
            && self.mixed == due.mixed
            && self.pending == due.pending
            && (self.taxed.is_empty() || self.taxed == due.taxed)
            && (self.costs.is_none() || self.costs == due.costs)
    }

    /// The quantity of the purchase `purchase` taken while its credit was pending
    /// ([`Covered::pending`]).
    pub fn pending_of(&self, purchase: &Id) -> Qty {
        self.pending
            .iter()
            .filter(|p| p.purchase == *purchase)
            .fold(Qty::ZERO, |acc, p| acc + p.qty)
    }

    /// The quantity whose liabilities wait for the credit ([`Covered::pending`]).
    pub fn pending_qty(&self) -> Qty {
        self.pending.iter().fold(Qty::ZERO, |acc, p| acc + p.qty)
    }

    /// The quantity taken from the invoice `invoice` ([`Covered::mixed`]).
    pub fn mixed_of(&self, invoice: &Id) -> Qty {
        self.mixed
            .iter()
            .filter(|m| m.invoice == *invoice)
            .fold(Qty::ZERO, |acc, m| acc + m.qty)
    }

    fn is_empty(&self) -> bool {
        self.costs.is_none()
            && !self.whole().is_positive()
            && !self.mixed.iter().any(|m| m.qty.is_positive())
            && !self.pending_qty().is_positive()
    }
}

/// Adds to `mark` the purchase cost of what the row's product is made of
/// (`engine::ports::ProductMaterials`: the material articles of its planned cost). This cost, not
/// the product's whole cost, is the base of the compensating п. 198.5 ПКУ liabilities of a product
/// used untaxed, because salary is not a purchase: «за товарами/послугами - виходячи з вартості їх
/// придбання» (п. 189.1; ЗІР 101.16 № 42361: «виходячи з вартості товарів/послуг, придбаних з ПДВ і
/// використаних для виготовлення такої продукції»). The base is not more than the cost written off.
/// If no base is given (goods, a product without a planned cost), the mark stays as it was.
pub fn with_purchase_base(mut mark: Mark, base: Option<Amount>) -> Mark {
    if let Some(base) = base.filter(|b| b.is_positive()) {
        mark.purchase_base = Some(base.to_scaled());
    }
    mark
}

/// The п. 198.5 ПКУ mark of a row, as stored under [`ATTR`] of its costing request. [`attrs`],
/// [`attrs_of`], [`attrs_for`], [`with_covered`] and [`with_purchase_base`] write it, and
/// [`mark_of`] reads it. It is one structure, so a mark without its rate or with a key the program
/// does not know is never written, and a stored one gives error 1008 instead of a supply without
/// liabilities. The fields are in the order the keys are stored: `base` is an explicit `null` when
/// not entered, and the parts are not stored when there are none.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mark {
    /// The VAT rate of the item.
    rate: VatRate,
    /// The base entered in the row (the purchase price of stock written down below it).
    base: Option<Amount>,
    /// The use of п. 198.5 ПКУ («г» if absent).
    #[serde(rename = "use", default, skip_serializing_if = "Option::is_none")]
    use_: Option<Use>,
    /// The recipient of a free supply ([`ConditionalTarget::FreeSupply`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    recipient: Option<Id>,
    /// The debit of the liabilities, if it differs from the request's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    debit: Option<String>,
    /// Its subconto.
    #[serde(rename = "debitSub", default, skip_serializing_if = "Vec::is_empty")]
    debit_sub: Vec<String>,
    /// The quantity compensated at the purchase, in thousandths ([`with_covered`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    compensated: Option<i64>,
    /// The quantity bought without VAT, in thousandths ([`with_covered`]).
    #[serde(
        rename = "withoutVat",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    without_vat: Option<i64>,
    /// The parts bought with the use of ст. 199 ПКУ ([`with_covered`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mixed: Vec<StoredMixed>,
    /// The parts whose credit is pending ([`with_covered`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<StoredPending>,
    /// The batches charged at the use ([`with_covered`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    taxed: Vec<StoredTaxed>,
    /// The purchase price of the parts ([`with_covered`], [`PartCosts`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    costs: Option<StoredCosts>,
    /// The purchase cost of the materials in a product, in kopecks ([`with_purchase_base`]).
    #[serde(
        rename = "purchaseBase",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    purchase_base: Option<i64>,
    /// The reason type that a mark of an earlier release stored for an exempt use
    /// ([`EXEMPT_REASON`]); only read.
    #[serde(rename = "reasonType", default, skip_serializing)]
    reason_type: Option<String>,
}

impl crate::platform::ledger::attrs::Attr for Mark {
    const KEY: &'static str = ATTR;
}

impl Mark {
    fn new(rate: VatRate, base: Option<Amount>) -> Self {
        Mark {
            rate,
            base,
            use_: None,
            recipient: None,
            debit: None,
            debit_sub: Vec::new(),
            compensated: None,
            without_vat: None,
            mixed: Vec::new(),
            pending: Vec::new(),
            taxed: Vec::new(),
            costs: None,
            purchase_base: None,
            reason_type: None,
        }
    }

    pub fn rate(&self) -> VatRate {
        self.rate
    }

    /// Converts to the form the calculator reads ([`ConditionalMark`]); a stored share that does
    /// not parse as a share is error 1008.
    fn read(self) -> Result<ConditionalMark> {
        let use_ = match self.use_ {
            Some(u) => u,
            // A mark stored before the kind of use was recorded: the reason type marks an exempt
            // use (a mark of an earlier release), otherwise it is «г», the only use there was then.
            None if self.reason_type.as_deref() == Some(EXEMPT_REASON) => Use::Exempt,
            None => Use::NonBusiness,
        };
        Ok(ConditionalMark {
            line: ConditionalLine {
                rate: self.rate,
                min_base: self.base,
            },
            target: match self.recipient {
                Some(recipient) => ConditionalTarget::FreeSupply(recipient),
                None => ConditionalTarget::Use(use_),
            },
            debit: self.debit.map(|account| (account, self.debit_sub)),
            // The quantity is stored in thousandths, as `with_covered` writes it.
            compensated: self.compensated.map(Qty::from_scaled),
            without_vat: self.without_vat.map(Qty::from_scaled),
            mixed: self
                .mixed
                .into_iter()
                .map(StoredMixed::part)
                .collect::<Result<_>>()?,
            pending: self.pending.into_iter().map(StoredPending::part).collect(),
            taxed: self
                .taxed
                .into_iter()
                .map(StoredTaxed::layer)
                .collect::<Result<_>>()?,
            // The kopecks, as `with_purchase_base` writes them.
            purchase_base: self.purchase_base.map(Amount::from_scaled),
        })
    }
}

/// Parses a share that a mark stores as text (in percent); one that does not parse is error 1008.
fn share_of(text: &str) -> Result<kernel::VatCreditCoef> {
    let unreadable = |e: &dyn std::fmt::Display| {
        crate::platform::ledger::attrs::unreadable(ATTR, &Value::String(text.to_string()), e)
    };
    // As the share deserializes from a stored attribute (`sharePercent` of a VAT event too).
    text.parse::<kernel::VatCreditCoef>()
        .map_err(|e| unreadable(&e))
}

/// Returns the conditional supply that a costing request carries ([`ATTR`]), or `None` for an
/// ordinary issue. A mark that does not parse is error 1008.
pub fn line_of(req: &CostingRequest) -> Result<Option<ConditionalLine>> {
    Ok(mark_of(req)?.map(|m| m.line))
}

/// Returns whether a costing request carries the mark ([`ATTR`]) without reading it; [`mark_of`]
/// reads it.
pub fn is_marked(req: &CostingRequest) -> bool {
    req.has::<Mark>()
}

/// Returns the purchase price of the marked row's parts ([`with_covered`], [`PartCosts`]), or
/// `None` if it is not stored (FIFO without prices, or an older mark). A stored price that does not
/// parse is an error, because it decides the п. 198.5 ПКУ base and the program wrote the mark
/// itself.
pub fn costs_of(req: &CostingRequest) -> Result<Option<PartCosts>> {
    Ok(req
        .attr::<Mark>()?
        .and_then(|m| m.costs)
        .map(StoredCosts::costs))
}

/// Returns the whole mark of a costing request ([`ATTR`]): the line, the target and the debit
/// ([`costs_of`] gives the purchase price of its parts). `None` means an ordinary issue. A mark
/// that does not parse is error 1008, never «no mark».
pub fn mark_of(req: &CostingRequest) -> Result<Option<ConditionalMark>> {
    req.attr::<Mark>()?.map(Mark::read).transpose()
}

/// [`PartCosts`] as stored: the thousandths of the quantity and the kopecks.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredCosts {
    charged_qty: i64,
    charged: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    mixed: Vec<(Id, i64)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending: Vec<(Id, i64)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layers: Option<Vec<(Id, i64)>>,
}

impl StoredCosts {
    fn of(c: &PartCosts) -> Self {
        let kopecks = |l: &[(Id, Amount)]| l.iter().map(|(i, a)| (*i, a.to_scaled())).collect();
        StoredCosts {
            charged_qty: c.charged_qty.to_scaled(),
            charged: c.charged.to_scaled(),
            mixed: kopecks(&c.mixed),
            pending: kopecks(&c.pending),
            layers: c.layers.as_deref().map(kopecks),
        }
    }

    fn costs(self) -> PartCosts {
        let amounts = |l: Vec<(Id, i64)>| {
            l.into_iter()
                .map(|(i, a)| (i, Amount::from_scaled(a)))
                .collect()
        };
        PartCosts {
            charged_qty: Qty::from_scaled(self.charged_qty),
            charged: Amount::from_scaled(self.charged),
            mixed: amounts(self.mixed),
            pending: amounts(self.pending),
            layers: self.layers.map(amounts),
        }
    }
}

/// A `mixed` part of a [`Mark`] as stored: the invoice, the quantity in thousandths and the share
/// of taxable supplies as text, in percent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct StoredMixed {
    invoice: Id,
    qty: i64,
    taxable_share: String,
}

impl StoredMixed {
    fn of(m: &MixedPart) -> Self {
        StoredMixed {
            invoice: m.invoice,
            qty: m.qty.to_scaled(),
            taxable_share: m.taxable_share.value().normalize().to_string(),
        }
    }
}

impl StoredMixed {
    /// Returns the part as [`with_covered`] wrote it; a share that does not parse is error 1008.
    fn part(self) -> Result<MixedPart> {
        Ok(MixedPart {
            invoice: self.invoice,
            qty: Qty::from_scaled(self.qty),
            taxable_share: share_of(&self.taxable_share)?,
        })
    }
}

/// A `pending` part of a [`Mark`] as stored: the purchase, the quantity in thousandths and the date
/// of the credit (absent if there is none yet).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredPending {
    purchase: Id,
    qty: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    credit: Option<kernel::Date>,
}

impl StoredPending {
    fn of(p: &PendingPart) -> Self {
        StoredPending {
            purchase: p.purchase,
            qty: p.qty.to_scaled(),
            credit: p.credit,
        }
    }
}

impl StoredPending {
    /// The part as [`with_covered`] wrote it.
    fn part(self) -> PendingPart {
        PendingPart {
            purchase: self.purchase,
            qty: Qty::from_scaled(self.qty),
            credit: self.credit,
        }
    }
}

/// A `taxed` batch of a [`Mark`] as stored: the batch, the quantity in thousandths and the share of
/// taxable supplies as text, in percent (absent means the whole cost).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredTaxed {
    batch: Id,
    qty: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<String>,
}

impl StoredTaxed {
    fn of(t: &TaxedLayer) -> Self {
        StoredTaxed {
            batch: t.batch,
            qty: t.qty.to_scaled(),
            share: t.share.map(|s| s.value().normalize().to_string()),
        }
    }
}

impl StoredTaxed {
    /// Returns the batch as [`with_covered`] wrote it; a share that does not parse is error 1008.
    fn layer(self) -> Result<TaxedLayer> {
        Ok(TaxedLayer {
            batch: self.batch,
            qty: Qty::from_scaled(self.qty),
            share: self.share.as_deref().map(share_of).transpose()?,
        })
    }
}

/// What the costing request of a write-off row carries for the calculator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalLine {
    /// VAT rate of the item.
    pub rate: VatRate,
    /// The base entered in the row (the purchase price of stock written down below it).
    pub min_base: Option<Amount>,
}

/// The mark of a costing request: its [`ConditionalLine`], where its liabilities go (a п. 198.5 ПКУ
/// use or a free supply), the debit of the liabilities if it differs from the request's, and the
/// part already compensated at the purchase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConditionalMark {
    pub line: ConditionalLine,
    pub target: ConditionalTarget,
    pub debit: Option<(String, Vec<String>)>,
    /// The part of the row whose input VAT was compensated at the purchase ([`with_covered`]).
    /// `None` if the mark does not store it (an older mark, or one of a use that does not ask for
    /// it).
    pub compensated: Option<Qty>,
    /// The part of the row bought without VAT ([`with_covered`]). `None` if the mark does not store
    /// it (an older mark, or nothing was bought that way).
    pub without_vat: Option<Qty>,
    /// The parts of the row bought with the use of ст. 199 ПКУ ([`with_covered`]); empty if none
    /// are stored.
    pub mixed: Vec<MixedPart>,
    /// The parts of the row whose credit was pending at the use ([`with_covered`]); empty if none
    /// are stored.
    pub pending: Vec<PendingPart>,
    /// The batches of the row charged at the use ([`Covered::taxed`]); empty if none are stored.
    pub taxed: Vec<TaxedLayer>,
    /// The purchase cost of the materials in the row's product ([`with_purchase_base`]). When it is
    /// lower than the cost written off, it is the base instead.
    pub purchase_base: Option<Amount>,
}

impl ConditionalMark {
    /// Returns the stored parts of the row: those that charge no liabilities at this use, or charge
    /// them only on the rest (empty if none are stored).
    pub fn covered(&self) -> Covered {
        Covered {
            compensated: match self.compensated {
                Some(q) => q,
                None => Qty::ZERO,
            },
            without_vat: match self.without_vat {
                Some(q) => q,
                None => Qty::ZERO,
            },
            mixed: self.mixed.clone(),
            pending: self.pending.clone(),
            taxed: self.taxed.clone(),
            costs: None,
        }
    }
}

/// Returns the cost written off and the line for the part of a row of `qty` not covered by the part
/// `compensated` bought with the compensated credit. Both are proportional to the quantity
/// (`(qty − compensated) / qty`), and nothing is left if all of it is covered. This is
/// [`uncompensated`] applied to the whole parts, less the untaxed share of every part bought with
/// the use of ст. 199 ПКУ. The units of such a part charge the liabilities only on the credit left:
/// the cost of the units × the share of taxable supplies (500 of 500 units at 60 % of 15 000,00
/// give 15 000 − 6 000 = 9 000,00).
fn uncovered(
    qty: Qty,
    covered: &Covered,
    written: Amount,
    line: ConditionalLine,
) -> (Amount, ConditionalLine) {
    // The parts whose credit is pending charge nothing at the use ([`deferred`]).
    let (mut rest, line) =
        uncompensated(qty, covered.whole() + covered.pending_qty(), written, line);
    for m in &covered.mixed {
        if m.qty.is_positive() && qty.is_positive() {
            let part = m.qty.min_of(qty).share_of(qty, written);
            rest -= part - part.mul_dec(m.taxable_share.fraction());
        }
    }
    (rest.max_of(Amount::ZERO), line)
}

/// The cost of the parts of a row of `qty` whose credit was pending at the use and whose tax
/// invoice was registered since ([`Covered::pending`] with a date): `(date, cost)` per date. The
/// cost of a part is its purchase price, else the cost of its batch, else its share of the cost
/// written off, in proportion to the quantity. A part whose invoice is not registered gives
/// nothing.
fn deferred(
    qty: Qty,
    covered: &Covered,
    written: Amount,
    by_batch: Option<&BatchCosts>,
) -> Vec<(kernel::Date, Amount)> {
    let mut out: Vec<(kernel::Date, Amount)> = Vec::new();
    if !qty.is_positive() {
        return out;
    }
    for p in &covered.pending {
        let Some(d) = p.credit else {
            continue;
        };
        if !p.qty.is_positive() {
            continue;
        }
        // The purchase is the batch, so the part takes the batch's own cost under FIFO, its
        // purchase price under the average cost, or else a share of the row.
        let part = p.qty.min_of(qty);
        let priced = covered
            .costs
            .as_ref()
            .and_then(|c| c.pending_of(&p.purchase));
        let cost = match (
            priced,
            by_batch.and_then(|b| batch_cost(b, &p.purchase, part)),
        ) {
            (Some(c), _) | (None, Some(c)) => c,
            (None, None) => part.share_of(qty, written),
        };
        match out.iter_mut().find(|(x, _)| *x == d) {
            Some(e) => e.1 += cost,
            None => out.push((d, cost)),
        }
    }
    out
}

/// The cost the provider of the costing wrote off per batch of a row: `batch → (qty, amount)`.
type BatchCosts = BTreeMap<Id, (Qty, Amount)>;

/// Returns the cost of `qty` units of `batch` written off by a row, at the batch's own cost per
/// unit (all of the cost for all of its units). Returns `None` if the row took nothing from the
/// batch.
fn batch_cost(costs: &BatchCosts, batch: &Id, qty: Qty) -> Option<Amount> {
    let (taken, amount) = costs.get(batch)?;
    if !taken.is_positive() {
        return None;
    }
    Some(qty.min_of(*taken).share_of(*taken, *amount))
}

/// Returns the cost of the part of a row of `qty` that charges the liabilities at the use under
/// FIFO ([`Covered::taxed`]). It is the purchase cost of the batches charged (п. 189.1 ПКУ —
/// «вартості їх придбання»), times the share of taxable supplies for a batch of ст. 199. For
/// example, 40 units with the credit at 30,00 in a row of 100 written off for 4 200,00 give
/// 1 200,00, not 40 / 100 × 4 200 = 1 680,00. Units the layers did not name (a batch the costing
/// did not take, a stock below the quantity) are charged in proportion to the cost of the row.
fn taxed_cost(qty: Qty, covered: &Covered, written: Amount, costs: &BatchCosts) -> Amount {
    let mut total = Amount::ZERO;
    let mut named = Qty::ZERO;
    // The purchase price of the batch with the costs bought with the credit only, else the cost the
    // costing wrote off.
    let prices = covered.costs.as_ref().and_then(|c| c.layers.as_ref());
    for t in &covered.taxed {
        if !t.qty.is_positive() {
            continue;
        }
        let priced = prices.and_then(|l| l.iter().find(|(b, _)| *b == t.batch).map(|(_, c)| *c));
        let cost = match (priced, batch_cost(costs, &t.batch, t.qty)) {
            (Some(c), _) | (None, Some(c)) => c,
            (None, None) => t.qty.share_of(qty, written),
        };
        total += match t.share {
            Some(share) => cost.mul_dec(share.fraction()),
            None => cost,
        };
        named += t.qty;
    }
    let mixed: Qty = covered.mixed.iter().fold(Qty::ZERO, |acc, m| acc + m.qty);
    let rest = qty - covered.whole() - covered.pending_qty() - named.max_of(mixed);
    if rest.is_positive() && qty.is_positive() {
        total += rest.share_of(qty, written);
    }
    total.max_of(Amount::ZERO)
}

/// Returns the cost of the part of a row of `qty` that charges the liabilities at the use under the
/// weighted average cost (п. 189.1 ПКУ — «вартості їх придбання»). It is the purchase price of the
/// units bought with the whole credit ([`PartCosts`]) and of the parts of ст. 199, the latter times
/// the share of taxable supplies. Units beyond the stock are charged in proportion to the cost of
/// the row. For example, 20 units bought at 300,00 in a row of 50 written off at the average 240,00
/// give 6 000,00, not 20 / 50 × 12 000,00 = 4 800,00.
fn priced_cost(qty: Qty, covered: &Covered, costs: &PartCosts, written: Amount) -> Amount {
    let mut total = costs.charged;
    let mut mixed_qty = Qty::ZERO;
    for m in &covered.mixed {
        if !m.qty.is_positive() {
            continue;
        }
        let cost = match costs.mixed_of(&m.invoice) {
            Some(c) => c,
            None => m.qty.min_of(qty).share_of(qty, written),
        };
        total += cost.mul_dec(m.taxable_share.fraction());
        mixed_qty += m.qty;
    }
    let rest = qty - covered.whole() - covered.pending_qty() - mixed_qty - costs.charged_qty;
    if rest.is_positive() && qty.is_positive() {
        total += rest.share_of(qty, written);
    }
    total.max_of(Amount::ZERO)
}

fn uncompensated(
    qty: Qty,
    compensated: Qty,
    written: Amount,
    line: ConditionalLine,
) -> (Amount, ConditionalLine) {
    if compensated >= qty {
        return (
            Amount::ZERO,
            ConditionalLine {
                min_base: None,
                ..line
            },
        );
    }
    let rest = qty - compensated;
    (
        rest.share_of(qty, written),
        ConditionalLine {
            min_base: line.min_base.map(|b| rest.share_of(qty, b)),
            rate: line.rate,
        },
    )
}

/// Returns `(base, VAT)` for one row: the base is the cost written off, but not lower than the base
/// entered in the row (п. 189.1 ПКУ). Returns `None` for rates without VAT.
pub fn liability(
    rates: &super::VatRates,
    line: &ConditionalLine,
    cost: Amount,
) -> Option<(Amount, Amount)> {
    let rate = Some(line.rate)
        .filter(|r| r.is_taxed())
        .and_then(|r| rates.percent(r))?;
    let base = match line.min_base {
        Some(b) if b > cost => b,
        _ => cost,
    };
    if !base.is_positive() {
        return None;
    }
    // 600.00 × 20 % = 120.00
    Some((base, base.percent(rate, Rounding::Kopeck)))
}

/// Builds the `vat_events` movement of the conditional supply at one rate: `amountWithVat` = base +
/// VAT, `vatAmount`, `rateBp`, `attrs = {vatRate, docType, base}`, and no counterparty or contract.
pub fn event(
    rates: &super::VatRates,
    rate: VatRate,
    base: Amount,
    vat: Amount,
    doc_type: &str,
) -> RegMovement {
    event_of(
        ConditionalTarget::default(),
        rates,
        rate,
        base,
        vat,
        doc_type,
    )
}

/// [`event`] of a [`ConditionalTarget`]: of a use, the event [`Use::event`] of the consolidated
/// tax invoice; of a free supply, the event `MIN_BASE` with the recipient, without a contract,
/// `attrs.free = true`.
pub fn event_of(
    target: ConditionalTarget,
    rates: &super::VatRates,
    rate: VatRate,
    base: Amount,
    vat: Amount,
    doc_type: &str,
) -> RegMovement {
    let attrs = VatEventAttrs {
        vat_rate: Some(rate),
        doc_type: Some(doc_type.to_string()),
        base: Some(base),
        ..VatEventAttrs::default()
    };
    match target {
        ConditionalTarget::Use(use_) => VatEvent::out(use_.event().code())
            .amounts(base + vat, vat)
            .rate(rates, rate.code())
            .attrs(attrs)
            .movement(),
        ConditionalTarget::FreeSupply(recipient) => VatEvent::out(VatEventKind::MinBase.code())
            .party(recipient, None)
            .amounts(base + vat, vat)
            .rate(rates, rate.code())
            .attrs(VatEventAttrs {
                free: Some(true),
                ..attrs
            })
            .movement(),
    }
}

/// A function that returns the goods of a document's conditional supply when they are not the rows
/// of its tables (the fuel above the norm of a waybill, not its refuels). The rows have `item` and
/// `qty`, and `amount` when the module knows the п. 198.5 base of a row (the cost written off). The
/// rows of the consolidated tax invoice take the document's liabilities in proportion to `amount`,
/// never in equal parts (Порядок № 1307 п. 16, графа 10: «вартість (частина вартості) товару … на
/// яку нараховується податок відповідно до пункту 198.5»). The module of the document type provides
/// these rows (a contribution to [`ConditionalSupplyRows`]), and the consolidated tax invoice of
/// type 13 takes its rows from them (`mod-vat`).
pub type SupplyRows = fn(&Document) -> Result<Vec<Row>>;

/// The extension point for the goods of a conditional supply (`Many`): the [`SupplyRows`] of a
/// document type, one per type (a type given twice is D02).
pub struct ConditionalSupplyRows;

// surface: the point ConditionalSupplyRows — The extension point for the goods of a conditional
// supply (`Many`).
impl crate::platform::app::Point for ConditionalSupplyRows {
    type Item = crate::platform::app::ByDocType<SupplyRows>;
    type Arity = crate::platform::app::Many;
    const NAME: &'static str = "conditional_supply_rows";

    fn verify(
        items: &[crate::platform::app::Contribution<Self::Item>],
        view: &crate::platform::app::BuildView<'_>,
        out: &mut crate::platform::declare::Findings,
    ) {
        crate::platform::app::verify_doc_types(Self::NAME, items, view, out);
    }
}

/// Returns the goods of the conditional supply of `doc` if its module provides them
/// ([`SupplyRows`]). `None` means the item rows of its tables.
pub fn supply_rows(app: &App, doc: &Document) -> Option<Result<Vec<Row>>> {
    crate::platform::app::by_doc_type_of(
        app.contributions::<ConditionalSupplyRows>(),
        &doc.doc_type,
    )
    .map(|c| c.run(|rows| (rows.item())(doc)))
}

/// The calculator of the conditional supply of a module (п. 198.5 «г» ПКУ). For every document with
/// costing requests marked [`attrs`] in the valued `registers`, it books per row Dt <the debit of
/// the request, with its subconto> Ct 643, re-accounted on the account of the scheme in force
/// ([`liability::direct`](super::liability::direct)), on
/// `max(the cost written off, the base entered)` at the rate of the row ([`liability`]), and
/// records per rate the event of the consolidated tax invoice of type 13 ([`event`]). It runs after
/// the provider of the costing protocol ([`COSTING`]) in the same round, because the cost is known
/// only after the issue is valued. `mod-inventory` registers it as `inventory.conditional` on
/// `stock` (the write-offs of the warehouse), `mod-consignment` as `consignment.conditional` on
/// `consignment.stock_at_agents` (a shortage at a commission agent or a processor).
pub struct ConditionalSupply {
    /// The source of the entries and movements (`<module>_conditional`).
    pub code: &'static str,
    /// The valued registers whose issues the calculator reads.
    pub registers: &'static [&'static str],
    /// What it reads besides the books (`Calculator::reads`). Which list a catalog goes into
    /// depends on the registers (the counterparty is a dimension of the stock at the agents, not of
    /// `stock`).
    pub reads: crate::calc::Reads,
}

impl Calculator for ConditionalSupply {
    fn code(&self) -> &str {
        self.code
    }

    fn reads(&self) -> crate::calc::Reads {
        self.reads
    }

    fn label(&self) -> Option<&str> {
        Some("ПЗ з ПДВ за п. 198.5 ПКУ")
    }

    /// The uses of the periods closed or filed before the update keep the liabilities by the
    /// document of the purchase ([`super::goods_vat::GOODS_VAT_BY_ROWS`]).
    fn verified_after(&self, ctx: &crate::ctx::ReadCtx<'_>, org: &Id) -> Result<Option<Date>> {
        crate::rule_start::fixed_through(ctx, org, &super::goods_vat::GOODS_VAT_BY_ROWS)
    }

    fn watches(&self) -> &[&str] {
        self.registers
    }

    /// It reads the cost the provider has just written off in the same round (a module tested
    /// without the provider has no cost to read).
    fn after_if_registered(&self) -> &[&'static str] {
        &[COSTING]
    }

    /// Dt <the debit of the request> Ct 641 and the `vat_events` event of the
    /// consolidated tax invoice of type 13.
    fn writes(&self) -> Writes {
        Writes {
            registers: &["vat_events"],
            accounts: WRITTEN_ACCOUNTS,
            request_accounts: true,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let mut recorders: BTreeSet<Id> = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for key in keys {
            if !self.registers.contains(&key.register.as_str()) {
                continue;
            }
            let layout = ValuedLayout::of(tx.app(), &key.register)?;
            let Some(k) = layout.key_of_dims(&key.dims)? else {
                continue;
            };
            if !seen.insert(k.clone()) {
                continue;
            }
            for r in tx.costing_requests_at(
                org,
                k.register,
                &k.location,
                crate::typed::AnyItemRef(k.item),
                Some(MomentBound::Before(from)),
            )? {
                if is_marked(&r.request) {
                    recorders.insert(r.recorder_id);
                }
            }
            // When a receipt covers an earlier document's shortage and so corrects its cost, that
            // document's liabilities change on the date of the correction.
            let layouts = crate::accounting::stock::store::Layouts::of(tx.app())?;
            recorders.extend(crate::accounting::stock::store::cover_recorders_shared(
                tx, &layouts, org, &k, from,
            )?);
        }
        for id in recorders {
            self.rebuild(tx, &id)?;
        }
        Ok(())
    }
}

/// Why the base of a conditional supply row changes on a date after its use. A receipt corrected
/// the cost of the units the row took beyond the stock, and the reason depends on what the receipt
/// brings to them ([`super::compensated::CoverCredit`]). The order of the variants is the order of
/// the entries on one date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum CoverWhy {
    /// The credit is there: the base follows the cost.
    Cost,
    /// There is no credit to compensate, so the provisional base is removed.
    NoCredit,
    /// The credit is pending, so the provisional base is removed on the date of the cover.
    Pending,
    /// The tax invoice of the purchase was registered: the purchase cost on that date.
    Registered,
    /// ст. 199: the purchase cost × the share of the taxable supplies.
    Mixed,
}

/// Returns how a row's base changes when its cost is corrected by `delta` (a correction on `at`
/// with the attributes `attrs`). The result depends on what the receipt brings to the units
/// ([`super::compensated::cover_credit`]): the date of the receipt, the registration and the share.
/// The units that the receipt brought without VAT lose their provisional base; the others follow
/// their credit at their own purchase price.
/// Every correction of the cost of an issue carries the units and their provisional cost
/// (`COVER_COST`), whether from its own shortage or from provisional units passed on by another
/// key. Without them, only the cost changes.
fn cover_changes(
    tx: &DerivedTx<'_, '_>,
    org: &Id,
    item: crate::typed::Ref<crate::kinds::Item>,
    attrs: Option<&Value>,
    delta: Amount,
    at: Moment,
) -> Result<Vec<(Moment, CoverWhy, Amount)>> {
    use super::compensated::CoverCredit;
    let Some(cost) = attrs.and_then(|a| a.get(COVER_COST)) else {
        return Ok(vec![(at, CoverWhy::Cost, delta)]);
    };
    let by = attrs
        .and_then(|a| a.get(COVER_OF))
        .and_then(Value::as_str)
        .ok_or_else(|| Error::internal(format!("«{COVER_COST}» без «{COVER_OF}»")))?;
    let by = Id::parse(by).map_err(|e| Error::internal(format!("«{COVER_OF}» «{by}»: {e}")))?;
    let cost: crate::accounting::stock::CoverCost = serde_json::from_value(cost.clone())
        .map_err(|e| Error::internal(format!("«{COVER_COST}»: {e}")))?;
    let cover = super::compensated::cover_credit(
        &tx.read(),
        org,
        crate::typed::AnyDocRef(by),
        item,
        at.date,
    )?;
    // The provisional cost lies evenly on the units; the units with VAT of a receipt of both kinds
    // take the price of their rows.
    let (provisional, without_vat) = cover.goods.split_even(cost.provisional);
    let actual = match cover.with_vat {
        Some((qty, amount)) => cover.goods.split(cost.qty).0.share_of(qty, amount),
        None => cost.provisional + delta,
    };
    let mut out = Vec::new();
    if !without_vat.is_zero() {
        out.push((at, CoverWhy::NoCredit, -without_vat));
    }
    if cover.goods.is_without_vat() {
        return Ok(out);
    }
    match cover.credit {
        CoverCredit::Credited => out.push((at, CoverWhy::Cost, actual - provisional)),
        CoverCredit::NoCredit => out.push((at, CoverWhy::NoCredit, -provisional)),
        CoverCredit::Pending(None) => out.push((at, CoverWhy::Pending, -provisional)),
        CoverCredit::Pending(Some(registered)) => out.extend([
            (at, CoverWhy::Pending, -provisional),
            (Moment::end_of(registered), CoverWhy::Registered, actual),
        ]),
        CoverCredit::Mixed(share) => out.push((
            at,
            CoverWhy::Mixed,
            actual.mul_dec(share.fraction()) - provisional,
        )),
    }
    Ok(out)
}

impl ConditionalSupply {
    /// Rebuilds the entries and events of the conditional supply of one document.
    fn rebuild(&self, tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
        tx.delete_gl_entries(id, None)?;
        tx.delete_movements(id, None)?;
        let Some(doc) = tx.document_opt(id)? else {
            return Ok(());
        };
        let requests: Vec<CostingRequest> = tx
            .recorder_costing_requests(id)?
            .into_iter()
            .map(|r| r.request)
            .filter(|r| self.registers.contains(&r.register.as_str()) && is_marked(r))
            .collect();
        if requests.is_empty() {
            return Ok(());
        }
        // Collects the cost the provider wrote off per (register, line) and per batch of it, that
        // is, the issue itself. A later correction of its cost by a receipt that covered its
        // shortage (`COVER_OF`) changes the liabilities on its own date (п. 189.1 ПКУ: the base is
        // the purchase cost, which the receipt made known).
        let mut cost: BTreeMap<(String, i64), Amount> = BTreeMap::new();
        let mut batches: BTreeMap<(String, i64), BatchCosts> = BTreeMap::new();
        // Collects the part of the cost written off that bore no input VAT: a delivery bought
        // without VAT in the cost of a batch bought with VAT (`super::non_credit`). This applies
        // only to the goods of `stock`.
        let read = tx.read();
        let mut non_credit = super::non_credit::NonCredit::of(&read, &doc)?;
        let mut no_credit: BTreeMap<(String, i64), (Exact, BTreeMap<Id, Exact>)> = BTreeMap::new();
        // Maps (register, line) → (moment, why) → the change of the base made by cost corrections
        // of the units the row took beyond the stock ([`cover_changes`]).
        let mut corrections: BTreeMap<(String, i64), BTreeMap<(Moment, CoverWhy), Amount>> =
            BTreeMap::new();
        for m in tx.recorder_movements(id)? {
            if m.source != COSTING || !self.registers.contains(&m.register.as_str()) {
                continue;
            }
            if m.attrs.as_ref().is_some_and(|a| a.get(COVER_OF).is_some()) {
                // An additional charge is an expense, a reversal a receipt without quantity.
                let layout = ValuedLayout::of(tx.app(), &m.register)?;
                let amount = m.row.amount(layout.amount_name)?;
                let delta = if m.sign < 0 { amount } else { -amount };
                let item = m.row.dim_id(layout.item_name)?.ok_or_else(|| {
                    Error::internal(format!("рух регістру «{}» без номенклатури", m.register))
                })?;
                for (at, why, change) in cover_changes(
                    tx,
                    &doc.org,
                    crate::typed::Ref::new(item),
                    m.attrs.as_ref(),
                    delta,
                    m.moment,
                )? {
                    *corrections
                        .entry((m.register.clone(), m.line_no))
                        .or_default()
                        .entry((at, why))
                        .or_insert(Amount::ZERO) += change;
                }
                continue;
            }
            if m.sign < 0 {
                let layout = ValuedLayout::of(tx.app(), &m.register)?;
                let amount = m.row.amount(layout.amount_name)?;
                let key = (m.register.clone(), m.line_no);
                *cost.entry(key.clone()).or_insert(Amount::ZERO) += amount;
                let batch = m.row.dim_id(layout.batch_name)?;
                if let Some(batch) = batch {
                    let e = batches
                        .entry(key.clone())
                        .or_default()
                        .entry(batch)
                        .or_insert((Qty::ZERO, Amount::ZERO));
                    e.0 += m.row.qty(layout.qty_name)?;
                    e.1 += amount;
                }
                let f = StockRecord::F;
                if m.register == StockRecord::CODE
                    && let Some(item) = m.row.dim(f.item.name())
                {
                    let share = non_credit.share(&super::non_credit::Taken {
                        warehouse: m.row.dim(f.warehouse.name()).map(str::to_string),
                        item: item.to_string(),
                        batch: m.row.dim(f.batch.name()).map(str::to_string),
                        qty: m.row.qty(f.qty.name())?,
                    })?;
                    if !share.is_zero() {
                        let e = no_credit.entry(key).or_default();
                        e.0 += share;
                        if let Some(b) = batch {
                            *e.1.entry(b).or_insert(Exact::ZERO) += share;
                        }
                    }
                }
            }
        }
        drop(non_credit);
        // The cost bought with VAT: the cost written off less the part without input VAT, per line
        // and per batch of it (each not below zero).
        for (key, (total, per_batch)) in &no_credit {
            if let Some(c) = cost.get_mut(key) {
                *c = (*c - total.round(Rounding::Kopeck)).max_of(Amount::ZERO);
            }
            if let Some(b) = batches.get_mut(key) {
                for (batch, share) in per_batch {
                    if let Some(e) = b.get_mut(batch) {
                        e.1 = (e.1 - share.round(Rounding::Kopeck)).max_of(Amount::ZERO);
                    }
                }
            }
        }
        let tax = super::liability::vat_tax_id(&tx.read())?;
        let rates = super::VatRates::on(&tx.read(), doc.date)?;
        let mut set = MovementSet::new();
        // Maps (target, rate, the date of a deferred part, or none at the use) → (base, VAT).
        let mut by_rate: BTreeMap<
            (ConditionalTarget, VatRate, Option<kernel::Date>),
            (Amount, Amount),
        > = BTreeMap::new();
        // Maps (target, rate, the date of a correction) → the change of (base, VAT).
        let mut by_cover: BTreeMap<(ConditionalTarget, VatRate, Moment), (Amount, Amount)> =
            BTreeMap::new();
        for req in &requests {
            let Some(mark) = mark_of(req)? else {
                continue;
            };
            let mut covered = mark.covered();
            covered.costs = costs_of(req)?;
            let purchase_base = mark.purchase_base;
            let ConditionalMark {
                line,
                target,
                debit,
                ..
            } = mark;
            let key = (req.register.clone(), req.line_no);
            // saturate: a key without a written cost has none
            let written = cost.get(&key).copied().unwrap_or(Amount::ZERO);
            // For a product, the base is the purchase cost of its materials (п. 189.1 ПКУ).
            let (written, by_batch) = match purchase_base {
                Some(b) => (b.min_of(written), None),
                // Under FIFO, uses the cost of the batches themselves.
                None => (written, batches.get(&key)),
            };
            // The parts whose credit was pending at the use are charged on the date the tax invoice
            // of their purchase was registered (none while it is not).
            let deferred = deferred(req.qty, &covered, written, by_batch);
            // Under п. 198.5 ПКУ, neither the part whose input VAT the liabilities compensated at
            // the purchase nor the part bought without VAT charges anything (`super::compensated`).
            let (written, line) = if covered.is_empty() {
                (written, line)
            } else {
                let (proportional, line) = uncovered(req.qty, &covered, written, line);
                match (&covered.costs, by_batch) {
                    // The average cost: the purchase price of the parts.
                    (Some(costs), _) if costs.layers.is_none() => {
                        (priced_cost(req.qty, &covered, costs, written), line)
                    }
                    (None, Some(b)) if !covered.taxed.is_empty() => {
                        (taxed_cost(req.qty, &covered, written, b), line)
                    }
                    // Under FIFO, prices the batches charged at their purchase price when the mark
                    // has it.
                    (Some(_), Some(b)) if !covered.taxed.is_empty() => {
                        (taxed_cost(req.qty, &covered, written, b), line)
                    }
                    (_, Some(_) | None) => (proportional, line),
                }
            };
            // Applies the cost corrections of the units the row took beyond the stock. No part of
            // these units was covered at the use (they had no batch), so each correction changes
            // the row's liability by the liability on the cost through that correction minus the
            // liability on the cost before it.
            let mut through = written;
            for ((at, why), delta) in corrections.get(&key).into_iter().flatten() {
                let zero = (Amount::ZERO, Amount::ZERO);
                // saturate: no liability (a rate without VAT, nothing to charge) counts as zero.
                let (b0, v0) = liability(&rates, &line, through).unwrap_or(zero);
                through += *delta;
                // saturate: no liability (a rate without VAT, nothing to charge) counts as zero.
                let (b1, v1) = liability(&rates, &line, through).unwrap_or(zero);
                if (b1 - b0).is_zero() && (v1 - v0).is_zero() {
                    continue;
                }
                let e = by_cover
                    .entry((target, line.rate, *at))
                    .or_insert((Amount::ZERO, Amount::ZERO));
                e.0 += b1 - b0;
                e.1 += v1 - v0;
                let what = match why {
                    CoverWhy::NoCredit => {
                        "Зменшення податкових зобов'язань з ПДВ: товар, списаний понад залишок, покрито надходженням без податкового кредиту — компенсувати нічого (п. 198.5 ПКУ)".to_string()
                    }
                    CoverWhy::Pending => {
                        "Зменшення податкових зобов'язань з ПДВ: товар, списаний понад залишок, покрито надходженням, ПН якого ще не зареєстровано, — права на податковий кредит ще немає; зобов'язання — у періоді кредиту за ПН (п. 198.5 ПКУ)".to_string()
                    }
                    CoverWhy::Registered => format!(
                        "Податкові зобов'язання з ПДВ на товар, списаний понад залишок, — у періоді податкового кредиту за ПН постачальника {} (п. 198.5 ПКУ)",
                        kernel::format_date_ua(at.date)
                    ),
                    CoverWhy::Mixed => {
                        "Податкові зобов'язання з ПДВ на товар, списаний понад залишок: ПН надходження «Частково в оподатковуваних операціях» — база лише на частку оподатковуваних операцій (п. 198.5, 199.1 ПКУ)".to_string()
                    }
                    CoverWhy::Cost if (v1 - v0).is_negative() => {
                        "Зменшення податкових зобов'язань з ПДВ: товар, списаний понад залишок, надійшов дешевше (п. 189.1, 198.5 ПКУ)".to_string()
                    }
                    CoverWhy::Cost => {
                        "Податкові зобов'язання з ПДВ на різницю собівартості товару, списаного понад залишок: ціну придбання визначило надходження (п. 189.1, 198.5 ПКУ)".to_string()
                    }
                };
                let entry = match &debit {
                    Some((account, subs)) => GlEntry::between(
                        crate::typed::Account::stored(account),
                        acc::TAX_LIABILITIES.account(),
                        v1 - v0,
                    )
                    .dr_subs(subs.iter().cloned()),
                    None => {
                        let mut entry = GlEntry::between(
                            crate::typed::Account::stored(&req.dr_account),
                            acc::TAX_LIABILITIES.account(),
                            v1 - v0,
                        );
                        entry.dr_sub = req.dr_sub.clone();
                        entry
                    }
                };
                set.entry(super::liability::direct(
                    entry
                        .content(format!("{what}, {}", doc.number))
                        .line(req.line_no)
                        .at(*at),
                    tax.as_deref(),
                ));
            }
            let mut parts: Vec<(Option<kernel::Date>, ConditionalLine, Amount)> =
                vec![(None, line.clone(), written)];
            for (date, cost) in deferred {
                parts.push((
                    Some(date),
                    ConditionalLine {
                        rate: line.rate,
                        min_base: None,
                    },
                    cost,
                ));
            }
            for (date, line, written) in parts {
                let Some((base, vat)) = liability(&rates, &line, written) else {
                    continue;
                };
                if vat.is_zero() {
                    continue;
                }
                let what = match target {
                    ConditionalTarget::Use(Use::NonBusiness) => {
                        "на умовне постачання (п. 198.5 ПКУ)".to_string()
                    }
                    ConditionalTarget::Use(use_) => format!("за {}", use_.norm()),
                    ConditionalTarget::FreeSupply(_) => {
                        "на безоплатне постачання (п. 188.1 ПКУ)".to_string()
                    }
                };
                let content = match date {
                    Some(d) => format!(
                        "Податкові зобов'язання з ПДВ {what}, {} — у періоді податкового кредиту за ПН постачальника {}",
                        doc.number,
                        kernel::format_date_ua(d)
                    ),
                    None => format!("Податкові зобов'язання з ПДВ {what}, {}", doc.number),
                };
                let entry = match &debit {
                    Some((account, subs)) => GlEntry::between(
                        crate::typed::Account::stored(account),
                        acc::TAX_LIABILITIES.account(),
                        vat,
                    )
                    .dr_subs(subs.iter().cloned())
                    .content(content),
                    None => {
                        let mut entry = GlEntry::between(
                            crate::typed::Account::stored(&req.dr_account),
                            acc::TAX_LIABILITIES.account(),
                            vat,
                        )
                        .content(content);
                        entry.dr_sub = req.dr_sub.clone();
                        entry
                    }
                };
                let entry = match date {
                    Some(d) => entry.at(Moment::end_of(d)),
                    None => entry,
                };
                // The event books the liability of the conditional supply on 641.
                set.entry(super::liability::direct(
                    entry.line(req.line_no),
                    tax.as_deref(),
                ));
                let e = by_rate
                    .entry((target, line.rate, date))
                    .or_insert((Amount::ZERO, Amount::ZERO));
                e.0 += base;
                e.1 += vat;
            }
        }
        for ((target, rate, date), (base, vat)) in by_rate {
            let m = event_of(target, &rates, rate, base, vat, &doc.doc_type);
            set.movement(match date {
                Some(d) => m.at(Moment::end_of(d)),
                None => m,
            });
        }
        // A decrease reverses the event of the use (its consolidated tax invoice is adjusted).
        for ((target, rate, at), (base, vat)) in by_cover {
            if base.is_zero() && vat.is_zero() {
                continue;
            }
            let mut m = event_of(target, &rates, rate, base.abs(), vat.abs(), &doc.doc_type);
            if vat.is_negative() || (vat.is_zero() && base.is_negative()) {
                m.sign = -1;
            }
            set.movement(m.at(at));
        }
        if set.is_empty() {
            return Ok(());
        }
        let recorder = Recorder {
            id: doc.id,
            org: doc.org,
            moment: doc.moment(),
        };
        tx.write_movements(&recorder, set)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// Builds the attributes of a costing request whose mark is stored as `text` (an old or a
    /// damaged form, as a database keeps it).
    fn stored_mark(text: &str) -> Value {
        let mut attrs = serde_json::Map::new();
        attrs.insert(ATTR.to_string(), serde_json::from_str(text).unwrap());
        Value::Object(attrs)
    }

    fn line(rate: VatRate, base: Option<&str>) -> ConditionalLine {
        ConditionalLine {
            rate,
            min_base: base.map(amount),
        }
    }

    fn request(account: &str, qty: i64) -> CostingRequest {
        CostingRequest::new(
            crate::typed::Ref::new(Id::new()),
            crate::typed::Ref::new(Id::new()),
            kernel::Qty::from_int(qty),
            account,
        )
    }

    #[test]
    fn attributes_round_trip() {
        let req = request("947", 1).with(&attrs(VatRate::Twenty, Some(amount("600"))));
        assert_eq!(
            line_of(&req).unwrap(),
            Some(line(VatRate::Twenty, Some("600")))
        );
        let plain = request("947", 1);
        assert_eq!(line_of(&plain).unwrap(), None);
        // The compensating liabilities of an exempt sale, booked on 949 (пп. «б» п. 198.5 ПКУ).
        let item = Id::new().to_string();
        let sale = request("902", 1).with(&attrs_of(
            VatRate::Twenty,
            None,
            Use::Exempt,
            Some(("949", vec![item.clone()])),
        ));
        assert_eq!(
            mark_of(&sale).unwrap(),
            Some(ConditionalMark {
                line: line(VatRate::Twenty, None),
                target: ConditionalTarget::Use(Use::Exempt),
                debit: Some(("949".into(), vec![item.clone()])),
                compensated: None,
                without_vat: None,
                mixed: Vec::new(),
                pending: Vec::new(),
                taxed: Vec::new(),
                purchase_base: None,
            })
        );
        // The part compensated at the purchase.
        let covered = request("902", 7).with(&with_covered(
            attrs_of(
                VatRate::Twenty,
                None,
                Use::Exempt,
                Some(("949", vec![item])),
            ),
            Covered {
                compensated: kernel::Qty::from_int(5),
                without_vat: kernel::Qty::from_int(1),
                mixed: vec![MixedPart {
                    invoice: Id::new(),
                    qty: kernel::Qty::from_int(1),
                    taxable_share: kernel::VatCreditCoef::HUNDRED,
                }],
                pending: Vec::new(),
                taxed: Vec::new(),
                costs: None,
            },
        ));
        let read = mark_of(&covered).unwrap().unwrap();
        assert_eq!(read.compensated, Some(kernel::Qty::from_int(5)));
        // The part bought without VAT.
        assert_eq!(read.covered().whole(), kernel::Qty::from_int(6));
        // The part of ст. 199.
        assert_eq!(read.covered().mixed.len(), 1);
        // A mark stored before the use was recorded means «г».
        assert_eq!(
            mark_of(&req).unwrap().map(|m| m.target),
            Some(ConditionalTarget::Use(Use::NonBusiness))
        );
        // A free supply keeps its recipient.
        let recipient = Id::new();
        let free = request("949", 1).with(&attrs_for(
            VatRate::Twenty,
            None,
            ConditionalTarget::FreeSupply(recipient),
        ));
        assert_eq!(
            mark_of(&free).unwrap().map(|m| m.target),
            Some(ConditionalTarget::FreeSupply(recipient))
        );
        // An exempt use stored by an earlier release is recognized by its reason type.
        let old = request("949", 1).attrs(stored_mark(&format!(
            r#"{{"rate":"20","base":null,"reasonType":"{EXEMPT_REASON}"}}"#
        )));
        assert_eq!(
            mark_of(&old).unwrap().map(|m| m.target),
            Some(ConditionalTarget::Use(Use::Exempt))
        );
    }

    /// The stored text of a mark does not change: the forms that databases hold are read into the
    /// structure and written back byte for byte (the order of the keys, the explicit `null` of the
    /// base, the parts only when there are some).
    #[test]
    fn the_stored_forms_round_trip_byte_for_byte() {
        let id = "0193a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b";
        for text in [
            r#"{"rate":"20","base":null}"#,
            r#"{"rate":"20","base":"600.00"}"#,
            r#"{"rate":"7","base":null,"use":"EXEMPT","debit":"949","debitSub":["x"]}"#,
            r#"{"rate":"EXEMPT","base":null,"use":"NOT_OBJECT"}"#,
            &format!(r#"{{"rate":"20","base":null,"recipient":"{id}"}}"#),
            &format!(
                r#"{{"rate":"20","base":null,"use":"EXEMPT","debit":"949","debitSub":["{id}"],"compensated":5000,"withoutVat":1000,"mixed":[{{"invoice":"{id}","qty":1000,"taxableShare":"60"}}],"pending":[{{"purchase":"{id}","qty":2000,"credit":"2026-03-31"}},{{"purchase":"{id}","qty":500}}],"taxed":[{{"batch":"{id}","qty":1000,"share":"60"}},{{"batch":"{id}","qty":1000}}],"costs":{{"chargedQty":1000,"charged":120000,"mixed":[["{id}",5000]]}},"purchaseBase":45000}}"#
            ),
        ] {
            let mark: Mark = serde_json::from_str(text).expect(text);
            assert_eq!(serde_json::to_string(&mark).unwrap(), text);
        }
        // The writers give the same text as the `json!` form that databases already hold.
        assert_eq!(
            serde_json::to_string(&attrs(VatRate::Twenty, Some(amount("600")))).unwrap(),
            r#"{"rate":"20","base":"600.00"}"#
        );
        assert_eq!(
            serde_json::to_string(&with_purchase_base(
                attrs_of(
                    VatRate::Seven,
                    None,
                    Use::Exempt,
                    Some(("949", vec!["x".into()]))
                ),
                Some(amount("450")),
            ))
            .unwrap(),
            r#"{"rate":"7","base":null,"use":"EXEMPT","debit":"949","debitSub":["x"],"purchaseBase":45000}"#
        );
    }

    /// A mark without a rate, with an unknown rate or key, or with a share that does not parse
    /// fails to read with error 1008, which names the mark. It never becomes a supply without
    /// liabilities.
    #[test]
    fn a_mark_that_does_not_read_is_the_error_1008() {
        let id = Id::new();
        for bad in [
            r#"{"base":null}"#.to_string(),
            r#"{"rate":"","base":null}"#.to_string(),
            r#"{"rate":"двадцять","base":null}"#.to_string(),
            r#"{"rate":"20","base":null,"extra":1}"#.to_string(),
            r#"{"rate":"20","base":null,"use":"SOMETHING"}"#.to_string(),
            format!(
                r#"{{"rate":"20","base":null,"mixed":[{{"invoice":"{id}","qty":1,"taxableShare":"сто"}}]}}"#
            ),
        ] {
            let req = request("947", 1).attrs(stored_mark(&bad));
            let e = mark_of(&req).expect_err("a broken mark");
            assert_eq!(e.code(), 1008, "{bad}");
            assert!(e.to_string().contains(ATTR), "{e}");
        }
    }

    #[test]
    fn the_use_of_a_supply_rate() {
        assert_eq!(
            Use::of_supply_rate(Some(VatRate::Exempt)),
            Some(Use::Exempt)
        );
        assert_eq!(
            Use::of_supply_rate(Some(VatRate::NotObject)),
            Some(Use::NotObject)
        );
        // A zero rate is a taxable supply, a non-payer has no credit (п. 199.1, 198.5 ПКУ).
        for r in [
            VatRate::ZeroExport,
            VatRate::ZeroDomestic,
            VatRate::NonPayer,
            VatRate::Twenty,
        ] {
            assert_eq!(Use::of_supply_rate(Some(r)), None, "{r:?}");
        }
        for u in [Use::NonBusiness, Use::NotObject, Use::Exempt] {
            assert_eq!(Use::parse(u.code()), Some(u));
        }
        assert_eq!(Use::Exempt.event(), VatEventKind::ExemptUse);
        assert_eq!(Use::NotObject.event(), VatEventKind::NotObjectUse);
        assert_eq!(Use::NonBusiness.event().code(), EVENT);
    }

    fn rates() -> super::super::VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    #[test]
    fn vat_on_the_cost_written_off() {
        // 20 кг × 30,00 = 600,00 → 120,00
        assert_eq!(
            liability(&rates(), &line(VatRate::Twenty, None), amount("600")),
            Some((amount("600"), amount("120")))
        );
        assert_eq!(
            liability(&rates(), &line(VatRate::Seven, None), amount("600")),
            Some((amount("600"), amount("42")))
        );
    }

    #[test]
    fn the_base_is_not_lower_than_the_purchase_price() {
        // The stock is written down to 450.00, so the purchase price 600.00 is the base (п. 189.1
        // ПКУ).
        assert_eq!(
            liability(&rates(), &line(VatRate::Twenty, Some("600")), amount("450")),
            Some((amount("600"), amount("120")))
        );
        // A base entered below the cost does not lower it.
        assert_eq!(
            liability(&rates(), &line(VatRate::Twenty, Some("100")), amount("450")),
            Some((amount("450"), amount("90")))
        );
    }

    #[test]
    fn the_compensated_part_charges_nothing() {
        // Of 700 written off for 21 000,00, 500 are covered, which leaves 200 / 700 × 21 000 =
        // 6 000,00.
        let (written, l) = uncompensated(
            kernel::Qty::from_int(700),
            kernel::Qty::from_int(500),
            amount("21000"),
            line(VatRate::Twenty, None),
        );
        assert_eq!(written, amount("6000"));
        assert_eq!(
            liability(&rates(), &l, written),
            Some((amount("6000"), amount("1200")))
        );
        let (written, l) = uncompensated(
            kernel::Qty::from_int(500),
            kernel::Qty::from_int(500),
            amount("15000"),
            line(VatRate::Twenty, Some("15000")),
        );
        assert_eq!(liability(&rates(), &l, written), None);
    }

    fn share_60() -> kernel::VatCreditCoef {
        match kernel::VatCreditCoef::new(60.into()) {
            Ok(s) => s,
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn the_part_of_article_199_charges_the_rest_of_the_credit() {
        // 500 of a purchase at the share 60 % sold exempt for 15 000,00: 15 000 × 60 % = 9 000,00,
        // VAT 1 800,00
        let covered = Covered {
            compensated: kernel::Qty::ZERO,
            without_vat: kernel::Qty::ZERO,
            mixed: vec![MixedPart {
                invoice: Id::new(),
                qty: kernel::Qty::from_int(500),
                taxable_share: share_60(),
            }],
            pending: Vec::new(),
            taxed: Vec::new(),
            costs: None,
        };
        let (written, l) = uncovered(
            kernel::Qty::from_int(500),
            &covered,
            amount("15000"),
            line(VatRate::Twenty, None),
        );
        assert_eq!(
            liability(&rates(), &l, written),
            Some((amount("9000"), amount("1800")))
        );
    }

    #[test]
    fn the_pending_part_waits_for_the_credit() {
        // All 50 of 50 units for 15 000,00 were bought without a registered tax invoice, so nothing
        // is charged at the use. If it is registered on 20.04, 15 000,00 is charged on that date;
        // if it never is, nothing is.
        let april = kernel::date!(2026, 4, 20);
        let covered = |credit| Covered {
            pending: vec![PendingPart {
                purchase: Id::new(),
                qty: kernel::Qty::from_int(50),
                credit,
            }],
            ..Covered::NONE
        };
        let (written, l) = uncovered(
            kernel::Qty::from_int(50),
            &covered(Some(april)),
            amount("15000"),
            line(VatRate::Twenty, None),
        );
        assert_eq!(liability(&rates(), &l, written), None);
        assert_eq!(
            deferred(
                kernel::Qty::from_int(50),
                &covered(Some(april)),
                amount("15000"),
                None
            ),
            vec![(april, amount("15000"))]
        );
        assert!(
            deferred(
                kernel::Qty::from_int(50),
                &covered(None),
                amount("15000"),
                None
            )
            .is_empty()
        );
    }

    #[test]
    fn the_base_of_fifo_is_the_cost_of_the_batches_charged() {
        // 40 units with the credit at 30,00 and 60 without VAT at 50,00 make 4 200,00 written off.
        // The base is 1 200,00, not 40 / 100 × 4 200 = 1 680,00.
        let (with_credit, without) = (Id::new(), Id::new());
        let costs: BatchCosts = [
            (with_credit, (kernel::Qty::from_int(40), amount("1200"))),
            (without, (kernel::Qty::from_int(60), amount("3000"))),
        ]
        .into_iter()
        .collect();
        let covered = Covered {
            without_vat: kernel::Qty::from_int(60),
            taxed: vec![TaxedLayer {
                batch: with_credit,
                qty: kernel::Qty::from_int(40),
                share: None,
            }],
            ..Covered::NONE
        };
        assert_eq!(
            taxed_cost(kernel::Qty::from_int(100), &covered, amount("4200"), &costs),
            amount("1200")
        );
    }

    #[test]
    fn no_liabilities_without_vat() {
        for rate in [
            VatRate::ZeroExport,
            VatRate::ZeroDomestic,
            VatRate::Exempt,
            VatRate::NotObject,
        ] {
            assert_eq!(
                liability(&rates(), &line(rate, None), amount("600")),
                None,
                "{rate:?}"
            );
        }
        assert_eq!(
            liability(&rates(), &line(VatRate::Twenty, None), Amount::ZERO),
            None
        );
    }

    /// `event` must give the movement that the calculators of mod-inventory and mod-fuel and the
    /// write-off of mod-retail would build by hand.
    #[test]
    fn the_event_of_a_rate() {
        let by_hand = RegMovement::receipt("vat_events")
            .dim("direction", "OUT")
            .dim("event", EVENT)
            .amount("amountWithVat", amount("720"))
            .amount("vatAmount", amount("120"))
            .int("rateBp", 2000)
            .attrs(crate::platform::ledger::attrs::to_value(&VatEventAttrs {
                vat_rate: Some(VatRate::Twenty),
                doc_type: Some("inventory.stock_writeoff".into()),
                base: Some(amount("600")),
                ..Default::default()
            }));
        assert_eq!(
            event(
                &rates(),
                VatRate::Twenty,
                amount("600"),
                amount("120"),
                "inventory.stock_writeoff"
            ),
            by_hand
        );
    }
}
