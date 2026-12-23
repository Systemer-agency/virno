//! «Виписка банку» (`cash.bank_statement`): the movements of a bank account by day, with the purpose
//! of each payment.

use engine::cash::HolderKind;
use engine::prelude::*;

use super::book::{BankStatementParams, Book, BookOf, run_book};
use engine::typed::FieldSet;

/// Виписка банку з рухом коштів.
pub struct BankStatementReport;

impl Report for BankStatementReport {
    fn meta(&self) -> ReportMeta {
        // Chronological like the cash book.
        ReportMeta::of("cash.bank_statement", "Виписка банку")
            .params(BankStatementParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        run_book(
            ctx,
            &BookOf::bank(params)?,
            &Book {
                title: "Виписка банку",
                kind: HolderKind::Bank,
            },
        )
    }
}
