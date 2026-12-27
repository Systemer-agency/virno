//! Which closing steps apply to an organization in a month and which are run: a single rule for the
//! orchestrator, the closing screen and the printed «Довідка-розрахунок закриття місяця».
//!
//! A step applies when the application's single rule says so ([`App::applicability`]), over the
//! organization's profile on the last day of the month ([`crate::tax_profile::ProfileOn`]). The
//! rule combines the manifest of the module that registered the step ([`crate::Manifest::applies`]
//! and [`crate::Manifest::steps_apply`]; the modules as the law defines them: the ФОП module for a
//! ФОП or a payer of the single tax, VAT for a payer, payroll with employees, production and fixed
//! assets with the flag of the area, whatever the kind of the person) with the accounting of a
//! legal entity, narrowed at the step (the steps that say so, [`ClosingStep::legal_entity_only`]:
//! class 8, 79, the profit tax, Закон № 996-XIV ст. 2 ч. 1).
//!
//! **Which steps run**. The orchestrator runs only an [`Applicable`] step, and only [`decide`]
//! makes one (`engine-seal`: `closing_step_not_applicable.rs`). The run is decided by the condition
//! of the step's module and of the step itself. The dated facts (the kind of the person, the tax
//! system, the VAT payer, Дія Сіті) count as they are. A flag of the card has no date and only
//! shows and hides, so for the run it is replaced by «the flag, or the area has data»
//! ([`module_has_data`]): a step of a module whose flag is off runs when the organization has
//! posted documents of the module, with one diagnostic «є дані ділянки X, хоча її вимкнено»
//! (`engine.closing_area_data_despite_profile`), and does not run when it has none. A step that is
//! not run has no movements and no diagnostics: it is shown as not applying, with the reason. The
//! accounting of a legal entity and `steps_apply` only mark a step that did nothing ([`mark`]):
//! they never stop a step from running.

use std::collections::BTreeMap;

use crate::accounting::tax_profile::on::ProfileOn;
use crate::codes::CodeEnum;
use crate::platform::closing::{ClosingStep, Diagnostic};
use crate::platform::manifest::{Applied, NotApplicable};
use crate::platform::meta::sections::{FlagSource, ProfileFacts, ProfileFlag, private};
use crate::platform::sql::SqlParams;
use crate::prelude::*;

use super::orchestrator::{StepResult, StepStatus};
use crate::accounting::invariants::notices::EngineClosingNotice;
use crate::notice::Notice;

/// Why a step of the accounting of a legal entity does not apply to a ФОП (also the reason the
/// closing module gives its steps, [`crate::Manifest::steps_apply`]).
pub use crate::platform::closing::LEGAL_ENTITY;

pub use crate::platform::closing::Applicable;

/// What [`decide`] says about a step.
pub enum Decision<'a> {
    /// Run it.
    Run(Applicable<'a>),
    /// Do not run it: it does not apply to the organization in the month.
    Skip {
        step: &'a dyn ClosingStep,
        why: Box<NotApplicable>,
    },
}

/// The profile for the run of a module: the dated facts as they are, and a flag of the card holds
/// when the card says so or the module has data. This is the single rule of what runs: the closing
/// steps ([`decide`]) and the clauses of the accounting policy order that the run reads
/// (`reports::policy_order`).
pub(crate) struct RunProfile<'p> {
    profile: &'p ProfileOn,
    has_data: bool,
}

impl<'p> RunProfile<'p> {
    /// The run profile over `profile` for a module that has data or not (`has_data`).
    pub(crate) fn new(profile: &'p ProfileOn, has_data: bool) -> Self {
        RunProfile { profile, has_data }
    }
}

impl private::Sealed for RunProfile<'_> {}

impl ProfileFacts for RunProfile<'_> {
    fn holds(&self, flag: ProfileFlag) -> bool {
        self.profile.flag(flag) || (flag.source() == FlagSource::Card && self.has_data)
    }

    fn on(&self) -> chrono::NaiveDate {
        self.profile.date()
    }
}

