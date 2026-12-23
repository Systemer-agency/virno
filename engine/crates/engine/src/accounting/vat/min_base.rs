//! The minimum VAT base of a supply (п. 188.1 ПКУ): the core service shared by every module that
//! supplies goods below their purchase price (the sales of trade, the transfers on commission).
//!
//! **Basis.** п. 188.1 ПКУ: the base of a supply of goods may not be lower than their purchase
//! price. The tax liabilities on the difference are recorded by a separate tax invoice with the
//! reason type 15 «складена на суму перевищення ціни придбання товарів/послуг над фактичною ціною
//! їх постачання» (Порядок заповнення ПН, наказ МФУ від 31.12.2015 № 1307). There are exactly three
//! exemptions in п. 188.1 абз. 2 ПКУ: prices under state regulation, gas for the needs of the
//! population, electricity priced on the market.
//!
//! * the rules that need no `ctx`: what a line is compared with ([`comparison_base`]) and the
//!   liabilities on the difference ([`line_liability`]);
//! * the protocol: a document whose goods leave at cost marks the costing request of a line with
//!   its base ([`attrs`], read back by [`line_of`]);
//! * the liabilities of the goods of one document by rate ([`goods_liabilities`]: the base of every
//!   marked line against the cost the provider of the costing protocol wrote off from `stock`) and
//!   their booking ([`book`]: Dt 949 Ct 643, whose credit
//!   [`liability::direct`](super::liability::direct) moves to the account of the scheme in force,
//!   and the `vat_events` event [`EVENT`] of the tax invoice of type 15 that `mod-vat` draws up);
//! * whether the control applies ([`enabled`]: to every VAT payer; the accounting policy cannot
//!   switch it off, because п. 188.1 абз. 2 ПКУ has no general exemption);
//! * the calculator [`MinBaseSupply`] that a module registers under its own code for its documents.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Amount, Date, Id, Moment, MomentBound, Price, Qty, Rounding};
use serde_json::Value;

use super::event::VatEvent;
use super::rates::VatRate;
use crate::accounting::chart::acc;
use crate::accounting::stock::{COSTING, COVER_OF, STOCK};
use crate::accounting::tax_profile::TaxProfileReadExt;
use crate::catalog::CatalogItem;
use crate::fields::Fields;
use crate::platform::document::{CostingRequest, Document, MovementSet};
use crate::platform::error::Result;
use crate::platform::ledger::calc::{Calculator, DimKey, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::platform::ledger::registers::Recorder;
use crate::posting::PostingReads;
use crate::typed::Ref;
use crate::typed::TypedRow;

/// The accounts the calculator writes: Дт 949 Кт 641, Дт 643 Кт 949 of a return.
const WRITTEN_ACCOUNTS: &[&str] = &[
    acc::TAXES.code(),
    acc::TAX_LIABILITIES.code(),
    acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
];

/// The `event` value of the `vat_events` movement for the liabilities on the difference.
pub const EVENT: &str = "MIN_BASE";

/// The attribute of the costing request of a line that is compared with its base: `{"tradeSale":
/// {"net": "<base of the line in UAH>", "rate": "<VAT rate code>", "exempt": "<reason>"}}` (it
/// keeps the name it had when only the sales of trade carried it).
pub const ATTR: &str = "tradeSale";

/// The code of the expense item for the liabilities on the difference (account 949).
pub const EXPENSE_ITEM: &str = "vat_min_base";
/// Name of the expense item [`EXPENSE_ITEM`].
pub const EXPENSE_ITEM_NAME: &str =
    "ПДВ на різницю між ціною придбання і ціною продажу (п. 188.1 ПКУ)";

/// The exemptions from the minimum base that a row can claim: the closed list of п. 188.1 абз. 2
/// ПКУ (checked against the text on zakon.rada.gov.ua): goods and services with prices regulated by
/// the state, gas supplied for the needs of the population, and electric energy priced on the
/// electricity market.
pub const EXEMPT_REASONS: &[(&str, &str)] = &[
    ("REGULATED_PRICE", "Ціни підлягають державному регулюванню"),
    (
        "GAS_POPULATION",
        "Газ, який постачається для потреб населення",
    ),
    (
        "ELECTRICITY_MARKET",
        "Електрична енергія, ціна на яку склалася на ринку електричної енергії",
    ),
];

/// The liabilities by VAT rate: rate → (base difference, VAT).
pub type ByRate = BTreeMap<VatRate, (Amount, Amount)>;

/// What a costing request carries for the check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinBaseLine {
    /// Base of the line: the amount without VAT in UAH.
    pub net: Amount,
    /// VAT rate of the line.
    pub rate: VatRate,
    /// An exemption reason chosen in the row (empty — none).
    pub exempt: String,
}

