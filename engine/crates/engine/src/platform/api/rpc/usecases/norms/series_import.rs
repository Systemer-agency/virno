//! `norms.series.import {code, csv, status?, legalRef?, confirmClosedMonths?}` — imports a monthly series from CSV
//! «місяць;значення»; nothing is written when any line is wrong. A series that touches closed
//! months needs `confirmClosedMonths` ([`super::closed_months`]).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::ledger::norms::{BasisKind, SeriesImport};
use crate::usecase::Command;

/// The statuses a series is imported with: an enacted act or a draft (a clarification is no
/// source of a series of values).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum ImportStatus {
    #[value(code = BasisKind::Enacted.code())]
    Enacted,
    #[value(code = BasisKind::Proposed.code())]
    Proposed,
}

impl ImportStatus {
    fn kind(self) -> BasisKind {
        match self {
            ImportStatus::Enacted => BasisKind::Enacted,
            ImportStatus::Proposed => BasisKind::Proposed,
        }
    }
}

crate::input! {
    #[derive(Debug)]
    pub struct NormsImportSeriesInput {
        code: ["trim", "required", "string"],
        csv: ["required", "string"],
        status: {"one_of": ImportStatus},
        legalRef: ["trim", "string"],
        confirmClosedMonths: [{"default": false}, "boolean"],
    }
}

pub struct NormsSeriesImport;

impl Command for NormsSeriesImport {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "norms.series.import";
    /// The accounting setup; a series that touches closed months needs
    /// `special:norm_closed_period` too and the confirmation ([`super::closed_months`]).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::SETUP);
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Ряд норми з CSV — для інтеграцій; на екрані «Налаштування → Норми законодавства» версії вводять по одній",
    );
    const DESCRIPTION: &'static str = "Імпорт ряду норми з CSV";
    const DETAILS: &'static str = "Ряд, що зачіпає закриті місяці, потребує права «Версія норми в закритому періоді» і confirmClosedMonths.";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("code", "Код норми"), ("csv", "Файл CSV")];
    type Input = NormsImportSeriesInput;
    type Output = SeriesImport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: NormsImportSeriesInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<SeriesImport> {
        // saturate: an optional parameter: a series of an enacted act unless told otherwise
        let status = input.status.map_or(BasisKind::Enacted, |s| s.get().kind());
        // saturate: an optional parameter: a series without a legal reference has an empty one
        let legal_ref = input.legal_ref.unwrap_or_default();
        let mode = super::closed_months::WriteMode {
            trial: false,
            confirm: input.confirm_closed_months,
        };
        let (_, imported) =
            super::closed_months::write_checked(ctx, &input.code, Self::NAME, mode, |c| {
                c.import_norm_series(&input.code, &input.csv, status, &legal_ref)
            })?;
        Ok(imported)
    }
}
