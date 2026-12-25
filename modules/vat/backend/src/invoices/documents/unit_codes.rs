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
//! * A row the list names states codes of its kind only, for every unit: one VIN code of a vehicle,
//!   one or several IMEI of a phone, joined with «/» (a count other than that of the item card is a
//!   warning, [`imei_warnings`]); a row of other goods states none ([`check`], an error of posting). A row without them is a warning, not an error
//!   ([`missing`]): a tax invoice on a prepayment does not know its units yet — the adjustment on
//!   the day of the shipment names them ([`super::generator`], `advance_units`) —, and whether ЄРПН
//!   refuses it the Порядок does not say yet.
//! * A tax invoice of the daily totals (п. 201.4 ПКУ, type 11) names every unit too, and its units
//!   are known on its date — the day is over: without the codes it is an error of posting
//!   ([`daily_without_codes`]). The Z-report it is drawn up from states them (`mod-retail`).
//! * **The place in the form** (until the order of the Ministry of Finance that changes the form
//!   and the Порядок № 1307 and the XSD of the ДПС with its own column — none on 22.12.2026,
//!   (unverified) on every new redaction of z0137-16): the codes follow the description in графа 2
//!   «Опис (номенклатура) товарів/послуг» — пп. «е» п. 201.1 is the requisite of the description —
//!   in the XML and on the printed copy alike ([`describe`]).
//! * The date: a tax invoice on its date; an adjustment on the date of the tax invoice it adjusts
//!   (its rows are those of the invoice, п. 192.1 ПКУ «в порядку, встановленому для податкових
//!   накладних»).

use engine::notice::EngineVatNotice;
use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};
use engine::vat::unit_codes::{
    ImeiFinding, Requirement, UnitCodeGoodsRow, count_error, each_unit, imei_findings, imei_rule,
    joined_vin, other_kind, repeated_imei, requirement_in,
};
use kernel::NetAmount;
use kernel::values::unit_codes::{UnitCodeKind, UnitCodes};

use crate::invoices::documents::rows::{InvoiceQty, InvoiceRow, InvoiceTables, ROWS};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;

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

/// The list in force on `date`: empty before its first version.
pub fn list_on(ctx: &dyn engine::BoundedReads, date: Date) -> Result<Vec<UnitCodeGoodsRow>> {
    // Reads the norm-list by its typed key (a bounded read; `goods_on` of the core reads the same
    // one).
    Ok(
        match engine::norms::keys::VAT_UNIT_CODE_GOODS.version(ctx, date)? {
            Some((rows, _)) => rows,
            None => Vec::new(),
        },
    )
}

