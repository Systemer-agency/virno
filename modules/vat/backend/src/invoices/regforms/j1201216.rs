//! J1201216 «Розрахунок коригування кількісних і вартісних показників до податкової накладної»
//! (додаток 2 до ПН) from an issued `vat.tax_adjustment` (наказ Мінфіну № 1307).
//!
//! * `HERPN`: the buyer registers the adjustment (a decrease for a VAT-payer buyer of an invoice
//!   given to it, п. 192.1 абз. 5 ПКУ); `HERPN0`: the supplier does (an increase, or a decrease of
//!   an invoice that was not given to the buyer);
//! * `HPODFILL`, `HPODNUM`: date and sequential number of the adjusted tax invoice;
//! * розділ А with signs (`R001G03` VAT; `R02G9`, `R02G111`, `R03G14` VAT at 20 / 7 / 14 %;
//!   `R01G9`, `R01G111`, `R01G14` volumes at 20 / 7 / 14 %; `R006G03`, `R007G03` codes 901, 902;
//!   `R01G11` code 903; in the adjustment `R01G9` is the volume at 20 %);
//! * розділ Б by п. 23 Порядку № 1307 ([`groups`]): every row of the document is a group of
//!   correction (2.2) with one reason code (2.1: 101 price, 102 quantity, 103 return of goods or of
//!   an advance, 104 nomenclature, 201 free supply, 301 correction of an error). The group has the
//!   current row of the invoice with «−» in every column (графа 1 holds its number) and the new row
//!   with the corrected indicators (a new number). It gives the quantity in графи 7–8 (codes other
//!   than 101) or the price in графи 9–10 (code 101, [`groups::value_change`]). A row with no row
//!   of the invoice to correct is the signed change. An adjustment of a consolidated invoice of
//!   п. 198.5 / 199.1 ПКУ by the invoices repeats the rows of that invoice: the volume and the VAT
//!   with «грн», no quantity, price or codes ([`groups::by_invoices`]).

use std::collections::BTreeMap;

use engine::ModuleBuilder;
use engine::prelude::*;
use regforms::forms::{Dec2, Int, J1201216 as K, J1201216Code, J1201216Required, Number};
use regforms::{Check, FillRequest, Filled, FormPackage};

use super::{
    BlankValues, InvoiceBlank, Parties, Purpose, RowGraphs, codes_of, exempt_only, form_code,
    imported, parties_of, row_table, serial_box, signatory, source_document, unit_of,
};
use crate::invoices::documents::numbering;
use crate::invoices::documents::rows::{AdjustmentRow, InvoiceRow, ROWS, row_qty};
use crate::invoices::documents::tax_adjustment::{TaxAdjustmentHeader, groups};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};
use crate::model::codes::{AdjustmentReason, RowReason};
use crate::model::rates::invoice_rate_code;
use crate::model::reasons;
use engine::typed::TypedRow;

/// The reason type of an adjustment to a redundant tax invoice (Порядок № 1307 п. 25: «зазначається
/// тип причини 20»).
pub const REDUNDANT_REASON: &str = "20";
/// Code of the form.
pub const FORM: &str = "J1201216";
/// The form of an individual who is a VAT payer (the same structure; `HTIN` is the РНОКПП).
pub const FORM_F: &str = "F1201216";

