//! Code shared by the module's documents: the header field metadata (counterparty, contract of the
//! document's kind), the goods rows ([`GoodsItem`], the priced amounts [`PricedAmounts`]), a
//! document's agent ([`Agent`]: its place in `consignment.stock_at_agents`), the checks of the rows
//! and of the items, the prices and VAT of the goods rows ([`Prices`]) and the VAT events
//! ([`VatEvents`]).
//!
//! The documents are structures: each declares its header and tables in its own folder. The goods
//! rows flatten [`GoodsItem`] (and the priced ones [`PricedAmounts`]), so the shared code reads and
//! writes them by the identifiers of these blocks.

use engine::acc;
use engine::accounting::registers::vat_events::{VatDirection, VatEventKind};
use engine::core_catalogs::{
    ContractData, ContractVatMode, ItemData, ItemKind, STOCK_ITEM_KINDS, contract_ref,
};
use engine::kinds::{Contract, Counterparty, Currency, Item};
use engine::prelude::*;
use engine::stock::{StockAccounts, StockPlace};
use engine::typed::{DocFields, FieldId, FieldSet, Kind, Ref, TableId, TypedRow};
use engine::vat::{VatEvent, VatRate};
use kernel::{Days, GrossAmount, NetAmount};

use super::codes::ConsignmentTransfer;
use crate::model::AgentKind;
use crate::model::contract::AgentContractData;
use crate::registers::STOCK_AT_AGENTS;

/// The goods label in the texts of row errors: «Товари, рядок 3: …».
pub const GOODS_LABEL: &str = "Товари";

/// The `vat_events` event for an increase of a supply's compensation (п. 192.1 ПКУ), when the agent
/// sells above the price of the transfer: the core's event [`engine::vat::PRICE_INCREASE`].
pub const PRICE_INCREASE_EVENT: &str = engine::vat::PRICE_INCREASE;

/// Message prefix of a row: «Товари, рядок 3: …».
pub fn row_msg(label: &str, i: usize, msg: &str) -> String {
    format!("{label}, рядок {}: {msg}", i + 1)
}

/// Field path of a row: `goods[2].qty`.
pub fn path<R, T: ?Sized>(
    table: TableId<R, impl Sized>,
    i: usize,
    field: FieldId<T, impl Sized>,
) -> String {
    format!("{}[{i}].{}", table.name(), field.name())
}

/// The error text for a contract of the wrong kind.
fn kind_message(kinds: &[AgentKind]) -> &'static str {
    match kinds {
        [AgentKind::Commission] => {
            "Договір має бути з комісіонером (вид «З комісіонером»). Оберіть договір комісії"
        }
        [AgentKind::Processing] => {
            "Договір має бути з переробником (вид «З переробником»). Оберіть договір переробки"
        }
        // Both kinds (the write-off): any other list is not declared by a document.
        _ => {
            "Договір має бути з комісіонером або з переробником (вид «З комісіонером», «З переробником»)"
        }
    }
}

/// Metadata of a document's contract field (`#[field(ctor = contract_of(…))]`): the contract
/// belongs to the organization and to the counterparty `cp_field` and is of one of the module's
/// kinds; it is filled when exactly one contract fits.
pub fn contract_of(name: &str, label: &str, cp_field: &str, kinds: &[AgentKind]) -> FieldMeta {
    let codes: Vec<&str> = kinds.iter().map(|k| k.contract_kind()).collect();
    let mut f = contract_ref(name, label, cp_field, &codes).required();
    f.choice.insert(
        0,
        ChoiceParam::context("$org", ChoiceContextKey::Org).message(
            "Договір «{value}» укладено іншою організацією. Оберіть договір цієї організації.",
        ),
    );
    for p in &mut f.choice {
        if p.param == ContractData::F.kind.name() {
            p.message = Some(kind_message(kinds).to_string());
        }
    }
    f
}

/// The item choices of a stock row (`#[field(meta = stock_item)]`): no groups and no services.
pub fn stock_item(f: FieldMeta) -> FieldMeta {
    stock_item_with(f, "«{value}» — послуга, її не обліковують на складі")
}

