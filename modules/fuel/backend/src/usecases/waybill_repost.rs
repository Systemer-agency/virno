//! `fuel.waybill.repost {org, from, vehicle?}` — reposts the posted waybills from a date (of one
//! vehicle or all) whose fuel on departure, refuelling or norm changed because of a waybill entered
//! back-dated or a back-dated norm order. Waybills go by date and moment, so each one sees the
//! chain already corrected.

use crate::documents::waybill::Waybill;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::{DryRun, ErrorCode};

use crate::documents::waybill::repost::{self, RecalcSummary, Reposted};

engine::input! {
    #[derive(Debug)]
    pub struct RecalcWaybillsInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        vehicle: "uuid",
    }
}

pub struct WaybillRepost;

impl Command for WaybillRepost {
    const NAME: &'static str = "fuel.waybill.repost";
    /// Reposts the waybills of a vehicle from a date: `POST` of the type.
    const ACCESS: Access = Access::doc::<Waybill>(DocAction::Post);
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Перепровести листи з дати однією дією на екрані ще не можна (обмеження довідки «Транспорт і ПММ»): у журналі листи перепроводять по одному; з дати — через API",
    );
    const DESCRIPTION: &'static str = "Перепровести подорожні листи з дати, у яких змінилися залишок при виїзді, заправки або норма";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("from", "Перепровести з дати"),
        ("vehicle", "Транспортний засіб"),
    ];
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Document);
    /// No such organization (1004); the date is in a locked period (1002). A waybill that cannot
    /// be reposted goes to `errors` and does not stop the others.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::PeriodLocked];
    /// It reposts documents: their movements and entries.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = RecalcWaybillsInput;
    type Output = Reposted;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<RecalcSummary>()
    }

    fn execute(&self, input: RecalcWaybillsInput, ctx: &mut WriteCtx<'_>) -> Result<Reposted> {
        repost::recalc_waybills(
            ctx,
            &input.org,
            *input.from,
            input
                .vehicle
                .map(|v| engine::typed::Ref::new(Valid::into_inner(v))),
        )
        .and_then(|s| Reposted::of(&s))
    }

    /// The counts and the waybills not reposted, with their numbers read after the commit.
    fn respond(&self, done: &Reposted, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(done.summary(ctx)?)?)
    }

    fn audit_title(&self, input: &RecalcWaybillsInput) -> Option<String> {
        Some(format!(
            "Перепроведення подорожніх листів з {}",
            kernel::format_date_ua(*input.from)
        ))
    }
}
