//! The VIN codes and IMEI of the units in the rows of a tax invoice and of an adjustment
//! calculation. These are required by пп. «е» п. 201.1 ПКУ in the redaction of Закон № 5064-IX від
//! 11.11.2026, in force from 01.01.2027: «У податковій накладній, що складається за операціями з
//! постачання транспортних засобів, що класифікуються в товарних позиціях 8702–8705 згідно з УКТ
//! ЗЕД, зазначається ідентифікаційний номер транспортного засобу (VIN-код), а за операціями з
//! постачання смартфонів … 8517 13 00 00 … та інших телефонів … 8517 14 00 00 … – міжнародний
//! ідентифікатор мобільного обладнання (IMEI) кожної одиниці таких товарів». Which goods these are
//! comes from the norm-list of the core `vat_unit_code_goods` (`engine::vat::unit_codes`), never
//! from a code written here.
//!
//! * The codes of a row are [`UnitCodes`]: a text that is not a VIN or an IMEI is not stored.
//! * A row with goods on the list states codes of its kind only, one per unit; a row of other goods
//!   states none ([`check`], an error of posting). A row without codes is a warning, not an error
//!   ([`missing`]): a tax invoice on a prepayment may not know its units yet, and the Порядок does
//!   not say yet whether ЄРПН rejects it.
//! * **The place in the form**: the codes follow the description in графа 2 «Опис (номенклатура)
//!   товарів/послуг», in the XML and on the printed copy alike ([`describe`]), because the
//!   description is a detail that пп. «е» п. 201.1 lists. This holds until an order of the Ministry
//!   of Finance changes the form and the Порядок № 1307 and the XSD of the ДПС gets its own column;
//!   there was none on 07.12.2026, (unverified) on every new redaction of z0137-16.
//! * The date: a tax invoice takes its own date; an adjustment takes the date of the tax invoice it
//!   adjusts (its rows are those of the invoice, п. 192.1 ПКУ «в порядку, встановленому для
//!   податкових накладних»).

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};
use engine::vat::unit_codes::{Requirement, UnitCodeGoodsRow, requirement_in};
use kernel::values::unit_codes::{UnitCodeKind, UnitCodes};

use crate::invoices::documents::rows::{InvoiceQty, InvoiceRow, InvoiceTables, ROWS};