/// The package of the form.
/// The package of the form `code` (J… or F…).
pub fn package_of(code: &str) -> FormPackage {
    let package = FormPackage::new(code)
        .title("Розрахунок коригування до податкової накладної")
        .norm("Наказ Мінфіну від 31.12.2015 № 1307 (додаток 2 до ПН); п. 192.1, 201.10 ПКУ")
        .periods(&[regforms::InYear::Month])
        .per_document(TAX_ADJUSTMENT)
        // The ZIP of a month for M.E.Doc (`regforms.documents.export`).
        .monthly_batch()
        // In розділ Б the quantity goes to графи 7–8 and a change of the value to графи 9–10
        // (`fill`).
        .table(
            row_table(RowGraphs {
                quantity: "7",
                price: "8",
                vat: "14",
            })
            .column(
                regforms::FieldSpec::column("RXXXXG7", "9", "Коригування вартості: ціна").ty(
                    regforms::FieldType::Decimal {
                        min_scale: 2,
                        max_scale: 12,
                    },
                ),
            )
            .column(
                regforms::FieldSpec::column("RXXXXG8", "10", "Коригування вартості: кількість").ty(
                    regforms::FieldType::Decimal {
                        min_scale: 0,
                        max_scale: 12,
                    },
                ),
            ),
        )
        .check(Check::new(
            "R001G03 = R02G9 + R02G111 + R03G14",
            "Розділ А: сума коригування ПДВ = коригування ПДВ за ставками 20, 7 і 14 %",
        ))
        .check(Check::new(
            "R001G03 = sum(RXXXXG11_10)",
            "Сума коригування ПДВ розділу А = сумі графи 14 розділу Б",
        ));
    super::filed_by_vat_payers(package, code)
}

/// The form package of a legal entity.
pub fn package() -> FormPackage {
    package_of(FORM)
}

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(FORM), fill));
    m.contribute::<regforms::RegForms>(regforms::registry::form(package_of(FORM_F), fill));
}

/// The stored rate code of a row (графа 8), `""` if blank.
fn rate_of(row: &Row) -> Result<String> {
    Ok(row
        .read(InvoiceRow::F.vat_rate)?
        .map(|r| r.code().to_string())
        // saturate: a row without a rate has no code
        .unwrap_or_default())
}

/// The reason code of a row (графа 2.1): the row's own code or that of the header reason.
pub fn row_reason(row: &Row, header_reason: Option<AdjustmentReason>) -> Result<RowReason> {
    if let Some(own) = row.read(AdjustmentRow::F.reason_code)? {
        return Ok(own);
    }
    match header_reason {
        Some(AdjustmentReason::Return | AdjustmentReason::AdvanceRefund) => Ok(RowReason::Return),
        Some(AdjustmentReason::Price) => Ok(RowReason::Price),
        Some(AdjustmentReason::Qty) => Ok(RowReason::Qty),
        Some(AdjustmentReason::Nomenclature) => Ok(RowReason::Nomenclature),
        Some(AdjustmentReason::Error | AdjustmentReason::HeaderError) => Ok(RowReason::Error),
        Some(AdjustmentReason::Other) | None => Err(Error::field(
            TaxAdjustmentHeader::F.reason.name(),
            "Для причини «Інша причина» вкажіть у рядках код причини коригування (101–104, 201, 301): без нього ЄРПН не прийме розрахунок",
        )),
    }
}

/// The values of J1201216 for the adjustment of the request.
pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let doc = source_document(ctx, req, TAX_ADJUSTMENT, "Розрахунок коригування")?;
    let filled = values(ctx, &doc, req.form.as_str(), Purpose::Xml).map(BlankValues::filled)?;
    let counterparty = doc
        .header
        .read(crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F.counterparty)?
        .map(|c| c.id());
    Ok(
        match super::nonresident_without_country(ctx, counterparty)? {
            Some(msg) => filled.error(super::NONRESIDENT_COUNTRY_FIELD, msg),
            None => filled,
        },
    )
}

/// The sign of the changes of an adjustment: «+» for an increase, «−» for a decrease.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sign {
    Plus,
    Minus,
}

impl Sign {
    fn of(increase: bool) -> Self {
        if increase { Sign::Plus } else { Sign::Minus }
    }

    fn amount(self, a: Amount) -> Amount {
        match self {
            Sign::Plus => a,
            Sign::Minus => -a,
        }
    }

    fn number(self, n: Number) -> Number {
        match self {
            Sign::Plus => n,
            Sign::Minus => Number::from(-n.decimal()),
        }
    }
}