/// The mark of a line compared with its base, as stored under [`ATTR`] of its costing request:
/// written by [`attrs`] and [`mark`], read by [`line_of`]. It is one structure, so a line without
/// its base or rate cannot be written, and if one is stored it is the error 1008, never a line that
/// skips the check. `exempt` is `""` when the row claims no exemption, which is how the databases
/// store it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeSale {
    net: Amount,
    rate: VatRate,
    exempt: String,
}

impl crate::platform::ledger::attrs::Attr for TradeSale {
    const KEY: &'static str = ATTR;
}

/// Returns the mark of a costing request for a line compared with its base ([`ATTR`]); `exempt` is
/// the exemption chosen in the row ([`EXEMPT_REASONS`], `""` for none).
pub fn attrs(net: Amount, rate: VatRate, exempt: &str) -> TradeSale {
    TradeSale {
        net,
        rate,
        exempt: exempt.to_string(),
    }
}

/// Adds the mark [`ATTR`] to the other attributes of a costing request (a request that a valuation
/// built: a transfer to a commission agent).
pub fn mark(req: CostingRequest, net: Amount, rate: VatRate, exempt: &str) -> CostingRequest {
    req.with(&attrs(net, rate, exempt))
}

/// Returns the line a costing request carries ([`ATTR`]), or `None` for an issue without the check.
/// A mark that does not parse is the error 1008.
pub fn line_of(req: &CostingRequest) -> Result<Option<MinBaseLine>> {
    Ok(req.attr::<TradeSale>()?.map(|m| MinBaseLine {
        net: m.net,
        rate: m.rate,
        exempt: m.exempt,
    }))
}

/// Returns whether a costing request carries the mark [`ATTR`], without parsing it ([`line_of`]
/// does).
pub fn is_marked(req: &CostingRequest) -> bool {
    req.has::<TradeSale>()
}

/// The ordinary price of an item (п. 188.1 абз. 2 ПКУ: the base of a supply of self-made goods is
/// not lower than their ordinary price, пп. 14.1.71 ПКУ): the fields that [`comparison_base`]
/// reads. The core declares them, so it reads them typed: a damaged stored value is an error that
/// names the field by its label, never «no ordinary price», which would silently drop the
/// comparison with the minimum base. `mod-vat` puts these fields on the card of an item (its
/// extension `VatOnItem`, a `flatten` block), so one declaration holds the key, the label and the
/// class of each field.
#[derive(crate::typed::CatalogFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct OrdinaryPrice {
    // п. 188.1 ПКУ: the base of the supply of own products is not lower than the ordinary
    // price (пп. 14.1.71 ПКУ); posting_input: the minimum base of the VAT reads it (`min_base`)
    #[field(
        posting_input,
        label = "Звичайна ціна без ПДВ (п. 188.1 ПКУ)",
        hint = "Для власної продукції: база оподаткування постачання не нижча за звичайну ціну",
        facet = "Ціни"
    )]
    pub ordinary_price: Option<Amount>,
    // posting_input: the minimum base of the VAT reads the price from this day (`min_base`)
    #[field(posting_input, label = "Звичайна ціна: діє з", facet = "Ціни")]
    pub ordinary_price_date: Option<Date>,
}

