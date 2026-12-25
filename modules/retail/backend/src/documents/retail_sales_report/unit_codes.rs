//! The VIN codes and IMEI of the units sold in the shop: пп. «е» п. 201.1 ПКУ in the redaction of
//! Закон № 5064-IX від 11.11.2026 (in force from 01.01.2027) names the code of every unit of the
//! goods of its list in the tax invoice, and the tax invoice of the daily totals (п. 201.4 ПКУ,
//! type 11) has no exception (п. 14 Порядку № 1307 — «інші дані та показники … заповнюються за
//! правилами, визначеними цим Порядком»). The units sold are known where they are sold: a row
//! of the sales of the Z-report states them, a same-day return names the unit that came back,
//! and the tax invoice of the day takes the rest.
//!
//! A Z-report without the codes is posted with a warning — the shift is a fact, its revenue and
//! its VAT are booked whatever the codes; the tax invoice of type 11 without them is not
//! (`mod-vat`, `unit_codes::daily_missing`). Codes that are given are checked: of the kind the
//! goods need, for every unit (a phone may have several IMEI, joined with «/»), no IMEI sold twice.

use engine::core_catalogs::ItemData;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, TypedRow};
use engine::vat::VatRate;
use engine::vat::unit_codes::{
    ImeiFinding, Requirement, UnitCodeGoodsRow, count_error, each_unit, imei_findings, imei_rule,
    joined_vin, other_kind, requirement_in,
};
use kernel::values::unit_codes::{CodedUnit, UnitCodeKind, UnitCodes};

use super::meta::{
    RETURNS_LABEL, RetailSalesReport, SALES_LABEL, ZLineBase, ZReportHeader, ZReportTables,
};
use crate::documents::common::{path, row_msg};
use crate::rules::notices::RetailNotice;

type BaseDraft = <ZLineBase as engine::typed::FieldSet>::Draft;

/// The list of the goods in force on `date` for the organization of the document: empty for a
/// non-payer of VAT (no tax invoice) and before the first version.
fn list_on(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    date: Date,
) -> Result<Vec<UnitCodeGoodsRow>> {
    if !ctx.is_vat_payer(&doc.org, date)? {
        return Ok(Vec::new());
    }
    // The norm-list by its typed key (a bounded read; `goods_on` of the core reads the same).
    Ok(
        match engine::norms::keys::VAT_UNIT_CODE_GOODS.version(ctx, date)? {
            Some((rows, _)) => rows,
            None => Vec::new(),
        },
    )
}

/// What the list requires of the goods of a row, their name and code of УКТ ЗЕД. The list is the
/// one of the day of the checks of the row — the date of its tax invoice. A row without an item
/// has no code, a row that is not an object no tax invoice.
fn requirement_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    row: &BaseDraft,
) -> Result<(Requirement, String, String)> {
    let none = || (Requirement::None, String::new(), String::new());
    if row.vat_rate == Some(VatRate::NotObject) {
        return Ok(none());
    }
    let Some(card) = (match row.item {
        Some(item) => ctx.catalog_item_opt(&item.id())?,
        None => None,
    }) else {
        return Ok(none());
    };
    // saturate: a row without the date of its check is of the report date
    let list = list_on(ctx, doc, row.check_date.unwrap_or(doc.date))?;
    if list.is_empty() {
        return Ok(none());
    }
    let code = match card.data.read(ItemData::F.uktzed)? {
        Some(c) => c.trim().to_string(),
        None => String::new(),
    };
    Ok((requirement_in(&list, &code), card.name.clone(), code))
}

/// The tables with the codes of the units, by their names.
fn tables() -> [&'static str; 2] {
    let t = ZReportTables::F;
    [t.sales.name(), t.returns.name()]
}

/// The bases of the rows of a draft: the table, its label, the index, the row, a sale or not.
fn bases(
    draft: &DocDraft<RetailSalesReport>,
) -> impl Iterator<Item = (&'static str, &'static str, usize, &BaseDraft, bool)> {
    let t = ZReportTables::F;
    let sales = draft.tables.sales.iter().map(|r| &r.base).enumerate();
    let returns = draft.tables.returns.iter().map(|r| &r.base).enumerate();
    sales
        .map(move |(i, b)| (t.sales.name(), SALES_LABEL, i, b, true))
        .chain(returns.map(move |(i, b)| (t.returns.name(), RETURNS_LABEL, i, b, false)))
}

