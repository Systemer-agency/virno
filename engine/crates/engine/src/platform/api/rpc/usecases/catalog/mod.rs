//! `catalog.*` — catalog items.

mod get;
mod list;
mod mark_deleted;
mod new;
mod save;
mod version_diff;
mod version_get;
mod version_list;
mod version_restore;

pub use get::{CatalogGet, CatalogGetInput};
pub use list::{CatalogList, CatalogListInput, CatalogListOutput};
pub use mark_deleted::{CatalogMarkDeleted, CatalogMarkDeletedInput};
pub use new::{CatalogNew, CatalogNewInput, CatalogNewOutput, NewItem};
pub use save::CatalogSave;
pub use version_diff::{CatalogDiffInput, CatalogVersionDiff};
pub use version_get::{CatalogVersionGet, CatalogVersionInput};
pub use version_list::{CatalogIdInput, CatalogVersionList};
pub use version_restore::{CatalogRestoreVersionInput, CatalogVersionRestore};

use crate::app::CoreBuilder;

/// Param labels of the catalog methods.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("type", "Тип довідника"),
    ("choice", "Параметри вибору"),
    ("choiceAll", "Показати всі"),
    ("dataIn", "Відбір за реквізитами"),
    ("orderBy", "Сортування"),
    ("ascending", "За зростанням"),
    ("subtype", "Вид аналітики"),
];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(CatalogList)
        .usecase(CatalogGet)
        .usecase(CatalogSave)
        .usecase(CatalogMarkDeleted)
        .usecase(CatalogNew)
        .usecase(CatalogVersionList)
        .usecase(CatalogVersionGet)
        .usecase(CatalogVersionDiff)
        .usecase(CatalogVersionRestore);
}