/// The steps of a month of `org` with the decision for each (in the order given): the profile on
/// the last day of the month, the data of the modules read once per module.
///
/// The run is decided by the condition of the module ([`crate::Manifest::applies`]) and the
/// condition of the step itself ([`ClosingStep::applies`]), with a flag of the card replaced by
/// «the flag, or the area has data». The accounting of a legal entity
/// ([`ClosingStep::legal_entity_only`]) and [`crate::Manifest::steps_apply`] only mark a step that
/// did nothing ([`mark`]): for a ФОП, the closing of 949 and 79 (the single tax, the military levy,
/// own ЄСВ) still runs, because applicability does not break the books.
pub fn decide<'a>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    steps: impl IntoIterator<Item = &'a dyn ClosingStep>,
) -> Result<Vec<Decision<'a>>> {
    let profile = crate::accounting::tax_profile::on::profile_on(ctx, org, period.last_day())?;
    let app = ctx.app();
    let mut data: BTreeMap<String, bool> = BTreeMap::new();
    let mut out = Vec::new();
    for step in steps {
        // Every registered step has the module that registered it.
        let module = app.closing_step_module(step.code()).ok_or_else(|| {
            Error::internal(format!("крок закриття «{}» без модуля", step.code()))
        })?;
        let manifest = app.manifest(module);
        let own = step.applies();
        let runs_for = |p: &dyn ProfileFacts| {
            manifest.is_none_or(|m| m.failing(p).is_none())
                && own.as_ref().is_none_or(|w| w.holds(p))
        };
        if runs_for(&profile) {
            out.push(Decision::Run(Applicable::new(step, None)));
            continue;
        }
        let has_data = match data.get(module) {
            Some(d) => *d,
            None => {
                let d = module_has_data(ctx, module, org, period.last_day())?;
                data.insert(module.to_string(), d);
                d
            }
        };
        // The step does not run for the real profile, so the single rule says why.
        let why = match app
            .applicability(Applied::ClosingStep(step.code()), None, &profile)
            .not_applicable()
        {
            Some(n) => n.clone(),
            None => {
                return Err(Error::internal(format!(
                    "крок закриття «{}» не виконується, але правило застосовності не каже чому",
                    step.code()
                )));
            }
        };
        let run = RunProfile {
            profile: &profile,
            has_data,
        };
        if runs_for(&run) {
            out.push(Decision::Run(Applicable::new(
                step,
                Some(data_despite_profile(app, module, &why)),
            )));
        } else {
            out.push(Decision::Skip {
                step,
                why: Box::new(why),
            });
        }
    }
    Ok(out)
}

/// «Є дані ділянки «Транспорт і ПММ», хоча її вимкнено в картці організації (є транспорт)»: the
/// single diagnostic of a step that runs only because its area has data.
fn data_despite_profile(app: &App, module: &str, why: &NotApplicable) -> Diagnostic {
    let label = match app.manifest(module) {
        Some(m) => m.label,
        None => module,
    };
    let mut d = Diagnostic::from(Notice::new(
        EngineClosingNotice::ClosingAreaDataDespiteProfile,
        format!(
            "Є дані ділянки «{label}», хоча її вимкнено в картці організації ({}): крок виконано за даними",
            why.reason
        ),
    ));
    // The flags of the card that switch the area on, when there are such: the action of the
    // catalogue, named.
    if let Some(hint) = &why.hint {
        d.fix = Some(hint.clone());
    }
    d
}

/// Whether the module `module` works for `org` in `period`, the module-level form of the rule of
/// [`decide`]: it applies by the dated profile of the month (its manifest), or it has data of the
/// area ([`module_has_data`]). It serves a port that a step of another module asks (the allocation
/// of production overhead, step 40), so that the port and the steps of the module answer by one
/// predicate.
pub fn module_runs(
    reads: &dyn crate::posting::PostingReads,
    module: &str,
    org: &Id,
    period: Period,
) -> Result<bool> {
    let ctx = crate::posting::read_ctx(reads);
    let profile = crate::accounting::tax_profile::on::profile_on(ctx, org, period.last_day())?;
    if ctx
        .app()
        .manifest(module)
        .is_none_or(|m| m.failing(&profile).is_none())
    {
        return Ok(true);
    }
    module_has_data(ctx, module, org, period.last_day())
}

