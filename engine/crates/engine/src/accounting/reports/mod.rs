//! The base reports of the accounting core: the GL reports (trial balance, account card and
//! analysis, chess sheet, journals), the journal-orders and the registers of Наказ 356, the general
//! ledger and the accounting policy order. They are built on the report framework of
//! [`crate::report`].

mod base;
mod by_analytics;
pub mod columns;
pub mod cost_objects;
pub mod journal;
mod ledger;
pub mod params;
pub mod policy_order;
pub mod registers356;

pub use base::{
    AccountAnalysis, AccountAnalysisParams, AccountCard, AccountCardParams, ChessSheet,
    ChessSheetParams, DetailParams, DocumentMovements, DocumentMovementsParams, EntriesJournal,
    EntriesJournalParams, SubcontoAnalysis, SubcontoAnalysisParams, SubcontoCard,
    SubcontoCardParams, TrialBalance, TrialBalanceParams,
};
pub use journal::{
    AccLevel, BalanceMode, Inflow, JournalSpec, RowAxis, SideCols, SubcontoPos, build_journal,
};
pub use ledger::{
    CorrLevel, GeneralLedger, GeneralLedgerParams, JournalOrder, JournalOrderParams, JournalRows,
    JournalSide, Register356, Register356Params, RegisterRows,
};
pub use params::PeriodParams;
pub use policy_order::{
    AccountingPolicyOrder, PolicyOrder, PolicyOrderParams, PolicyOrderRow,
    policy_order as build_policy_order,
};
pub use registers356::{FORMS_356, Form356, form_356, journal_of};

// The report framework, named `super::…` by the files of this folder.
use crate::report::{
    Column, Drill, Report, ReportResult, ReportRow, RowStyle, month_label, params_object,
    period_subtitle, put_balance, split_net, std_params,
};

/// Builds a report row at the level `level` from the cells of a typed row (`#[derive(ReportRow)]`);
/// a blank value gives a blank cell.
fn typed_row<R: crate::typed::ReportRowValues>(level: u32, row: &R) -> ReportRow {
    ReportRow {
        cells: row.cells(),
        ..ReportRow::new(level)
    }
}

/// Registers the base reports of the accounting core: the GL reports and the registers of the
/// journal-order form. The engine registers them before the platform's generic reports.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    // The general ledger reports are restricted and granted by the brick `gl_reports`; a document's
    // movements open only through a drill-down.
    app.report(TrialBalance).restricted();
    app.report(AccountCard).restricted();
    app.report(AccountAnalysis).restricted();
    app.report(SubcontoAnalysis).restricted();
    app.report(SubcontoCard).restricted();
    app.report(ChessSheet).restricted();
    app.report(EntriesJournal).restricted();
    // The reports by cost object (R).
    app.report(cost_objects::WipByCostObject).restricted();
    app.report(cost_objects::TurnoversByCostObject).restricted();
    // «Результат проведення» opens from a document: the right to read that document, not a
    // permission of the report
    app.report(DocumentMovements)
        .drill_access(crate::usecase::Access::document(
            crate::platform::access::DocAction::Read,
            crate::usecase::Target::Id("params.id"),
        ));
    app.report(JournalOrder).restricted();
    app.report(Register356).restricted();
    app.report(GeneralLedger).restricted();
    // The order on the accounting policy (the edition in force on a date).
    app.report(AccountingPolicyOrder);
}
