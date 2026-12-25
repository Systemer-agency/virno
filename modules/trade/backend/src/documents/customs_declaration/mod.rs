//! «Митна декларація (імпорт)» (`trade.customs_declaration`): customs payments on imported goods.
//!
//! The declaration is entered on the basis of the posted import receipt (`trade.purchase_receipt`).
//! For every row the customs value is the invoice value in the contract currency at the NBU rate on
//! the declaration date plus the costs included in the customs value (transport, insurance); the
//! import duty is a percentage of the customs value (or an entered amount for specific rates); the
//! VAT base is customs value + duty + excise (ПКУ п. 190.1).
//!
//! **Postings** (the customs payments are settled on 377, the only account that the declaration
//! accepts):
//! * duty and excise: Dt 281 (item, warehouse) Ct 377 (customs, contract) plus an amount-only
//!   `stock` receipt on the batch of the receipt, since both are part of the cost of the goods
//!   (П(С)БО 9 п. 9);
//! * VAT: Dt 641 (ПДВ) Ct 377 for a VAT payer (tax credit by the customs declaration); a non-payer
//!   adds it to the cost of the goods like the duty;
//! * register `trade.customs_vat` ([`crate::registers::CUSTOMS_REGISTER`], VAT payers only): one
//!   movement per VAT rate with the customs value, duty, VAT base and VAT. The VAT return (line 11)
//!   and the СЕА ПДВ limit (ΣМитн) of `mod-vat` read it instead of guessing from account pairs.
//!
//! The metadata are in `meta.rs`, the checks in `invariants.rs`, the posting in `posting.rs`; the
//! arithmetic of a row is [`crate::domain::customs`].

pub mod covers;
mod invariants;
mod meta;
pub mod model;
mod posting;

pub mod print {
    pub mod customs_summary;
}

use std::collections::BTreeMap;

use engine::document::{BasedOnCheck, Phase};
use engine::prelude::*;
use engine::vat;

use super::codes::{CUSTOMS_DECLARATION, PURCHASE_RECEIPT};
use super::common::{GOODS, UAH, contract_currency, doc_vat_mode, qty_by_item, read_doc_lines};
use super::purchase_receipt::PurchaseReceiptTables;
use crate::domain::customs::{CustomsAmounts, CustomsInput, compute_customs};
use crate::model::choice::is_foreign_receipt;
use engine::core_catalogs::ContractData;
use engine::kinds::{Currency as CurrencyItem, Warehouse};
use engine::typed::Currencies;
use engine::typed::{
    Account, AnyDocRef, DocDraft, FieldSet, FromBasis, Link, Ref, Remainder, Taken, TypedRow,
};

use super::purchase_receipt::{PurchaseReceipt, PurchaseReceiptHeader};

/// The document date field (the generic header field of every document).
pub(super) const DATE_FIELD: &str = "date";
use crate::rules::TradeNotice;
use engine::notice::Notice;
use engine::vat::VatRate;
use kernel::Currency;
use kernel::{CurAmount, FxRate, Percent};
pub use model::{
    CustomsDeclaration, CustomsDeclarationHeader, CustomsDeclarationTables, CustomsFillParams,
    CustomsGoodsRow, CustomsTotals,
};

/// Why a receipt cannot be the base document of a declaration: it is not an import.
const NOT_IMPORT: &str = "Митну декларацію (імпорт) вводять на підставі надходження імпортних товарів: за договором у валюті або від постачальника-нерезидента. Це надходження — від резидента за гривневим договором, митних платежів за ним немає.";

/// Why a receipt cannot be the base document of a declaration: its goods are fully declared.
const FULLY_DECLARED: &str = "Усі товари цього надходження вже оформлено митними деклараціями: друга декларація на ті самі товари задвоїла б мито й податковий кредит з ПДВ, сплаченого на митниці (п. 190.1, 201.12 ПКУ). Доплату мита й ПДВ за аркушем коригування митної декларації проводять документом «Додаткові витрати на придбання».";

/// Why a receipt cannot yet be the base document of a declaration: it is not posted.
const NOT_POSTED: &str = "Спершу проведіть надходження товарів: мито й акциз включаються до собівартості вже оприбуткованої партії.";

/// Default account of settlements with the customs.
pub const DEFAULT_CUSTOMS_ACCOUNT: &str = engine::acc::OTHER_DEBTORS.code();