/// [`stock_item`] with its own error text for a service.
pub fn stock_item_with(f: FieldMeta, service_text: &str) -> FieldMeta {
    f.choice(
        ChoiceParam::value("$isGroup", json!(false))
            .message("«{value}» — група номенклатури, оберіть товар"),
    )
    .choice(ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS).message(service_text))
}

/// The item choices of a service row: services only, with the text `text`.
pub fn service_item(f: FieldMeta, text: &str) -> FieldMeta {
    f.choice(
        ChoiceParam::values(ItemData::F.kind.name(), &[ItemKind::Service.code()]).message(text),
    )
}

/// A goods row: a stock item and its quantity. These are the goods of «Передача в переробку»,
/// «Повернення матеріалів з переробки» and «Списання запасів у комісіонера (переробника)», and the
/// first fields of every priced row.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct GoodsItem {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
}

/// The amounts of a priced row after its price: `qty × price`, the rate, the VAT by the prices
/// of the contract (`Prices`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PricedAmounts {
    #[field(label = "Сума", default, read_only, hint = "Кількість × ціна")]
    pub amount: Amount,
    /// The rate of the row: derived from the item and the VAT status of the seller
    /// (`engine::vat::derive_line_rate`; пп. «а» п. 193.1, ст. 180 ПКУ).
    #[field(
        label = "Ставка ПДВ",
        hint = "Береться з картки номенклатури й статусу продавця; змінену вручну програма не перезаписує",
        derived(engine::vat::LINE_RATE_RULE, &["item"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(label = "ПДВ", default, read_only)]
    pub vat_amount: Amount,
}

/// A priced row of goods (передача, звіт, повернення): the goods, the price, the amounts.
pub trait PricedRow {
    fn goods(&self) -> &GoodsItem;
    fn price(&self) -> Option<Price>;
    fn amounts(&self) -> &PricedAmounts;
}

/// Implements [`PricedRow`] of a row `{ goods: GoodsItem, price: Option<Price>, amounts:
/// PricedAmounts }`.
macro_rules! priced_row {
    ($ty:ty) => {
        impl $crate::documents::common::PricedRow for $ty {
            fn goods(&self) -> &$crate::documents::common::GoodsItem {
                &self.goods
            }
            fn price(&self) -> Option<engine::kernel::Price> {
                self.price
            }
            fn amounts(&self) -> &$crate::documents::common::PricedAmounts {
                &self.amounts
            }
        }
    };
}
pub(crate) use priced_row;

/// Identifiers of a row's goods block.
pub const G: <GoodsItem as FieldSet>::Ids = GoodsItem::F;
/// Identifiers of a row's priced amounts.
pub const A: <PricedAmounts as FieldSet>::Ids = PricedAmounts::F;

/// How the row prices of a document relate to VAT (`contract.vatMode`, the organization's status).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Prices {
    /// The prices include VAT: the VAT is the part of the amount (`gross × rate / (1 + rate)`).
    Included,
    /// The VAT is on top of the prices (`net × rate`).
    Excluded,
    /// No VAT: an organization that is not a VAT payer, a contract «Без ПДВ».
    Without,
}

impl Prices {
    /// The prices of a contract: «Експорт» and a blank mode mean prices with VAT, because a
    /// transfer on commission and a processing are domestic operations.
    pub fn of_contract(mode: Option<ContractVatMode>) -> Prices {
        match mode {
            None | Some(ContractVatMode::Included) | Some(ContractVatMode::Export) => {
                Prices::Included
            }
            Some(ContractVatMode::Excluded) => Prices::Excluded,
            Some(ContractVatMode::None) => Prices::Without,
        }
    }

    /// The prices of a contract card: a blank mode means with VAT, and a damaged one is a field
    /// error.
    pub fn of_card(card: &CatalogItem) -> Result<Prices> {
        Ok(Prices::of_contract(
            card.data.read(ContractData::F.vat_mode)?,
        ))
    }

