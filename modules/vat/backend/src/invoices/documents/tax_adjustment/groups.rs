//! Groups of correction of an adjustment calculation (п. 23 Порядку заповнення ПН, наказ Мінфіну
//! від 31.12.2015 № 1307; added by наказ № 763 від 17.09.2018, amended by наказ № 131 від
//! 01.03.2021):
//!
//! > «показники рядка податкової накладної, що коригується, зазначаються із знаком «-» окремо в
//! > кожній графі; додається(ються) новий(і) рядок(ки) з виправленими показниками (за потреби),
//! > якому(им) присвоюється новий черговий порядковий номер, що не зазначався в податковій
//! > накладній; рядку … із знаком «-», та новому(им) рядку(ам) … присвоюється однаковий порядковий
//! > номер групи коригування … та наводиться однакова причина коригування».
//!
//! A row of the `vat.tax_adjustment` document keeps the **change** (`qty`, `price`, `amount`,
//! `vat`, by which the liabilities change; totals, postings and the open amount of the invoice rest
//! on it). Its group is derived from the **current state** of the tax invoice: the rows of the
//! invoice (numbered from 1) after the groups of the earlier adjustments of the same invoice, so a
//! later adjustment corrects the new row that an earlier one added. The group is
//! * the row being corrected, with a «−» (`qtyBefore`, `priceBefore`, `amountBefore`, `vatBefore`,
//!   number `invoiceLine`);
//! * the new row with the corrected indicators (`newLine`, `qtyAfter`, `priceAfter`, `amountAfter`,
//!   `vatAfter`), absent when nothing is left (a return of the whole row, a refund of the whole
//!   advance).
//!
//! Example: the tax invoice has buckwheat, 2 000 kg × 40,00 = 80 000,00 / 16 000,00; the price
//! becomes 38,00, code 101: row 1 has гр. 9 −40,00, гр. 10 2 000, −80 000,00 / −16 000,00; new row
//! 2 has гр. 9 38,00, гр. 10 2 000, 76 000,00 / 15 200,00; the total is −4 000,00 / −800,00.
//!
//! A row that cannot correct the current row it names (no such row, a decrease larger than the row
//! holds, a change of the quantity at another price) becomes a new row in an increase (a new
//! nomenclature, a supply at another price) or the signed change in a decrease («difference» row,
//! with a warning).

use engine::prelude::*;
use engine::typed::{FieldId, FieldName, TypedRow};
use kernel::{GrossAmount, NetAmount};

use super::model::TaxAdjustmentHeader;
use crate::invoices::documents::TAX_ADJUSTMENT;
use crate::invoices::documents::rows::{
    self as doc_rows, AdjustmentRow, InvoicePrice, InvoiceQty, InvoiceRow, QTY_MAX_SCALE, ROWS,
    TaxInvoiceLine, row_qty,
};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::model::codes::{AdjustmentKind, RowReason};
use engine::typed::LineRef;

/// The fields of a row of goods (a current row of the invoice, the change of an adjustment).
const R: <InvoiceRow as engine::typed::FieldSet>::Ids = InvoiceRow::F;
/// The fields of a row of an adjustment.
const A: <AdjustmentRow as engine::typed::FieldSet>::Ids = AdjustmentRow::F;

/// Number of a current row of a tax invoice (графа 1 розділу Б).
pub const LINE: &str = "line";

/// Fields of a row of the adjustment that describe its group (read-only, recomputed on save).
pub const GROUP_FIELDS: [FieldName; 9] = [
    A.qty_before.erased(),
    A.price_before.erased(),
    A.amount_before.erased(),
    A.vat_before.erased(),
    A.new_line.erased(),
    A.qty_after.erased(),
    A.price_after.erased(),
    A.amount_after.erased(),
    A.vat_after.erased(),
];

/// Descriptive fields a row of the invoice passes to its new row.
const DESCRIPTIVE: [FieldName; 6] = [
    R.item.erased(),
    R.description.erased(),
    R.uktzed.erased(),
    R.unit.erased(),
    R.vat_rate.erased(),
    R.benefit_code.erased(),
];

/// The goods of a new row of a change of the nomenclature (104).
const NOMENCLATURE: [FieldName; 4] = [
    R.item.erased(),
    R.description.erased(),
    R.uktzed.erased(),
    R.unit.erased(),
];