/// The accounts accepted for settlements with the customs: only 377 «Розрахунки з іншими
/// дебіторами». Customs payments (duty, import VAT) are payments to the budget through the customs,
/// not an advance to a supplier under a supply contract: Інструкція № 291, субрах. 371 — «авансів,
/// виданих іншим підприємствам», 377 — «розрахунки за іншими операціями». On 371 the customs would
/// become a supplier in the settlements register (the state of settlements, the reconciliation act,
/// the split of payments onto 631).
pub const CUSTOMS_ACCOUNTS: &[&str] = &[engine::acc::OTHER_DEBTORS.code()];

/// Header and rate data of a declaration derived from its receipt.
pub(super) struct Basis {
    pub(super) receipt: Document,
    pub(super) warehouse: Option<Ref<Warehouse>>,
    pub(super) currency: String,
    pub(super) currency_id: Option<Ref<CurrencyItem>>,
}

/// The first receipt of a declaration ([`receipt_id`]): its contract is the contract of every
/// receipt of the declaration (Положення № 450 п. 17), so the currency and the rate are its.
pub(super) fn receipt_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<Document>> {
    match receipt_id(doc)? {
        Some(id) => ctx.document_opt(&id),
        None => Ok(None),
    }
}

/// The id of the first receipt the rows of a declaration name ([`receipt_ids`]).
pub fn receipt_id(doc: &Document) -> Result<Option<Id>> {
    Ok(receipt_ids(doc)?.into_iter().next())
}

/// The receipts the rows of a declaration name, each once, in the order of the rows: one
/// declaration clears the goods of several receipts of one foreign contract. A damaged value is
/// the error of the field.
pub fn receipt_ids(doc: &Document) -> Result<Vec<Id>> {
    let field = CustomsGoodsRow::F.receipt;
    let mut out: Vec<Id> = Vec::new();
    for row in doc.rows(GOODS) {
        if let Some(r) = row.read(field)?
            && !out.contains(&r.id())
        {
            out.push(r.id());
        }
    }
    Ok(out)
}

/// The receipts of a declaration ([`receipt_ids`]) that exist and are receipts.
fn receipts_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Document>> {
    let mut out = Vec::new();
    for id in receipt_ids(doc)? {
        if let Some(r) = ctx
            .document_opt(&id)?
            .filter(|r| r.doc_type == PURCHASE_RECEIPT)
        {
            out.push(r);
        }
    }
    Ok(out)
}

pub(super) fn basis(ctx: &dyn engine::BoundedReads, receipt: Document) -> Result<Basis> {
    let h = PurchaseReceiptHeader::F;
    let warehouse = receipt.header.read(h.warehouse)?;
    let (currency, currency_id) = match receipt.header.read(h.contract)? {
        Some(r) => match ctx.catalog_item_opt(&r.id())? {
            Some(c) => (
                contract_currency(ctx, &c)?,
                c.data.read(ContractData::F.currency)?,
            ),
            None => (UAH.to_string(), None),
        },
        None => (UAH.to_string(), None),
    };
    Ok(Basis {
        receipt,
        warehouse,
        currency,
        currency_id,
    })
}

/// The header's customs settlement account (377 if blank).
pub(super) fn customs_account(account: Option<&Account>) -> Account {
    account
        .cloned()
        .unwrap_or_else(|| engine::acc::OTHER_DEBTORS.account())
}

/// The NBU rate of the currency `currency` (the currency code of the receipt's contract) in force
/// on `date`, that is, at 0 hours of the day the declaration is filed (Митний кодекс ст. 3¹ ч. 1;
/// ПКУ п. 39¹.1): the last rate set on or before the date, with the date of its record
/// ([`engine::fx::fx_rate_on`], the rule of every currency document); 1 for the hryvnia. `None` if
/// no rate is set at all: the hryvnias of the declaration are then unknown, not zero
/// ([`missing_rate_text`]).
pub(super) fn fx_rate(
    ctx: &dyn engine::BoundedReads,
    currency: &str,
    date: Date,
) -> Result<Option<FxRate>> {
    let code = Currency::parse(currency.trim()).map_err(|e| Error::validation(e.to_string()))?;
    engine::fx::fx_rate_on(ctx, code, date)
}

/// The text for when there is no NBU rate of `currency` on or before `date`: it tells the
/// accountant what to do (the warning of the draft and the posting error on the field «Курс»).
pub(super) fn missing_rate_text(currency: &str, date: Date) -> String {
    let date = kernel::format_date_ua(date);
    format!(
        "Курс НБУ валюти {currency} на {date} не встановлено: митна вартість перераховується в гривні за курсом НБУ на дату декларації (ст. 3¹ Митного кодексу, п. 39¹.1 ПКУ). Задайте курс НБУ на дату {date} у розділі «Банк і каса» → «Курси валют»."
    )
}