/// The list in force for the rows of `doc` ([`list_date`]).
pub fn list_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<UnitCodeGoodsRow>> {
    list_on(ctx, list_date(ctx, doc)?)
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
/// «Смартфон Альфа; IMEI: 490154203237518, 352099001761481»; the several IMEI of one phone with «/»
/// between them.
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

/// Whether a row of `doc` with the base `amount` brings units into the supply: every row of a tax
/// invoice; of an adjustment, a row of an increase and the new rows («+») of a change of the
/// nomenclature. The other rows repeat units of the tax invoice, so nothing is asked about the count
/// of their IMEI.
fn adds_units(doc: &Document, amount: Amount) -> Result<bool> {
    use crate::invoices::documents::{TAX_ADJUSTMENT, tax_adjustment::TaxAdjustmentHeader};
    use crate::model::codes::AdjustmentKind;
    if doc.doc_type != TAX_ADJUSTMENT {
        return Ok(true);
    }
    Ok(match doc.header.read(TaxAdjustmentHeader::F.kind)? {
        Some(AdjustmentKind::Increase) => true,
        Some(AdjustmentKind::Nomenclature) => !amount.is_negative(),
        Some(AdjustmentKind::Decrease | AdjustmentKind::NoChange) | None => false,
    })
}

/// Reports the errors in the unit codes of the rows of `doc`, a tax invoice or an adjustment read
/// as a draft: a code of a kind other than the goods need, fewer units with codes than a whole
/// quantity (but some), several VIN codes of one vehicle, fewer IMEI than the card says once the
/// norm asks for all of them (`engine::vat::unit_codes::ImeiRule`), one IMEI in two rows, codes on
/// goods the list does not name. More units than the quantity are allowed. Nothing is checked before
/// the list ([`list_of`]) is in force (01.01.2027). The rows of a consolidated tax invoice by tax
/// invoices have no goods, so the caller does not check them.
pub fn check<'a>(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    rows: impl Iterator<Item = &'a <InvoiceRow as FieldSet>::Draft>,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let date = list_date(ctx, doc)?;
    let list = list_on(ctx, date)?;
    if list.is_empty() {
        return Ok(());
    }
    let imei = imei_rule(ctx, date)?;
    // The rows that name the IMEI of whole units: those that bring the units in, and those that take
    // them out (a change of the nomenclature repeats a row of the invoice).
    let mut phones: [Vec<(usize, &UnitCodes)>; 2] = Default::default();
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
        match requirement_in(&list, &code) {
            Requirement::Required(kind) => {
                if let Some(wrong) = codes.not_of(kind).next() {
                    errors.push(goods.row_error(
                        i,
                        f.unit_codes,
                        format!(
                            "товар з кодом УКТ ЗЕД {code} потребує {} (пп. «е» п. 201.1 ПКУ), а «{wrong}» — {}",
                            kind.label(),
                            other_kind(kind).label()
                        ),
                    ));
                    continue;
                }
                if non_standard_unconfirmed(row, codes, i, errors) {
                    continue;
                }
                if let Some(text) = joined_vin(kind, codes) {
                    errors.push(goods.row_error(i, f.unit_codes, text));
                    continue;
                }
                // saturate: a blank amount in a row is zero, as the form shows it
                let adds = adds_units(doc, row.amount.map_or(Amount::ZERO, NetAmount::amount))?;
                if kind == UnitCodeKind::Imei
                    && adds
                    && let Some(item) = row.item
                    && let Some(card) = ctx.catalog_item_opt(&item.id())?
                {
                    for finding in imei_findings(imei, &card, codes)? {
                        if let ImeiFinding::Error(text) = finding {
                            errors.push(goods.row_error(i, f.unit_codes, text));
                        }
                    }
                }
                // A row without a quantity or a share of a supply (a fractional quantity) has no
                // units to count.
                let Some(row_qty) = row.qty else {
                    continue;
                };
                let qty = row_qty.value();
                if qty.is_sign_positive() && !qty.is_zero() && qty.fract().is_zero() {
                    // Every unit has its codes, so there must not be fewer units with codes than
                    // whole units. A tax invoice for a part of a supply (the rest after an advance)
                    // may name the units of the whole supply; the rule of integrity compares them
                    // with the sale.
                    let named = InvoiceQty::of_qty(codes.units());
                    if named < row_qty {
                        errors.push(goods.row_error(
                            i,
                            f.unit_codes,
                            count_error(kind, Qty::new(qty), codes, "у податковій накладній зазначається"),
                        ));
                    }
                    if kind == UnitCodeKind::Imei && named == row_qty {
                        phones[usize::from(adds)].push((i, codes));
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
    // A consolidated tax invoice covers several supplies: a phone returned and sold again to the
    // same buyer is in two of its rows.
    if doc.header.blank_at(TaxInvoiceHeader::F.consolidated) {
        for rows in phones {
            for (i, text) in repeated_imei(rows) {
                errors.push(goods.row_error(i, f.unit_codes, text));
            }
        }
    }
    Ok(())
}

/// The warnings on the rows `rows` (`(the number of the row, the row)`) that have fewer or more IMEI
/// of one phone than its item card says: `(the number, the notice, the text)`.
fn imei_warnings_of<'a>(
    ctx: &dyn engine::BoundedReads,
    date: Date,
    rows: impl Iterator<Item = (usize, &'a Row)>,
) -> Result<Vec<(usize, EngineVatNotice, String)>> {
    let mut out = Vec::new();
    let list = list_on(ctx, date)?;
    if list.is_empty() {
        return Ok(out);
    }
    let rule = imei_rule(ctx, date)?;
    for (n, row) in rows {
        let codes = codes_of(row)?;
        if codes.is_empty()
            || requirement_of(ctx, &list, row)?.0.required() != Some(UnitCodeKind::Imei)
        {
            continue;
        }
        // A row without an item has no card to compare with.
        let Some(item) = row.read(InvoiceRow::F.item)? else {
            continue;
        };
        let Some(card) = ctx.catalog_item_opt(&item.id())? else {
            continue;
        };
        for finding in imei_findings(rule, &card, &codes)? {
            if let ImeiFinding::Warning(notice, text) = finding {
                out.push((n, notice, format!("Товари / послуги, рядок {n}: {text}")));
            }
        }
    }
    Ok(out)
}

/// The warnings of a tax invoice or an adjustment on the count of the IMEI of its phones
/// (`engine.imei_fewer_than_expected`, `engine.imei_more_than_expected`), for the rows that bring
/// units into the supply ([`adds_units`]). The law does not say how many IMEI of a phone a tax
/// invoice needs, so the document is posted and submitted with them.
pub fn imei_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    use crate::invoices::documents::rows::row_amount;
    let mut rows = Vec::new();
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        if adds_units(doc, row_amount(row)?)? {
            rows.push((i + 1, row));
        }
    }
    Ok(
        imei_warnings_of(ctx, list_date(ctx, doc)?, rows.into_iter())?
            .into_iter()
            .map(|(n, notice, text)| {
                engine::notice::Notice::on(
                    notice,
                    FieldError::new(
                        format!("{ROWS}[{}].{}", n - 1, InvoiceRow::F.unit_codes.name()),
                        text,
                    ),
                )
            })
            .collect(),
    )
}

/// [`imei_warnings`] of a tax invoice as its adjustments leave it: a phone returned or an IMEI added
/// by an adjustment without a change of the sums is not warned about any more.
pub fn imei_warnings_now(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    use crate::invoices::documents::tax_adjustment::groups;
    // The usual invoice has nothing to say, and its adjustments are then not read.
    if imei_warnings(ctx, invoice)?.is_empty() {
        return Ok(Vec::new());
    }
    let (lines, _) = groups::current_lines(ctx, invoice, None)?;
    let rows = lines.iter().enumerate().map(|(i, r)| (i + 1, r));
    Ok(imei_warnings_of(ctx, invoice.date, rows)?
        .into_iter()
        .map(|(_, notice, text)| engine::notice::Notice::new(notice, text))
        .collect())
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

/// The rows of a tax invoice or an adjustment that need the codes of their units and have none,
/// or whose code does not tell: `(index, what)`. The row of the tax invoice a change of the
/// nomenclature takes out («−», code 104) is as the invoice has it — without codes when it has none.
pub fn missing(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<(usize, Missing)>> {
    use crate::invoices::documents::{TAX_ADJUSTMENT, rows::row_amount, tax_adjustment};
    let list = list_of(ctx, doc)?;
    let mut out = Vec::new();
    if list.is_empty() {
        return Ok(out);
    }
    let nomenclature = doc.doc_type == TAX_ADJUSTMENT && tax_adjustment::is_nomenclature(doc)?;
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        if nomenclature && row_amount(row)?.is_negative() {
            continue;
        }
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

/// The rows of a tax invoice of the daily totals (type 11) whose goods need the codes of
/// their units and have fewer of them than whole units: `(index, the kind, the number of codes)`.
/// Empty for any other tax invoice and before the list is in force.
pub fn daily_without_codes(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<(usize, UnitCodeKind, usize)>> {
    use crate::invoices::documents::rows::row_qty;
    let mut out = Vec::new();
    if doc.doc_type != crate::invoices::documents::TAX_INVOICE
        || doc.header.read(TaxInvoiceHeader::F.reason_type)?
            != Some(crate::model::reasons::ReasonType::DailyTotals)
    {
        return Ok(out);
    }
    let list = list_of(ctx, doc)?;
    if list.is_empty() {
        return Ok(out);
    }
    for (i, row) in doc.rows(ROWS).iter().enumerate() {
        let Requirement::Required(kind) = requirement_of(ctx, &list, row)?.0 else {
            continue;
        };
        let codes = codes_of(row)?;
        if codes.is_empty() || InvoiceQty::of_qty(codes.units()) < row_qty(row)? {
            out.push((i, kind, codes.len()));
        }
    }
    Ok(out)
}

/// The errors of posting of a tax invoice of the daily totals without the codes of its units
/// ([`daily_without_codes`]; fewer codes than units, but some, is the error of [`check`]).
pub fn check_daily(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    for (i, kind, codes) in daily_without_codes(ctx, doc)? {
        if codes == 0 {
            errors.push(InvoiceTables::F.goods.row_error(
                i,
                InvoiceRow::F.unit_codes,
                format!(
                    "не зазначено {} (пп. «е» п. 201.1 ПКУ, з 01.01.2027) — податкова накладна за щоденними підсумками без них не проводиться. Впишіть коди проданих одиниць у «VIN / IMEI» рядка Z-звіту й сформуйте ПН ще раз або впишіть їх у цьому рядку. Окремої графи для кодів у формі ПН станом на 22.12.2026 немає, і ДПС порядку їх подання не роз'яснила: програма зазначає їх в описі товару (графа 2)",
                    each_unit(kind)
                ),
            ));
        }
    }
    Ok(())
}

/// Whether an adjustment only names the units of its tax invoice: a change of the nomenclature
/// (code 104) that changes no sum and states codes in its new rows.
pub fn names_units(doc: &Document) -> Result<bool> {
    use crate::invoices::documents::{TAX_ADJUSTMENT, rows::row_amount, tax_adjustment};
    if doc.doc_type != TAX_ADJUSTMENT
        || !tax_adjustment::is_nomenclature(doc)?
        || !tax_adjustment::is_no_change(doc)?
    {
        return Ok(false);
    }
    for row in doc.rows(ROWS) {
        if row_amount(row)?.is_positive() && !codes_of(row)?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The notice of an adjustment that names the units an advance paid for ([`names_units`]): the
/// answer of an expert, not of the ДПС.
pub fn unconfirmed_adjustment(doc: &Document) -> Result<Option<engine::notice::Notice>> {
    if !names_units(doc)? {
        return Ok(None);
    }
    Ok(Some(engine::notice::Notice::on(
        crate::rules::VatNotice::UnitCodesAdjustmentUnconfirmed,
        FieldError::new(
            ROWS,
            "Розрахунок коригування дописує VIN-код чи IMEI до податкової накладної на аванс без зміни сум (код причини 104), його реєструє продавець. Цей порядок ДПС ще не підтвердила: станом на 22.12.2026 роз'яснень немає, а форма ПН і Порядок № 1307 окремої графи для кодів не мають — коди зазначено в описі товару (графа 2 ПН, графа 3 РК). Перед реєстрацією перевірте, чи не з'явилися нова форма або роз'яснення",
        ),
    )))
}

/// The message for a row without the codes of its units.
pub fn missing_text(row: usize, kind: UnitCodeKind) -> String {
    format!(
        "Товари / послуги, рядок {}: не зазначено {} (пп. «е» п. 201.1 ПКУ). Зазначте їх у рядку або в рядку реалізації, з якої складено документ; до ПН на аванс їх на дату відвантаження дописує розрахунок коригування («Сформувати ПН»). Без них податкова накладна не відповідає ПКУ; чи відмовить ЄРПН у реєстрації, Порядок № 1307 поки не встановлює",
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
        let two = UnitCodes::parse("350000000000014/350000000000022, 350000000000030").unwrap();
        assert_eq!(
            describe("Смартфон Альфа", &two, None),
            "Смартфон Альфа; IMEI: 350000000000014/350000000000022, 350000000000030"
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
