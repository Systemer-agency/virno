//! `report.keyBalance.list` returns «Ключові залишки» головної. It reads the books by the rule of
//! the balance sheet (`crate::accounting::key_balances`), so it belongs to the accounting layer;
//! the other `report.*` methods belong to the platform
//! (`crate::platform::api::rpc::usecases::report`).

mod key_balance_list;

pub use key_balance_list::{ReportKeyBalanceList, ReportKeyBalanceListInput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.artifact(ReportKeyBalanceList);
}