    /// Returns `(VAT, amount with VAT)` for a row's `amount` at `rate` (`None` if it is not a rate
    /// of the law, and then there is no VAT). The VAT is rounded to the kopeck at the percent that
    /// the list of rates gives on the date (`engine::vat::VatRates::in_gross`, `VatRates::on_net`).
    pub fn vat_of(
        self,
        rates: &engine::vat::VatRates,
        amount: Amount,
        rate: Option<VatRate>,
    ) -> (Amount, Amount) {
        match (self, rate) {
            (Prices::Included, Some(r)) => {
                let vat = rates.in_gross(r, GrossAmount::from_amount(amount)).vat();
                (vat, amount)
            }
            (Prices::Excluded, Some(r)) => {
                let vat = rates.on_net(r, NetAmount::from_amount(amount)).vat();
                (vat, amount + vat)
            }
            (Prices::Included | Prices::Excluded, None) | (Prices::Without, _) => {
                (Amount::ZERO, amount)
            }
        }
    }

    /// Returns `(VAT, amount with VAT)` for each row of one document, given as `(amount, rate)`, in
    /// the order of the rows. The VAT of each rate is computed on the total amount of the rows at
    /// that rate and distributed over them by the largest remainder
    /// ([`engine::vat::math::by_lines`]); a lone row gets [`Prices::vat_of`].
    pub fn vats_of(
        self,
        rates: &engine::vat::VatRates,
        lines: &[(Amount, Option<VatRate>)],
    ) -> Vec<(Amount, Amount)> {
        use engine::vat::math::{LinesBase, by_lines};
        let codes: Vec<(&str, Amount)> = lines.iter().map(|(a, r)| (rate_code(*r), *a)).collect();
        let vats = match self {
            Prices::Included => by_lines(rates, LinesBase::Gross, &codes),
            Prices::Excluded => by_lines(rates, LinesBase::Net, &codes),
            Prices::Without => vec![Amount::ZERO; lines.len()],
        };
        lines
            .iter()
            .zip(vats)
            .map(|((amount, _), vat)| match self {
                Prices::Excluded => (vat, *amount + vat),
                Prices::Included | Prices::Without => (vat, *amount),
            })
            .collect()
    }

    /// Returns the VAT included in an amount with VAT at `rate` (`None` means no VAT).
    pub fn vat_in(rates: &engine::vat::VatRates, amount: Amount, rate: Option<VatRate>) -> Amount {
        Prices::Included.vat_of(rates, amount, rate).0
    }
}

/// The prices of a document of `org` on `date` under `contract`: `Without` if the organization is
/// not a VAT payer (its prices carry no VAT of its own), otherwise those of the contract.
pub fn prices(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    contract: Option<Ref<Contract>>,
) -> Result<Prices> {
    if !ctx.is_vat_payer(org, date)? {
        return Ok(Prices::Without);
    }
    let Some(contract) = contract else {
        return Ok(Prices::Included);
    };
    Ok(match ctx.catalog_item_opt(&contract.id())? {
        Some(c) => Prices::of_card(&c)?,
        None => Prices::Included,
    })
}

/// The prices of a document by the contract in its header (`header_contract` is the identifier of
/// that header field).
pub fn prices_of_doc(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    header_contract: FieldId<Ref<Contract>, impl Sized>,
) -> Result<Prices> {
    prices(ctx, &doc.org, doc.date, doc.header.read(header_contract)?)
}

/// Returns a row's rate: its own; otherwise the rate of its item by the shared rule of the core
/// ([`engine::vat::item_rate`]: the card's, otherwise the basic rate of `rates`); otherwise, for a
/// row without an item, the basic rate of `rates` (пп. «а» п. 193.1 ПКУ). A damaged rate on a card
/// is an error that names the card, not «без ПДВ» here and 20 % in retail.
pub fn row_rate(
    ctx: &dyn engine::BoundedReads,
    rates: &engine::vat::VatRates,
    own: Option<VatRate>,
    item: Option<Ref<Item>>,
) -> Result<VatRate> {
    match (own, item) {
        (Some(rate), _) => Ok(rate),
        (None, Some(item)) => engine::vat::item_rate_of(ctx, item, rates),
        (None, None) => rates.standard(),
    }
}