/// The unit codes of a group's new row: those of the invoice row `before`, minus the codes of the
/// adjustment row `row` if it takes units out, plus them if it adds units. For a change of the
/// price they stay as they are.
fn codes_after(
    before: &Row,
    row: &Row,
    change: std::cmp::Ordering,
) -> Result<kernel::values::unit_codes::UnitCodes> {
    use crate::invoices::documents::unit_codes::codes_of;
    use kernel::values::unit_codes::UnitCodes;
    let (was, adjusted) = (codes_of(before)?, codes_of(row)?);
    Ok(match change {
        // A unit named by one of its codes leaves with all of them.
        std::cmp::Ordering::Less => was.without(&adjusted),
        std::cmp::Ordering::Greater => {
            UnitCodes::distinct(was.iter().chain(adjusted.iter()).cloned())
        }
        std::cmp::Ordering::Equal => was,
    })
}

/// The group of correction of one row of an adjustment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Group {
    /// The current row of the invoice being corrected (shown with «−»), with its number in
    /// [`LINE`].
    pub before: Option<Row>,
    /// The new row with the corrected indicators, with its new number in [`LINE`].
    pub after: Option<Row>,
}

impl Group {
    /// Neither row: the adjustment row is shown as the signed change («difference» row).
    pub fn is_difference(&self) -> bool {
        self.before.is_none() && self.after.is_none()
    }
}

/// The reason code (графа 2.1) of a row, without failing if it has none: the row's own code,
/// otherwise the one by the reason of the header (see
/// [`crate::invoices::regforms::j1201216::row_reason`]).
fn code_of(
    row: &Row,
    header_reason: Option<crate::model::codes::AdjustmentReason>,
) -> Result<Option<RowReason>> {
    use crate::model::codes::AdjustmentReason;
    // A row without its code under «Інша причина» (or without a reason) has none: the check names
    // it; a damaged code is the error of its field.
    if row.read(A.reason_code)?.is_none()
        && matches!(header_reason, Some(AdjustmentReason::Other) | None)
    {
        return Ok(None);
    }
    crate::invoices::regforms::j1201216::row_reason(row, header_reason).map(Some)
}

/// The price of a row (графа 7), zero when blank.
fn row_price(row: &Row) -> Result<InvoicePrice> {
    // saturate: a blank of a row of a tax invoice is zero, as the form shows it (an advance has no quantity or price: Порядок № 1307 п. 16, графи 5–7)
    Ok(row.read(R.price)?.unwrap_or(InvoicePrice::ZERO))
}

pub use crate::invoices::documents::rows::{row_amount, row_vat};

/// The price of a row without VAT: its `price`, else the price that gives its volume
/// ([`InvoicePrice::fit`]).
pub(crate) fn price_of(row: &Row) -> Result<InvoicePrice> {
    let price = row_price(row)?;
    if price.is_positive() {
        return Ok(price);
    }
    // Without a quantity there is no price of a unit.
    match InvoicePrice::fit(row_amount(row)?, row_qty(row)?.value(), None) {
        Some(p) => Ok(p),
        None => Ok(InvoicePrice::ZERO),
    }
}

/// Whether a row of an adjustment changes the value of the invoice row and keeps its quantity
/// (графи 9–10 «коригування вартості»: the price with the sign, the quantity). Such is a change of
/// the price (101), or a change of a consolidated tax invoice without a quantity. Any other row
/// changes the quantity at the price of the row (графи 7–8). The rows of a consolidated tax invoice
/// of п. 198.5 / 199.1 ПКУ by the invoices ([`by_invoices`]) have neither: their adjustment repeats
/// the row as the invoice has it, with the volume and the VAT only.
pub fn value_change(code: Option<RowReason>, change: &Row) -> Result<bool> {
    Ok(match code {
        Some(RowReason::Price) => true,
        // These codes are for adjustments of the consolidated tax invoices (the directory of the
        // conventional codes of ДПС, Порядок № 1307 п. 23): 201 is п. 198.5, 202 is п. 199.1, 203
        // is абз. 11 п. 201.4 ПКУ.
        Some(
            RowReason::Consolidated1985 | RowReason::Consolidated1991 | RowReason::Consolidated2014,
        ) => row_qty(change)?.is_zero(),
        Some(
            RowReason::Qty
            | RowReason::Return
            | RowReason::Nomenclature
            | RowReason::FreeSupply
            | RowReason::Error,
        )
        | None => false,
    })
}