/// The warning for a stale rate: its record is older than the last working day before `date` (for a
/// day off, the last working day before it), so the rate of the date was not loaded and the last
/// known one is used. The NBU rate is in force from the next working day, and the rate set before
/// days off is in force during them (постанова Правління НБУ від 10.12.2019 № 148, розд. III п. 10
/// **(unverified)** the current redaction), so a rate of the previous working day is not stale.
/// This is the same rule as `engine.rate_for_currency_operation`; the declaration posts no currency
/// entries, so that rule does not see it.
pub(super) fn stale_rate_text(
    cal: &engine::calendar::NormCalendar,
    rate: FxRate,
    date: Date,
) -> Option<String> {
    let set = rate.valid_from()?;
    let due = engine::fx::fresh_rate_since(cal, date);
    if set >= due {
        return None;
    }
    let date = kernel::format_date_ua(date);
    Some(format!(
        "Курс НБУ валюти {cur} на {date} не завантажено: митну вартість перераховано за останнім відомим курсом {rate} від {set}. Задайте курс НБУ на дату {date} у розділі «Банк і каса» → «Курси валют».",
        cur = rate.currency(),
        rate = rate.rate().to_string().replace('.', ","),
        set = kernel::format_date_ua(set),
    ))
}

/// The rate warning of a draft declaration: no rate at all, or a stale one.
fn rate_warning(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let Some(receipt) = receipt_of(ctx, doc)?.filter(|r| r.doc_type == PURCHASE_RECEIPT) else {
        return Ok(Vec::new());
    };
    let b = basis(ctx, receipt)?;
    let field = CustomsDeclarationHeader::F.rate;
    Ok(match fx_rate(ctx, &b.currency, doc.date)? {
        None => vec![Notice::on(
            TradeNotice::CustomsRateMissing,
            field.error(missing_rate_text(&b.currency, doc.date)),
        )],
        Some(rate) => stale_rate_text(&engine::calendar::NormCalendar::load(ctx)?, rate, doc.date)
            .map(|text| Notice::on(TradeNotice::CustomsRateStale, field.error(text)))
            .into_iter()
            .collect(),
    })
}

/// The entered values of a declaration row (blank amounts are zero).
pub(super) struct RowValues {
    pub(super) invoice_value: Option<CurAmount>,
    pub(super) additions: Option<Amount>,
    pub(super) duty_rate: Option<Percent>,
    pub(super) duty: Option<Amount>,
    pub(super) excise: Option<Amount>,
}

impl RowValues {
    /// The values of a draft row (the recalculation).
    pub(super) fn of_draft(row: &<CustomsGoodsRow as FieldSet>::Draft) -> Self {
        RowValues {
            invoice_value: row.invoice_value,
            additions: row.additions,
            duty_rate: row.duty_rate,
            duty: row.duty,
            excise: row.excise,
        }
    }

    /// The values of a row read for posting.
    pub(super) fn of_row(row: &CustomsGoodsRow) -> Self {
        RowValues {
            invoice_value: Some(row.invoice_value),
            additions: Some(row.additions),
            duty_rate: row.duty_rate,
            duty: Some(row.duty),
            excise: Some(row.excise),
        }
    }
}

/// The amounts of a declaration row at `rate`. A declaration without a rate has no hryvnias at all,
/// so the caller leaves them blank.
pub(super) fn row_amounts(
    rates: &vat::VatRates,
    row: RowValues,
    rate: FxRate,
    vat_rate: &str,
) -> Result<CustomsAmounts> {
    Ok(compute_customs(CustomsInput {
        invoice_value: row
            .invoice_value
            // saturate: a draft row without the invoice value computes zero amounts, as the form shows them
            .unwrap_or(CurAmount::zero(rate.currency())),
        rate: Some(rate),
        // saturate: a blank addition, duty or excise means there is none in the declaration (графи
        // 45–47): zero
        additions: row.additions.unwrap_or(Amount::ZERO),
        duty_rate: row.duty_rate,
        // saturate: a blank duty means no duty in the declaration (графа 47): zero
        duty: row.duty.unwrap_or(Amount::ZERO),
        // saturate: a blank excise means no excise in the declaration (графа 47): zero
        excise: row.excise.unwrap_or(Amount::ZERO),
        vat_percent: rates.percent_of(vat_rate),
        of: std::marker::PhantomData,
    })?)
}