/// Whether the columns «VIN / IMEI» are shown (`unitCodesShown` of the header): a row of goods
/// the list names or whose code it does not tell, or a row with codes already.
fn shown(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let f = ZLineBase::F;
    for table in tables() {
        if doc.rows(table).iter().any(|r| !r.blank_at(f.unit_codes)) {
            return Ok(true);
        }
    }
    let draft = engine::typed::draft_of::<RetailSalesReport>(doc.clone());
    for (_, _, _, row, _) in bases(&draft) {
        if !matches!(requirement_of(ctx, doc, row)?.0, Requirement::None) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// `fill`: the codes in their one form (the capital letters of a VIN, an IMEI without hyphens,
/// «, » between the codes; a value that is no list of codes stays as typed — [`check`] names it)
/// and the mark that shows their column, written only when shown.
pub(super) fn fill(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let name = ZLineBase::F.unit_codes.name();
    for table in tables() {
        for row in doc.rows_mut(table).iter_mut() {
            let Some(text) = row.get(name).and_then(|v| v.as_str()) else {
                continue;
            };
            if let Ok(codes) = UnitCodes::parse(text) {
                let v = if codes.is_empty() {
                    Value::Null
                } else {
                    Value::String(codes.to_string())
                };
                row.insert(name.to_string(), v);
            }
        }
    }
    let shown_field = ZReportHeader::F.unit_codes_shown;
    if shown(ctx, doc)? {
        doc.header.write(shown_field, true);
    } else {
        doc.header.unset(shown_field);
    }
    Ok(())
}

/// The errors of the codes that are given: a text that is no list of codes, codes of goods the
/// list does not name, of another kind than the goods need, of neither format and not confirmed,
/// for another number of units than the quantity, an IMEI sold twice. A row without codes is a
/// warning ([`warnings`]).
pub(super) fn check(
    draft: &DocDraft<RetailSalesReport>,
    ctx: &dyn engine::BoundedReads,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let f = ZLineBase::F;
    // The phones taken back the same day: one of them may be sold again in this report.
    let mut back: Vec<&CodedUnit> = Vec::new();
    for (i, r) in draft.tables.returns.iter().enumerate() {
        if same_day_return(draft, i)
            && let Some(codes) = &r.base.unit_codes
        {
            back.extend(codes.iter());
        }
    }
    let mut sold: Vec<(usize, &CodedUnit)> = Vec::new();
    for (table, label, i, row, sale) in bases(draft) {
        let mut error = |text: &str| {
            errors.push(FieldError::new(
                path(table, i, f.unit_codes),
                row_msg(label, i, text),
            ));
        };
        if let Some(raw) = draft.doc.rows(table).get(i)
            && let Err(Error::Validation { messages }) = raw.read(f.unit_codes)
        {
            for m in messages {
                error(&m.message);
            }
            continue;
        }
        let Some(codes) = row.unit_codes.as_ref().filter(|c| !c.is_empty()) else {
            continue;
        };
        let (req, name, code) = requirement_of(ctx, &draft.doc, row)?;
        if matches!(req, Requirement::None) {
            // Before the first version of the list nothing is checked: the shop may keep its codes
            // saturate: a row without the date of its check is of the report date.
            let date = row.check_date.unwrap_or(draft.doc.date);
            if !list_on(ctx, &draft.doc, date)?.is_empty() {
                error(&format!(
                    "VIN-код або IMEI зазначають лише для транспортних засобів і телефонів, для яких їх вимагає пп. «е» п. 201.1 ПКУ; код УКТ ЗЕД «{name}» — {}",
                    if code.is_empty() {
                        "не заповнено"
                    } else {
                        code.as_str()
                    }
                ));
            }
            continue;
        }
        if row.unit_codes_confirmed != Some(true)
            && let Some(n) = codes.non_standard().next()
        {
            error(&format!(
                "{}. Якщо код одиниці справді такий (старий чи саморобний транспортний засіб, телефон з нестандартним IMEI), позначте «Нестандартні коди підтверджено»",
                n.problem()
            ));
            continue;
        }
        let Requirement::Required(kind) = req else {
            continue;
        };
        if let Some(wrong) = codes.not_of(kind).next() {
            error(&format!(
                "«{name}» (код УКТ ЗЕД {code}) потребує {} (пп. «е» п. 201.1 ПКУ), а «{wrong}» — {}",
                kind.label(),
                other_kind(kind).label()
            ));
            continue;
        }
        if let Some(text) = joined_vin(kind, codes) {
            error(&text);
            continue;
        }
        if let Some(qty) = row.qty
            && codes.units() != qty
        {
            error(&count_error(
                kind,
                qty,
                codes,
                &format!("«{name}»: у податковій накладній за щоденними підсумками зазначається"),
            ));
        }
        if !sale || kind != UnitCodeKind::Imei {
            continue;
        }
        for finding in imei_findings_of(ctx, &draft.doc, row, codes)? {
            if let ImeiFinding::Error(text) = finding {
                error(&text);
            }
        }
        // One IMEI does not stand in two rows of the sales, unless the phone came back in between.
        for u in codes.iter() {
            let earlier = sold.iter().find(|(at, x)| *at != i && x.shares_code(u));
            if let Some((at, x)) = earlier {
                if let Some(n) = back.iter().position(|b| b.shares_code(u)) {
                    back.remove(n);
                } else if let Some(c) = u.codes().find(|c| x.codes().any(|y| y == *c)) {
                    error(&format!("IMEI «{c}» уже зазначено в рядку {}", at + 1));
                }
            }
            sold.push((i, u));
        }
    }
    Ok(())
}

/// Whether the return row `i` takes back a sale of its own day (the tax invoice of the day then
/// leaves the unit out); a return of an earlier day adjusts the tax invoice of that day.
fn same_day_return(draft: &DocDraft<RetailSalesReport>, i: usize) -> bool {
    let Some(r) = draft.tables.returns.get(i) else {
        return false;
    };
    // saturate: a row without the date of its check is of the report date
    let day = r.base.check_date.unwrap_or(draft.doc.date);
    r.sale_date.is_none_or(|d| d >= day)
}

/// The count of the IMEI of the units `codes` of a row against its item card
/// (`engine::vat::unit_codes::imei_findings`), by the rule of the date of its tax invoice.
fn imei_findings_of(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    row: &BaseDraft,
    codes: &UnitCodes,
) -> Result<Vec<ImeiFinding>> {
    let Some(item) = row.item else {
        return Ok(Vec::new());
    };
    let Some(card) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(Vec::new());
    };
    // saturate: a row without the date of its check is of the report date
    let rule = imei_rule(ctx, row.check_date.unwrap_or(doc.date))?;
    imei_findings(rule, &card, codes)
}

/// The warnings of the sales on the phones with fewer or more IMEI than their item card says: the
/// tax invoice of the day takes the codes as they are.
fn imei_counts(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let draft = engine::typed::draft_of::<RetailSalesReport>(doc.clone());
    let mut out = Vec::new();
    for (table, label, i, row, sale) in bases(&draft) {
        let Some(codes) = row.unit_codes.as_ref().filter(|c| sale && !c.is_empty()) else {
            continue;
        };
        if requirement_of(ctx, doc, row)?.0.required() != Some(UnitCodeKind::Imei) {
            continue;
        }
        for finding in imei_findings_of(ctx, doc, row, codes)? {
            if let ImeiFinding::Warning(notice, text) = finding {
                out.push(Notice::on(
                    notice,
                    FieldError::new(
                        path(table, i, ZLineBase::F.unit_codes),
                        row_msg(label, i, &text),
                    ),
                ));
            }
        }
    }
    Ok(out)
}

/// The warnings of the rows whose goods need the codes of their units and have none: a sale, and
/// a return of the same day (the tax invoice of the day names the units that stayed sold). The
/// tax invoice of type 11 is not posted without them. And the sales of phones with fewer or more
/// IMEI than their item card says ([`imei_counts`]).
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let f = ZLineBase::F;
    let draft = engine::typed::draft_of::<RetailSalesReport>(doc.clone());
    let mut out = Vec::new();
    for (table, label, i, row, sale) in bases(&draft) {
        if row.unit_codes.as_ref().is_some_and(|c| !c.is_empty()) {
            continue;
        }
        // A return of an earlier day is an adjustment of the tax invoice of that day.
        if !sale && !same_day_return(&draft, i) {
            continue;
        }
        if let (Requirement::Required(kind), name, _) = requirement_of(ctx, doc, row)? {
            out.push(Notice::on(
                RetailNotice::UnitCodesMissing,
                FieldError::new(
                    path(table, i, f.unit_codes),
                    row_msg(
                        label,
                        i,
                        &format!(
                            "«{name}»: не зазначено {} (пп. «е» п. 201.1 ПКУ, з 01.01.2027). Без них податкова накладна за щоденними підсумками не проводиться — впишіть коди з чеків зміни",
                            each_unit(kind)
                        ),
                    ),
                ),
            ));
        }
    }
    out.extend(imei_counts(ctx, doc)?);
    Ok(out)
}