/// The date whose list applies to the rows of `doc`: a tax invoice's own date; for an adjustment,
/// the date of the tax invoice it adjusts (its own date while that is blank).
pub fn list_date(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Date> {
    if doc.doc_type == crate::invoices::documents::TAX_ADJUSTMENT {
        let ti = crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader::F.tax_invoice;
        if let Some(r) = doc.header.read(ti)?
            && let Some(invoice) = ctx.document_opt(&r.id())?
        {
            return Ok(invoice.date);
        }
    }
    Ok(doc.date)
}

/// The list in force for the rows of `doc` ([`list_date`]).
pub fn list_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<UnitCodeGoodsRow>> {
    // Reads the norm-list by its typed key (a bounded read; `goods_on` of the core reads the same
    // one).
    Ok(
        match engine::norms::keys::VAT_UNIT_CODE_GOODS.version(ctx, list_date(ctx, doc)?)? {
            Some((rows, _)) => rows,
            None => Vec::new(),
        },
    )
}

/// What the list requires of a row, and the code of УКТ ЗЕД it is judged by: the code of the row or
/// of the card of its item, as its file carries it ([`crate::invoices::regforms::codes_of`]).
pub fn requirement_of(
    ctx: &dyn engine::BoundedReads,
    list: &[UnitCodeGoodsRow],
    row: &Row,
) -> Result<(Requirement, String)> {
    let (uktzed, _) = crate::invoices::regforms::codes_of(ctx, row)?;
    Ok((requirement_in(list, &uktzed), uktzed))
}

/// The codes of a row: none if blank; a malformed value is the error of its field.
pub fn codes_of(row: &Row) -> Result<UnitCodes> {
    Ok(match row.read(InvoiceRow::F.unit_codes)? {
        Some(codes) => codes,
        None => UnitCodes::EMPTY,
    })
}

/// Writes the codes of the rows in their one form (`fill` of a tax invoice and an adjustment): a
/// VIN in capital letters, an IMEI without hyphens, «, » between the codes. A value that is not a
/// list of codes stays as typed, and the error of [`format_errors`] names it.
pub fn normalize(doc: &mut Document) {
    let name = InvoiceRow::F.unit_codes.name();
    for row in doc.rows_mut(ROWS).iter_mut() {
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

/// The errors for values of «VIN / IMEI» that are not a list of VIN codes or IMEI (the reading of
/// the draft leaves them blank): «Товари / послуги, рядок N: IMEI «…» має містити 15 цифр».
pub fn format_errors(doc: &Document, errors: &mut Vec<FieldError>) {
    let name = InvoiceRow::F.unit_codes.name();
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        if let Some(text) = row.get(name).and_then(|v| v.as_str())
            && let Err(e) = UnitCodes::parse(text)
        {
            errors.push(FieldError::new(
                format!("{ROWS}[{i}].{name}"),
                format!("Товари / послуги, рядок {}: {}", i + 1, e.message()),
            ));
        }
    }
}

/// The kind of code the goods of `row` need on the date of the tax invoice `doc`, used for the
/// label of графа 2 of a row with only non-standard codes. `None` if no code is required.
pub fn required_kind(
    ctx: &dyn PostingReads,
    doc: &Document,
    row: &Row,
) -> Result<Option<UnitCodeKind>> {
    let list = list_of(ctx, doc)?;
    Ok(requirement_of(ctx, &list, row)?.0.required())
}

/// Графа 2 of a row: the description and the codes of its units after it:
/// «Смартфон Альфа; IMEI: 490154203237518, 352099001761481».
pub fn describe(description: &str, codes: &UnitCodes, kind: Option<UnitCodeKind>) -> String {
    let description = description.trim();
    if codes.is_empty() {
        return description.to_string();
    }
    // The kind of the codes themselves, else the kind the goods need (only non-standard codes).
    let label = match codes.first_kind().or(kind) {
        Some(k) => k.label(),
        None => "VIN-код / IMEI",
    };
    if description.is_empty() {
        format!("{label}: {codes}")
    } else {
        format!("{description}; {label}: {codes}")
    }
}

/// «VIN-код кожного транспортного засобу», «IMEI кожної одиниці».
fn each_unit(kind: UnitCodeKind) -> &'static str {
    match kind {
        UnitCodeKind::Vin => "VIN-код кожного транспортного засобу",
        UnitCodeKind::Imei => "IMEI кожної одиниці",
    }
}

/// Reports the errors in the unit codes of the rows of a tax invoice or an adjustment read as a
/// draft: a code of a kind other than the goods need, fewer codes than units of a whole quantity
/// (but some), codes on goods the list does not name. More codes than units are allowed. `list` is
/// [`list_of`] the document; if it is empty, nothing is checked (before 01.01.2027). The rows of a
/// consolidated tax invoice by tax invoices have no goods, so the caller does not check them.
pub fn check<'a>(
    ctx: &dyn engine::BoundedReads,
    list: &[UnitCodeGoodsRow],
    rows: impl Iterator<Item = &'a <InvoiceRow as FieldSet>::Draft>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    if list.is_empty() {
        return Ok(());
    }
    let (goods, f) = (InvoiceTables::F.goods, InvoiceRow::F);
    for (i, row) in rows.enumerate() {
        let Some(codes) = row.unit_codes.as_ref().filter(|c| !c.is_empty()) else {
            continue;
        };
        // Takes the code of the row, else that of the card of its item.
        let mut code = match row.uktzed.as_deref() {
            Some(c) => c.trim().to_string(),
            None => String::new(),
        };
        if code.is_empty()
            && let Some(item) = row.item
            && let Some(card) = ctx.catalog_item_opt(&item.id())?
        {
            code = engine::vat::supply::item_code(&card)?;
        }
        match requirement_in(list, &code) {
            Requirement::Required(kind) => {
                if let Some(wrong) = codes.not_of(kind).next() {
                    let other = match kind {
                        UnitCodeKind::Vin => UnitCodeKind::Imei,
                        UnitCodeKind::Imei => UnitCodeKind::Vin,
                    };
                    errors.push(goods.row_error(
                        i,
                        f.unit_codes,
                        format!(
                            "товар з кодом УКТ ЗЕД {code} потребує {} (пп. «е» п. 201.1 ПКУ), а «{wrong}» — {}",
                            kind.label(),
                            other.label()
                        ),
                    ));
                    continue;
                }
                if non_standard_unconfirmed(row, codes, i, errors) {
                    continue;
                }
                // A row without a quantity or a share of a supply (a fractional quantity) has no
                // units to count.
                let Some(row_qty) = row.qty else {
                    continue;
                };
                let qty = row_qty.value();
                if qty.is_sign_positive() && !qty.is_zero() && qty.fract().is_zero() {
                    let units = qty.trunc().normalize();
                    // There is one code per unit, so there must not be fewer codes than whole
                    // units. A tax invoice for a part of a supply (the rest after an advance) may
                    // name the units of the whole supply; the rule of integrity compares them with
                    // the sale.
                    if InvoiceQty::of_qty(codes.units()) < row_qty {
                        errors.push(goods.row_error(
                            i,
                            f.unit_codes,
                            format!(
                                "у податковій накладній зазначається {} (пп. «е» п. 201.1 ПКУ) — кількість {units}, зазначено кодів: {}",
                                each_unit(kind),
                                codes.len()
                            ),
                        ));
                    }
                }
            }
            Requirement::Ambiguous(_) => {
                non_standard_unconfirmed(row, codes, i, errors);
            }
            Requirement::None => errors.push(goods.row_error(
                i,
                f.unit_codes,
                format!(
                    "VIN-код або IMEI зазначають лише для транспортних засобів і телефонів, для яких їх вимагає пп. «е» п. 201.1 ПКУ; код УКТ ЗЕД рядка — {}",
                    if code.is_empty() { "не заповнено" } else { code.as_str() }
                ),
            )),
        }
    }
    Ok(())
}