/// The row's VAT rate code: its own rate, otherwise the basic rate on the date (from the core's
/// list of rates).
pub(super) fn row_vat_rate(rates: &vat::VatRates, rate: Option<VatRate>) -> Result<String> {
    Ok(
        match rate.map(VatRate::code).filter(|r| vat::is_known_rate(r)) {
            Some(code) => code.to_string(),
            None => rates.standard()?.code().to_string(),
        },
    )
}

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use engine::stock::MovesStock;
    // The receipt, the rate and the quantity of a row.
    m.derive_rule(
        ROW_RECEIPT,
        engine::meta::derived::or_gone(derive_row_receipt),
    );
    m.derive_rule(
        ROW_RATE,
        engine::meta::derived::or_undecided(derive_row_rate),
    );
    m.derive_rule(ROW_QTY, engine::meta::derived::or_undecided(derive_row_qty));
    m.document(CustomsDeclarationType)
        .moves_stock()
        .typed::<CustomsDeclaration>()
        .invariants()
        .based_on::<PurchaseReceipt>();
    m.rule(covers::CUSTOMS_COVER_RECEIPT);
}

/// «Митна декларація» на підставі «Надходження»: its goods, each row naming the receipt
/// ([`fill_from_receipt`]).
impl FromBasis<PurchaseReceipt> for CustomsDeclaration {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        fill_from_receipt(ctx, basis, doc)?;
        Ok(taken.whole())
    }
}

/// «Митна декларація (імпорт)».
pub struct CustomsDeclarationType;

impl DocumentType for CustomsDeclarationType {
    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    /// «Заповнити за надходженням» (Alt+F): the rows from the receipt of its parameter
    /// ([`fill_by_receipt`]).
    fn fill_command(&self) -> Option<&'static str> {
        Some(crate::usecases::CUSTOMS_DECLARATION_FILL)
    }

    /// The receipt that «Заповнити за надходженням» proposes: the one the rows name, otherwise the
    /// receipt the declaration is entered «на підставі» (read from the document header only, so it
    /// is cheap).
    fn command_params(
        &self,
        _ctx: &dyn engine::BoundedReads,
        doc: &Document,
        method: &str,
    ) -> Result<Option<Value>> {
        if method != crate::usecases::CUSTOMS_DECLARATION_FILL {
            return Ok(None);
        }
        let Some(id) = receipt_id(doc)?.or(doc.based_on) else {
            return Ok(None);
        };
        let mut params = Row::new();
        params.write(CustomsFillParams::F.receipt, Link::new(id));
        Ok(Some(Value::Object(params)))
    }

    /// «На підставі» takes only a «Надходження» of an import: a contract in a foreign currency or a
    /// nonresident supplier (the import of goods is an object of VAT, пп. «в» п. 185.1 and п. 190.1
    /// ПКУ; the duty is under Митний кодекс). The «Надходження» must be posted: the declaration
    /// applies to a batch already received into stock.
    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        if src.doc_type != PURCHASE_RECEIPT {
            return Ok(BasedOnCheck::available());
        }
        if !is_foreign_receipt(ctx, src)? {
            return Ok(BasedOnCheck::unavailable(NOT_IMPORT));
        }
        // A receipt whose goods are all declared already has nothing to clear: a second declaration
        // on them would double the duty and the tax credit.
        if src.is_posted() && fully_declared(ctx, src, &AnyDocRef(src.id))? {
            return Ok(BasedOnCheck::unavailable(FULLY_DECLARED));
        }
        Ok(BasedOnCheck::available().needs_post().reason(NOT_POSTED))
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = CustomsDeclarationHeader::F;
        // The customs settlement account is the `default_value` 377, and the receipt of a new row
        // is derived ([`ROW_RECEIPT`]). When a receipt is chosen in a row of a declaration that has
        // no goods, the goods of the receipt are filled in, as by «Ввести на підставі» (otherwise
        // the goods are typed by hand).
        let item = CustomsGoodsRow::F.item;
        let mut without_goods = !doc.rows(GOODS).is_empty();
        for r in doc.rows(GOODS) {
            without_goods &= r.read(item)?.is_none();
        }
        if without_goods
            && let Some(r) = receipt_of(ctx, doc)?.filter(|r| r.doc_type == PURCHASE_RECEIPT)
        {
            let receipt = engine::typed::draft_in::<PurchaseReceipt>(r, &Currencies::of(ctx));
            fill_from_receipt(ctx, &receipt, doc)?;
        }
        let basis = match receipt_of(ctx, doc)? {
            Some(r) if r.doc_type == PURCHASE_RECEIPT => Some(basis(ctx, r)?),
            _ => None,
        };
        let mut rate = Some(FxRate::uah());
        if let Some(b) = &basis {
            // The warehouse of the receipts; of different ones — blank (each row has its own).
            let mut warehouse = b.warehouse;
            for r in receipts_of(ctx, doc)? {
                if r.header.read(PurchaseReceiptHeader::F.warehouse)? != b.warehouse {
                    warehouse = None;
                }
            }
            match warehouse {
                Some(w) => doc.header.write(f.warehouse, w),
                None => doc.header.unset(f.warehouse),
            }
            doc.header.write_opt(f.currency, b.currency_id);
            rate = fx_rate(ctx, &b.currency, doc.date)?;
        }
        // With no rate, the rate and the hryvnias stay blank, not zero (the field shows a warning,
        // and posting gives an error).
        match rate {
            Some(r) => doc.header.write(f.rate, r.rate()),
            None => doc.header.unset(f.rate),
        }
        let mut totals = CustomsAmounts::default();
        let header = doc.header.clone();
        let currencies = Currencies::of(ctx);
        let currencies = currencies.with_header(&header);
        let g = CustomsGoodsRow::F;
        let rates = vat::VatRates::on(ctx, doc.date)?;
        // The rate and the quantity of a row are derived ([`ROW_RATE`], [`ROW_QTY`]).
        for row in doc.rows_mut(GOODS) {
            let mut problems = Vec::new();
            let draft = CustomsGoodsRow::read_draft_from_in(row, &currencies, &mut problems);
            Error::check(problems)?;
            let Some(rate) = rate else {
                // With no rate, the hryvnias at the rate are unknown, so they are blank, not zero;
                // an entered duty (a specific rate) stays as entered.
                row.unset(g.customs_value);
                if draft.duty_rate.is_some() {
                    row.unset(g.duty);
                }
                row.unset(g.vat_base);
                row.unset(g.vat);
                continue;
            };
            let a = row_amounts(
                &rates,
                RowValues::of_draft(&draft),
                rate,
                &row_vat_rate(&rates, draft.vat_rate)?,
            )?;
            row.write(g.customs_value, a.customs_value);
            row.write(g.duty, a.duty);
            row.write(g.vat_base, a.base);
            row.write(g.vat, a.vat);
            totals.customs_value += a.customs_value;
            totals.duty += a.duty;
            totals.excise += a.excise;
            totals.base += a.base;
            totals.vat += a.vat;
        }
        let t = CustomsTotals::F;
        if rate.is_none() {
            for field in [
                t.customs_value,
                t.duty,
                t.excise,
                t.vat_base,
                t.vat,
                t.total,
            ] {
                doc.totals.unset(field);
            }
            return Ok(());
        }
        doc.totals.write(t.customs_value, totals.customs_value);
        doc.totals.write(t.duty, totals.duty);
        doc.totals.write(t.excise, totals.excise);
        doc.totals.write(t.vat_base, totals.base);
        doc.totals.write(t.vat, totals.vat);
        // Customs payments of the declaration.
        doc.totals
            .write(t.total, totals.duty + totals.excise + totals.vat);
        Ok(())
    }
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let mut warnings = rate_warning(ctx, doc)?;
        warnings.extend(rate_differs_warning(ctx, doc)?);
        out.notices(warnings);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Warns when the NBU rate on the date of the declaration differs from that of its receipt: the
