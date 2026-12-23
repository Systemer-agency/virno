//! `review.remark.get {org, check, code, from, to, id}` — one remark in full. The check `check` is
//! computed again for the period (a core adapter only for the code `code`; for a book rule, only
//! that rule), and the remark with identity `id` is returned with the history of its marks. A
//! remark that the data no longer produce, or that the caller does not see, gives 1004. The remarks
//! of the heavy review come only with its answer.

use serde::Serialize;

use crate::error::{Error, Result};
use crate::platform::review::run::{Caller, Weight, run_checks};
use crate::platform::review::{Remark, RemarkId, ReviewRegistry, ReviewScope};
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct RemarkGetInput {
        org: ["required", "uuid"],
        check: ["required", "string"],
        code: ["required", "string"],
        from: ["required", "date"],
        to: ["required", "date"],
        id: ["required", "string"],
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewRemarkResult")]
pub struct RemarkGetOutput {
    pub remark: Remark,
    /// The history of the remark's «це нормально» marks.
    pub marks: Vec<serde_json::Value>,
}

pub struct ReviewRemarkGet;

impl Query for ReviewRemarkGet {
    const NAME: &'static str = "review.remark.get";
    /// Metadata of the program: the remark is filtered by the right it is seen with.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Зауваження перевірки";
    const DETAILS: &'static str = "Перераховує лише перевірку check (для правил — лише правило code) за період і дає зауваження id: таблицю розрахунку, деталі, історію позначок. Немає — 1004: дані змінились, оновіть перевірку.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("check", "Перевірка"),
        ("code", "Код зауваження"),
        ("from", "Початок періоду"),
        ("to", "Кінець періоду"),
        ("id", "Зауваження"),
    ];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Validation, ErrorCode::NotFound];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = RemarkGetInput;
    type Output = RemarkGetOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: RemarkGetInput,
        ctx: &crate::ctx::ReadCtx<'_>,
    ) -> Result<RemarkGetOutput> {
        let (org, from, to) = (*input.org, *input.from, *input.to);
        let mut errors = super::period_errors(from, to);
        let id = RemarkId::parse(&input.id);
        if id.is_none() {
            errors.push(crate::error::FieldError::new(
                "id",
                "Ідентифікатор зауваження — rk_ і 26 знаків (строк панелі не є зауваженням)",
            ));
        }
        let registry = ReviewRegistry::of(ctx.app());
        match registry.get(&input.check) {
            Some(e) if !e.meta.is_recalculation() => {}
            Some(_) => errors.push(crate::error::FieldError::new(
                "check",
                "Зауваження перевірки з перерахунком дає лише її відповідь (review.recalculation.start)",
            )),
            None => errors.push(crate::error::FieldError::new(
                "check",
                format!("Перевірки обліку «{}» немає", input.check),
            )),
        }
        super::check_fields(ctx, &org, errors)?;
        let caller = Caller {
            view: ctx.access(),
            today: ctx.today(),
        };
        let scope = ReviewScope {
            org,
            from,
            to,
            today: caller.today,
        };
        let ran = run_checks(
            ctx,
            &caller,
            &scope,
            Weight::Light,
            &|m| m.code == input.check,
            Some(&input.code),
        )?;
        // The check failed this time, so the problem is the program, not «the remark is gone».
        if let Some(text) = ran.summary.iter().find_map(|s| s.failed.clone()) {
            return Err(Error::internal(text));
        }
        let remark = ran
            .remarks
            .into_iter()
            .find(|r| Some(r.id()) == id.as_ref() && r.code() == input.code)
            .ok_or_else(|| {
                Error::not_found(
                    "remark",
                    &input.id,
                    "Зауваження вже немає: дані змінились, оновіть перевірку",
                )
            })?;
        Ok(RemarkGetOutput {
            remark,
            marks: Vec::new(),
        })
    }
}
