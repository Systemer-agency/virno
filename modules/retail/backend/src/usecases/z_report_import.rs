//! `retail.zReport.import {org, store, json, post?}` imports Z-reports exported by a PRRO service
//! (the format is close to the export of Checkbox; the API fields are unverified). Every report
//! becomes a «Звіт про роздрібні продажі». Goods are found by `sku` (the code of the item), then by
//! name; a report with unrecognized goods of an itemised store is saved as a draft «на розгляд».
//! Import is idempotent by (`prroFiscalNumber`, `zFiscalNumber`).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::typed::Ref;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::import::{ImportResult, ZReportsImported, import_z_reports};

/// The name of the method (also the method of the processor «Імпорт Z-звітів ПРРО»).
pub const IMPORT_Z_REPORTS: &str = "retail.zReport.import";

engine::input! {
    #[derive(Debug)]
    pub struct ImportZReportsInput {
        org: ["required", "uuid"],
        store: ["required", "uuid"],
        json: ["required", "string"],
        post: [{"default": true}, "boolean"],
    }
}

pub struct ZReportImport;

impl Command for ZReportImport {
    const NAME: &'static str = IMPORT_Z_REPORTS;
    /// The method of the processor «Імпорт Z-звітів ПРРО»: it writes and posts the reports, so
    /// `RUN`.
    const ACCESS: Access = Access::processor("retail.import", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Імпорт Z-звітів ПРРО (JSON-масив звітів) у документи «Звіт про роздрібні продажі»";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("store", "Магазин"),
        ("json", "Дані Z-звітів (JSON)"),
        ("post", "Провести розпізнані звіти"),
    ];
    /// No such store or organization (1004); a report dated in a locked period (1002). A report
    /// that cannot be posted stays a draft «на розгляд» and is listed in `created[].problems`.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::PeriodLocked];
    type Input = ImportZReportsInput;
    /// It saves and posts the reports.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The receipt: the documents created and skipped, the problems of each.
    type Output = ZReportsImported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ImportResult>()
    }

    fn execute(
        &self,
        input: ImportZReportsInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<ZReportsImported> {
        import_z_reports(
            ctx,
            &input.org,
            &Ref::new(*input.store),
            &input.json,
            input.post,
        )
    }

    /// The imported documents as stored in the database.
    fn respond(&self, done: &ZReportsImported, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(done.result(ctx)?)?)
    }
}
