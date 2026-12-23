//! `referenceData.apply {sets?}` — applies the store's sets that are newer than those in the
//! current database, merging them into the catalogs and the reference table under the database
//! writer, with one journal entry «Оновлено довідкові дані: …». A version never goes down, and the
//! accountant's cards are not touched. A set that the database receives for the first time also
//! fills what its seeders left empty without it (the tax payees: `Seed::reading`).

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::reference::ApplyReport;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct ReferenceDataApplyInput {
        sets: {"list_of": ["required", "string", {"max_length": 100}]},
    }
}

pub struct ReferenceDataApply;

impl Command for ReferenceDataApply {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "referenceData.apply";
    /// The database administrator.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_BASES);
    const DESCRIPTION: &'static str = "Застосувати довідкові дані";
    const DETAILS: &'static str = "Застосовує до поточної бази набори зі сховища, новіші за базу (або лише sets): довідники доповнюються й оновлюються за кодом, картки бухгалтера лишаються без змін, таблиці замінюються. Коли рахунки Казначейства з'являються в базі вперше, порожні реквізити отримувачів у картках податків заповнюються. Одна операція журналу змін.";
    const LABELS: &'static [(&'static str, &'static str)] = &[("sets", "Набори")];
    type Input = ReferenceDataApplyInput;
    type Output = ApplyReport;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<ApplyReport>()
    }

    fn respond(
        &self,
        done: &ApplyReport,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(done)?)
    }

    fn execute(
        &self,
        input: ReferenceDataApplyInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<ApplyReport> {
        let report = crate::platform::reference::apply::apply_pending(ctx, input.sets.as_deref())?;
        ctx.app().seed_from_new_sets(ctx, &report)?;
        ctx.set_op_title(if report.sets.is_empty() {
            "Довідкові дані: нічого застосовувати".to_string()
        } else {
            "Застосовано довідкові дані".to_string()
        });
        Ok(report)
    }
}