/// Whether `invoice` is a consolidated tax invoice of п. 198.5 / 199.1 ПКУ by the invoices (Порядок
/// № 1307 п. 11, 16: графа 2 holds the dates and numbers of the invoices, графа 4 «грн», and графи
/// 3.1–3.3, 5–9 are blank; not type 13). Its adjustment fills the rows the same way: the invoice
/// row with «−» and the new row with the volume and the VAT, without quantity, price or codes («РК
/// повинен відтворювати структуру того рядка, який коригується»).
pub fn by_invoices(invoice: &Document) -> Result<bool> {
    let h = TaxInvoiceHeader::F;
    Ok(crate::model::reasons::by_invoices(
        invoice.header.read(h.consolidated)?,
        invoice.header.read(h.reason_type)?,
    ))
}

fn put_decimal(row: &mut Row, field: FieldId<InvoiceQty, impl Sized>, value: Decimal) {
    doc_rows::set(row, field, InvoiceQty::of(value));
}

/// Applies the rows of one adjustment to the current rows of its invoice: every row gets its
/// group, the corrected rows leave `lines`, the new rows join them with numbers after `last`.
pub fn expand(lines: &mut Vec<Row>, last: &mut i64, adjustment: &Document) -> Result<Vec<Group>> {
    let h = TaxAdjustmentHeader::F;
    let kind = adjustment.header.read(h.kind)?;
    let no_change = kind == Some(AdjustmentKind::NoChange);
    // A row that names no row of the invoice is a new row in an increase (a new nomenclature, a
    // supply at another price) and in a change of the nomenclature (the goods shipped against an
    // advance, code 104; the rows hold their own signs).
    let adds_rows = matches!(
        kind,
        Some(AdjustmentKind::Increase | AdjustmentKind::Nomenclature)
    );
    let sign = if adds_rows {
        Decimal::ONE
    } else {
        -Decimal::ONE
    };
    let header_reason = adjustment.header.read(h.reason)?;
    let mut out = Vec::new();
    for row in adjustment.rows(ROWS) {
        let code = code_of(row, header_reason)?;
        let number = row
            .read(A.invoice_line)?
            // saturate: a row that names no line of the invoice is a new row (the comment below)
            .map_or(0, |l| l.as_i64());
        // A row that cannot correct a current row of the invoice: an increase adds a new row (a new
        // nomenclature, a supply at another price), a decrease is the difference row.
        let lone = |lines: &mut Vec<Row>, last: &mut i64| -> Group {
            if !adds_rows {
                return Group::default();
            }
            *last += 1;
            let mut after = row.clone();
            for f in GROUP_FIELDS {
                after.remove(f.as_ref());
            }
            after.unset(A.invoice_line);
            after.unset(A.reason_code);
            after.put(LINE, *last);
            lines.push(after.clone());
            Group {
                before: None,
                after: Some(after),
            }
        };
        let mut found = None;
        for (i, l) in lines.iter().enumerate() {
            if l.get_i64(LINE)? == number {
                found = Some(i);
                break;
            }
        }
        let Some(pos) = found else {
            out.push(lone(lines, last));
            continue;
        };
        // п. 192.1 абз. 6 ПКУ, п. 23 Порядку № 1307: the correction of an error without a change of
        // the compensation gives the row with «−» and the new row with the corrected goods (the
        // code, the unit, the description) and the same quantity, price and amounts.
        if no_change {
            let before = lines.remove(pos);
            *last += 1;
            let mut a = before.clone();
            for f in NOMENCLATURE {
                if !row.is_blank(f.as_ref()) {
                    doc_rows::copy_field(row, &mut a, f);
                }
            }
            a.put(LINE, *last);
            lines.push(a.clone());
            out.push(Group {
                before: Some(before),
                after: Some(a),
            });
            continue;
        }
        let before = lines[pos].clone();
        let amount_b = row_amount(&before)?;
        let vat_b = row_vat(&before)?;
        let amount_a = amount_b + row_amount(row)?.mul_dec(sign);
        let vat_a = vat_b + row_vat(row)?.mul_dec(sign);
        let qty_b = row_qty(&before)?.value();
        let price_b = price_of(&before)?;
        let value = value_change(code, row)?;
        let (qty_a, price_a) = if value {
            // зміна ціни (вартості): the quantity stays; the new price is the price of the row less (plus)
            // its change when it gives the new volume — the price the parties agreed on (0,125 кг × 200,03
            // = 25,00), — else the new volume per unit (25,00 / 0,125 = 200,00)
            let change = row_price(row)?;
            let agreed = (price_b.is_positive() && change.is_positive())
                .then(|| InvoicePrice::of(price_b.value() + change.value() * sign))
                .filter(|p| p.is_positive());
            let price = match InvoicePrice::fit(amount_a, qty_b, agreed) {
                Some(p) => p,
                None => InvoicePrice::ZERO,
            };
            (qty_b, price)
        } else {
            // A change of the quantity or a return: the price stays, and the quantity changes.
            let q = row_qty(row)?.value();
            let qty = if q > Decimal::ZERO && qty_b > Decimal::ZERO {
                qty_b + q * sign
            } else if qty_b > Decimal::ZERO && price_b.is_positive() {
                (amount_a.decimal() / price_b.value())
                    .round_dp_with_strategy(QTY_MAX_SCALE, kernel::ROUNDING)
                    .normalize()
            } else {
                Decimal::ZERO
            };
            (qty, price_b)
        };
        // The corrected row must still be a row: quantity × price = volume (a change of the
        // quantity at a price other than the row's is not a correction of that row).
        let consistent = if qty_a.is_zero() {
            // If nothing is left of the quantity, nothing may be left of the volume.
            qty_b.is_zero() || amount_a.is_zero()
        } else {
            value || !price_a.is_positive() || price_a.gives(amount_a, qty_a)
        };
        if amount_a.is_negative() || vat_a.is_negative() || qty_a < Decimal::ZERO || !consistent {
            // The change is larger than what the row holds, or does not fit it.
            out.push(lone(lines, last));
            continue;
        }
        lines.remove(pos);
        let after = if amount_a.is_zero() && vat_a.is_zero() {
            None
        } else {
            *last += 1;
            let mut a = Row::new();
            for f in DESCRIPTIVE {
                doc_rows::copy_field(&before, &mut a, f);
            }
            // зміна номенклатури (104): the new row describes the new goods
            if code == Some(RowReason::Nomenclature) {
                for f in NOMENCLATURE {
                    if !row.is_blank(f.as_ref()) {
                        doc_rows::copy_field(row, &mut a, f);
                    }
                }
            }
            if qty_a > Decimal::ZERO {
                put_decimal(&mut a, R.qty, qty_a);
            }
            if price_a.is_positive() {
                doc_rows::set(&mut a, R.price, price_a);
            }
            doc_rows::set(&mut a, R.amount, NetAmount::from_amount(amount_a));
            doc_rows::set(&mut a, R.vat, vat_a);
            doc_rows::set(&mut a, R.total, GrossAmount::from_amount(amount_a + vat_a));
            // The VIN codes or IMEI of the new row (пп. «е» п. 201.1 ПКУ) are the codes of the
            // invoice row, without the units that the adjustment takes out (fewer units) or with
            // those it adds (more units). For a change of the price they stay the same.
            let after_codes = codes_after(&before, row, qty_a.cmp(&qty_b))?;
            if !after_codes.is_empty() {
                doc_rows::set(&mut a, R.unit_codes, after_codes);
                if before.read(R.unit_codes_confirmed)? == Some(true)
                    || row.read(R.unit_codes_confirmed)? == Some(true)
                {
                    doc_rows::set(&mut a, R.unit_codes_confirmed, true);
                }
            }
            a.put(LINE, *last);
            lines.push(a.clone());
            Some(a)
        };
        out.push(Group {
            before: Some(before),
            after,
        });
    }
    Ok(out)
}