/// Whether `org` has data in the area of the module `module` dated no later than `until`: posted
/// documents of the module, or movements of the registers of its area ([`App::area_registers`]) by
/// any documents (inventory stock is moved by the purchases and sales of trade). The system
/// documents that the closing posts itself are not data of an area.
pub fn module_has_data(
    ctx: &dyn crate::posting::BoundedReads,
    module: &str,
    org: &Id,
    until: chrono::NaiveDate,
) -> Result<bool> {
    let types: Vec<&str> = ctx
        .app()
        .document_metas()
        .filter(|m| m.module() == module && !m.system)
        .map(|m| m.code.as_str())
        .collect();
    // The class of the reads behind a judgement (`platform::verdict::capture`): the movements of
    // the organization's registers of the area and its documents of every type (the posted ones of
    // the module, the recorders of the movements).
    let key = crate::platform::document::posting::reads::bounded_read_ctx(ctx).capture_key();
    for register in ctx.app().area_registers(module) {
        crate::platform::verdict::capture::note_movements(key, register, org);
    }
    let _class = crate::platform::verdict::capture::typed(
        key,
        crate::platform::verdict::Input::any_date(crate::platform::verdict::What::Every(
            crate::platform::verdict::Kind::Document,
        )),
    );
    // The core reads its own table, read-only (`own_tables().core()`).
    let mut stmt = ctx.own_tables().core().prepare_cached(
        "SELECT EXISTS(SELECT 1 FROM pri_core_documents WHERE type = ?1 AND org_id = ?2
            AND date <= ?3 AND status = ?4 AND deletion_mark = 0)",
    )?;
    for ty in types {
        let exists: bool = stmt.query_row(
            rusqlite::params![ty, org, until, DocStatus::Posted.sql()],
            |r| r.get(0),
        )?;
        if exists {
            return Ok(true);
        }
    }
    // The movements of the registers of the area, whoever makes them: the stock of a ФОП that buys
    // and sells goods through trade with «Є запаси» unchecked is data of the inventory, and its
    // costing runs (applicability does not take away what the accountant needs). Only the movements
    // of the accountant's documents count: a closing writes its own.
    let registers: Vec<serde_json::Value> = ctx
        .app()
        .area_registers(module)
        .into_iter()
        .map(serde_json::Value::from)
        .collect();
    let system: Vec<serde_json::Value> = ctx
        .app()
        .document_metas()
        .filter(|m| m.system)
        .map(|m| serde_json::Value::from(m.code.as_str()))
        .collect();
    let mut p = SqlParams::new();
    let of_area = p.json_in("m.register", &registers, false);
    let of_org = p.push(*org);
    let up_to = p.push(until);
    let posted = p.push(DocStatus::Posted.sql());
    let by_accountant = p.json_in("d.type", &system, true);
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM led_core_reg_movements m
            JOIN pri_core_documents d ON d.id = m.recorder_id
            WHERE {of_area} AND m.org_id = {of_org} AND m.date <= {up_to}
            AND d.status = {posted} AND d.deletion_mark = 0 AND {by_accountant})"
    );
    let refs = p.refs();
    Ok(ctx
        .own_tables()
        .core()
        .prepare_cached(&sql)?
        .query_row(refs.as_slice(), |r| r.get(0))?)
}

/// Why the registered closing step `code` does not apply to the organization of `p` (`None` if it
/// does): the single rule ([`App::applicability`]).
pub fn step_not_applicable(app: &App, code: &str, p: &dyn ProfileFacts) -> Option<String> {
    app.applicability(Applied::ClosingStep(code), None, p)
        .not_applicable()
        .map(|n| n.reason.clone())
}

