//! `referenceData.*` — the installation's reference data packs and their sets in the database: the
//! list with the database and store versions, what applying them would change, and applying them to
//! the current database. Uploading a file and applying it to every database belong to the server
//! (`server.referenceData.*`).

mod apply;
mod diff;
mod list;

pub use apply::{ReferenceDataApply, ReferenceDataApplyInput};
pub use diff::{ReferenceDataDiff, ReferenceDataDiffInput};
pub use list::{PackView, ReferenceDataList, ReferenceDataListInput, ReferenceDataView, SetView};

use crate::app::CoreBuilder;

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(ReferenceDataList)
        .usecase(ReferenceDataDiff)
        .usecase(ReferenceDataApply);
}
