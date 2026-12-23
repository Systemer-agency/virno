//! Cash order numbers (ПКО / ВКО) shared by every module: a numbering service of the core «Гроші».
//!
//! Under Положення НБУ № 148 (п. 39 розд. IV, форма КО-4), every receipt and expense of a cash desk
//! is recorded in the cash book under the number of its cash order, so the numbering of receipt
//! orders must be continuous regardless of which document brought the cash in. Other modules (the
//! Z-report of a shop prints a «Прибутковий касовий ордер» for the day's cash proceeds) take the
//! number from the same sequence as the cash order documents: the engine's numbering of these
//! document types per organization and year. The module that owns the cash order documents names
//! them once, as a contribution to the extension point [`CashOrderSeries`] (`Optional`); without
//! them there is no sequence and [`reserve_order_number`] returns `None`.
//!
//! A module that writes a `cash` movement on a cash desk without its own cash order:
//! 1. reserves the number once, when the document is first saved or imported, with
//!    [`reserve_order_number`] (or the cash module's RPC `cash.orderNumber.reserve`);
//! 2. stores it in the header field [`ORDER_NUMBER_FIELD`] (`cashOrderNumber`).
//!
//! The cash book and its print form show that number in the «Номер документа» column
//! ([`book_number`]); without it they show the document number.

use kernel::{Date, Id};

use crate::ctx::WriteCtx;
use crate::document::Document;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::platform::app::{Optional, Point};

/// Header field of a document of another module with the number of its cash order.
pub const ORDER_NUMBER_FIELD: &str = "cashOrderNumber";

/// The header field of another module's document that holds the kind of its cash order
/// ([`OrderKind::code`]). The module writes it with the number ([`ORDER_NUMBER_FIELD`]), and the
/// number is unique within an organization, a year and a kind, enforced by the key
/// `pri_core_documents__ix_k_cash_order` (uniqueness in the primary tables).
pub const ORDER_KIND_FIELD: &str = "cashOrderKind";

/// Kind of a cash order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum OrderKind {
    /// Прибутковий касовий ордер (КО-1).
    #[value(code = "RECEIPT", label = "Прибутковий касовий ордер")]
    Receipt,
    /// Видатковий касовий ордер (КО-2).
    #[value(code = "EXPENSE", label = "Видатковий касовий ордер")]
    Expense,
}

/// The document types whose numbering the cash orders share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderSeries {
    pub receipt: &'static str,
    pub expense: &'static str,
}

/// The extension point of the cash order series (`Optional`): the module that owns the cash order
/// documents contributes their types (`m.contribute::<CashOrderSeries>( OrderSeries { receipt:
/// CASH_RECEIPT.code, expense: CASH_EXPENSE.code })`). Without it the «cash orders» concept is
/// absent; a second series is D08.
pub struct CashOrderSeries;

// surface: the point CashOrderSeries — the extension point of the cash order series (`Optional`)
impl Point for CashOrderSeries {
    type Item = OrderSeries;
    type Arity = Optional;
    const NAME: &'static str = "cash_order_series";
}

impl OrderKind {
    /// The document type whose numbering this kind shares, if the application has cash order
    /// documents.
    pub fn doc_type(self, ctx: &crate::ctx::ReadCtx<'_>) -> Option<String> {
        let series = ctx.port::<CashOrderSeries>()?;
        match self {
            OrderKind::Receipt => Some(series.receipt.to_string()),
            OrderKind::Expense => Some(series.expense.to_string()),
        }
    }
}

/// Reserves an organization's next cash order number for the year of `date`, from the same sequence
/// that the engine uses to number cash order documents (`ПКО-000017`). Every call takes a new
/// number, so call it once per document and keep the result in [`ORDER_NUMBER_FIELD`]. `None` if
/// the application has no cash order documents.
pub fn reserve_order_number(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    kind: OrderKind,
    date: Date,
) -> Result<Option<String>> {
    let Some(doc_type) = kind.doc_type(ctx) else {
        return Ok(None);
    };
    ctx.next_document_number(org, &doc_type, date).map(Some)
}

/// [`reserve_order_number`] that fails without the documents of the cash orders.
pub fn require_order_number(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    kind: OrderKind,
    date: Date,
) -> Result<String> {
    reserve_order_number(ctx, org, kind, date)?.ok_or_else(|| {
        Error::business(
            "Касові ордери не ведуться: модуль «Банк і каса» не підключено, наскрізної нумерації касових ордерів немає",
        )
    })
}

/// Number shown in the cash book for a document: the number of its cash order when another
/// module stored one, otherwise the document number.
pub fn book_number(doc: &Document) -> Result<String> {
    let order = doc
        .header
        .text_of(ORDER_NUMBER_FIELD, "Номер касового ордера")?;
    let order = order.trim();
    Ok(if order.is_empty() {
        doc.number.clone()
    } else {
        order.to_string()
    })
}