/// Returns a draft row's rate from its fields (`rate` is the row's rate field). A code of the row's
/// own that is not a rate stays as it is (`None` means no VAT; the field check reports it). `true`
/// means a blank rate that the program fills from the item.
pub fn draft_rate(
    ctx: &dyn engine::BoundedReads,
    rates: &engine::vat::VatRates,
    row: &Row,
    rate: FieldId<VatRate, impl Sized>,
    item: FieldId<Ref<Item>, impl Sized>,
) -> Result<(Option<VatRate>, bool)> {
    let item = row.read(item)?;
    if !row.blank_at(rate) {
        return Ok((row.read(rate)?, false));
    }
    Ok((Some(row_rate(ctx, rates, None, item)?), item.is_some()))
}

/// Recalculates the priced rows of a table (`qty × price`, the rate, the VAT by `prices`) and
/// returns `(total with VAT, VAT)`; `price` — the field of the price of the rows.
pub fn recalc_priced<R>(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    prices: Prices,
    table: TableId<R, impl Sized>,
    price: FieldId<Price, impl Sized>,
) -> Result<(Amount, Amount)> {
    let mut total = Amount::ZERO;
    let mut vat_total = Amount::ZERO;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut rows = std::mem::take(doc.rows_mut(table.name()));
    let mut lines = Vec::with_capacity(rows.len());
    for row in rows.iter_mut() {
        // The row's rate is derived (`engine::vat::derive_line_rate`).
        let (rate, _) = draft_rate(ctx, &rates, row, A.vat_rate, G.item)?;
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let amount = row.read(price)?.unwrap_or_default() * row.read(G.qty)?.unwrap_or_default();
        lines.push((amount, rate));
    }
    // The VAT of each rate is computed on the total amount at that rate, over the rows.
    for ((row, (amount, _)), (vat, gross)) in rows
        .iter_mut()
        .zip(&lines)
        .zip(prices.vats_of(&rates, &lines))
    {
        let amount = *amount;
        row.write(A.amount, amount);
        row.write(A.vat_amount, vat);
        total += gross;
        vat_total += vat;
    }
    *doc.rows_mut(table.name()) = rows;
    Ok((total, vat_total))
}

/// A priced row as the posting reads it.
#[derive(Debug, Clone)]
pub struct PricedLine {
    pub index: usize,
    pub item: Ref<Item>,
    pub qty: Qty,
    pub rate: Option<VatRate>,
    /// The amount with VAT.
    pub gross: Amount,
    pub vat: Amount,
}

impl PricedLine {
    /// The costing request's line (the row, 1-based).
    pub fn line_no(&self) -> i64 {
        line_no(self.index)
    }

    /// The amount without VAT.
    pub fn net(&self) -> Amount {
        self.gross - self.vat
    }
}

/// The line of a costing request for the row `index` (1-based, `kernel::count`).
pub use kernel::count::line_no;

/// The code of a row's rate (`""` for a code that is not a rate of the law).
pub fn rate_code(rate: Option<VatRate>) -> &'static str {
    // saturate: a blank rate shows blank
    rate.map_or("", VatRate::code)
}

/// The priced rows of a table as the posting reads them: the amounts by `prices` (not the
/// stored ones).
pub fn priced_lines<R: PricedRow>(
    ctx: &dyn PostingReads,
    rates: &engine::vat::VatRates,
    prices: Prices,
    rows: &[R],
) -> Result<Vec<PricedLine>> {
    let mut lines = Vec::with_capacity(rows.len());
    for row in rows {
        let g = row.goods();
        let rate = Some(row_rate(ctx, rates, row.amounts().vat_rate, Some(g.item))?);
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        lines.push((row.price().unwrap_or_default() * g.qty, rate));
    }
    // The VAT of each rate is computed on the total amount at that rate, over the rows.
    let mut out = Vec::with_capacity(rows.len());
    for (((index, row), (_, rate)), (vat, gross)) in rows
        .iter()
        .enumerate()
        .zip(&lines)
        .zip(prices.vats_of(rates, &lines))
    {
        let g = row.goods();
        let rate = *rate;
        out.push(PricedLine {
            index,
            item: g.item,
            qty: g.qty,
            rate,
            gross,
            vat,
        });
    }
    Ok(out)
}