/// customs value is converted at the NBU rate on the day the declaration is filed (Митний кодекс
/// ст. 3¹ ч. 1; ПКУ п. 39¹.1, 190.1), while the goods were received at the rate of the date of the
/// receipt (П(С)БО 21 п. 5). Usually the dates coincide (the goods are received on the day of
/// customs clearance), so a different rate most often means a wrong date of the declaration. It
/// does not block: the declaration may be filed on another day.
fn rate_differs_warning(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    for receipt in receipts_of(ctx, doc)? {
        out.extend(rate_differs_of(ctx, doc, receipt)?);
    }
    Ok(out)
}

/// [`rate_differs_warning`] of one receipt of the declaration.
fn rate_differs_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    receipt: Document,
) -> Result<Vec<Notice>> {
    if receipt.date == doc.date {
        return Ok(Vec::new());
    }
    let b = basis(ctx, receipt)?;
    if b.currency == UAH {
        return Ok(Vec::new());
    }
    let (Some(own), Some(theirs)) = (
        ctx.rate_opt(&b.currency, doc.date)?,
        ctx.rate_opt(&b.currency, b.receipt.date)?,
    ) else {
        return Ok(Vec::new());
    };
    if own == theirs || !own.is_positive() {
        return Ok(Vec::new());
    }
    let ua = |r: Rate| r.to_string().replace('.', ",");
    Ok(vec![Notice::on(
        TradeNotice::CustomsRateDiffers,
        FieldError::new(
            DATE_FIELD,
            format!(
                "Курс НБУ {cur} на дату декларації {date} — {own}, а надходження {num} від {rdate} оприбутковано за курсом {theirs}: митна вартість рахується за курсом на день подання митної декларації (ст. 3¹ Митного кодексу, п. 39¹.1, 190.1 ПКУ). Перевірте дату декларації — зазвичай це дата митного оформлення, якою оприбутковано товар.",
                cur = b.currency,
                date = kernel::format_date_ua(doc.date),
                own = ua(own),
                num = b.receipt.number,
                rdate = kernel::format_date_ua(b.receipt.date),
                theirs = ua(theirs),
            ),
        ),
    )])
}