/// Returns the base that a goods line may not go below (п. 188.1 абз. 2 ПКУ). For goods it is the
/// purchase price (`cost`: the cost written off plus the write-down to net realisable value that
/// the units carried, [`goods_liabilities`]). For self-made products it is the ordinary price
/// ([`OrdinaryPrice`] × quantity, from its date; пп. 14.1.71 ПКУ; the program takes the price of
/// the card, and that way of determining it is unverified). `None` means there is nothing to
/// compare with (a product without an ordinary price). The kind of the item and its ordinary price
/// are read strictly: a damaged one is an error that names the field, so it never leads to
/// comparing the goods with the cost or a product with nothing.
pub fn comparison_base(
    item: &CatalogItem,
    qty: Qty,
    cost: Amount,
    date: Date,
) -> Result<Option<Amount>> {
    let f = crate::core_catalogs::ItemData::F;
    // A card without a kind is goods (the default of the field `kind`).
    if item.data.read(f.kind)? != Some(crate::core_catalogs::ItemKind::Product) {
        return Ok(Some(cost));
    }
    let OrdinaryPrice {
        ordinary_price,
        ordinary_price_date,
    } = item.data::<OrdinaryPrice>()?;
    let Some(price) = ordinary_price.filter(|p| p.is_positive()) else {
        return Ok(None);
    };
    if ordinary_price_date.is_some_and(|from| from > date) {
        return Ok(None);
    }
    Ok(Some(Price::new(price.decimal()) * qty))
}

/// Returns the tax liabilities on the difference of one line, `(base difference, VAT)`, when the
/// cost written off exceeds the base and the line bears VAT and claims no exemption.
pub fn line_liability(
    rates: &super::VatRates,
    line: &MinBaseLine,
    cost: Amount,
) -> Option<(Amount, Amount)> {
    if !line.exempt.trim().is_empty() {
        return None;
    }
    let rate = Some(line.rate)
        .filter(|r| r.is_taxed())
        .and_then(|r| rates.percent(r))?;
    let diff = cost - line.net;
    if !diff.is_positive() {
        return None;
    }
    // 300.00 × 20 % = 60.00
    Some((diff, diff.percent(rate, Rounding::Kopeck)))
}

/// Adds `(base, VAT)` to the liabilities of a rate.
pub fn add(by_rate: &mut ByRate, rate: VatRate, base: Amount, vat: Amount) {
    let e = by_rate.entry(rate).or_insert((Amount::ZERO, Amount::ZERO));
    e.0 += base;
    e.1 += vat;
}

/// Returns the liabilities of the goods of one document by rate. Every costing request marked with
/// [`attrs`] is checked against the purchase price of the units that the provider wrote off from
/// `stock` for its line (an issue, a transfer to another valued register), compared by
/// [`comparison_base`] (a line without a card of its item is compared with the purchase price).
///
/// The purchase price is the cost written off **plus the write-down to net realisable value** that
/// the units carried (the attribute [`crate::accounting::stock::WRITEDOWN`] of the expense
/// movement: write-downs less restorations, НП(С)БО 9 п. 24–28), which gives their initial cost
/// (НП(С)БО 9 п. 9: the price paid to the supplier, the import duty, the transport costs). п. 188.1
/// абз. 2 ПКУ names three measures in one sentence: «ціни придбання» for goods, «звичайних цін» for
/// self-made goods and «балансової (залишкової) вартості за даними бухгалтерського обліку» for
/// non-current assets. A write-down is an accounting estimate and does not change the price at
/// which the goods were bought.
pub fn goods_liabilities(ctx: &dyn PostingReads, recorder: &Id, date: Date) -> Result<ByRate> {
    let mut by_rate = ByRate::new();
    let Some(lines) = LineCosts::of(ctx, recorder, date)? else {
        return Ok(by_rate);
    };
    for (line, l) in &lines.lines {
        let Some(cost) = lines.own.get(line) else {
            continue;
        };
        if let Some((base, vat)) = lines.liability(ctx, *line, l, *cost)? {
            add(&mut by_rate, l.rate, base, vat);
        }
    }
    Ok(by_rate)
}

/// The change of the liabilities of a document on the date of a correction of the cost of its
/// goods: a receipt covered the units a line sold beyond the stock, so their purchase price became
/// known only then (ЗІР 101.16 № 40388: the tax invoice of type 15 on the date of the first event
/// of the purchase, by analogy, unverified). `more` means the liabilities grow (a tax invoice of
/// type 15), `less` that they go down (its adjustment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CoverLiability {
    pub at: Moment,
    pub more: ByRate,
    pub less: ByRate,
}

