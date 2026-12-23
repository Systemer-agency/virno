//! `statements.manualLine.set {org, form, to, line, amount, reason}`: enters manually, with a
//! reason, the value of a line that the ledger does not provide: line 2310 «Витрати (доходи), які
//! зменшують (збільшують) фінансовий результат після оподаткування» of form 2-мс (НП(С)БО 25
//! розд. III п. 2.7: «різниця між витратами і доходами, які не визнаються витратами або доходами
//! Податковим кодексом України та не відображені у складі витрат і доходів в інших статтях»). The
//! amount is in hryvnias for the period from 1 January to `to`: expenses are positive (they reduce
//! line 2350), incomes negative; `amount: 0` removes the entry.

use crate::model::edition::LineFill;
use chrono::Datelike;
use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::model::edition;
use crate::queries::store::{self, ManualLine};

engine::input! {
    #[derive(Debug)]
    pub struct SetManualLineInput {
        org: ["required", "uuid"],
        form: ["required", "string"],
        to: ["required", "date"],
        line: ["trim", "required", "string"],
        amount: ["required", "amount"],
        reason: ["trim", "string"],
    }
}

pub struct ManualLineSet;

impl Command for ManualLineSet {
    const NAME: &'static str = "statements.manualLine.set";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    /// Why there is no screen (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Введення рядка форми вручну на екрані ще немає (обмеження довідки «Фінансова звітність»); поки — через API",
    );
    const DESCRIPTION: &'static str = "Ввести вручну з причиною суму рядка форми, якого облік не дає (рядок 2310 форми 2-мс; 0 — скасувати)";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("form", "Форма звітності"),
        ("to", "Кінець звітного періоду"),
        ("line", "Код рядка"),
        ("amount", "Сума, грн (витрати — додатна, доходи — від'ємна)"),
        ("reason", "Причина"),
    ];
    /// The journal group: a setting of the statements.
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Reporting);
    type Input = SetManualLineInput;
    /// Writes a line value entered by hand.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    /// The form and period written; the response is what the database holds for the form in that
    /// period after the save.
    type Output = super::FormYear;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Vec<ManualLine>>()
    }

    fn respond(&self, done: &super::FormYear, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(store::manual_lines(
            ctx,
            &done.org,
            done.form()?,
            done.year()?,
            done.month,
        )?)?)
    }

    fn execute(
        &self,
        input: SetManualLineInput,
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
        if !ed
            .line(&input.line)
            .is_some_and(|l| l.fill == LineFill::Manual)
        {
            return Err(Error::field(
                "line",
                format!(
                    "Рядок {} у {} не вводиться вручну: його значення дає облік",
                    input.line,
                    ed.display()
                ),
            ));
        }
        let amount = *input.amount;
        // saturate: a missing reason becomes an empty one
        let reason = input.reason.clone().unwrap_or_default();
        if !amount.is_zero() && reason.trim().is_empty() {
            return Err(Error::field(
                "reason",
                "Вкажіть причину: які витрати чи доходи не визнаються Податковим кодексом і не відображені в інших статтях",
            ));
        }
        let m = ManualLine {
            form: form.to_string(),
            year: to.year(),
            month: to.month(),
            line: input.line.clone(),
            amount,
            reason,
        };
        store::set_manual_line(ctx, &input.org, &m)?;
        super::FormYear::of(*input.org, form, to.year(), to.month())
    }
}
