//! Trade reports, one per file (a report with a print form is a folder with `print/`):
//! `trade.settlements` (with aging), `trade.reconciliation_act`, `trade.sales_gross_profit`,
//! `trade.customs_declarations`, `trade.fx_settlement_terms` (limit terms for settlements on
//! exports and imports of goods), `trade.min_base` (sales below the purchase price, п. 188.1 ПКУ),
//! `trade.stat_9zez` (Держстат form № 9-ЗЕЗ «Звіт про експорт-імпорт послуг»),
//! `trade.unpaid_invoices` (customer invoices without payment).

pub mod customs_declarations;
pub mod fx_settlement_terms;
pub mod reconciliation_act;
pub mod sales_gross_profit;
pub mod settlements;
pub mod stat_9zez;
pub mod trade_min_base;
pub mod unpaid_invoices;

pub use customs_declarations::{CUSTOMS_DECLARATIONS, CustomsDeclarationsReport};
pub use fx_settlement_terms::{FX_SETTLEMENT_TERMS, FxSettlementTermsReport};
pub use reconciliation_act::ReconciliationAct;
pub use sales_gross_profit::GrossProfitReport;
pub use settlements::{SETTLEMENTS, SettlementsReport};
pub use stat_9zez::{STAT_9ZEZ, Stat9ZezReport};
pub use trade_min_base::{MIN_BASE_REPORT, MinBaseReport};
pub use unpaid_invoices::{UNPAID_INVOICES, UnpaidInvoicesReport};

use engine::ModuleBuilder;
use engine::app::{ItemRef, Menu};

/// Code of the reconciliation act (drill target of the settlements report).
pub const RECONCILIATION_ACT: &str = "trade.reconciliation_act";

/// Registers the reports in the order of the menu.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(SettlementsReport);
    m.report(ReconciliationAct);
    m.report(GrossProfitReport);
    m.report(CustomsDeclarationsReport);
    m.report(FxSettlementTermsReport);
    m.report(UnpaidInvoicesReport);
    m.report(MinBaseReport);
    for p in trade_min_base::placements() {
        m.menu(Menu::place(ItemRef::report(MIN_BASE_REPORT), p));
    }
    m.report(Stat9ZezReport);
    for p in stat_9zez::placements() {
        m.menu(Menu::place(ItemRef::report(STAT_9ZEZ), p));
    }
    // Registers the XML of № 9-ЗЕЗ (S0500913), built from the rows of the same report.
    stat_9zez::xml::register(m);
}