/// The agent of a document: the counterparty, the contract and where our inventories are.
#[derive(Debug, Clone)]
pub struct Agent {
    pub counterparty: Ref<Counterparty>,
    pub contract: Ref<Contract>,
    pub kind: AgentKind,
    /// The counterparty is a VAT payer on the date of the document (its dated status,
    /// `engine::vat::counterparty_vat_payer_on`; not the flag of the card).
    pub vat_payer_on_date: bool,
    /// The agent's reporting term (`contract.reportTermDays`; zero means it is not checked).
    pub report_term: Days,
}

impl Agent {
    /// The agent's place in `consignment.stock_at_agents`, kept on 283 / 206.
    pub fn place(&self) -> StockPlace {
        StockPlace::of(
            STOCK_AT_AGENTS,
            [
                self.counterparty.id().to_string(),
                self.contract.id().to_string(),
                self.kind.code().to_string(),
            ],
            self.kind.account().code(),
        )
    }

    /// `[counterparty, contract]`: the subconto of the settlements and of 643 / 644.
    pub fn parties(&self) -> [Id; 2] {
        [self.counterparty.id(), self.contract.id()]
    }

    /// The agent of a contract (no checks); its VAT payer status is the status on `date`
    /// (`engine::vat::counterparty_vat_payer_on`).
    pub fn of_contract(
        ctx: &dyn engine::BoundedReads,
        counterparty: Ref<Counterparty>,
        c: &CatalogItem,
        date: Date,
    ) -> Result<Agent> {
        // Documents reach this point after `validate` has checked the kind (`check_agent`). The
        // closing checks and «Заповнити» take the contracts of the stock at agents, whose kind a
        // card edited later may no longer name; such a contract is read as a commission (deriving
        // the role from the contract kind has to wait until the platform supports a role set by a
        // field).
        // saturate: a kind that a card edited later no longer names reads as a commission (see the
        // comment above)
        let kind = AgentKind::of_contract_kind(&contract_kind(c)?).unwrap_or(AgentKind::Commission);
        let vat_payer = match ctx.catalog_item_opt(&counterparty.id())? {
            Some(cp) => engine::vat::counterparty_vat_payer_on(&cp.data, date)?,
            None => false,
        };
        Ok(Agent {
            counterparty,
            contract: Ref::new(c.id),
            kind,
            vat_payer_on_date: vat_payer,
            report_term: AgentContractData::of(c)?.report_term(),
        })
    }
}

/// The kind of a contract card (`contract.kind`): a blank one means none, and a damaged one is a
/// field error.
pub fn contract_kind(c: &CatalogItem) -> Result<String> {
    Ok(c.data
        .read(ContractData::F.kind)?
        // saturate: a blank kind of a contract card is none (the doc comment above)
        .unwrap_or_default())
}

/// Loads the agent of a document being posted; `validate` has already made the checks.
pub fn load_agent(
    ctx: &dyn engine::BoundedReads,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    date: Date,
) -> Result<Agent> {
    let c = ctx.catalog_item_of(Contract::CODE, &contract.id())?;
    Agent::of_contract(ctx, counterparty, &c, date)
}

/// Whether the currency of a contract is not the hryvnia (the module keeps commission and
/// processing in hryvnias: a contract in a currency is refused, [`check_agent`]).
fn foreign_contract(ctx: &dyn engine::BoundedReads, c: &CatalogItem) -> Result<bool> {
    let Some(cur) = c.data.read(ContractData::F.currency)? else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(&cur.id())? {
        Some(item) => !item.code.is_empty() && item.code != Currency::UAH.code(),
        None => false,
    })
}

/// The deal fields of a header as the checks read them: the counterparty and the contract.
#[derive(Debug, Clone, Copy, Default)]
pub struct DealDraft {
    pub counterparty: Option<Ref<Counterparty>>,
    pub contract: Option<Ref<Contract>>,
}

