//! Rows of trade tables: their labels and checks, and the recalculation of a document (VAT mode,
//! row rates, prices, amounts, totals, the contract currency).

use engine::core_catalogs::ItemKind;
use engine::core_catalogs::{ContractData, ItemData};
use engine::kinds::{Contract, Item};
use engine::prelude::*;
use engine::typed::{FieldId, Kind, Ref, TableId, TypedRow};
use engine::vat;
use kernel::{CurAmount, Currency};

use crate::documents::model::{
    GoodsRow, GoodsRowDraft, LineFields, LineFieldsDraft, PricesFields, SaleGoodsRowDraft,
    ServiceRowDraft, TradeTotals,
};
use crate::documents::sales_invoice::SalesInvoiceHeader;

use super::vat::contract_vat_mode;
use super::{
    FOREIGN_CURRENCY, GOODS, LineAmounts, ORG_VAT_PAYER, SERVICES, UAH, VatEvents, VatMode,
    compute_lines, contract_currency, effective_rate, is_export_sale, vat_forced_none,
};
use crate::rules::TradeNotice;
use engine::notice::Notice;

/// The number of a line from 1 of a row and the row of a line (`kernel::count`).
pub use kernel::count::{line_no, row_index};

/// `"Товари, рядок 2"`.
pub fn row_label(table_label: &str, index: usize) -> String {
    format!("{table_label}, рядок {}", index + 1)
}

/// Label of a trade table.
pub fn table_label(table: &str) -> &'static str {
    match table {
        GOODS => "Товари",
        SERVICES => "Послуги",
        _ => "Рядки",
    }
}

/// A row of a trade table read as a draft (`DocDraft`): its item and the amounts of [`LineFields`],
/// which the checks shared by all trade tables ([`check_lines`]) read.
pub trait LineDraft {
    /// The item of the row (`None` if blank or malformed).
    fn item(&self) -> Option<Ref<Item>>;
    /// The quantity, the price and the rate of the row.
    fn line(&self) -> &LineFieldsDraft;
}

/// Implements [`LineDraft`] for the row drafts that name their item `item` and flatten
/// [`LineFields`] as `line`.
macro_rules! line_draft {
    ($($draft:ty),* $(,)?) => {
        $(
            impl $crate::documents::common::rows::LineDraft for $draft {
                fn item(&self) -> Option<engine::typed::Ref<engine::kinds::Item>> {
                    self.item
                }
                fn line(&self) -> &$crate::documents::model::LineFieldsDraft {
                    &self.line
                }
            }
        )*
    };
}
pub(crate) use line_draft;

line_draft!(GoodsRowDraft, SaleGoodsRowDraft, ServiceRowDraft);

/// The error of a document without rows, on its first table (`goods`): «Додайте хоча б один
/// товар або послугу» when it has a table of services too, «… товар» otherwise.
pub fn no_rows<T>(goods: TableId<T, impl Sized>, with_services: bool) -> FieldError {
    let msg = if with_services {
        "Додайте хоча б один товар або послугу"
    } else {
        "Додайте хоча б один товар"
    };
    FieldError::new(goods.name(), msg)
}