/// Returns how corrections of their cost change the liabilities for one document's goods
/// ([`CoverLiability`]), in date order: for each line, the liability on the cost through the
/// correction less the liability on the cost before it ([`line_liability`]).
pub fn cover_liabilities(
    ctx: &dyn PostingReads,
    recorder: &Id,
    date: Date,
) -> Result<Vec<CoverLiability>> {
    let Some(lines) = LineCosts::of(ctx, recorder, date)? else {
        return Ok(Vec::new());
    };
    let mut by_moment: BTreeMap<Moment, (ByRate, ByRate)> = BTreeMap::new();
    for (line, l) in &lines.lines {
        let (Some(own), Some(corrections)) = (lines.own.get(line), lines.corrections.get(line))
        else {
            continue;
        };
        let mut cost = *own;
        let mut steps: BTreeMap<Moment, Amount> = BTreeMap::new();
        for (at, delta) in corrections {
            *steps.entry(*at).or_insert(Amount::ZERO) += *delta;
        }
        for (at, delta) in steps {
            let before = lines.liability(ctx, *line, l, cost)?;
            cost += delta;
            let after = lines.liability(ctx, *line, l, cost)?;
            let zero = (Amount::ZERO, Amount::ZERO);
            // saturate: no liability (the price covers the purchase cost) is a zero one
            let (b0, v0) = before.unwrap_or(zero);
            // saturate: no liability (the price covers the purchase cost) is a zero one
            let (b1, v1) = after.unwrap_or(zero);
            let (base, vat) = (b1 - b0, v1 - v0);
            let e = by_moment.entry(at).or_default();
            if base.is_positive() || vat.is_positive() {
                add(&mut e.0, l.rate, base, vat);
            } else if base.is_negative() || vat.is_negative() {
                add(&mut e.1, l.rate, -base, -vat);
            }
        }
    }
    Ok(by_moment
        .into_iter()
        .filter(|(_, (more, less))| !more.is_empty() || !less.is_empty())
        .map(|(at, (more, less))| CoverLiability { at, more, less })
        .collect())
}

/// The marked lines of a document and the cost that the provider of the costing protocol wrote off
/// for each ([`goods_liabilities`]): its own issue, and the corrections that a later receipt made
/// by covering its shortage ([`COVER_OF`]: an additional charge is an expense, a reversal is a
/// receipt without quantity).
struct LineCosts {
    lines: Vec<(i64, MinBaseLine)>,
    own: BTreeMap<i64, Amount>,
    corrections: BTreeMap<i64, Vec<(Moment, Amount)>>,
    items: BTreeMap<i64, (Id, Qty)>,
    rates: super::VatRates,
    date: Date,
}

impl LineCosts {
    fn of(ctx: &dyn PostingReads, recorder: &Id, date: Date) -> Result<Option<LineCosts>> {
        let requests = ctx.recorder_costing_requests(recorder)?;
        let mut lines: Vec<(i64, MinBaseLine)> = Vec::new();
        for r in &requests {
            if let Some(l) = line_of(&r.request)? {
                lines.push((r.request.line_no, l));
            }
        }
        if lines.is_empty() {
            return Ok(None);
        }
        let mut own: BTreeMap<i64, Amount> = BTreeMap::new();
        let mut corrections: BTreeMap<i64, Vec<(Moment, Amount)>> = BTreeMap::new();
        for m in ctx.recorder_movements(recorder)? {
            if m.register != STOCK || m.source != COSTING {
                continue;
            }
            let amount = m.row.amount(
                crate::accounting::stock::register::StockRecord::F
                    .amount
                    .name(),
            )?;
            if m.attrs.as_ref().is_some_and(|a| a.get(COVER_OF).is_some()) {
                let delta = if m.sign < 0 { amount } else { -amount };
                corrections
                    .entry(m.line_no)
                    .or_default()
                    .push((m.moment, delta));
            } else if m.sign < 0 {
                *own.entry(m.line_no).or_insert(Amount::ZERO) +=
                    amount + carried_writedown(m.attrs.as_ref())?;
            }
        }
        let items = requests
            .iter()
            .map(|r| (r.request.line_no, (r.request.item, r.request.qty)))
            .collect();
        Ok(Some(LineCosts {
            lines,
            own,
            corrections,
            items,
            rates: super::VatRates::on(ctx, date)?,
            date,
        }))
    }