/// Checks the header: the contract is filled in, has a kind that the document allows, belongs to
/// the counterparty and is in hryvnias. Returns the agent if the contract can be used.
/// `contract_field` is the header's contract field, where the errors are reported.
pub fn check_agent(
    ctx: &dyn engine::BoundedReads,
    date: Date,
    deal: DealDraft,
    contract_field: FieldId<Ref<Contract>, impl Sized>,
    kinds: &[AgentKind],
    errors: &mut Vec<FieldError>,
) -> Result<Option<Agent>> {
    let field = contract_field.name();
    let Some(contract) = deal.contract else {
        errors.push(FieldError::new(field, "Вкажіть договір"));
        return Ok(None);
    };
    let Some(c) = ctx.catalog_item_opt(&contract.id())? else {
        errors.push(FieldError::new(field, "Вкажіть договір"));
        return Ok(None);
    };
    let before = errors.len();
    let kind = AgentKind::of_contract_kind(&contract_kind(&c)?);
    if !kind.is_some_and(|k| kinds.contains(&k)) {
        errors.push(FieldError::new(field, kind_message(kinds)));
    }
    if let Some(cp) = deal.counterparty
        && c.data.read(ContractData::F.counterparty)? != Some(cp)
    {
        errors.push(FieldError::new(
            field,
            format!("Договір «{}» укладено з іншим контрагентом", c.name),
        ));
    }
    if foreign_contract(ctx, &c)? {
        errors.push(FieldError::new(
            field,
            "Договір у валюті не підтримується: облік комісії й переробки ведеться в гривнях",
        ));
    }
    if engine::core_catalogs::vat_mode_of(&c)?.is_some_and(ContractVatMode::is_export) {
        errors.push(FieldError::new(
            field,
            "Договір «Експорт» не підтримується: передача на комісію й у переробку — внутрішні операції (п. 189.6 ПКУ)",
        ));
    }
    match deal.counterparty {
        Some(cp) if errors.len() == before => Ok(Some(Agent::of_contract(ctx, cp, &c, date)?)),
        _ => Ok(None),
    }
}

/// Whether stock on `account` may be held at a place of this kind: goods (281) and finished
/// products (26) at a commission agent, production stock (20х except 206) at a processor.
fn fits(kind: AgentKind, account: &str) -> bool {
    match kind {
        // Goods (281) and finished products (26): a manufacturer's products at the agent are also
        // kept on 283 (Інструкція № 291, рах. 26: кредит з дебетом 28, субрах. 283).
        AgentKind::Commission => {
            account == acc::GOODS_IN_WAREHOUSE.code() || account == acc::FINISHED_GOODS.code()
        }
        AgentKind::Processing => {
            account.starts_with(acc::MATERIALS.code())
                && !account.starts_with(acc::MATERIALS_IN_PROCESSING.code())
        }
    }
}

/// Checks an item against what a place of a kind may hold: goods (281) and finished products (26)
/// at a commission agent, production stock (20х except 206) at a processor. Returns `None` if the
/// item fits, otherwise the text.
pub fn item_refusal(
    ctx: &dyn engine::BoundedReads,
    stock: &StockAccounts,
    kind: AgentKind,
    item: Ref<Item>,
) -> Result<Option<String>> {
    let Some(it) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(None);
    };
    if it.catalog_type != Item::CODE || it.is_group {
        return Ok(None);
    }
    if is_service(&it)? {
        return Ok(Some(format!(
            "«{}» — послуга, її не обліковують як запас",
            it.name
        )));
    }
    let account = stock.of(ctx, &item.id())?;
    if fits(kind, &account) {
        return Ok(None);
    }
    Ok(Some(match kind {
        AgentKind::Commission => format!(
            "На комісію передаються товари (рахунок 281) і готова продукція (рахунок 26). «{}» обліковується на рахунку {account}",
            it.name
        ),
        AgentKind::Processing => format!(
            "У переробку передаються лише виробничі запаси (рахунок 20, Інструкція № 291, субрахунок 206). «{}» обліковується на рахунку {account}",
            it.name
        ),
    }))
}

/// Whether an item card is a service (`item.kind = SERVICE`; a damaged kind is the error of the
/// field).
pub fn is_service(it: &CatalogItem) -> Result<bool> {
    Ok(it.data.read(ItemData::F.kind)? == Some(ItemKind::Service))
}