/// Row checks shared by trade tables: quantity > 0, price ≥ 0, the VAT rate of the row is in force
/// on the date of the document (dated rates of the core, ПКУ п. 193.1), and the item kind matches
/// the table (the goods table takes every stock kind: goods, materials, low-value items,
/// semi-finished and finished products; the services table takes services). The errors have the
/// form of the generic row checks: `goods[0].qty`, «Товари, рядок 1: …».
pub fn check_lines<T, R: LineDraft>(
    ctx: &dyn engine::BoundedReads,
    date: Date,
    table: TableId<T, impl Sized>,
    rows: &[R],
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let services = table.name() == SERVICES;
    let l = LineFields::F;
    let rates = vat::VatRates::on(ctx, date)?;
    for (i, row) in rows.iter().enumerate() {
        let line = row.line();
        if !line.qty.is_some_and(Qty::is_positive) {
            errors.push(table.row_error(i, l.qty, "кількість має бути більшою за нуль"));
        }
        if line.price.is_some_and(Price::is_negative) {
            errors.push(table.row_error(i, l.price, "ціна не може бути від'ємною"));
        }
        // A supply takes a rate that is in force on its date: the 14 % of пп. «г» п. 193.1 ПКУ
        // applies only from 01.03.2021 (Закон № 1115-IX), according to the core list `vat_rates`.
        if let Some(why) = line.vat_rate.and_then(|r| rates.not_in_force(r.code())) {
            errors.push(table.row_error(i, l.vat_rate, why));
        }
        if let Some(item) = row.item()
            && let Some(card) = item_card(ctx, item)?
            && (ItemKind::of(&card)? == ItemKind::Service) != services
        {
            let name = ctx.repr(&item.to_string())?;
            let msg = if services {
                format!("«{name}» — товар; перенесіть його на вкладку «Товари»")
            } else {
                format!("«{name}» — послуга; перенесіть її на вкладку «Послуги»")
            };
            errors.push(table.row_error(i, GoodsRow::F.item, msg));
        }
    }
    Ok(())
}

/// The card of an item of the catalog «Номенклатура» (`None` for an item of another catalog or no
/// item).
pub fn item_card(ctx: &dyn engine::BoundedReads, item: Ref<Item>) -> Result<Option<CatalogItem>> {
    Ok(ctx
        .catalog_item_opt(&item.id())?
        .filter(|c| c.catalog_type == Item::CODE))
}

/// The contract of a trade document: every trade document names it `contract` (the amounts of its
/// rows and totals are in its currency; `App::build` checks the field in every header).
pub(crate) const CONTRACT: FieldId<Ref<Contract>, SalesInvoiceHeader> =
    SalesInvoiceHeader::F.contract;

/// The contract of the document (`None` if blank; a damaged value is an error of the field).
pub(crate) fn contract_of(doc: &Document) -> Result<Option<Ref<Contract>>> {
    doc.header.read(CONTRACT)
}

