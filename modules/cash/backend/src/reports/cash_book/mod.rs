//! «Касова книга» (`cash.book`): the movements of a cash desk by day (Положення НБУ № 148, п. 39
//! розд. IV), printed as «Вкладний аркуш касової книги» (КО-4, [`print::cash_book_sheet`]).

pub mod print {
    pub mod cash_book_sheet;
}

use engine::cash::HolderKind;
use engine::prelude::*;

use super::book::{Book, BookOf, CashBookParams, run_book};
use engine::typed::FieldSet;

/// Касова книга.
pub struct CashBook;

impl Report for CashBook {
    fn meta(&self) -> ReportMeta {
        // Chronological with the balance after each document: rows are not sorted.
        ReportMeta::of("cash.book", "Касова книга")
            .params(CashBookParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        run_book(
            ctx,
            &BookOf::cash(params)?,
            &Book {
                title: "Касова книга",
                kind: HolderKind::Cash,
            },
        )
    }
}