/// The profile of `org` on the last day of `period` (the dated tax status).
pub fn profile_of_month(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<ProfileOn> {
    crate::accounting::tax_profile::on::profile_on(ctx, org, period.last_day())
}

/// Whether a step did nothing: skipped or not run, no movements, no diagnostics.
fn did_nothing(s: &StepResult) -> bool {
    matches!(s.status, StepStatus::Skipped | StepStatus::Pending)
        && s.diagnostics.is_empty()
        && s.movements == 0
}

/// Whether the registered closing step `code` only checks: it writes no entries and no register
/// movements ([`StepResult::check`]). A step whose module is no longer in the build is not known to
/// be a check.
pub fn is_check(app: &App, code: &str) -> bool {
    app.closing_steps()
        .iter()
        .find(|st| st.code() == code)
        .is_some_and(|st| st.is_check())
}

/// Marks the steps of a month of `org` that do not apply to it and did nothing
/// ([`StepResult::not_applicable`], the reason); the others lose any flag they had. Every step also
/// gets the processors its owner declares ([`StepResult::processors`]) and whether it only checks
/// ([`StepResult::check`]): like the flag, they are
/// added when the steps are read and are never stored.
pub fn mark(ctx: &ReadCtx<'_>, org: &Id, period: Period, steps: &mut [StepResult]) -> Result<()> {
    if steps.is_empty() {
        return Ok(());
    }
    for s in steps.iter_mut() {
        s.check = is_check(ctx.app(), &s.code);
        // A stored step whose module is no longer in the build opens nothing.
        s.processors = ctx
            .app()
            .closing_steps()
            .iter()
            .find(|st| st.code() == s.code)
            .map_or_else(Vec::new, |st| {
                st.processors().iter().map(|p| p.to_string()).collect()
            });
    }
    let Some(profile) =
        crate::accounting::profile_flags::profile_on_opt(ctx, org, period.last_day())?
    else {
        return Ok(());
    };
    for s in steps.iter_mut() {
        s.not_applicable =
            step_not_applicable(ctx.app(), &s.code, &profile).filter(|_| did_nothing(s));
    }
    Ok(())
}

/// «Не застосовуються до організації: 18 кроків (ФОП і єдиний податок, виробництво)» for the
/// steps [`mark`] marked; `None` when there are none.
pub fn summary(steps: &[StepResult]) -> Option<String> {
    let reasons: Vec<&str> = steps
        .iter()
        .filter_map(|s| s.not_applicable.as_deref())
        .collect();
    if reasons.is_empty() {
        return None;
    }
    let mut distinct: Vec<&str> = Vec::new();
    for r in &reasons {
        if !distinct.contains(r) {
            distinct.push(r);
        }
    }
    let n = reasons.len();
    Some(format!(
        "Не застосовуються до організації: {} ({})",
        kernel::words::counted(n, ["крок", "кроки", "кроків"]),
        distinct.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::profile_flags::TestProfile;
    use crate::platform::manifest::Manifest;
    use crate::platform::meta::sections::Visibility;
    use ProfileFlag::*;

    /// The module manifest decides for the steps of its module, and for a ФОП the condition of a
    /// legal-entity step decides.
    #[test]
    fn the_manifest_of_the_module_decides() {
        let shops = Manifest::new("shops", "Магазини")
            .applies(Visibility::flag(HasRetail), "роздрібна торгівля");
        let books = Manifest::new("books", "Книги")
            .applies_to_all("тестова реєстрація")
            .steps_apply(Visibility::legal_entity(), LEGAL_ENTITY);
        let tax = Manifest::new("tax", "Податок")
            .applies_to_all("тестова реєстрація")
            .steps_apply(Visibility::flag(VatPayer), "ПДВ");
        let company = TestProfile::of(&[VatPayer]);
        assert_eq!(
            shops.steps_not_applicable(&company),
            Some("роздрібна торгівля")
        );
        assert_eq!(books.steps_not_applicable(&company), None);
        assert_eq!(tax.steps_not_applicable(&company), None);
        let fop = TestProfile::of(&[Fop, SingleTax3, HasRetail]);
        assert_eq!(shops.steps_not_applicable(&fop), None);
        assert_eq!(books.steps_not_applicable(&fop), Some(LEGAL_ENTITY));
        assert_eq!(tax.steps_not_applicable(&fop), Some("ПДВ"));
    }

    /// For the run, a flag of the card means «the flag, or the area has data», but data does not
    /// replace a dated fact (a non-payer's VAT steps do not run just because there are VAT
    /// documents).
    #[test]
    fn the_run_replaces_only_the_flags_of_the_card_by_the_data() {
        let retail = Visibility::flag(HasRetail);
        let vat = Visibility::flag(VatPayer);
        let p = TestProfile::of(&[Fop, SingleTax2]);
        let with_data = |f: ProfileFlag| p.holds(f) || (f.source() == FlagSource::Card);
        assert!(!retail.holds(&p));
        assert!(retail.holds_by(&with_data));
        assert!(!vat.holds_by(&with_data));
    }

    #[test]
    fn the_summary_counts_and_names_the_reasons() {
        let step = |code: &str, reason: Option<&str>| StepResult {
            code: code.into(),
            label: code.into(),
            order: 1,
            scope: crate::platform::closing::StepScope::EveryMonth,
            status: StepStatus::Skipped,
            movements: 0,
            entries: Vec::new(),
            diagnostics: Vec::new(),
            skip_reason: None,
            check: false,
            not_applicable: reason.map(str::to_string),
            ran_at: None,
            processors: Vec::new(),
        };
        let steps = vec![
            step("a", Some("ФОП і єдиний податок")),
            step("b", None),
            step("c", Some("виробництво")),
            step("d", Some("ФОП і єдиний податок")),
        ];
        assert_eq!(
            summary(&steps).as_deref(),
            Some("Не застосовуються до організації: 3 кроки (ФОП і єдиний податок, виробництво)")
        );
        assert_eq!(summary(&steps[1..2]), None);
    }
}