/// The numbers of the groups of correction (графа 2.2) of the rows of an adjustment, one per row.
/// Each row is its own group, except a new row of a change of the nomenclature (code 104): it joins
/// the group of the invoice row with «−» above it, as п. 23 Порядку № 1307 says: «рядку із знаком
/// «-», та новому (им) рядку(ам) … присвоюється однаковий порядковий номер групи». For example, an
/// advance at 20 % with «−» and medicines at 7 % form one group.
pub fn numbers(kind: Option<AdjustmentKind>, groups: &[Group]) -> Vec<u32> {
    let mut out = Vec::with_capacity(groups.len());
    let mut last = 0u32;
    for g in groups {
        let joins = kind == Some(AdjustmentKind::Nomenclature)
            && g.before.is_none()
            && g.after.is_some()
            && last > 0;
        if !joins {
            last += 1;
        }
        out.push(last);
    }
    out
}

/// The ordering key of the adjustments of one invoice: by date, then by the sequence of the
/// timeline (a new document comes after the others of its day).
fn order_key(doc: &Document) -> (chrono::NaiveDate, i64) {
    (doc.date, if doc.seq > 0 { doc.seq } else { i64::MAX })
}

/// The current rows of a tax invoice before `upto` (after all its adjustments if `None`): the rows
/// of the invoice numbered from 1 (`line`), after the groups of its other non-deleted adjustments
/// dated earlier (of the same date: those earlier in the timeline). Returns the rows and the last
/// number used (removed rows keep their numbers, so a new row never reuses one).
pub fn current_lines(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
    upto: Option<&Document>,
) -> Result<(Vec<Row>, i64)> {
    // The rows of the invoice are lines 1, 2, …; `last` is the last number used.
    let mut last = 0i64;
    let mut lines: Vec<Row> = invoice
        .rows(ROWS)
        .iter()
        .map(|r| {
            last += 1;
            let mut l = r.clone();
            l.put(LINE, last);
            l
        })
        .collect();
    // A row of a consolidated invoice by the invoices has no quantity and price.
    if by_invoices(invoice)? {
        for l in lines.iter_mut() {
            l.unset(R.qty);
            l.unset(R.price);
        }
    }
    // Finds the adjustments of the invoice, posted or not, through the index of the links.
    let mut others = ctx.documents_referring(
        &invoice.id,
        TAX_ADJUSTMENT,
        TaxAdjustmentHeader::F.tax_invoice.name(),
    )?;
    others.retain(|d| d.org == invoice.org);
    if let Some(doc) = upto {
        let key = order_key(doc);
        others.retain(|d| d.id != doc.id && order_key(d) < key);
    }
    others.sort_by_key(order_key);
    for adj in &others {
        expand(&mut lines, &mut last, adj)?;
    }
    Ok((lines, last))
}

