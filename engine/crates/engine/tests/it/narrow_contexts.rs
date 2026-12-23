//! The narrow contexts («Хто що отримує»): what could slip past them, and the delegates' runtime
//! checks.
//!
//! * a closing step does not lift the read-only mode of its connection (`PRAGMA query_only` through
//!   `ReadCtx::conn`) to write past its `StepOutcome`;
//! * the delegates `WriteCtx::derived`, `StepCtx::derived` and `StepCtx::clear_info` reject another
//!   module's calculator and information register;
//! * a calculator does not take the source of a document's own rows (`primary`) or of a closing
//!   step as its code, because «its own source» would then be someone else's rows;
//! * the accounting policy, a register of the core API, is written only by that API.

use engine::info::InfoSource;
use engine::prelude::*;
use engine::testing::{TestApp, date};
use engine::{EngineModule, InfoRegisterDef};
use pretty_assertions::assert_eq;

const OWN_INFO: &str = "nc_owner.info";
const OWNER_CALC: &str = "nc_owner.calc";

/// A calculator that watches nothing and writes nothing.
struct Quiet(&'static str);

impl Calculator for Quiet {
    fn code(&self) -> &str {
        self.0
    }
    fn watches(&self) -> &[&str] {
        &[]
    }
    fn recalc(&self, _: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        Ok(())
    }
}

/// The module that owns the calculator and the information register.
struct Owner;

impl Module for Owner {
    fn manifest(&self) -> Manifest {
        Manifest::new("nc_owner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.calculator(Quiet(OWNER_CALC));
        m.register(
            InfoRegisterDef::new(
                OWN_INFO,
                "Відомості власника",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .org_scoped()
            .value(FieldMeta::string("note", "Примітка")),
        );
    }
}

/// `ncOther.derive`: a use case of another module that writes through the owner's calculator.
struct ForeignDerived;

engine::input! {
    struct OrgInput {
        org: ["required", "uuid"],
    }
}

impl Command for ForeignDerived {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "ncOther.derive";
    const DESCRIPTION: &'static str = "Похідні рухи чужого калькулятора";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = OrgInput;
    type Output = bool;

    fn execute(&self, input: OrgInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.derived(OWNER_CALC, &input.org, |_| Ok(()))?;
        Ok(true)
    }
}

/// `ncOther.policy`: a use case of another module that writes the accounting policy past the
/// API of the policy (`policy.set`, which checks it and recalculates the cost).
struct ForeignPolicy;

impl Command for ForeignPolicy {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "ncOther.policy";
    const DESCRIPTION: &'static str = "Облікова політика повз її API";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = OrgInput;
    type Output = bool;

    fn execute(&self, input: OrgInput, ctx: &mut WriteCtx<'_>) -> Result<bool> {
        ctx.set_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&*input.org),
            date("2026-01-01"),
            &[],
            serde_json::to_value({
                let mut p = AccountingPolicy::default();
                p.inventory_method = InventoryMethod::Average;
                p
            })?,
            None,
        )?;
        Ok(true)
    }
}

/// `ncOther.policyDelete`: the same, but it deletes the policy records.
struct ForeignPolicyDelete;

impl Command for ForeignPolicyDelete {
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
    const NAME: &'static str = "ncOther.policyDelete";
    const DESCRIPTION: &'static str = "Вилучення облікової політики повз її API";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = OrgInput;
    type Output = usize;

    fn execute(&self, input: OrgInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
        ctx.delete_info_records(
            engine::info::ACCOUNTING_POLICY,
            Some(&*input.org),
            date("2026-01-01"),
            InfoSource::Any,
        )
    }
}

/// A step of another module that tries the delegates on what the owner registered and reports
/// what they answered.
struct ForeignStep;

impl ClosingStep for ForeignStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "nc_other.foreign_step"
    }
    fn label(&self) -> &str {
        "Чужі делегати"
    }
    fn order(&self) -> u32 {
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        let derived = cx.derived(OWNER_CALC, org, |_| Ok(()));
        let cleared = cx.clear_info(OWN_INFO, org, period.first_day(), InfoSource::Any);
        for (code, r) in [("derived", derived.map(|_| 0)), ("clear_info", cleared)] {
            let text = match r {
                Ok(_) => "дозволено".to_string(),
                Err(e) => e.to_string(),
            };
            out.diagnostics.push(engine::testing::diagnostic(
                engine::Severity::Info,
                code,
                text,
            ));
        }
        Ok(out)
    }
}

/// The module of the foreign use cases and the step.
struct Other;

impl Module for Other {
    fn manifest(&self) -> Manifest {
        // Test registrations have no description for an agent (D13).
        Manifest::new("nc_other", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .owns_rpc_prefix("ncOther")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.usecase(ForeignDerived);
        m.usecase(ForeignPolicy);
        m.usecase(ForeignPolicyDelete);
        m.closing_step(ForeignStep);
    }
}

fn app() -> (TestApp, Id) {
    let mut t = TestApp::builder()
        .today(date("2027-01-20"))
        .module(Owner)
        .module(Other)
        .build();
    let org = t.org("ТОВ «Тест»");
    (t, org)
}

fn step<'v>(r: &'v Value, code: &str) -> &'v Value {
    r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == code)
        .unwrap_or_else(|| panic!("no step {code}: {r:#}"))
}