    /// Returns the liability of `line` at the cost `cost`, compared by [`comparison_base`].
    fn liability(
        &self,
        ctx: &dyn PostingReads,
        line: i64,
        l: &MinBaseLine,
        cost: Amount,
    ) -> Result<Option<(Amount, Amount)>> {
        let compare = match self.items.get(&line) {
            Some((item, qty)) => match ctx.catalog_item_opt(item)? {
                Some(i) => comparison_base(&i, *qty, cost, self.date)?,
                None => Some(cost),
            },
            None => Some(cost),
        };
        Ok(compare.and_then(|c| line_liability(&self.rates, l, c)))
    }
}

/// Returns the write-down to net realisable value that an expense movement of `stock` carried away
/// ([`crate::accounting::stock::WRITEDOWN`], written by the provider of the costing protocol), or
/// zero if there is none. A mark that does not parse is the error 1008, not a movement without a
/// write-down, because the minimum base would lose it (п. 188.1 ПКУ).
pub fn carried_writedown(attrs: Option<&Value>) -> Result<Amount> {
    Ok(
        match crate::platform::ledger::attrs::attr_in::<crate::accounting::stock::Writedown>(attrs)?
        {
            Some(w) => w.0,
            None => Amount::ZERO,
        },
    )
}

/// Returns the documents with costing requests marked with [`attrs`] at the `stock` keys among
/// `keys`, from `from` on. These are the documents whose liabilities an earlier movement of the key
/// may change.
pub fn recorders_of_keys(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    keys: &[DimKey],
    from: Moment,
) -> Result<BTreeSet<Id>> {
    let mut out = BTreeSet::new();
    let mut seen: BTreeSet<(Id, Id)> = BTreeSet::new();
    let ctx = tx.read();
    let layouts = crate::accounting::stock::store::Layouts::of(ctx.app())?;
    for key in keys.iter().filter(|k| k.register == STOCK) {
        let (Some(wh), Some(item)) = (key.dim(0), key.dim(1)) else {
            continue;
        };
        let (Ok(wh), Ok(item)) = (Id::parse(wh), Id::parse(item)) else {
            continue;
        };
        if !seen.insert((wh, item)) {
            continue;
        }
        for r in ctx.costing_requests(
            org,
            Some(&crate::document::Loc::one(wh)),
            Some(crate::typed::AnyItemRef(item)),
            Some(MomentBound::Before(from)),
        )? {
            if is_marked(&r.request) {
                out.insert(r.recorder_id);
            }
        }
        // A receipt that covered an earlier document's shortage corrected its cost, which changes
        // its liabilities on the date of the correction (read once for the calculators of the
        // call).
        out.extend(crate::accounting::stock::store::cover_recorders_shared(
            tx,
            &layouts,
            org,
            &crate::accounting::stock::StockKey::new(
                crate::typed::Ref::new(wh),
                crate::typed::Ref::new(item),
            ),
            from,
        )?);
    }
    Ok(out)
}

/// Writes the entries Dt 949 Ct 643 and the events [`EVENT`] of the liabilities by rate of the
/// document `doc` with the buyer `cp` under `contract`;
/// [`liability::direct`](super::liability::direct) moves the credit to the account of the scheme in
/// force. `sign` −1 reverses the liabilities on the debit of 643 (a return of the goods, п. 192.1
/// ПКУ), and `sale` names the supply a reversal belongs to.
#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
pub fn book(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    by_rate: &ByRate,
    cp: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: crate::typed::Ref<crate::kinds::Contract>,
    sign: i8,
    doc: &Document,
    sale: Option<Id>,
) -> Result<()> {
    let cp = cp.id();
    let contract = contract.id();
    book_with(
        ctx,
        set,
        doc,
        MinBaseBooking {
            by_rate,
            expense: MinBaseExpense::Other,
            counterparty: cp,
            contract,
            sign,
            sale,
        },
    )
}

/// What [`book_with`] books: the liabilities by rate, the expense they go to, the parties of the
/// supply, the sign (−1 — a return) and the supply a reversal belongs to.
#[derive(Debug, Clone, Copy)]
pub struct MinBaseBooking<'a> {
    pub by_rate: &'a ByRate,
    pub expense: MinBaseExpense,
    pub counterparty: Id,
    pub contract: Id,
    pub sign: i8,
    pub sale: Option<Id>,
}