/// The groups of the rows of an adjustment (one per row, in order) against the current rows of its
/// invoice. If there is no invoice, every row is a difference row.
pub fn groups_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Group>> {
    // The tax invoice of the program or of the previous program.
    let Some(invoice) = super::adjusted_document(ctx, doc)? else {
        return Ok(vec![Group::default(); doc.rows(ROWS).len()]);
    };
    let (mut lines, mut last) = current_lines(ctx, &invoice, Some(doc))?;
    expand(&mut lines, &mut last, doc)
}

/// A row of an adjustment that changes the quantity of a row of the tax invoice at a price other
/// than the price of that row ([`price_mismatches`]).
#[derive(Debug, Clone, PartialEq)]
pub struct PriceMismatch {
    /// The index of the row of the adjustment.
    pub index: usize,
    /// Its price.
    pub price: InvoicePrice,
    /// The row of the tax invoice it names and its price.
    pub line: LineRef<TaxInvoiceLine>,
    pub line_price: InvoicePrice,
}

/// The rows of a decrease that lower the quantity of a current row of its tax invoice at another
/// price. A change of the quantity or a return corrects the invoice row with «−» and the new row of
/// the same price (Порядок № 1307 п. 23; графи 7–8 РК are the quantity and the price). An increase
/// at another price is a new row. Not checked: a change of the value (101, a consolidated invoice),
/// a correction without a change of the amount, a row without a price and a row that names no
/// current row of the invoice.
pub fn price_mismatches(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<PriceMismatch>> {
    let h = TaxAdjustmentHeader::F;
    // An increase at another price is a new row of the invoice, not a change of a row. An
    // adjustment made by the generator follows the change of the compensation that its source
    // document made (п. 192.1 ПКУ): a return at a price other than the sale price is shown by the
    // warning of its group ([`warnings`]) until the generator splits it into a change of the
    // quantity at the price of the invoice and a change of the price.
    if doc.header.read(h.kind)? != Some(crate::model::codes::AdjustmentKind::Decrease)
        || !doc.header.blank_at(h.source_document)
    {
        return Ok(Vec::new());
    }
    let Some(invoice) = (match doc.header.read(h.tax_invoice)? {
        Some(id) => ctx.document_opt(&id.id())?,
        None => None,
    }) else {
        return Ok(Vec::new());
    };
    let (lines, _) = current_lines(ctx, &invoice, Some(doc))?;
    let header_reason = doc.header.read(h.reason)?;
    let mut out = Vec::new();
    for (index, row) in doc.rows(ROWS).iter().enumerate() {
        // A change of the quantity or a return (102, 103); a row without a code is checked by the
        // form, the other codes change the value or the nomenclature.
        if !matches!(
            code_of(row, header_reason)?,
            Some(RowReason::Qty | RowReason::Return)
        ) {
            continue;
        }
        let price = row_price(row)?;
        let Some(line) = row.read(A.invoice_line)? else {
            continue;
        };
        if !price.is_positive() {
            continue;
        }
        let mut before = None;
        for l in &lines {
            if l.get_i64(LINE)? == line.as_i64() {
                before = Some(l);
                break;
            }
        }
        let Some(before) = before else {
            continue;
        };
        let line_price = price_of(before)?;
        if line_price.is_positive() && line_price != price {
            out.push(PriceMismatch {
                index,
                price,
                line,
                line_price,
            });
        }
    }
    Ok(out)
}

/// Stores the groups in the rows of the adjustment (the read-only fields of [`GROUP_FIELDS`]):
/// the form shows the row being corrected and the new row.
pub fn store(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let groups = groups_of(ctx, doc)?;
    for (row, g) in doc.rows_mut(ROWS).iter_mut().zip(groups) {
        for f in GROUP_FIELDS {
            row.remove(f.as_ref());
        }
        if let Some(b) = &g.before {
            let qty = row_qty(b)?;
            if qty.is_positive() {
                put_decimal(row, A.qty_before, qty.value());
            }
            let price = price_of(b)?;
            if price.is_positive() {
                doc_rows::set(row, A.price_before, price);
            }
            doc_rows::set(row, A.amount_before, row_amount(b)?);
            doc_rows::set(row, A.vat_before, row_vat(b)?);
        }
        if let Some(a) = &g.after {
            doc_rows::set(row, A.new_line, a.get_i64(LINE)?);
            let qty = row_qty(a)?;
            if qty.is_positive() {
                put_decimal(row, A.qty_after, qty.value());
            }
            let price = row_price(a)?;
            if price.is_positive() {
                doc_rows::set(row, A.price_after, price);
            }
            doc_rows::set(row, A.amount_after, row_amount(a)?);
            doc_rows::set(row, A.vat_after, row_vat(a)?);
        }
    }
    Ok(())
}

/// Warns about the rows of a decrease whose change cannot be shown by п. 23 against the current row
/// of the invoice they name (the invoice has no such row, the decrease is larger than the row
/// holds, the quantity changes at another price). Such a row is printed as the signed change.
pub fn warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<engine::notice::Notice>> {
    if doc
        .header
        .read(TaxAdjustmentHeader::F.tax_invoice)?
        .is_none()
    {
        return Ok(Vec::new());
    }
    let groups = groups_of(ctx, doc)?;
    let mut out = Vec::new();
    for (i, (row, g)) in doc.rows(ROWS).iter().zip(groups).enumerate() {
        if g.is_difference() && row_amount(row)?.is_positive() {
            out.push(engine::notice::Notice::on(
                crate::rules::VatNotice::AdjustmentRowAsDifference,
                FieldError::new(
                format!("{ROWS}[{i}].{}", A.invoice_line.name()),
                format!(
                    "Товари / послуги, рядок {}: зменшення не вдається показати рядком ПН зі знаком «−» і новим рядком (п. 23 Порядку № 1307) — у податковій накладній з урахуванням попередніх розрахунків коригування немає рядка № {}, зменшення більше за його обсяг або кількість змінюється за іншою ціною; рядок буде показано однією різницею. Перевірте «№ рядка ПН, що коригується», кількість і ціну",
                    i + 1,
                    // saturate: a row that names no line of the invoice shows line 0
                    row.read(A.invoice_line)?.map_or(0, |l| l.as_i64())
                ),
            )));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(v: Value) -> Row {
        v.as_object().cloned().unwrap()
    }

    fn adjustment(kind: &str, reason: &str, rows: Vec<Value>) -> Document {
        let mut doc = Document::new(
            TAX_ADJUSTMENT,
            Id::new(),
            chrono::NaiveDate::from_ymd_opt(2026, 8, 20).unwrap(),
        );
        doc.header.put("kind", kind);
        doc.header.put("reason", reason);
        *doc.rows_mut(ROWS) = rows.into_iter().map(row).collect();
        doc
    }

    fn line(n: i64, qty: &str, price: &str, amount: &str, vat: &str) -> Row {
        row(
            json!({"line": n, "description": "Гречка", "uktzed": "1008100000", "vatRate": "20",
            "qty": qty, "price": price, "amount": amount, "vat": vat}),
        )
    }

    #[test]
    fn price_decrease_gives_the_minus_row_and_a_new_row() {
        // ПН: 2 000 кг × 40,00 = 80 000,00 / 16 000,00; ціна → 38,00: зменшення 2 000 × 2,00 =
        // 4 000,00 / 800,00
        let mut lines = vec![line(1, "2000", "40", "80000", "16000")];
        let mut last = 1;
        let rk = adjustment(
            "DECREASE",
            "PRICE",
            vec![
                json!({"invoiceLine": 1, "qty": "2000", "price": "2", "amount": "4000", "vat": "800"}),
            ],
        );
        let groups = expand(&mut lines, &mut last, &rk).unwrap();
        let b = groups[0].before.as_ref().unwrap();
        assert_eq!(b.get_i64(LINE).unwrap(), 1);
        let a = groups[0].after.as_ref().unwrap();
        // 76 000,00 / 2 000 = 38,00; 16 000 − 800 = 15 200,00
        assert_eq!(a.get_i64(LINE).unwrap(), 2);
        assert_eq!(row_price(a).unwrap(), InvoicePrice::of(Decimal::from(38)));
        assert_eq!(row_qty(a).unwrap().value(), Decimal::from(2000));
        assert_eq!(row_amount(a).unwrap(), Amount::from_int(76000));
        assert_eq!(row_vat(a).unwrap(), Amount::from_int(15200));
        // The next adjustment corrects row 2: return of 500 кг at 38,00 = 19 000,00 / 3 800,00.
        let rk2 = adjustment(
            "DECREASE",
            "RETURN",
            vec![
                json!({"invoiceLine": 2, "qty": "500", "price": "38", "amount": "19000", "vat": "3800"}),
            ],
        );
        let groups = expand(&mut lines, &mut last, &rk2).unwrap();
        assert_eq!(groups[0].before.as_ref().unwrap().get_i64(LINE).unwrap(), 2);
        let a = groups[0].after.as_ref().unwrap();
        // 2 000 − 500 = 1 500 кг × 38,00 = 57 000,00 / 11 400,00, row 3
        assert_eq!(a.get_i64(LINE).unwrap(), 3);
        assert_eq!(row_qty(a).unwrap().value(), Decimal::from(1500));
        assert_eq!(row_amount(a).unwrap(), Amount::from_int(57000));
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn return_of_the_whole_row_has_no_new_row() {
        let mut lines = vec![line(1, "10", "100", "1000", "200")];
        let mut last = 1;
        let rk = adjustment(
            "DECREASE",
            "RETURN",
            vec![
                json!({"invoiceLine": 1, "qty": "10", "price": "100", "amount": "1000", "vat": "200"}),
            ],
        );
        let groups = expand(&mut lines, &mut last, &rk).unwrap();
        assert!(groups[0].before.is_some());
        assert!(groups[0].after.is_none());
        assert!(lines.is_empty());
        // A decrease of a row that is gone is a difference row.
        let groups = expand(&mut lines, &mut last, &rk).unwrap();
        assert!(groups[0].is_difference());
    }

    #[test]
    fn increase_by_a_new_nomenclature_is_a_new_row() {
        let mut lines = vec![line(1, "10", "100", "1000", "200")];
        let mut last = 1;
        let rk = adjustment(
            "INCREASE",
            "QTY",
            vec![json!({"invoiceLine": 5, "description": "Доставка", "amount": "50", "vat": "10"})],
        );
        let groups = expand(&mut lines, &mut last, &rk).unwrap();
        assert!(groups[0].before.is_none());
        assert_eq!(groups[0].after.as_ref().unwrap().get_i64(LINE).unwrap(), 2);
    }
}