/// The goods of a row as the checks read them.
#[derive(Debug, Clone, Copy)]
pub struct GoodsDraft {
    pub item: Option<Ref<Item>>,
    pub qty: Qty,
}

/// The goods rows of a table as the checks read them (a value that is not of its type is an
/// error, as of a getter).
pub fn goods_rows<R>(doc: &Document, table: TableId<R, impl Sized>) -> Result<Vec<GoodsDraft>> {
    doc.rows(table.name())
        .iter()
        .map(|row| {
            Ok(GoodsDraft {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                qty: row.read(G.qty)?.unwrap_or_default(),
                item: row.read(G.item)?,
            })
        })
        .collect()
}

/// A goods row read as a draft (`DocDraft`): its goods block, which [`check_goods`] reads.
pub trait GoodsLineDraft {
    fn goods(&self) -> &GoodsItemDraft;
}

impl GoodsLineDraft for GoodsItemDraft {
    fn goods(&self) -> &GoodsItemDraft {
        self
    }
}

/// Implements [`GoodsLineDraft`] for the row drafts that flatten [`GoodsItem`] as `goods`.
macro_rules! goods_line_draft {
    ($($draft:ty),* $(,)?) => {
        $(
            impl $crate::documents::common::GoodsLineDraft for $draft {
                fn goods(&self) -> &$crate::documents::common::GoodsItemDraft {
                    &self.goods
                }
            }
        )*
    };
}
pub(crate) use goods_line_draft;

/// The checks of a goods table of a document of `org` dated `date`: at least one row, a
/// positive quantity, the items of the kind.
pub fn check_goods<T, R: GoodsLineDraft>(
    ctx: &dyn engine::BoundedReads,
    (org, date): (&Id, Date),
    table: TableId<T, impl Sized>,
    rows: &[R],
    kind: Option<AgentKind>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if rows.is_empty() {
        errors.push(FieldError::new(table.name(), "Додайте хоча б один рядок"));
    }
    let stock = StockAccounts::new(ctx.policy(org, date)?);
    for (i, row) in rows.iter().map(GoodsLineDraft::goods).enumerate() {
        if !row.qty.is_some_and(Qty::is_positive) {
            errors.push(FieldError::new(
                path(table, i, G.qty),
                row_msg(GOODS_LABEL, i, "кількість має бути більшою за нуль"),
            ));
        }
        if let (Some(kind), Some(item)) = (kind, row.item)
            && let Some(text) = item_refusal(ctx, &stock, kind, item)?
        {
            errors.push(FieldError::new(path(table, i, G.item), text));
        }
    }
    Ok(())
}

/// What a VAT event of the module adds to its attributes (`attrs` of `vat_events`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventExtra {
    /// Nothing more.
    None,
    /// A price increase on the transfer `sale` (п. 192.1 ПКУ).
    PriceIncrease(Ref<ConsignmentTransfer>),
    /// A price decrease on the transfer `sale` (п. 192.1 ПКУ).
    PriceDecrease(Ref<ConsignmentTransfer>),
}

/// The VAT events of a document by rate: `(gross, VAT)` per rate.
#[derive(Debug, Default)]
pub struct VatEvents {
    by_rate: Vec<(Option<VatRate>, Amount, Amount)>,
}

impl VatEvents {
    pub fn add(&mut self, rate: Option<VatRate>, gross: Amount, vat: Amount) {
        match self.by_rate.iter_mut().find(|(r, _, _)| *r == rate) {
            Some(e) => {
                e.1 += gross;
                e.2 += vat;
            }
            None => self.by_rate.push((rate, gross, vat)),
        }
    }