/// The values of the form of the adjustment `doc` (`form`: J1201216 or F1201216). The file for ЄРПН
/// ([`fill`]) and the printed copy (`crate::invoices::documents::tax_adjustment::print`) are made
/// from them.
pub fn values(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    form: &str,
    purpose: Purpose,
) -> Result<BlankValues<K>> {
    let code: J1201216Code = form_code(form)?;
    let strict = purpose == Purpose::Xml;
    let a = TaxAdjustmentHeader::F;
    let h = TaxInvoiceHeader::F;
    // The adjusted tax invoice is one of this program, or one of the previous program named by its
    // number and date. The latter counts as an ordinary tax invoice to the recipient of the
    // adjustment.
    let adjusted = match crate::invoices::documents::tax_adjustment::adjusted(ctx, doc)? {
        Some(a) => a,
        None => {
            return Err(Error::field(
                a.tax_invoice.name(),
                "Не вказано податкову накладну, що коригується: оберіть ПН або заповніть номер і дату ПН попередньої програми",
            ));
        }
    };
    let invoice = match &adjusted {
        crate::invoices::documents::tax_adjustment::Adjusted::Invoice(i) => Some(i.as_ref()),
        crate::invoices::documents::tax_adjustment::Adjusted::Previous(_) => None,
    };
    if invoice.is_some_and(|i| i.doc_type != TAX_INVOICE) {
        return Err(Error::field(
            a.tax_invoice.name(),
            "Розрахунок коригування складається до податкової накладної",
        ));
    }
    let (invoice_date, invoice_serial) = match &adjusted {
        crate::invoices::documents::tax_adjustment::Adjusted::Invoice(i) => {
            (i.date, numbering::serial_of(i))
        }
        crate::invoices::documents::tax_adjustment::Adjusted::Previous(p) => (p.date, p.serial()?),
    };
    let reason = match invoice {
        Some(i) => i.header.read(h.reason_type)?,
        None => None,
    };
    // The rows of a change of the nomenclature (code 104) hold their own signs.
    let kind = doc.header.read(a.kind)?;
    let sign = Sign::of(crate::invoices::documents::tax_adjustment::row_sign(kind) > 0);
    // saturate: no sequential number is 0: refused right below for the XML (strict)
    let serial = u32::try_from(numbering::serial_of(doc).unwrap_or(0))
        // saturate: a number too large for u32 is none: refused right below for the XML (strict)
        .ok()
        .filter(|n| *n >= 1 && i64::from(*n) <= numbering::MAX_SERIAL);
    if serial.is_none() && strict {
        return Err(Error::field(
            numbering::SERIAL,
            "Порядковий номер РК має бути цілим числом від 1 до 9 999 999",
        ));
    }
    // saturate: no number of the invoice is 0: refused right below for the XML (strict)
    let invoice_serial = u32::try_from(invoice_serial.unwrap_or(0))
        // saturate: a number too large for u32 is none: refused right below for the XML (strict)
        .ok()
        .filter(|n| *n >= 1);
    if invoice_serial.is_none() && strict {
        return Err(Error::field(
            a.tax_invoice.name(),
            "Порядковий номер податкової накладної, що коригується, не визначено",
        ));
    }
    let cp = match invoice {
        Some(i) => i.header.read(h.counterparty)?,
        None => doc.header.read(a.counterparty)?,
    };
    let buyer_payer = match cp {
        Some(id) => match ctx.catalog_item_opt(&id.id())? {
            Some(i) => engine::vat::counterparty_vat_payer_on(&i.data, invoice_date)?,
            None => false,
        },
        None => false,
    };
    let consolidated = match invoice {
        Some(i) => i.header.read(h.consolidated)?,
        None => None,
    };
    let rows = doc.rows(ROWS);
    let (seller, buyer) = parties_of(ctx, &doc.org, cp, reason, invoice_date, purpose)?;
    let parties = Parties { seller, buyer };
    let mut f = K::new(J1201216Required {
        HNUM: serial_box(serial),
        HPODFILL: invoice_date,
        HPODNUM: serial_box(invoice_serial),
        HNAMESEL: parties.seller.name.clone(),
        HNAMEBUY: parties.buyer.name.clone(),
        HKSEL: parties.seller_ipn(),
        HKBUY: parties.buyer_ipn(),
    });
    // п. 192.1 абз. 5 ПКУ: the buyer registers a decrease of an invoice given to a VAT-payer buyer,
    // and the supplier registers any other adjustment. A change of the nomenclature goes by the
    // sign of its VAT (a provisional decision: `tax_adjustment::effect`); the supplier registers a
    // decrease of rows without VAT (`tax_adjustment::decreases_credit`).
    let decrease = crate::invoices::documents::tax_adjustment::decreases_credit(doc)?;
    if decrease && buyer_payer && reason.is_none() {
        f.HERPN = true;
    } else {
        f.HERPN0 = true;
    }
    f.put_kind(
        // saturate: the codes of the consolidated invoices are numbers (1, 2, 4); a code that is not one is no code
        consolidated.and_then(|c| c.code().parse::<u32>().ok()),
        exempt_only(rows)?,
    );
    f.put_reason(reason);
    // An adjustment to a redundant tax invoice states тип 20 under «Не підлягає наданню отримувачу
    // … з причин» without the mark «х», and the date and the number of the correct tax invoice in
    // the information field (Порядок № 1307 п. 25).
    if crate::invoices::documents::tax_adjustment::is_redundant(doc)? {
        f.HORIG1 = false;
        f.HTYPR = Some(REDUNDANT_REASON.to_string());
        if let Some(correct) = doc.header.read(a.correct_invoice)?
            && let Some(ti) = ctx.document_opt(&correct.id())?
        {
            f.R0301G1D = Some(ti.date);
            if let Some(n) = numbering::serial_of(&ti)
                && let Ok(n) = u32::try_from(n)
                && n >= 1
            {
                f.R0301G2 = Some(Int::from(n));
            }
        }
    }
    f.HFILL = Some(doc.date);
    f.put_parties(&parties);
    f.put_signatory(signatory(ctx, doc, purpose)?);
    // розділ А
    let mut by_code: BTreeMap<&'static str, (Amount, Amount)> = BTreeMap::new();
    for r in rows {
        let e = by_code.entry(invoice_rate_code(&rate_of(r)?)).or_default();
        e.0 += sign.amount(groups::row_amount(r)?);
        e.1 += sign.amount(groups::row_vat(r)?);
    }
    // saturate: a rate the adjustment does not have is zero in розділ А (the form prints zero rows)
    let get = |c: &str| by_code.get(c).copied().unwrap_or_default();
    let vat_total: Amount = by_code.values().map(|v| v.1).sum();
    f.R001G03 = Some(Dec2::from(vat_total));
    // A rate with a volume or a VAT: both cells.
    let both = |(b, v): (Amount, Amount)| {
        (!b.is_zero() || !v.is_zero()).then(|| (Some(Dec2::from(v)), Some(Dec2::from(b))))
    };
    // A zero rate or an exemption: the volume.
    let volume = |(b, _): (Amount, Amount)| (!b.is_zero()).then(|| Dec2::from(b));
    if let Some((v, b)) = both(get("20")) {
        (f.R02G9, f.R01G9) = (v, b);
    }
    if let Some((v, b)) = both(get("7")) {
        (f.R02G111, f.R01G111) = (v, b);
    }
    if let Some((v, b)) = both(get("14")) {
        (f.R03G14, f.R01G14) = (v, b);
    }
    f.R006G03 = volume(get("901"));
    f.R007G03 = volume(get("902"));
    f.R01G11 = volume(get("903"));
    let header_reason = doc.header.read(a.reason)?;
    let groups = groups::groups_of(ctx, doc)?;
    // The list of the goods named by VIN / IMEI on the date of the adjusted invoice: the label of a
    // row with only non-standard codes.
    let list = crate::invoices::documents::unit_codes::list_of(ctx, doc)?;
    // The rows of an adjustment of a consolidated invoice by the invoices repeat the rows of that
    // invoice (Порядок № 1307 п. 16, 21, 23).
    let form = RowForm {
        by_invoices: invoice.map(groups::by_invoices).transpose()? == Some(true),
    };
    let mut n = 0u32;
    let numbers = groups::numbers(kind, &groups);
    for ((group_no, row), group) in numbers.into_iter().zip(rows).zip(groups) {
        // A draft of «Інша причина» without the code of a row prints графа 2.1 blank.
        let code = match row_reason(row, header_reason) {
            Ok(c) => Some(c),
            // saturate: a draft of «Інша причина» without the code of a row prints графа 2.1 blank
            // (the comment above); the XML rejects it
            Err(_) if !strict => None,
            Err(e) => return Err(e),
        };
        let value = groups::value_change(code, row)?;
        let group_of = RowGroup {
            code,
            value,
            number: group_no,
        };
        if group.is_difference() {
            // No current row of the invoice to correct: the signed change in one row.
            n += 1;
            let line = row
                .read(AdjustmentRow::F.invoice_line)?
                // saturate: a row that names no line of the invoice is the first line
                .map_or(1, |l| l.as_i64());
            put_row((ctx, &list), &mut f, (n, line), group_of, row, sign, form)?;
            continue;
        }
        // п. 23 Порядку № 1307: the row of the invoice with «−» in every column and the new row
        // with the corrected indicators form one group with one reason.
        for (part, part_sign) in [(&group.before, Sign::Minus), (&group.after, Sign::Plus)] {
            if let Some(r) = part {
                n += 1;
                // A line of the invoice is numbered by the groups themselves; a damaged number is
                // an error, never the first line of the XML.
                let line = r.get_i64(groups::LINE)?;
                put_row(
                    (ctx, &list),
                    &mut f,
                    (n, line),
                    group_of,
                    r,
                    part_sign,
                    form,
                )?;
            }
        }
    }
    // The obligatory details of the rows use the same list as the document and ЄРПН.
    Ok(BlankValues {
        form: f,
        code,
        doc_count: serial,
        warnings: super::j1201016::requisite_warnings(ctx, doc)?,
    })
}