/// `WriteCtx::derived`: the derived rows of a calculator are written only by a use case of
/// its module.
#[test]
fn a_use_case_does_not_write_the_derived_rows_of_another_module() {
    let (mut t, org) = app();
    let err = t.err("ncOther.derive", json!({"org": org}));
    assert!(
        err.message.contains(
            "калькулятор «nc_owner.calc» зареєстрував модуль «nc_owner», а пише модуль «nc_other»"
        ),
        "{}",
        err.message
    );
}

/// `StepCtx::derived` and `StepCtx::clear_info`: a step writes the derived rows of a calculator,
/// and clears the records of a register, of its own module only.
#[test]
fn a_closing_step_does_not_use_the_calculator_or_the_register_of_another_module() {
    let (mut t, org) = app();
    let r = t.close_month(json!({"org": org, "period": "2026-01"}));
    let s = step(&r, "nc_other.foreign_step");
    let said: Vec<(String, String)> = s["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["code"].as_str().unwrap().to_string(),
                d["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(said.len(), 2, "{s:#}");
    assert_eq!(said[0].0, "derived");
    assert!(
        said[0]
            .1
            .contains("пише похідні рухи калькулятора «nc_owner.calc» чужого модуля"),
        "{}",
        said[0].1
    );
    assert_eq!(said[1].0, "clear_info");
    assert!(
        said[1]
            .1
            .contains("вилучає записи регістру відомостей «nc_owner.info» чужого модуля"),
        "{}",
        said[1].1
    );
}

/// The accounting policy is a register of the core API (`info::CORE_API_REGISTERS`): a module
/// writes it through `policy.set` / `set_policy`, which check it and recalculate what depends on
/// it, never as a bare record. Another module's `set_info` and `delete_info_records` are rejected,
/// and nothing is written.
#[test]
fn a_module_does_not_write_the_accounting_policy_past_its_api() {
    let (mut t, org) = app();
    let before = t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}));
    let err = t.err("ncOther.policy", json!({"org": org}));
    assert!(
        err.message.contains("облікову політику пише лише API ядра"),
        "{}",
        err.message
    );
    let err = t.err("ncOther.policyDelete", json!({"org": org}));
    assert!(
        err.message.contains("облікову політику пише лише API ядра"),
        "{}",
        err.message
    );
    let after = t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}));
    assert_eq!(before, after);
}

/// A closing step that lifts the read-only mode of its connection itself (`PRAGMA query_only`
/// through `ReadCtx::conn`), writes a record with a context of its own and restores the mode is
/// rejected by the platform's write guard (`write_guard::authorize`): the step fails, nothing it
/// wrote remains, and the month stays open.
struct LiftingStep;

impl ClosingStep for LiftingStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "nc_owner.lifting_step"
    }
    fn label(&self) -> &str {
        "Знімає «лише читання»"
    }
    fn order(&self) -> u32 {
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        cx.test_conn().execute_batch("PRAGMA query_only = 0")?;
        let mut tx = engine::testing::write_ctx(cx.app(), cx.test_conn());
        tx.set_info(
            OWN_INFO,
            Some(org),
            period.first_day(),
            &[],
            json!({"note": "повз результат"}),
            None,
        )?;
        cx.test_conn().execute_batch("PRAGMA query_only = 1")?;
        Ok(StepOutcome::default())
    }
}

struct Lifter;

impl Module for Lifter {
    fn manifest(&self) -> Manifest {
        Manifest::new("nc_owner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.register(
            InfoRegisterDef::new(
                OWN_INFO,
                "Відомості власника",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .org_scoped()
            .value(FieldMeta::string("note", "Примітка")),
        );
        m.closing_step(LiftingStep);
    }
}

#[test]
fn a_closing_step_does_not_lift_the_read_only_mode_of_its_connection() {
    let mut t = TestApp::builder()
        .today(date("2027-01-20"))
        .module(Lifter)
        .build();
    let org = t.org("ТОВ «Тест»");
    let r = t.close_month(json!({"org": org, "period": "2026-01"}));
    let s = step(&r, "nc_owner.lifting_step");
    assert_eq!(s["status"], "ERROR", "{s:#}");
    assert_eq!(r["closed"], false, "{r:#}");
    let records: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM pri_core_info_records WHERE register = ?1",
            [OWN_INFO],
            |r| r.get(0),
        )?)
    });
    assert_eq!(records, 0);
}

/// A module whose register runs `f`.
struct With(fn(&mut ModuleBuilder<'_>));

impl Module for With {
    fn manifest(&self) -> Manifest {
        Manifest::new("nc_with", "Пробний модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn build_error(m: With) -> String {
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    b.add_module(&m);
    match b.build() {
        Ok(_) => panic!("the build must fail"),
        Err(e) => e.to_string(),
    }
}

/// A calculator's code is the source of every row it writes (`DerivedTx`): a calculator named
/// `primary` would write and delete the documents' own rows as «its own», and one named like a
/// closing step would do the same with that step's rows on the closing document. `build` rejects
/// both.
#[test]
fn a_calculator_does_not_take_the_source_of_the_rows_of_others() {
    let err = build_error(With(|m| {
        m.calculator(Quiet("primary"));
    }));
    assert!(
        err.contains(
            "D02 [nc_with] калькулятор «primary»: код зайнято джерелом рядків самих документів"
        ),
        "{err}"
    );
    let err = build_error(With(|m| {
        m.calculator(Quiet("nc_other.foreign_step"));
        m.closing_step(ForeignStep);
    }));
    assert!(
        err.contains(
            "D02 [nc_with] калькулятор «nc_other.foreign_step» має код кроку закриття «nc_other.foreign_step»"
        ),
        "{err}"
    );
}