/// The currency of the document's contract (the hryvnia if there is no contract or the contract has
/// no currency): the currency of the amounts that recalculation writes. An error reading the
/// contract stays an error rather than falling back to the hryvnia, so that amounts in a foreign
/// currency are not written as hryvnias.
pub(crate) fn document_currency(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Currency> {
    match contract_of(doc)? {
        Some(c) => engine::fx::contract_currency_of(ctx, &c.id()),
        None => Ok(Currency::UAH),
    }
}

/// The code of the rule that derives the price of a sale row (`trade.itemPrice`,
/// [`derive_item_price`]).
pub const ITEM_PRICE_RULE: &str = "trade.itemPrice";

/// The rule `trade.itemPrice`, which derives the price of a row: in a sale and an invoice for
/// payment it is the selling price from the item card (`item.defaultPrice`), until the accountant
/// changes it by hand (`manualFields`). A purchase or a return takes no price from the card, and
/// neither does a row whose card has none. The card price is only the current offer: a row of a
/// written document keeps the price it took while its item stays the same (ЦКУ ст. 632 ч. 3).
pub fn derive_item_price(
    ctx: &engine::ReadCtx<'_>,
    s: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    use crate::documents::codes as c;
    if !matches!(s.form, c::SALES_INVOICE | c::CUSTOMER_INVOICE) {
        return Ok(None);
    }
    let Some(item) = s.id(GoodsRow::F.item.name()) else {
        return Ok(None);
    };
    let Some(card) = ctx
        .catalog_item_opt(&item)?
        .filter(|c| c.catalog_type == Item::CODE)
    else {
        return Ok(None);
    };
    Ok(card
        .data
        .read(ItemData::F.default_price)?
        .map(serde_json::to_value)
        .transpose()?)
}

/// Recalculates the trade tables of a document: the VAT status of the organization, the stamp of
/// the contract's mode, the row amounts and the totals `amount`, `vat`, `total`. «Ціни»
/// (`vatMode`), the row rates (`vatRate`) and the prices of a sale are derived fields
/// ([`super::vat::derive_vat_mode`], `engine::vat::derive_line_rate`, [`derive_item_price`]) that
/// the platform derives beforehand; this recalculation only reads them.
pub fn recalc_tables(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    tables: &[&str],
) -> Result<()> {
    let h = PricesFields::F;
    let l = LineFields::F;
    let org_payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let vat_rates = vat::VatRates::on(ctx, doc.date)?;
    let forced = vat_forced_none(ctx, doc)?;
    // The mode used to compute the amounts: «Без ПДВ», whatever the field holds, while the
    // organization or the seller is not a VAT payer (ст. 180, п. 198.6 ПКУ); otherwise the field
    // (derived or set by hand).
    let mode = if forced {
        VatMode::None
    } else {
        // An unknown code is the error of the field.
        match doc.header.read(h.vat_mode)? {
            Some(m) => m,
            // saturate: a contract without its VAT mode: VAT is in the price («ПДВ у сумі»), the default of the contracts
            None => contract_vat_mode(ctx, doc)?.unwrap_or(VatMode::Included),
        }
    };
    // The flag is stored even when false: a document without it shows «Ціни» (it was saved before
    // the flag existed), and a typed write keeps the key blank instead of writing `false`.
    doc.header.put(ORG_VAT_PAYER, org_payer);
    // The mode the document took from its contract (`contract_terms_warnings`): the program's mode
    // is that one (`derive_vat_mode`); gone with the contract, a seller who is not a payer or an
    // export.
    if !engine::meta::derived::is_manual(&doc.header, h.vat_mode.name()) {
        let takes_contract = contract_of(doc)?.is_some()
            && !forced
            && !is_export_sale(ctx, doc)?
            && contract_vat_mode(ctx, doc)?.is_some();
        if takes_contract {
            doc.header.write(h.vat_mode_contract, mode);
        } else {
            doc.header.unset(h.vat_mode_contract);
        }
    } else if let Some(stored) = ctx.document_opt(&doc.id)?
        && contract_of(&stored)? != contract_of(doc)?
    {
        // A mode set by hand does not come from the contract chosen now: the stamp belonged to the
        // previous one.
        doc.header.unset(h.vat_mode_contract);
    }
    let currency = document_currency(ctx, doc)?;
    let cur = |a: Amount| CurAmount::new(a, currency);
    let mut totals = LineAmounts::default();
    // The rows of all tables, each with its table, index, quantity, price and rate. Their amounts
    // are those of one document: the VAT of a rate covers the goods and services together.
    let mut rows: Vec<(&str, usize, Qty, Price, String)> = Vec::new();
    for table in tables {
        for (index, row) in doc.rows(table).iter().enumerate() {
            // saturate: a blank quantity or price of a draft is zero for the totals, as the form shows them
            let qty = row.read(l.qty)?.unwrap_or(Qty::ZERO);
            // saturate: a blank price of a draft is zero for the totals, as the form shows it
            let price = row.read(l.price)?.unwrap_or(Price::ZERO);
            rows.push((*table, index, qty, price, effective_rate(row, mode)?));
        }
    }
    // The VAT of a rate is computed on the total volume at that rate, across the rows.
    let inputs: Vec<(Qty, Price, &str)> = rows
        .iter()
        .map(|(_, _, qty, price, rate)| (*qty, *price, rate.as_str()))
        .collect();
    for ((table, index, ..), line) in rows.iter().zip(compute_lines(&vat_rates, &inputs, mode)) {
        if let Some(row) = doc.rows_mut(table).get_mut(*index) {
            row.write_cur(l.amount, cur(line.amount));
            row.write_cur(l.vat, cur(line.vat));
            row.write_cur(l.total, cur(line.total));
        }
        totals.amount += line.amount;
        totals.vat += line.vat;
        totals.total += line.total;
    }
    let t = TradeTotals::F;
    doc.totals.write_cur(t.amount, cur(totals.amount));
    doc.totals.write_cur(t.vat, cur(totals.vat));
    doc.totals.write_cur(t.total, cur(totals.total));
    put_currency(ctx, doc, totals.total)?;
    put_uah_vat(ctx, doc)
}

/// The VAT base and the VAT in hryvnias of a document in the foreign currency of its contract
/// (`totals.baseUah`, `totals.vatUah`, Порядок № 1307 п. 4 абз. 2, ПКУ п. 193.1). They are the
/// figures of the supply events (`SHIPMENT`, `RETURN`, `PRICE_INCREASE`) that its posting writes
/// now: the advance part at the hryvnias of the advance, the rest at the NBU rate of the date
/// (П(С)БО 21 п. 5, 6), with the base of every row in hryvnias and its VAT. The totals in the
/// contract's currency keep the amounts of the rows; these two are what the tax invoice, the tax
/// credit and the rule `engine.vat_events_match_document_totals` read. A hryvnia document, a draft
/// whose valuation fails (no contract yet, a blank row) and a document without supply events (a
/// seller who is not a VAT payer) have none.
///
/// The figures come from the valuation of the type's own posting ([`UahFigures`]: the function with
/// which its `post` books the lines, the debt and the events), over bounded reads, so the form
/// shows them live (no posting is built in a form).
pub fn put_uah_vat(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let totals = TradeTotals::F;
    doc.totals.unset(totals.base_uah);
    doc.totals.unset(totals.vat_uah);
    let foreign = match contract_of(doc)? {
        Some(contract) => engine::fx::contract_is_foreign(ctx, &contract.id())?,
        None => false,
    };
    if !foreign {
        return Ok(());
    }
    use crate::documents::codes as c;
    let figures = match doc.doc_type.as_str() {
        c::SALES_INVOICE => crate::documents::sales_invoice::posting::uah_figures(ctx, doc),
        c::PURCHASE_RECEIPT => crate::documents::purchase_receipt::posting::uah_figures(ctx, doc),
        c::CUSTOMER_RETURN => crate::documents::customer_return::posting::uah_figures(ctx, doc),
        c::SUPPLIER_RETURN => crate::documents::supplier_return::posting::uah_figures(ctx, doc),
        c::SALES_ADJUSTMENT => crate::documents::sales_adjustment::posting::uah_figures(ctx, doc),
        _ => return Ok(()),
    };
    let Some(figures) = engine::unless_refused(figures)? else {
        return Ok(());
    };
    // «Усього, грн» is the debt that posting books: the hryvnias of its `settlements` movement,
    // with the part covered by an advance at the rate of the advance and the rest at the NBU rate
    // of the date (НП(С)БО 21 п. 5, 6). It is never the whole total at the rate of the date, which
    // `put_currency` estimates for a draft that does not post yet.
    if let Some(debt) = figures.debt {
        doc.totals.write(totals.total_uah, debt.abs());
    }
    if let Some((base, vat)) = figures.events.as_ref().and_then(VatEvents::supply_totals) {
        doc.totals.write(totals.base_uah, base);
        doc.totals.write(totals.vat_uah, vat);
    }
    Ok(())
}

/// The hryvnia figures of a trade document in its contract's currency, as its posting books them
/// ([`put_uah_vat`]): each type takes them from the valuation that its `post` takes its lines from.
#[derive(Debug, Default)]
pub struct UahFigures {
    /// The hryvnias of its `settlements` movement (when the amount in the currency is not zero);
    /// `None` if there is no such movement.
    pub debt: Option<Amount>,
    /// The events it books for the supply (or its return or change), by rate; `None` if it books
    /// none (not a VAT payer).
    pub events: Option<VatEvents>,
}

/// The balance of the contract of `deal` before `doc`, without the document's own movements: what
/// its posting reads (`engine::settlements::balance` of the posting), through bounded reads.
pub fn deal_balance(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    deal: &engine::settlements::Deal,
    side: engine::settlements::Side,
) -> Result<engine::settlements::Balance> {
    engine::settlements::balance_at(
        ctx,
        &doc.org,
        doc.date,
        kernel::MomentBound::Before(doc.moment()),
        &engine::registers::Exclude::recorder(doc.id),
        engine::typed::Ref::new(deal.counterparty),
        engine::typed::Ref::new(deal.contract),
        side,
    )
}

/// The «Курс НБУ» warning for a draft in the foreign currency of its contract when no NBU rate of
/// that currency is in force on the date of the document. It is the very text with which posting
/// rejects the document ([`super::deal_rate`] → `rate`, П(С)БО 21 п. 5), from the same reading,
/// shown before «Провести»: the draft has no rate and no hryvnias ([`put_currency`]), and the
/// accountant learns what is missing before posting, not from the rejection.
pub fn currency_rate_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<Notice>> {
    let h = PricesFields::F;
    if doc.header.read(h.foreign_currency)? != Some(true) {
        return Ok(None);
    }
    let Some(code) = doc.header.read(h.currency_code)? else {
        return Ok(None);
    };
    match ctx.rate(code.as_str(), doc.date) {
        Ok(_) => Ok(None),
        // The refusal itself first, then where to set the rate.
        Err(e @ Error::Business(_)) => Ok(Some(Notice::on(
            TradeNotice::CurrencyRateMissing,
            FieldError::new(
                h.currency_rate.name(),
                format!(
                    "{e}: документ не проведеться. Задайте курс НБУ на дату {} у розділі «Банк і каса» → «Курси валют»",
                    kernel::format_date_ua(doc.date)
                ),
            ),
        ))),
        Err(e) => Err(e),
    }
}

/// Writes the currency fields of a document in the foreign currency of its contract, as BAS shows
/// them in the header: «Валюта договору» and «Курс НБУ» on the document date (the rate the posting
/// uses, П(С)БО 21 п. 5), and the total in hryvnias at that rate. The total is only an estimate: a
/// document that posts gets the debt its posting books instead ([`put_uah_vat`]: an advance offset
/// keeps its rate). Hryvnia documents have none of these.
fn put_currency(ctx: &dyn engine::BoundedReads, doc: &mut Document, total: Amount) -> Result<()> {
    let h = PricesFields::F;
    let contract = match contract_of(doc)? {
        Some(c) => ctx.catalog_item_opt(&c.id())?,
        None => None,
    };
    let currency = match &contract {
        Some(c) => c
            .data
            .read(ContractData::F.currency)?
            .map(|id| (id, contract_currency(ctx, c))),
        None => None,
    };
    match currency {
        Some((id, code)) if code.as_deref().is_ok_and(|c| c != UAH) => {
            let code = code?;
            // The flag is stored as `true` (it shows «Валюта договору» and «Курс НБУ»).
            doc.header.put(FOREIGN_CURRENCY, true);
            doc.header.write(h.currency, id);
            match Currency::parse(&code) {
                Ok(c) => doc.header.write(h.currency_code, c),
                Err(e) => return Err(Error::validation(e.to_string())),
            }
            match ctx.rate_opt(&code, doc.date)? {
                Some(rate) => {
                    doc.header.write(h.currency_rate, rate);
                    // The total in the currency of the contract at the rate of the date.
                    let currency =
                        Currency::parse(&code).map_err(|e| Error::validation(e.to_string()))?;
                    let fx = kernel::FxRate::entered(currency, rate)
                        .map_err(|e| Error::validation(e.to_string()))?;
                    doc.totals.write(
                        TradeTotals::F.total_uah,
                        fx.convert(CurAmount::new(total, currency))?,
                    );
                }
                None => {
                    doc.header.unset(h.currency_rate);
                    doc.totals.unset(TradeTotals::F.total_uah);
                }
            }
        }
        _ => {
            doc.header.unset(h.foreign_currency);
            doc.header.unset(h.currency);
            doc.header.unset(h.currency_code);
            doc.header.unset(h.currency_rate);
            doc.totals.unset(TradeTotals::F.total_uah);
        }
    }
    Ok(())
}
