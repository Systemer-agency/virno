//! `norms.*` — the legal norms and their versions with validity dates. It lists the norms with
//! their state on a date, the versions of both layers and the version in force on a date; writes
//! and withdraws the accountant's versions and runs «прийняти вбудовану», with a trial that names
//! the closed months a change touches ([`closed_months`]); compares two editions of a list; and
//! gives the monthly series.

mod closed_months;
mod effective_get;
mod list;
mod series_get;
mod series_import;
mod versions_accept_builtin;
mod versions_diff;
mod versions_list;
mod versions_set;
mod versions_withdraw;

pub use closed_months::{ClosedMonthsOfOrg, NormWriteResult};
pub use effective_get::{NormDateState, NormEffective, NormsEffectiveGet, NormsEffectiveGetInput};
pub use list::{NormListItem, NormReader, NormsList, NormsListInput};
pub use series_get::{NormsSeriesGet, NormsSeriesInput};
pub use series_import::{NormsImportSeriesInput, NormsSeriesImport};
pub use versions_accept_builtin::{NormsVersionsAcceptBuiltin, NormsVersionsAcceptBuiltinInput};
pub use versions_diff::{NormListDiff, NormRowChange, NormsVersionsDiff, NormsVersionsDiffInput};
pub use versions_list::{NormsVersionsList, NormsVersionsListInput};
pub use versions_set::{NormsVersionsSet, NormsVersionsSetInput};
pub use versions_withdraw::{NormsVersionsWithdraw, NormsVersionsWithdrawInput};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(NormsVersionsList)
        .usecase(NormsVersionsSet)
        .usecase(NormsVersionsWithdraw)
        .usecase(NormsVersionsAcceptBuiltin)
        .usecase(NormsVersionsDiff)
        .usecase(NormsList)
        .usecase(NormsEffectiveGet)
        .usecase(NormsSeriesGet)
        .usecase(NormsSeriesImport);
}