/// The expense that the liabilities of the minimum base are booked on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinBaseExpense {
    /// 949 with the expense item «ПДВ на різницю…» ([`EXPENSE_ITEM`]): a supply below the purchase
    /// price, a service provided free of charge for another purpose.
    Other,
    /// 93 «Витрати на збут» with the expense item: a service provided free of charge to promote
    /// sales (НП(С)БО 16 п. 19; the counterpart, for services, of the rule for goods).
    Selling(Id),
}

/// [`book`] on the expense of the booking ([`MinBaseBooking::expense`]).
pub fn book_with(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    doc: &Document,
    booking: MinBaseBooking<'_>,
) -> Result<()> {
    let MinBaseBooking {
        by_rate,
        expense: expense_side,
        counterparty: cp,
        contract,
        sign,
        sale,
    } = booking;
    if by_rate.is_empty() {
        return Ok(());
    }
    let expense_side = match expense_side {
        MinBaseExpense::Other => {
            let item = ctx.require_catalog_by_code(
                <acc::ExpenseItem as crate::typed::Kind>::CODE,
                EXPENSE_ITEM,
            )?;
            acc::OTHER_OPERATING_EXPENSE_ITEMS.with(Some(Ref::new(item.id)))
        }
        MinBaseExpense::Selling(item) => acc::SELLING_EXPENSES.with(Some(Ref::new(item))),
    };
    let tax = super::liability::vat_tax_id(ctx)?;
    let rates = super::VatRates::on(ctx, doc.date)?;
    // The returned part waits for its adjustment («зменшення, що чекає реєстрації РК»); the
    // liability itself goes to 641 (`liability::direct`).
    let kind = if sign < 0 {
        super::balance_kind::kind_ref(ctx, super::Kind643::PendingAdjustment)?
    } else {
        super::balance_kind::tax_invoice_scheme_kind(ctx)?
    };
    for (rate, (base, vat)) in by_rate {
        let parties = (Some(Ref::new(cp)), Some(Ref::new(contract)), kind);
        // The supply books the liability of the minimum base on 641 (п. 187.1, 188.1 ПКУ). Its
        // decrease on a return waits on the debit of 643 for the buyer to register the adjustment
        // (пп. 192.1.1 ПКУ, the last paragraph).
        let e = if sign < 0 {
            acc::entry(
                acc::TAX_LIABILITIES.with(parties),
                expense_side.clone(),
                *vat,
            )
            .content(format!(
                "Зменшення податкових зобов'язань мінімальної бази на повернуту частину (п. 188.1, 192.1 ПКУ), {}",
                doc.number
            ))
        } else {
            super::liability::direct(
                acc::entry(
                    expense_side.clone(),
                    acc::TAX_LIABILITIES.with(parties),
                    *vat,
                )
                .content(format!(
                    "Податкові зобов'язання на різницю між ціною придбання і ціною постачання (п. 188.1 ПКУ), {}",
                    doc.number
                )),
                tax.as_deref(),
            )
        };
        set.entry(e);
        let attrs = super::attrs::VatEventAttrs {
            vat_rate: Some(*rate),
            doc_type: Some(doc.doc_type.to_string()),
            base: Some(*base),
            sale,
            ..Default::default()
        };
        set.movement(
            VatEvent::out(EVENT)
                .sign(sign)
                .party(cp, contract)
                .amounts(*base + *vat, *vat)
                .rate(&rates, rate.code())
                .attrs(attrs)
                .movement(),
        );
    }
    Ok(())
}

/// Returns whether the minimum base applies to the supplies of `org` on `date`, which is the case
/// when the organization is a VAT payer. Under п. 188.1 абз. 2 ПКУ (redaction of 01.11.2026) the
/// base «не може бути нижче ціни придбання», there are three exemptions and a row claims its own
/// (`minBaseExempt`), so no option of the accounting policy switches the control off.
pub fn enabled(ctx: &dyn crate::posting::BoundedReads, org: &Id, date: Date) -> Result<bool> {
    ctx.is_vat_payer(org, date)
}

