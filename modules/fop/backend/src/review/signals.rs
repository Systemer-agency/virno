//! The «Потребує уваги» signals of a single tax payer in «Звітність»: what the ФОП panel already
//! counts, shown on the page of the area where the declaration is made. The module applies to a ФОП
//! and a legal entity on the single tax only (its manifest), so a legal entity on the general
//! system sees neither signal.
//!
//! * **«Податки й звіти платника єдиного податку»**: the group of deadlines from the source
//!   `fop.calendar` (the single tax, the military levy, ЄСВ, ПДФО and the declaration that are
//!   unmet and overdue or due within the horizon; ПКУ ст. 295, 296).
//! * **«Ліміт доходу»**: the state of the group's income limit as of today, with the one condition
//!   and the texts of the review `fop.income_limit_use` ([`limit::verdict`]). Using up the share
//!   set in the setting gives a warning; exceeding the limit gives a warning until the day of the
//!   application (п. 293.8 ПКУ) and an error after it. Last year's excess whose transition is not
//!   registered remains the state of the limit in the new year (its application is due in January).

use engine::Severity;
use engine::access::Perm;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{
    DeadlineSignal, ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue,
};
use engine::sections::Section;

use crate::model::settings::INCOME_LIMIT_WARNING_PERCENT;
use crate::model::status::Timeline;
use crate::queries::limit;

/// The code of the group «Податки й звіти платника єдиного податку».
pub const TAXES: &str = "fop.taxes_and_reports";
/// The code of the signal «Ліміт доходу».
pub const LIMIT: &str = "fop.income_limit_state";

const LIMIT_REPORT: &str = "fop.limit_monitor";
const LIMIT_SUBJECTS: &[Perm] = &[Perm::report(LIMIT_REPORT)];

/// A link to a report of the module, opened but not run.
fn report(code: &str) -> Target {
    Target::Report {
        code: code.to_string(),
        params: None,
        run: false,
    }
}

/// The group «Податки й звіти платника єдиного податку» of the source `fop.calendar`: a ФОП and a
/// legal entity on the single tax alike.
fn taxes() -> DeadlineSignal {
    DeadlineSignal::new(
        TAXES,
        "Податки й звіти платника єдиного податку",
        "Єдиний податок, військовий збір, ЄСВ, ПДФО і декларація платника єдиного податку, строк \
         сплати чи подання яких минув або настане в горизонті панелі, а сплату чи подання ще не \
         відображено; нагадування про сплату — і тоді, коли суму ще не нараховано",
        super::calendar::CODE,
        report("fop.tax_calendar"),
    )
    .task("Сплатити податки й подати звіти")
    .place(Section::Reporting, 20)
    // Finding out whether a tax is paid reads the entries of the period, so this is not a light
    // signal of every refresh (`read_budget`).
    .heavy()
}

/// «Ліміт доходу» (Зв-4).
struct IncomeLimit;

impl SignalSource for IncomeLimit {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            LIMIT,
            "Ліміт доходу",
            "Скільки ліміту доходу групи єдиного податку використано з 1 січня: попередження — \
             з частки налаштування «Попереджати про наближення до ліміту доходу, % ліміту», \
             перевищення — зі строком заяви про перехід (ПКУ п. 291.4, 293.8). Перевищення \
             минулого року, перехід після якого не оформлено, лишається, доки його не оформлять, \
             але не довше за поточний рік (ПКУ пп. 298.2.3)",
            LIMIT_SUBJECTS,
        )
        .task("Перевірити ліміт доходу")
        .place(Section::Reporting, 30)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let t = Timeline::load(&read, &scope.org)?;
        let warn_from = INCOME_LIMIT_WARNING_PERCENT.get(&read)?;
        // The same reading as the panel review: the previous year's excess not followed by the
        // transition remains the state of the limit (`limit::current_facts`).
        let c = limit::current_facts(&read, &scope.org, &t, scope.today)?;
        // The tile opens the report for the year of the state shown, already run, so the user sees
        // the excess and its month there.
        let target = Target::Report {
            code: LIMIT_REPORT.to_string(),
            params: Some([("year".to_string(), serde_json::json!(c.year(scope.today)))].into()),
            run: true,
        };
        let Some(v) = limit::verdict(&c.facts, warn_from) else {
            return Ok(SignalValue::new(0, "", Severity::Info, target));
        };
        let severity = match v.deadline() {
            Some(d) if d < scope.today => Severity::Error,
            _ => Severity::Warning,
        };
        let mut out = SignalValue::new(1, c.what(&v), severity, target).amount(v.magnitude());
        if let Some(d) = v.deadline() {
            out = out.date(d);
            if d < scope.today {
                out = out.overdue(1);
            }
        }
        Ok(out)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.deadline_signal(taxes());
    m.signals(IncomeLimit);
}
