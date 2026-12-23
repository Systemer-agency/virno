//! The cash order number of a Z-report, for the form command
//! `retail.salesReport.reserveCashOrderNumber` and the Z-report import: the next number in the
//! continuous numbering of the organization's cash orders. It comes from the core numbering service
//! `engine::cash::reserve_order_number`, which draws on the same sequence as the cash order
//! documents of mod-cash (Положення НБУ № 148, п. 39 розд. IV: every receipt of the cash desk is
//! recorded in the cash book under its order number). Net cash proceeds get a receipt order (ПКО),
//! and cash refunds exceeding the cash sales get an expense order (ВКО). A number already given is
//! kept.

use engine::cash::OrderKind;
use engine::prelude::*;
use engine::typed::TypedRow;

use super::CASH_ORDER_FIELD;
use super::lines::Payments;

/// Reserves the number of the cash order of a Z-report (when it has none and the cash moved).
pub fn reserve_cash_order(ctx: &mut WriteCtx<'_>, doc: &mut Document) -> Result<()> {
    // Keeps a number already given (by the accountant or an earlier save).
    if let Some(number) = doc.header.read(CASH_ORDER_FIELD)?
        && !number.trim().is_empty()
    {
        return Ok(());
    }
    let net = Payments::of(doc)?.net_cash();
    if net.is_zero() {
        return Ok(());
    }
    let kind = if net.is_positive() {
        OrderKind::Receipt
    } else {
        OrderKind::Expense
    };
    let Some(number) = engine::cash::reserve_order_number(ctx, &doc.org, kind, doc.date)? else {
        return Err(Error::business(
            "Нумерація касових ордерів недоступна: модуль «Банк і каса» не підключено",
        ));
    };
    doc.header.write(CASH_ORDER_FIELD, number);
    Ok(())
}

/// Writes the kind of the Z-report's cash order next to its number (cash order numbering is keyed
/// by organization, year, kind and number): a receipt order for net cash proceeds, an expense order
/// when the cash refunds exceed the cash sales (Положення НБУ № 148, п. 25, 26 розд. III). Without
/// a number there is no kind.
pub fn write_kind(doc: &mut Document) -> Result<()> {
    // saturate: without a number of the cash order there is no kind
    let number = doc.header.read(CASH_ORDER_FIELD)?.unwrap_or_default();
    if number.trim().is_empty() {
        doc.header.unset(super::CASH_ORDER_KIND_FIELD);
        return Ok(());
    }
    let kind = if Payments::of(doc)?.net_cash().is_negative() {
        OrderKind::Expense
    } else {
        OrderKind::Receipt
    };
    doc.header
        .write(super::CASH_ORDER_KIND_FIELD, kind.code().to_string());
    Ok(())
}

/// Whether the application numbers the cash orders (the documents of the cash orders are
/// registered).
pub fn numbering_available(ctx: &ReadCtx<'_>) -> bool {
    OrderKind::Receipt.doc_type(ctx).is_some()
}