/// The calculator of the minimum base for the documents of a module (п. 188.1 ПКУ). For every
/// document of its types with costing requests marked [`attrs`] at the `stock` keys, [`book`] books
/// the liabilities of its goods ([`goods_liabilities`]) to the counterparty and the contract of its
/// header. It runs after the provider of the costing protocol ([`COSTING`]) in the same round,
/// because the cost is known only after the issue is valued. `mod-consignment` registers it as
/// `consignment.min_base` (the transfers on commission); the calculator of trade (`trade.min_base`)
/// adds the services of a sale to the same rules.
pub struct MinBaseSupply {
    /// The source of the entries and movements (`<module>_min_base`).
    pub code: &'static str,
    /// The document types of the module whose marked requests it books (the calculators of other
    /// modules book the requests of their documents).
    pub doc_types: &'static [&'static str],
}

impl Calculator for MinBaseSupply {
    fn code(&self) -> &str {
        self.code
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> crate::calc::Reads {
        crate::calc::Reads {
            info: &["accounting_policy", "tax_status"],
            cards: &["item", "organization"],
            posted_cards: &["expense_item", "tax", "vat_balance_kind"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Мінімальна база ПДВ")
    }

    fn watches(&self) -> &[&str] {
        &[STOCK]
    }

    fn after_if_registered(&self) -> &[&'static str] {
        &[COSTING]
    }

    /// Dt 949 Ct 641 (Dt 643 Ct 949 of a return) and the `vat_events` event of the
    /// tax invoice of type 15.
    fn writes(&self) -> Writes {
        Writes {
            registers: &["vat_events"],
            accounts: WRITTEN_ACCOUNTS,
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
        for id in recorders_of_keys(tx, org, keys, from)? {
            self.rebuild(tx, &id)?;
        }
        Ok(())
    }
}

impl MinBaseSupply {
    /// Rebuilds the minimum base entries and events of one document.
    fn rebuild(&self, tx: &mut DerivedTx<'_, '_>, id: &Id) -> Result<()> {
        tx.delete_gl_entries(id, None)?;
        tx.delete_movements(id, None)?;
        let Some(doc) = tx.document_opt(id)? else {
            return Ok(());
        };
        if !self.doc_types.contains(&doc.doc_type.as_str()) {
            return Ok(());
        }
        let read = tx.read();
        if !enabled(&read, &doc.org, doc.date)? {
            return Ok(());
        }
        let by_rate = goods_liabilities(&read, id, doc.date)?;
        let covers = cover_liabilities(&read, id, doc.date)?;
        if by_rate.is_empty() && covers.is_empty() {
            return Ok(());
        }
        // Takes the deal party of the document by its role, not by a literal field name.
        let Some(party) = crate::document::party::deal_field_of(read.app(), &doc.doc_type) else {
            return Err(crate::platform::error::Error::internal(format!(
                "the document `{}` books the VAT of a minimal base, but declares no deal party (`party(…, settles)`)",
                doc.doc_type
            )));
        };
        let cp = doc.header.req_id(party, "Контрагент")?;
        let contract = doc.header.req_id("contract", "Договір")?;
        let mut set = MovementSet::new();
        book(
            &read,
            &mut set,
            &by_rate,
            crate::typed::Ref::new(cp),
            crate::typed::Ref::new(contract),
            1,
            &doc,
            None,
        )?;
        for c in &covers {
            book_cover(
                &read,
                &mut set,
                c,
                crate::typed::Ref::new(cp),
                crate::typed::Ref::new(contract),
                &doc,
            )?;
        }
        let recorder = Recorder {
            id: doc.id,
            org: doc.org,
            moment: doc.moment(),
        };
        tx.write_movements(&recorder, set)
    }
}

/// Books a [`CoverLiability`] on its date: the liabilities that grew (a tax invoice of type 15)
/// and those that went down (its adjustment), with the content that names the reason.
pub fn book_cover(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    c: &CoverLiability,
    cp: crate::typed::Ref<crate::kinds::Counterparty>,
    contract: crate::typed::Ref<crate::kinds::Contract>,
    doc: &Document,
) -> Result<()> {
    let cp = cp.id();
    let contract = contract.id();
    for (by_rate, sign, content) in [
        (
            &c.more,
            1,
            "Податкові зобов'язання на різницю між ціною придбання товару, проданого понад залишок, і ціною його постачання — ціну придбання визначило надходження (п. 188.1 ПКУ)",
        ),
        (
            &c.less,
            -1,
            "Зменшення податкових зобов'язань мінімальної бази: товар, проданий понад залишок, надійшов дешевше (п. 188.1, 192.1 ПКУ)",
        ),
    ] {
        let mut part = MovementSet::new();
        book(
            ctx,
            &mut part,
            by_rate,
            crate::typed::Ref::new(cp),
            crate::typed::Ref::new(contract),
            sign,
            doc,
            None,
        )?;
        for e in &mut part.gl {
            e.moment = Some(c.at);
            e.content = format!("{content}, {}", doc.number);
        }
        for m in &mut part.regs {
            m.moment = Some(c.at);
        }
        set.gl.extend(part.gl);
        set.regs.extend(part.regs);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::amount;
    use serde_json::json;

    fn line(net: &str, rate: &str, exempt: &str) -> MinBaseLine {
        MinBaseLine {
            net: amount(net),
            rate: VatRate::parse(rate).unwrap(),
            exempt: exempt.into(),
        }
    }

    fn rates() -> super::super::VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    #[test]
    fn liability_on_the_difference_to_the_purchase_price() {
        // Bought 10 kg × 150.00, sold at 120.00 without VAT: 1 500 − 1 200 = 300; 300 × 20 % =
        // 60.00.
        assert_eq!(
            line_liability(&rates(), &line("1200", "20", ""), amount("1500")),
            Some((amount("300"), amount("60")))
        );
        // 7 %: 300 × 7 % = 21.00
        assert_eq!(
            line_liability(&rates(), &line("1200", "7", ""), amount("1500")),
            Some((amount("300"), amount("21")))
        );
        // rounding: 0.07 × 20 % = 0.014 → 0.01
        assert_eq!(
            line_liability(&rates(), &line("100", "20", ""), amount("100.07")),
            Some((amount("0.07"), amount("0.01")))
        );
    }

    #[test]
    fn no_liability_at_or_above_the_purchase_price_or_without_vat() {
        assert_eq!(
            line_liability(&rates(), &line("1500", "20", ""), amount("1500")),
            None
        );
        assert_eq!(
            line_liability(&rates(), &line("1600", "20", ""), amount("1500")),
            None
        );
        for rate in ["0_export", "0_domestic", "EXEMPT", "NOT_OBJECT"] {
            assert_eq!(
                line_liability(&rates(), &line("1200", rate, ""), amount("1500")),
                None,
                "{rate}"
            );
        }
        assert_eq!(
            line_liability(
                &rates(),
                &line("1200", "20", "REGULATED_PRICE"),
                amount("1500")
            ),
            None
        );
    }

    #[test]
    fn a_marked_request_carries_its_line() {
        let req = CostingRequest::new(
            crate::typed::Ref::new(Id::new()),
            crate::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "902",
        )
        .with(&attrs(amount("1200"), VatRate::Twenty, ""));
        assert_eq!(line_of(&req).unwrap(), Some(line("1200", "20", "")));
        let plain = CostingRequest::new(
            crate::typed::Ref::new(Id::new()),
            crate::typed::Ref::new(Id::new()),
            Qty::from_int(1),
            "902",
        );
        assert_eq!(line_of(&plain).unwrap(), None);
    }

    #[test]
    fn the_purchase_price_includes_the_writedown_carried() {
        // 100 kg bought at 200.00 and written down to 150.00: the sale writes off 15 000.00 and
        // carries 5 000.00 of write-down, so the purchase price is 20 000.00.
        assert_eq!(
            carried_writedown(Some(
                &json!({crate::accounting::stock::WRITEDOWN: "5000.00"})
            ))
            .unwrap(),
            amount("5000")
        );
        assert_eq!(carried_writedown(None).unwrap(), Amount::ZERO);
        assert_eq!(
            line_liability(
                &rates(),
                &line("16000", "20", ""),
                amount("15000") + amount("5000")
            ),
            Some((amount("4000"), amount("800")))
        );
    }
}