/// The units of a line of the tax invoice of a day: those of its sales without those of its same-day
/// returns, in the order of the rows, each once; and the units of the returns whose sale is not among
/// them (another Z-report of the day sold the unit). A return takes one sale of its unit off, so a
/// phone sold, taken back and sold again stays sold; it may name the phone by one of its IMEI.
pub(super) fn sold<'a>(
    sales: impl Iterator<Item = &'a UnitCodes>,
    returns: impl Iterator<Item = &'a UnitCodes>,
) -> (UnitCodes, UnitCodes) {
    let mut back: Vec<&CodedUnit> = returns.flat_map(UnitCodes::iter).collect();
    let mut left: Vec<&CodedUnit> = Vec::new();
    for u in sales.flat_map(UnitCodes::iter) {
        match back.iter().position(|b| b.shares_code(u)) {
            Some(n) => {
                back.remove(n);
            }
            None => left.push(u),
        }
    }
    (
        UnitCodes::distinct(left.into_iter().cloned()),
        UnitCodes::distinct(back.into_iter().cloned()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(text: &str) -> UnitCodes {
        UnitCodes::parse(text).unwrap()
    }

    /// Phone 2 is sold, taken back (named by one IMEI) and sold again: it stays sold; the phone of
    /// another Z-report is returned as it is named.
    #[test]
    fn a_return_takes_one_sale_of_its_phone_off() {
        let sales = [
            codes("350000000000014/350000000000022, 350000000000030/350000000000048"),
            codes("350000000000030/350000000000048"),
        ];
        let returns = [codes("350000000000048, 350000000000055")];
        assert_eq!(
            sold(sales.iter(), returns.iter()),
            (
                codes("350000000000014/350000000000022, 350000000000030/350000000000048"),
                codes("350000000000055")
            )
        );
    }
}
