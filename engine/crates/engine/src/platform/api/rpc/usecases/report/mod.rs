//! `report.*` — reports: `report.run` and the saved report variants `report.variant.*` (shared by
//! all users of the database, [`crate::platform::report::variants`]).

mod run;
mod variant_get;
mod variant_import;
mod variant_list;
mod variant_list_versions;
mod variant_mark_deleted;
mod variant_save;
mod variant_set_default;

pub use run::{ReportRun, ReportRunInput};
pub use variant_get::{RbVariantGetInput, ReportVariantGet};
pub use variant_import::{RbVariantImportInput, ReportVariantImport};
pub use variant_list::{RbVariantListInput, ReportVariantList};
pub use variant_list_versions::{RbVariantHistoryInput, ReportVariantListVersions};
pub use variant_mark_deleted::{RbVariantMarkDeletedInput, ReportVariantMarkDeleted};
pub use variant_save::{RbVariantSaveInput, ReportVariantSave};
pub use variant_set_default::{RbVariantSetDefaultInput, ReportVariantSetDefault};

use crate::app::CoreBuilder;

/// Labels of the input fields of `report.variant.*`.
pub(crate) const VARIANT_LABELS: &[(&str, &str)] = &[
    ("search", "Пошук"),
    ("spec", "Налаштування звіту"),
    ("report", "Звіт"),
    ("kind", "Вид варіанта"),
    ("name", "Назва"),
    ("description", "Опис"),
    ("folder", "Тека"),
    ("section", "Розділ"),
    ("template", "Шаблон"),
    ("version", "Версія"),
    ("mark", "Позначка на вилучення"),
    ("variant", "Варіант"),
    ("includeDeleted", "Показати вилучені"),
    ("items", "Варіанти"),
    ("params", "Параметри звіту"),
    ("withInterval", "З періодом"),
];

/// The report of a saved variant (`Target::Via` of `report.variant.get`, `listVersions`,
/// `markDeleted`); `None` if there is no such variant (the handler answers 1004).
pub(crate) fn variant_report(
    ctx: &crate::ctx::ReadCtx<'_>,
    id: &str,
) -> crate::error::Result<Option<crate::usecase::ObjectRef>> {
    let Ok(id) = kernel::Id::parse(id) else {
        return Ok(None);
    };
    Ok(crate::platform::report::variants::get_opt(ctx, &id)?
        .map(|v| crate::usecase::ObjectRef::Report(v.report)))
}

/// A shared variant belongs to its report, so the caller needs `RUN` of `report`. Methods that
/// write a variant have the special permission `report_variants` (`crate::access::REPORT_VARIANTS`)
/// as their access, so the use case checks the report itself, the way the dispatcher would.
pub(crate) fn may_run(
    ctx: &crate::ctx::WriteCtx<'_>,
    method: &str,
    report: &str,
) -> crate::error::Result<()> {
    crate::platform::api::access::check::check_static(
        ctx.app(),
        ctx.access(),
        method,
        &crate::usecase::Access::report(crate::usecase::Target::Param("report")),
        &serde_json::json!({ "report": report }),
        &ctx.actor().user_id,
    )
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(ReportRun);
}

/// Registers `report.variant.*`. In `rpc.discover` they follow `reportBuilder.*` (the order of
/// the methods is part of the contract).
pub(crate) fn register_variants(app: &mut CoreBuilder<'_>) {
    app.usecase(ReportVariantList)
        .usecase(ReportVariantGet)
        .usecase(ReportVariantSave)
        .usecase(ReportVariantMarkDeleted)
        .usecase(ReportVariantSetDefault)
        .usecase(ReportVariantListVersions)
        .usecase(ReportVariantImport);
}