/// The error of a row with a code of neither format that the accountant has not confirmed;
/// `true` when there is one.
fn non_standard_unconfirmed(
    row: &<InvoiceRow as FieldSet>::Draft,
    codes: &UnitCodes,
    i: usize,
    errors: &mut Vec<FieldError>,
) -> bool {
    if row.unit_codes_confirmed == Some(true) {
        return false;
    }
    let Some(n) = codes.non_standard().next() else {
        return false;
    };
    errors.push(InvoiceTables::F.goods.row_error(
        i,
        InvoiceRow::F.unit_codes,
        format!(
            "{}. Якщо код одиниці справді такий (старий чи саморобний транспортний засіб, телефон з нестандартним IMEI), позначте «Нестандартні коди підтверджено»",
            n.problem()
        ),
    ));
    true
}

/// A row with goods on the list but without the codes of their units (`kind`), or a row whose code
/// of УКТ ЗЕД does not tell whether the list names it (`ambiguous`, the notice of the core on the
/// row, `engine.unit_code_goods_ambiguous`).
#[derive(Debug, Clone, PartialEq)]
pub enum Missing {
    Codes(UnitCodeKind),
    Ambiguous(Box<engine::notice::Notice>),
}

/// Returns `(index, what)` for the rows of a tax invoice or an adjustment that need the codes of
/// their units and have none, or whose code does not tell whether they need them.
pub fn missing(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<(usize, Missing)>> {
    let list = list_of(ctx, doc)?;
    let mut out = Vec::new();
    if list.is_empty() {
        return Ok(out);
    }
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        let (req, code) = requirement_of(ctx, &list, row)?;
        match req {
            Requirement::Required(kind) if codes_of(row)?.is_empty() => {
                out.push((i, Missing::Codes(kind)));
            }
            Requirement::Ambiguous(_) => {
                if let Some(n) = req.notice(&code, |w| {
                    FieldError::new(
                        format!("{ROWS}[{i}].{}", InvoiceRow::F.uktzed.name()),
                        format!("Товари / послуги, рядок {}: {w}", i + 1),
                    )
                }) {
                    out.push((i, Missing::Ambiguous(Box::new(n))));
                }
            }
            Requirement::Required(_) | Requirement::None => {}
        }
    }
    Ok(out)
}