/// «Заповнити за надходженням» (`trade.customsDeclaration.fill`, Alt+F): the goods of the receipt
/// `receipt` not declared yet by the other posted declarations, each row naming the receipt — the
/// rows of «Ввести на підставі» ([`fill_from_receipt`]). The rows of the other receipts of the
/// same contract stay (one declaration clears several receipts, the command is given for each);
/// the rest — of this receipt, of another contract, without a receipt — are replaced. A receipt the
/// declaration cannot clear is the error of the parameter `receipt`, with the reason «Ввести на підставі» gives ([`DocumentType::based_on_check`]): not
/// an import, not posted, every item already declared by the other declarations.
pub fn fill_by_receipt(
    ctx: &dyn engine::InteractiveReads,
    doc: &mut Document,
    receipt: &Id,
) -> Result<()> {
    let field = CustomsFillParams::F.receipt.name();
    let Some(src) = ctx
        .document_opt(receipt)?
        .filter(|d| d.doc_type == PURCHASE_RECEIPT)
    else {
        return Err(Error::field(
            field,
            "Оберіть надходження товарів: рядки декларації заповнюються з нього",
        ));
    };
    if !is_foreign_receipt(ctx, &src)? {
        return Err(Error::field(field, NOT_IMPORT));
    }
    if !src.is_posted() {
        return Err(Error::field(field, NOT_POSTED));
    }
    if fully_declared(ctx, &src, &AnyDocRef(doc.id))? {
        return Err(Error::field(field, FULLY_DECLARED));
    }
    let contract = src.header.read(PurchaseReceiptHeader::F.contract)?;
    let mut same_contract = Vec::new();
    for r in receipts_of(ctx, doc)? {
        if r.id != src.id && r.header.read(PurchaseReceiptHeader::F.contract)? == contract {
            same_contract.push(r.id);
        }
    }
    let mut kept: Vec<Row> = Vec::new();
    for row in doc.rows(GOODS) {
        if row
            .read(CustomsGoodsRow::F.receipt)?
            .is_some_and(|r| same_contract.contains(&r.id()))
        {
            kept.push(row.clone());
        }
    }
    let basis = engine::typed::draft_in::<PurchaseReceipt>(src, &Currencies::of(ctx));
    fill_from_receipt(ctx, &basis, doc)?;
    kept.append(doc.rows_mut(GOODS));
    doc.tables.insert(GOODS.to_string(), kept);
    Ok(())
}