/// One row of розділ Б: графа 1 holds `line` (the number of the row of the invoice, or the new
/// number of a new row), 2.1 `code` and 2.2 `group`. It has the quantity (графи 7–8, графа 7 with
/// the sign) or, for a change of the value (`value`, [`groups::value_change`]: code 101, a
/// consolidated invoice without a quantity), the price (графи 9–10, графа 9 with the sign), then
/// the volume (13) and the VAT (14) with `sign`. A row of an adjustment of a consolidated invoice
/// by the invoices (`by_invoices`) is filled as the row of that invoice: графа 3 holds the dates
/// and numbers of the invoices, 5 «грн», then 13 and 14; графи 4, 6–12 are blank (Порядок № 1307
/// п. 16, 21, 23; ЗІР 101.15 № 42721).
///
/// The group of correction a row of розділ Б belongs to: its reason code (графа 2.1), whether it
/// changes the value (графи 9–10) and its number (графа 2.2).
#[derive(Debug, Clone, Copy)]
struct RowGroup {
    code: Option<RowReason>,
    value: bool,
    number: u32,
}

/// What of the adjustment as a whole a row of розділ Б depends on: the rows of a consolidated
/// invoice by the invoices.
#[derive(Debug, Clone, Copy)]
struct RowForm {
    by_invoices: bool,
}