/// The warnings for rows whose code of УКТ ЗЕД does not tell whether a tax invoice names their
/// units ([`Missing::Ambiguous`]; the text is the core's, `Requirement::warning`). Rows without
/// codes are among the details that [`crate::invoices::documents::rows::missing_requisites`]
/// reports.
pub fn ambiguity_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    Ok(missing(ctx, doc)?
        .into_iter()
        .filter_map(|(_, m)| match m {
            Missing::Ambiguous(n) => Some(*n),
            Missing::Codes(_) => None,
        })
        .collect())
}

/// Warns about rows whose unit codes are not VIN codes or IMEI but were confirmed by the
/// accountant: they go into the tax invoice as they are.
pub fn confirmed_non_standard(doc: &Document) -> Result<Vec<engine::notice::Notice>> {
    let mut out = Vec::new();
    let f = InvoiceRow::F;
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        if row.read(f.unit_codes_confirmed)? != Some(true) {
            continue;
        }
        let codes = codes_of(row)?;
        let odd: Vec<&str> = codes.non_standard().map(|n| n.as_str()).collect();
        if !odd.is_empty() {
            out.push(engine::notice::Notice::on(
                crate::rules::VatNotice::UnitCodesConfirmedNonStandard,
                FieldError::new(
                    format!("{ROWS}[{i}].{}", f.unit_codes.name()),
                    format!(
                        "Товари / послуги, рядок {}: коди {} не мають формату VIN-коду (17 знаків) чи IMEI (15 цифр з контрольною цифрою) — підтверджено бухгалтером; у податковій накладній вони підуть як є",
                        i + 1,
                        odd.join(", ")
                    ),
                ),
            ));
        }
    }
    Ok(out)
}

/// The message for a row without the codes of its units.
pub fn missing_text(row: usize, kind: UnitCodeKind) -> String {
    format!(
        "Товари / послуги, рядок {}: не зазначено {} (пп. «е» п. 201.1 ПКУ). Зазначте їх у рядку або в рядку реалізації, з якої складено документ. Без них податкова накладна не відповідає ПКУ; чи відмовить ЄРПН у реєстрації, Порядок № 1307 поки не встановлює",
        row + 1,
        each_unit(kind)
    )
}

/// Whether the rows show the column «VIN / IMEI» (`unitCodesShown` of the header): true if a row
/// has goods that the list names or whose code does not tell, or a row has codes already.
pub fn shown(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    for row in doc.rows(ROWS) {
        if !codes_of(row)?.is_empty() {
            return Ok(true);
        }
    }
    let list = list_of(ctx, doc)?;
    if list.is_empty() {
        return Ok(false);
    }
    for row in doc.rows(ROWS) {
        if !matches!(requirement_of(ctx, &list, row)?.0, Requirement::None) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_follow_the_description_in_column_2() {
        let codes = UnitCodes::parse("490154203237518, 352099001761481").unwrap();
        assert_eq!(
            describe(" Смартфон Альфа ", &codes, None),
            "Смартфон Альфа; IMEI: 490154203237518, 352099001761481"
        );
        let vin = UnitCodes::parse("WVWZZZ1KZ6W612305").unwrap();
        assert_eq!(
            describe("Легковий автомобіль", &vin, None),
            "Легковий автомобіль; VIN-код: WVWZZZ1KZ6W612305"
        );
        assert_eq!(describe("Цукор", &UnitCodes::EMPTY, None), "Цукор");
        // Only non-standard codes: the kind the goods need.
        let old = UnitCodes::parse("XTA2106012345").unwrap();
        assert_eq!(
            describe("Автомобіль 1990 року", &old, Some(UnitCodeKind::Vin)),
            "Автомобіль 1990 року; VIN-код: XTA2106012345"
        );
    }
}