/// Fills a declaration from its receipt: one goods row per item of the receipt, naming the receipt,
/// with its quantity, its invoice value in the contract currency (without VAT: a nonresident
/// charges none) and the VAT rate of the row, which is the rate of VAT on import of the goods
/// (ст. 193 ПКУ) and which the receipt shows next to VAT 0,00. Used by «Ввести на підставі» and by
/// choosing the receipt in a row of a declaration without goods (`fill`). The rows of the receipt
/// are read strictly, with the currencies of its amounts.
fn fill_from_receipt(
    ctx: &dyn engine::BoundedReads,
    basis: &DocDraft<PurchaseReceipt>,
    doc: &mut Document,
) -> Result<()> {
    let receipt = &basis.doc;
    let mut by_item: BTreeMap<Id, (Qty, Amount, Option<VatRate>)> = BTreeMap::new();
    let mode = doc_vat_mode(ctx, receipt)?;
    let rows = receipt.table_in(PurchaseReceiptTables::F.goods, &Currencies::of(ctx))?;
    let services = receipt.table_in(PurchaseReceiptTables::F.services, &Currencies::of(ctx))?;
    let rates = vat::VatRates::on(ctx, receipt.date)?;
    // The VAT of a rate is that of the goods and the services of the receipt together.
    let (goods, _) = read_doc_lines(&rates, &rows, &services, mode, Currency::UAH);
    for (line, row) in goods.into_iter().zip(&rows) {
        // The rate of the row as entered, not the effective rate of a document «Без ПДВ»: a rate of
        // VAT, not «Без ПДВ — продавець не є платником».
        let rate = row.line.vat_rate.filter(|r| vat::has_percent(r.code()));
        let e = by_item
            .entry(line.item)
            .or_insert((Qty::ZERO, Amount::ZERO, rate));
        e.0 += line.qty;
        e.1 += line.cur.net();
    }
    // Takes the rest that the other posted declarations of the receipt have not declared yet (a
    // partial clearance: the second one gets what the first left).
    let declared = declared_of_receipt(ctx, &AnyDocRef(receipt.id), &AnyDocRef(doc.id))?;
    let mut rows = Vec::new();
    let g = CustomsGoodsRow::F;
    for (item, (qty, value, rate)) in by_item {
        let (qty, declared_value) = left(qty, declared.get(&item));
        if !qty.is_positive() {
            continue;
        }
        let value = (value - declared_value).max(Amount::ZERO);
        let mut row = Row::new();
        row.write(g.receipt, Link::new(receipt.id));
        row.write(g.item, Ref::new(item));
        row.write(g.qty, qty);
        // The number of the invoice value: its currency is the field `currency` of the header.
        row.write_cur(g.invoice_value, CurAmount::new(value, Currency::UAH));
        if let Some(rate) = rate {
            row.write(g.vat_rate, rate);
        }
        rows.push(row);
    }
    doc.tables.insert(GOODS.to_string(), rows);
    Ok(())
}

/// Posted customs declarations that refer to a receipt (through the field `receipt` of their rows,
/// `goods.receipt`), in the order of the books. Reads the link index by the receipt (bounded). A
/// posted document is never marked for deletion (the mark unposts it), so the posted ones of the
/// index are all of them.
pub fn declarations_of_receipt(
    ctx: &dyn engine::BoundedReads,
    receipt: &Id,
) -> Result<Vec<Document>> {
    let path = format!("{GOODS}.{}", CustomsGoodsRow::F.receipt.name());
    let mut docs = ctx.documents_referring(receipt, CUSTOMS_DECLARATION, &path)?;
    docs.retain(|d| d.status == DocStatus::Posted);
    // A declaration names its receipt in every row, so it is listed once.
    let mut seen = std::collections::BTreeSet::new();
    docs.retain(|d| seen.insert(d.id));
    Ok(docs)
}

/// What the posted declarations of `receipt` other than `except` declared, by item: the quantity
/// and the invoice value (a number in the currency of the contract).
pub(super) fn declared_of_receipt(
    ctx: &dyn engine::BoundedReads,
    receipt: &AnyDocRef,
    except: &AnyDocRef,
) -> Result<BTreeMap<Id, (Qty, Amount)>> {
    let currencies = Currencies::of(ctx);
    let mut out: BTreeMap<Id, (Qty, Amount)> = BTreeMap::new();
    for d in declarations_of_receipt(ctx, &receipt.id())? {
        if d.id == except.id() {
            continue;
        }
        let draft = engine::typed::draft_in::<CustomsDeclaration>(d, &currencies);
        for row in &draft.tables.goods {
            let Some(item) = row.item else {
                continue;
            };
            // The rows of the other receipts of the same declaration declare those receipts.
            if row.receipt.is_none_or(|r| r.id() != receipt.id()) {
                continue;
            }
            let e = out.entry(item.id()).or_default();
            // A blank quantity or value in a posted row declares nothing of it.
            if let Some(q) = row.qty {
                e.0 += q;
            }
            if let Some(v) = row.invoice_value {
                e.1 += v.amount();
            }
        }
    }
    Ok(out)
}

/// The rest of `received` not declared yet (never below zero) and the invoice value declared.
fn left(received: Qty, declared: Option<&(Qty, Amount)>) -> (Qty, Amount) {
    let (qty, value) = match declared {
        Some(d) => *d,
        // Nothing is declared yet.
        None => (Qty::ZERO, Amount::ZERO),
    };
    let rest = received - qty;
    (if rest.is_negative() { Qty::ZERO } else { rest }, value)
}

/// Whether every item of the posted receipt `receipt` is declared in full by its posted
/// declarations other than `except` (the declaration being filled, or the receipt itself to exclude
/// none).
fn fully_declared(
    ctx: &dyn engine::BoundedReads,
    receipt: &Document,
    except: &AnyDocRef,
) -> Result<bool> {
    let received = qty_by_item(receipt, GOODS)?;
    if received.is_empty() {
        return Ok(false);
    }
    let declared = declared_of_receipt(ctx, &AnyDocRef(receipt.id), except)?;
    Ok(received
        .iter()
        .all(|(item, q)| !left(*q, declared.get(item)).0.is_positive()))
}

