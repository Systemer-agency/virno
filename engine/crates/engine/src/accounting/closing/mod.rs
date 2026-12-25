//! «Закриття»: month and year closing in the accounting core (service `closing`). The orchestrator,
//! the closing document and the general steps live here, so the closing steps of any module run
//! without mod-closing (which keeps the profit tax, the tax on withdrawn capital, the reserve for
//! doubtful debts, deferred taxes and the year-end adjustments):
//!
//! * [`orchestrator`]: month status (open, closed, needs re-closing, before the start of
//!   accounting), sequential months, running the registered steps in `order`, the preview (dry
//!   run), reopening, year closing (`closing.month.list`, `closing.month.preview`,
//!   `closing.month.close`, `closing.month.reopen`, `closing.year.close`, [`usecases`]);
//! * [`document`]: the system document `month_closing` on whose behalf every step writes its
//!   movements; its `moves` are the core registers and those that the registered steps declare
//!   (`ClosingStep::registers`);
//! * [`fingerprint`]: the hash of a closed month's inputs (`needs_reclose`), including module
//!   tables (`ClosingInputs`, [`hooks`]), and the stamp of the norms the month used (only a change
//!   of a used norm marks the month, and the reason names the norm);
//! * [`verdicts`]: whether a closed month is current, without reading the ledger: its remembered
//!   inputs, with the classes they read and the change counters;
//! * [`after_update`]: after a program upgrade, re-closes the closed months whose only change is a
//!   value of a built-in norm (`closing.afterUpdate.step`);
//! * [`trial`]: the trial re-closing of a stale closed month: a dry run of its closing, a new mark
//!   if its rows come out the same, named causes ([`causes`]) if they do not;
//! * [`impact`]: the re-closing impact report (`closing.impact.start`), with the figures that
//!   modules keep in a closed month's snapshot (`ClosingSnapshots`);
//! * [`progress`]: where a long run of the steps of one call currently is (the dry run of
//!   `closing.impact.start`), for a client that asks meanwhile (`closing.impactProgress.get`);
//! * [`hooks`]: what a module adds to the closing: the extension points `ClosingInputs`,
//!   `ClosingSnapshots`, `YearCloseChecks` and the port [`BalanceSheetTotals`];
//! * [`steps`]: the general steps `period_checks` (6), `close_income_expense` (70),
//!   `close_profit_tax` (85), `close_79` (90), `final_checks` (99); the revaluation of foreign
//!   currency items (`fx_revaluation`, 10) is a step of [`crate::accounting::fx`];
//! * [`invariants`]: the rules of a closed month (`engine.closed_month_income_expense_zero`,
//!   `engine.closed_year_result_zero`, `engine.closed_month_is_current`) and the months they judge
//!   ([`invariants::closing_months`]: the closed months and the month being closed);
//! * [`sign_rules`]: the sign of balances after closing (Т2 `BalanceSign`: 443, class 8, 23, 471,
//!   285 within 282);
//! * [`recompute`]: Т10 `Recompute` of the closing steps: a dry run of the closing of a closed
//!   month reproduces its rows (`engine.closing_recompute_stable`, [`recompute::StepRecompute`] for
//!   the rules of a step's owners).
//!
//! Order rules of the closing steps over the accounts of Наказ 291: the steps that close 7x/9x and
//! 98 to 79 and the month's cost calculation (23, 24, 91) come after every step that posts to those
//! accounts. The platform registry ([`crate::platform::closing`]) checks every step against them.
//!
//! The first day of an organization's accounting ([`accounting_start`]): months before it are not
//! closed and are not part of the VAT shares of `mod-vat`.

pub mod after_update;
pub mod applicability;
pub mod causes;
pub mod document;
pub mod filed_year;
pub mod fingerprint;
pub mod gl;
pub mod hooks;
pub mod impact;
pub mod invariants;
pub mod orchestrator;
pub mod plan;
pub mod progress;
pub mod recompute;
pub mod sections;
pub mod sign_rules;
pub mod steps;
pub mod trial;
pub mod usecases;
pub(crate) mod verdicts;
#[cfg(any(test, feature = "test-stubs"))]
pub use verdicts::verdicts_differing;

pub use document::{
    ClosingKind, MONTH_CLOSING, MonthClosing, MonthClosingHeader, MonthClosingTables, StepRow,
};
pub use filed_year::{FiledYear, filed_year_reason};
pub use fingerprint::{
    KeptClosing, Staleness, any_month_changed_by_the_program, fingerprint, fingerprints,
    months_with_changed_norms, staleness, stalenesses,
};
pub use hooks::{
    BalanceSheetTotals, BalanceTotals, ClosingHooks, ClosingInput, ClosingInputs, ClosingSnapshot,
    ClosingSnapshots, FiledStatements, YearCloseCheck, YearCloseChecks,
};
pub use impact::{ImpactReport, MonthSnapshot, ReasonKind, ReclosingReason, reasons};