fn put_row(
    (ctx, list): (&ReadCtx<'_>, &[engine::vat::unit_codes::UnitCodeGoodsRow]),
    f: &mut K,
    (n, line): (u32, i64),
    group: RowGroup,
    row: &Row,
    sign: Sign,
    form: RowForm,
) -> Result<()> {
    let RowGroup {
        code,
        value,
        number: group,
    } = group;
    let RowForm { by_invoices } = form;
    let r = InvoiceRow::F;
    f.RXXXXG001.set(n, line);
    // A draft of «Інша причина» without the code of a row leaves графа 2.1 blank.
    f.RXXXXG21
        // saturate: a row without a reason code prints графа 21 blank (a draft; the XML rejects it
        // above)
        .set(n, Int::code(code.map_or("", RowReason::code)));
    f.RXXXXG22.set(n, group);
    // saturate: a row without a description prints графа 3 blank
    let description = row.read(r.description)?.unwrap_or_default();
    // графа 3: the description and the VIN codes or IMEI of the units
    let codes = crate::invoices::documents::unit_codes::codes_of(row)?;
    // Only non-standard codes: the label of the kind the goods need, as in the tax invoice.
    let kind = if !codes.is_empty() && codes.first_kind().is_none() {
        crate::invoices::documents::unit_codes::requirement_of(ctx, list, row)?
            .0
            .required()
    } else {
        None
    };
    f.RXXXXG3S.set(
        n,
        crate::invoices::documents::unit_codes::describe(&description, &codes, kind).as_str(),
    );
    let rate = rate_of(row)?;
    if by_invoices {
        f.RXXXXG4S.set(n, reasons::CONSOLIDATED_UNIT);
        f.RXXXXG010.set(n, sign.amount(groups::row_amount(row)?));
        if engine::vat::is_taxed(&rate) {
            f.RXXXXG11_10.set(n, sign.amount(groups::row_vat(row)?));
        }
        return Ok(());
    }
    let (uktzed, dkpp) = codes_of(ctx, row)?;
    if !uktzed.is_empty() {
        f.RXXXXG4.set(n, uktzed);
    }
    if imported(ctx, row)? {
        f.RXXXXG32.set(n, true);
    }
    if !dkpp.is_empty() {
        f.RXXXXG33.set(n, dkpp);
    }
    let (unit, kspovo) = unit_of(ctx, row)?;
    if !unit.is_empty() {
        f.RXXXXG4S.set(n, unit);
    }
    if !kspovo.is_empty() {
        f.RXXXXG105_2S.set(n, kspovo);
    }
    let qty = row_qty(row)?;
    let base = groups::row_amount(row)?;
    // For графа 7, takes the price of the row, or the one that gives its volume (up to 12
    // decimals).
    let price = row.read(r.price)?.filter(|p| p.is_positive()).or_else(|| {
        crate::invoices::documents::rows::InvoicePrice::fit(base.abs(), qty.value(), None)
    });
    if qty.is_positive() {
        let qty = Number::from(qty.value());
        if value {
            // A change of the price (value): графа 9 is the price (±), графа 10 the quantity.
            if let Some(p) = price {
                f.RXXXXG7.set(n, sign.number(Number::from(p.value())));
            }
            f.RXXXXG8.set(n, qty);
        } else {
            // A change of quantity or a return: графа 7 is the quantity (±), графа 8 the price.
            f.RXXXXG5.set(n, sign.number(qty));
            if let Some(p) = price {
                f.RXXXXG6.set(n, Number::from(p.value()));
            }
        }
    }
    let rate_code = invoice_rate_code(&rate);
    f.RXXXXG008.set(n, Int::code(rate_code));
    if rate_code == "903" {
        // saturate: a row at rate 903 without the code of the benefit leaves it blank; the check of
        // the document asks for it
        let benefit = row.read(r.benefit_code)?.unwrap_or_default();
        if !benefit.trim().is_empty() {
            f.RXXXXG009.set(n, Int::code(benefit.trim()));
        }
    }
    f.RXXXXG010.set(n, sign.amount(base));
    if engine::vat::is_taxed(&rate) {
        f.RXXXXG11_10.set(n, sign.amount(groups::row_vat(row)?));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_matches_the_schema() {
        assert_eq!(package().problems(), Vec::<String>::new());
        assert_eq!(package_of(FORM_F).problems(), Vec::<String>::new());
    }

    #[test]
    fn reason_codes_of_rows() {
        let row = Row::new();
        let code = |row: &Row, reason| row_reason(row, Some(reason)).map(RowReason::code);
        assert_eq!(code(&row, AdjustmentReason::Return).unwrap(), "103");
        assert_eq!(code(&row, AdjustmentReason::Price).unwrap(), "101");
        assert_eq!(code(&row, AdjustmentReason::Error).unwrap(), "301");
        assert!(code(&row, AdjustmentReason::Other).is_err());
        let mut own = Row::new();
        crate::invoices::documents::rows::set(
            &mut own,
            AdjustmentRow::F.reason_code,
            RowReason::Nomenclature,
        );
        assert_eq!(code(&own, AdjustmentReason::Other).unwrap(), "104");
    }
}
