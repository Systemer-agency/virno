//! `statements.roundingAdjustment.set {org, form, to, column, line, delta, reason}`: manually
//! corrects the rounding of one line by ±1 unit of the form, with a reason, when algorithm R cannot
//! apportion a difference (diagnostic `rounding_residual`). `delta: 0` removes the correction.

use chrono::Datelike;
use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::model::edition;
use crate::queries::store::{self, Adjustment, ComparativeColumn};

engine::input! {
    #[derive(Debug)]
    pub struct SetRoundingAdjustmentInput {
        org: ["required", "uuid"],
        form: ["required", "string"],
        to: ["required", "date"],
        column: ["required", {"one_of": AdjustedColumn}],
        line: ["trim", "required", "string"],
        delta: ["required", {"one_of": [-1, 0, 1]}],
        reason: ["trim", "string"],
    }
}

/// The form column of the corrected line (`column`): the balance at the beginning and end of the
/// year, the period, and the same period of the previous year.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum AdjustedColumn {
    #[value(code = ComparativeColumn::Begin.code())]
    Begin,
    #[value(code = "end")]
    End,
    #[value(code = "current")]
    Current,
    #[value(code = ComparativeColumn::Previous.code())]
    Previous,
}

pub struct RoundingAdjustmentSet;

impl Command for RoundingAdjustmentSet {
    const NAME: &'static str = "statements.roundingAdjustment.set";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Скоригувати округлення рядка форми на ±1 одиницю вручну з причиною (0 — скасувати)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("form", "Форма звітності"),
        ("to", "Кінець звітного періоду"),
        ("column", "Графа"),
        ("line", "Код рядка"),
        ("delta", "Коригування"),
        ("reason", "Причина"),
    ];
    /// The journal group: a setting of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    type Input = SetRoundingAdjustmentInput;
    /// It writes a rounding correction of a line.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    /// The form and period written; the response is what the database holds for the form in that
    /// period after the save.
    type Output = super::FormYear;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Vec<Adjustment>>()
    }

    fn respond(&self, done: &super::FormYear, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(store::adjustments(
            ctx,
            &done.org,
            done.form()?,
            done.year()?,
            done.month,
        )?)?)
    }

    fn execute(
        &self,
        input: SetRoundingAdjustmentInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<super::FormYear> {
        super::require_legal_org(ctx, &input.org)?;
        let form = edition::form_code(&input.form).ok_or_else(|| {
            Error::field(
                "form",
                format!("Невідома форма фінансової звітності «{}»", input.form),
            )
        })?;
        let to = *input.to;
        let ed = edition::select(form, to, None).map_err(|e| Error::field("form", e))?;
        if ed.line(&input.line).is_none_or(|l| !l.has_value()) {
            return Err(Error::field(
                "line",
                format!("Рядка {} немає у {}", input.line, ed.display()),
            ));
        }
        let delta: i64 = match input.delta {
            -1 => -1,
            1 => 1,
            _ => 0,
        };
        // saturate: a missing reason becomes an empty one
        let reason = input.reason.clone().unwrap_or_default();
        if delta != 0 && reason.trim().is_empty() {
            return Err(Error::field(
                "reason",
                "Вкажіть причину ручного коригування округлення",
            ));
        }
        let a = Adjustment {
            form: form.to_string(),
            year: to.year(),
            month: to.month(),
            column: input.column.code().to_string(),
            line: input.line.clone(),
            delta,
            reason,
        };
        store::set_adjustment(ctx, &input.org, &a)?;
        super::FormYear::of(*input.org, form, to.year(), to.month())
    }
}