pub use invariants::{CLOSED_MONTH_IS_CURRENT, closing_months, closing_months_in};
pub use orchestrator::{
    EntryView, JournalEntry, MonthReport, MonthState, MonthStatus, ReopenReport, StatusReport,
    StepResult, StepStatus, YearReport, close_month, close_year, journal, kept_figures,
    month_state, preview_month, recorded_closed_months, regulated_current, reopen_month, states_of,
    status, step_result_current,
};
pub use recompute::StepRecompute;

/// The «Звіти» group shared by the closing and the financial statements it produces
/// ([`crate::Manifest::report_group`] of the modules `closing` and `statements`): both modules use
/// one group.
pub const REPORT_GROUP: &str = "Закриття і фінзвітність";

/// The «Регламентована звітність» tab shared by the profit tax return of `closing` and the
/// financial statements of `statements` filed with it (п. 46.2 ПКУ), through `regforms::forms_area`
/// of both modules, so both are on one tab. The code is the filter of the «Закриття» forms screen
/// (`/regforms?module=closing`).
pub const FORMS_AREA: &str = "closing";
/// The label of [`FORMS_AREA`].
pub const FORMS_AREA_LABEL: &str = "Податок на прибуток";

use chrono::NaiveDate;
use kernel::Id;

use crate::app::CoreBuilder;
use crate::error::Result;
use crate::posting::BoundedReads;
use crate::typed::TypedRow;

/// Registers the core closing (`EngineModule`; its table `pri_core_closing_periods` belongs to the
/// core base schema, `platform::schema`, and the orchestrator's `closing.*` methods are registered
/// after the core methods, [`usecases::register`]): the closing document and its recorder role, the
/// general steps, the closed month rules and their places in the «Закриття» section.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    // The core closing rules are named `engine.*`, like every core rule (`closing.*` names the
    // closing module).
    app.document(MonthClosing)
        .typed::<MonthClosing>()
        .invariants();
    app.closing_recorder(MONTH_CLOSING);
    // Moving the lock date into a year with filed statements needs a reason.
    app.app()
        .slot_mut::<crate::platform::integrity::PeriodGuardSlot>()
        .0 = Some(std::sync::Arc::new(filed_year::FiledYearGuard));
    steps::register(app);
    invariants::register(app);
    sections::register(app);
}

/// Order of the step that closes income and expense accounts to 79.
pub const CLOSE_INCOME_EXPENSE_ORDER: u32 = 70;
/// Order of the step that closes 98 to 79.
pub const CLOSE_PROFIT_TAX_ORDER: u32 = 85;
/// The first order of the month's cost calculation: the production closing (32–39), the fallback
/// allocation of general production costs (40) and the cost of services provided without the
/// production module (41) close 23, 24 and 91.
pub const PRODUCTION_FIRST_ORDER: u32 = 32;
/// Last order of the cost calculation of the month (`closing.services_cost`: 23 → 903 after the
/// overhead of 40 reached 23).
pub const PRODUCTION_LAST_ORDER: u32 = 41;

/// Whether an account is a production cost account closed by the cost calculation steps
/// 32–41: 23 «Виробництво», 24 «Брак у виробництві», 91 «Загальновиробничі витрати»
/// (Інструкція 291; НП(С)БО 16 п. 11–15: direct labour with its social contributions and the
/// general production costs make the production cost of the period).
fn closed_by_cost_calculation(code: &str) -> bool {
    ["23", "24", "91"].iter().any(|p| code.starts_with(p))
}

/// Whether an account (or group) code is an income or expense account of classes 7–9 that step 70
/// closes to 79: 70–78, 90–97 (НП(С)БО 3 / Інструкція 291: 79 «Фінансові результати» accumulates
/// them). Step 85 closes 98 later.
fn closed_by_step_70(code: &str) -> bool {
    let two: String = code.chars().take(2).collect();
    matches!(
        two.as_str(),
        "70" | "71" | "72" | "73" | "74" | "75" | "76" | "77" | "78"
    ) || matches!(
        two.as_str(),
        "90" | "91" | "92" | "93" | "94" | "95" | "96" | "97"
    )
}