    /// One movement of `vat_events` per rate: the `direction`, the event (`SHIPMENT`, `RETURN`,
    /// [`PRICE_INCREASE_EVENT`]), the attributes `{vatRate, docType}` and `extra`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the rates of VAT of the date joined the inputs of the movement; a builder is a separate refactor"
    )]
    pub fn emit(
        self,
        rates: &engine::vat::VatRates,
        set: &mut MovementSet,
        agent: &Agent,
        direction: VatDirection,
        event: &str,
        doc_type: &str,
        extra: EventExtra,
    ) {
        let (price_decrease, sale) = match extra {
            EventExtra::None => (None, None),
            EventExtra::PriceIncrease(t) => (None, Some(t)),
            EventExtra::PriceDecrease(t) => (Some(true), Some(t)),
        };
        for (rate, gross, vat) in self.by_rate {
            if gross.is_zero() && vat.is_zero() {
                continue;
            }
            // The rate, the document type and the transfer whose price a report changes. A sale by
            // the agent below the price of the transfer changes the price, not the quantity
            // (п. 192.1 ПКУ; the code 101 of the adjustment rows, the quantity of the tax invoice
            // row): the same reason that «Коригування реалізації» writes.
            let attrs = engine::vat::attrs::VatEventAttrs {
                vat_rate: rate,
                doc_type: Some(doc_type.to_string()),
                price_decrease,
                adjustment_reason: price_decrease
                    .map(|_| engine::vat::attrs::AdjustmentReason::Price),
                sale: sale.map(|t| t.id()),
                ..Default::default()
            };
            set.movement(
                VatEvent::new(direction.code(), event)
                    .party(agent.counterparty.id(), agent.contract.id())
                    .amounts(gross, vat)
                    .rate(rates, rate_code(rate))
                    .attrs(attrs)
                    .movement(),
            );
        }
    }
}

/// The event codes of the VAT events of the module.
pub const SHIPMENT: &str = VatEventKind::Shipment.code();
/// A return of a supply (and a decrease of its price).
pub const RETURN: &str = VatEventKind::Return.code();

/// An incoming tax invoice row of a module document (`engine::vat::input`: the agent's fee, a
/// processor's service), with the row keys that the VAT module reads.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct InputVatRow {
    #[field(label = "Послуга")]
    pub item: Option<Ref<Item>>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    #[field(label = "Ціна", default)]
    pub price: Price,
    /// The amount without VAT.
    #[field(label = "Сума", default)]
    pub amount: Amount,
    #[field(label = "Ставка ПДВ")]
    pub vat_rate: Option<VatRate>,
    #[field(label = "ПДВ", default)]
    pub vat_amount: Amount,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rate of a row with an item follows the shared rule of the core: the card's rate, the
    /// basic rate for a blank card, and an error naming the card for a damaged stored code (not
    /// «без ПДВ» here and 20 % in retail).
    #[test]
    fn the_rate_of_an_item_is_the_rule_of_the_core() {
        let mut t = engine::testing::TestApp::new();
        let rates = engine::testing::vat_rates_on(kernel::date!(2026, 3, 5));
        let seven = t.goods("Ліки");
        let blank = t.goods("Чайник");
        let damaged = t.goods("Цукор");
        engine::testing::unguarded(|| {
            for (id, data) in [
                (seven, r#"json_set(data, '$.vatRate', '7')"#),
                (blank, r#"json_remove(data, '$.vatRate')"#),
                (damaged, r#"json_set(data, '$.vatRate', 'сім')"#),
            ] {
                let sql =
                    format!("UPDATE pri_core_catalog_items SET data = {data} WHERE id = '{id}'");
                assert_eq!(t.conn.execute(&sql, []).unwrap(), 1, "{sql}");
            }
        });
        let rate = |item: Id, own: Option<VatRate>| {
            t.read(|ctx| Ok(row_rate(ctx, &rates, own, Some(Ref::new(item)))))
        };
        assert_eq!(rate(seven, None).ok(), Some(VatRate::Seven));
        // A blank card gets the basic rate on the date (пп. «а» п. 193.1 ПКУ).
        assert_eq!(rate(blank, None).ok(), Some(VatRate::Twenty));
        // The row's own rate wins over the card's.
        assert_eq!(
            rate(damaged, Some(VatRate::Exempt)).ok(),
            Some(VatRate::Exempt)
        );
        let err = rate(damaged, None).expect_err("a damaged rate of a card");
        assert!(err.to_string().contains("«Цукор»"), "{err}");
        assert!(err.to_string().contains("«сім»"), "{err}");
    }
}