/// The rule of «Надходження товарів» of a row of a declaration that names none yet: the receipt of
/// the first row that names one — else the receipt the declaration is entered «на підставі»: the
/// goods of one receipt go in a row. A row that names its receipt keeps it: a declaration clears
/// several receipts, so another row is no reason to change it.
pub const ROW_RECEIPT: &str = "trade.customsRowReceipt";

/// [`ROW_RECEIPT`] for the row of `scope`.
fn derive_row_receipt(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let field = CustomsGoodsRow::F.receipt.name();
    if let Some(own) = scope
        .value(CustomsGoodsRow::F.receipt)
        .filter(|v| !engine::meta::derived::blank(v))
    {
        return Ok(Some(own.clone()));
    }
    let named = scope
        .tables
        .and_then(|t| t.get(GOODS))
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(i, _)| Some(*i) != scope.row_index)
        .find_map(|(_, r)| r.get(field).filter(|v| !engine::meta::derived::blank(v)))
        .cloned();
    if named.is_some() {
        return Ok(named);
    }
    Ok(match scope.based_on {
        Some(b) => ctx
            .document_opt(&b)?
            .filter(|d| d.doc_type == PURCHASE_RECEIPT)
            .map(|d| Value::String(d.id.to_string())),
        None => None,
    })
}

/// The rule for «Ставка ПДВ» of a declaration row: the rate from the item card, or the basic rate
/// on the date of the declaration if the card has none, until the accountant changes it.
pub const ROW_RATE: &str = "trade.customsRowRate";

/// The rule for «Кількість» of a declaration row: the rest of the receipt's item that the other
/// declarations of the receipt have not declared yet ([`declared_of_receipt`]), until the
/// accountant types the part of a partial clearance.
pub const ROW_QTY: &str = "trade.customsRowQty";

/// The item card of the row of `scope`.
fn row_item(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<engine::catalog::CatalogItem>> {
    // A damaged item of the row is the error of the field.
    let item = match scope.row {
        Some(r) => r.read(CustomsGoodsRow::F.item)?,
        None => None,
    };
    match item {
        Some(r) => ctx.catalog_item_opt(&r.id()),
        None => Ok(None),
    }
}

/// [`ROW_RATE`] for the row of `scope`.
fn derive_row_rate(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(item), Some(date)) = (row_item(ctx, scope)?, scope.date) else {
        return Ok(None);
    };
    // Takes the card's rate; a card without one takes the basic rate on the date of the declaration
    // (the rule of `engine::vat::item_rate`). The list of rates is read only for a card without its
    // own rate, because a derived field is recalculated on every change of the form.
    let rate = match vat::supply::card_rate(&item)? {
        Some(own) => own,
        None => vat::VatRates::on(ctx, date)?.standard()?,
    };
    Ok(Some(engine::typed::FieldValue::write_value(&rate)))
}

/// [`ROW_QTY`] for the row of `scope`.
fn derive_row_qty(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(item) = row_item(ctx, scope)? else {
        return Ok(None);
    };
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(None);
    };
    let mut view = Document::new(scope.form, org, date);
    if let Some(id) = scope.id {
        view.id = id;
    }
    view.header = scope.header.clone();
    if let Some(tables) = scope.tables {
        view.tables = tables.clone();
    }
    // The receipt of the row itself, else the one the rows name.
    let own = match scope.row {
        Some(r) => r.read(CustomsGoodsRow::F.receipt)?,
        None => None,
    };
    let receipt = match own {
        Some(r) => ctx.document_opt(&r.id())?,
        None => receipt_of(ctx, &view)?,
    };
    let (received, declared) = match receipt.filter(|r| r.doc_type == PURCHASE_RECEIPT) {
        Some(receipt) => (
            // saturate: for an item the receipt did not bring, nothing was received and nothing
            // is left to declare
            qty_by_item(&receipt, GOODS)?
                .get(&item.id)
                .copied()
                // saturate: for an item the receipt did not bring, nothing was received and
                // nothing is left to declare
                .unwrap_or(Qty::ZERO),
            declared_of_receipt(ctx, &AnyDocRef(receipt.id), &AnyDocRef(view.id))?
                .get(&item.id)
                .copied(),
        ),
        None => (Qty::ZERO, None),
    };
    Ok(Some(engine::typed::FieldValue::write_value(
        &left(received, declared.as_ref()).0,
    )))
}