/// Finds violations of the closing order rules in a registry (`(code, order, posts_to)` triples, as
/// in `meta.closingSteps`):
/// * a step posting to income/expense accounts 70–97 must have `order < 70`, except the steps that
///   close to 79 (those that declare `79`);
/// * a step posting to `98` must have `order < 85`, with the same exception;
/// * a step posting to the production cost accounts 23, 24, 91 must have `order < 32`, so that the
///   month's cost calculation sees its costs, unless it is one of the cost calculation steps 32–41
///   (otherwise, for example, the vacation reserve of production workers posted at order 58 would
///   stay on 23 after the production closing).
///
/// Returns human-readable texts (empty if the registry is consistent).
pub fn order_violations<'a>(
    steps: impl IntoIterator<Item = (&'a str, u32, &'a [String])>,
) -> Vec<String> {
    let mut out = Vec::new();
    for (code, order, accounts) in steps {
        if accounts.iter().any(|a| a.starts_with("79")) {
            continue;
        }
        if let Some(a) = accounts.iter().find(|a| closed_by_step_70(a))
            && order >= CLOSE_INCOME_EXPENSE_ORDER
        {
            out.push(format!(
                "крок «{code}» (order {order}) проводить рахунок {a}, але закриття 7x/9x на 79 \
                 виконується кроком {CLOSE_INCOME_EXPENSE_ORDER}: потрібен order < {CLOSE_INCOME_EXPENSE_ORDER}"
            ));
        }
        if accounts.iter().any(|a| a.starts_with("98")) && order >= CLOSE_PROFIT_TAX_ORDER {
            out.push(format!(
                "крок «{code}» (order {order}) проводить рахунок 98, але 98 закривається на 79 \
                 кроком {CLOSE_PROFIT_TAX_ORDER}: потрібен order < {CLOSE_PROFIT_TAX_ORDER}"
            ));
        }
        if let Some(a) = accounts.iter().find(|a| closed_by_cost_calculation(a))
            && order > PRODUCTION_LAST_ORDER
        {
            out.push(format!(
                "крок «{code}» (order {order}) проводить рахунок {a}, але собівартість місяця \
                 розраховують кроки {PRODUCTION_FIRST_ORDER}–{PRODUCTION_LAST_ORDER}: потрібен \
                 order < {PRODUCTION_FIRST_ORDER}"
            ));
        }
    }
    out
}

/// [`order_violations`] as the closing order rule of the application
/// ([`crate::AppBuilder::closing_order_rule`]).
pub fn order_rule(steps: &[(&str, u32, &[String])]) -> Vec<String> {
    order_violations(steps.iter().copied())
}

// ---- start of accounting -------------------------------------------------------------------

/// The organization's first day of accounting: its `accountingStartDate` (set by the «Нове
/// підприємство» wizard), otherwise the day after the earliest posted opening balances
/// (`opening_balance` is dated the last day before the start). `None` if unknown: then every month
/// may be closed.
///
/// Months before it were accounted for elsewhere (the previous accounting system), or the
/// enterprise did not exist yet: their result reaches the ledger through the opening balances, so
/// there is nothing to close in this database (Закон № 996-XIV, ст. 13: звітний період; перший
/// звітний період новоствореного підприємства — з дати реєстрації) (unverified).
pub fn accounting_start(ctx: &dyn BoundedReads, org: &Id) -> Result<Option<NaiveDate>> {
    if let Some(item) = ctx.catalog_item_opt(org)?
        && let Some(start) = item
            .data
            .read(crate::accounting::catalogs::OrganizationData::F.accounting_start_date)?
    {
        return Ok(Some(start));
    }
    let opening = ctx.first_posted_document_date("opening_balance", org)?;
    Ok(opening.and_then(|d| d.succ_opt()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn order_rules_of_the_registry() {
        let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let (fop_old, fop_new, close70, deferred, close85, late98) = (
            v(&["949", "641"]),
            v(&["949", "641"]),
            v(&["79", "70", "90", "92"]),
            v(&["98", "54", "17"]),
            v(&["98", "79"]),
            v(&["98"]),
        );
        let (reserve, production, overhead) = (
            v(&["23", "91", "92", "93", "471"]),
            v(&["23", "24", "25", "26", "91", "901"]),
            v(&["23", "91", "9491"]),
        );
        // ЄП on order 82 it would leave a balance on 949 after step 70
        let steps = [
            ("fop_single_tax_old", 82, fop_old.as_slice()),
            ("fop.single_tax", 64, fop_new.as_slice()),
            ("close_income_expense", 70, close70.as_slice()),
            ("closing.deferred_tax", 81, deferred.as_slice()),
            ("close_98", 85, close85.as_slice()),
            ("late_98", 86, late98.as_slice()),
            // td-assets-closing № 1: the vacation reserve on 58 missed the production closing
            ("vacation_reserve_old", 58, reserve.as_slice()),
            ("payroll.vacation_reserve", 31, reserve.as_slice()),
            ("production.level_2", 35, production.as_slice()),
            ("closing.overhead_allocation", 40, overhead.as_slice()),
        ];
        let errors = order_violations(steps);
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors[0].contains("fop_single_tax_old"));
        assert!(errors[0].contains("949"));
        assert!(errors[1].contains("late_98"));
        assert!(errors[2].contains("vacation_reserve_old"));
        assert!(errors[2].contains("рахунок 23"));
        assert!(closed_by_cost_calculation("231"));
        assert!(!closed_by_cost_calculation("92"));
        assert!(closed_by_step_70("9491"));
        assert!(!closed_by_step_70("98"));
        assert!(!closed_by_step_70("79"));
        assert!(!closed_by_step_70("641"));
    }
}
