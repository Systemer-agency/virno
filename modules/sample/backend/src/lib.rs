//! `sample-module`: the sample over-ledger module, «План витрат за об'єктами (приклад)». The
//! accountant plans the monthly expenses of a cost object, and the report compares the plan with
//! the actual figures: the debit turnover of account 23 «Виробництво» (Інструкція № 291) by cost
//! object, read through `ledger.query.run` with the user's rights.
//!
//! It depends on `module-sdk` alone, so it cannot use any engine type. Its registrar offers no way
//! to write the books: the module cannot post, close or set the policy.
#![forbid(unsafe_code)]

mod plan;

use module_sdk::ExtensionRegistrar;
use module_sdk::decl::{
    AnalyticTypeDecl, AnalyticValues, FieldDecl, FieldKind, HelpPage, MethodDecl, Place,
    RegisterDecl, ReportDecl, SectionDecl,
};
use module_sdk::registrar::{ExtensionModule, ModuleManifest};

module_sdk::sdk_requirement!(pub SDK = "1.x");

pub const MODULE: &str = "sample";
/// The module's analytic type «Напрям»: it has its own list and may be a cost object.
pub const DIRECTION: &str = "sample.direction";
/// The register of the plan: organization × cost object × month → the planned amount.
pub const PLAN: &str = "sample.plan";
/// The report «План і факт витрат за об'єктами».
pub const PLAN_FACT: &str = "sample.plan_fact";
/// The module's menu section.
pub const SECTION: &str = "sample.plans";
/// The reading method of the plan and the fact.
pub const PLAN_FACT_GET: &str = "sample.planFact.get";
/// The command that writes the plan of a month.
pub const PLAN_SET: &str = "sample.plan.set";
/// The account of the fact: 23 «Виробництво» (Інструкція № 291 про застосування Плану рахунків).
pub const ACCOUNT: &str = "23";

/// The module.
pub struct SampleModule;

/// A code of the module: the constants above and the codes of the fields are valid codes
/// (`tests/plan_fact.rs` declares the module and finds no refusal).
#[expect(
    clippy::expect_used,
    reason = "a code is a constant of the module; a typo in it is a defect the tests of the module find"
)]
fn code<T: std::str::FromStr>(text: &str) -> T
where
    T::Err: std::fmt::Debug,
{
    text.parse().expect("a code of the module is a valid code")
}

fn field(code_text: &str, label: &str, kind: FieldKind, required: bool) -> FieldDecl {
    FieldDecl {
        code: code(code_text),
        label: label.to_string(),
        kind,
        required,
    }
}

fn reference(catalog: &str) -> FieldKind {
    FieldKind::Ref {
        catalog: catalog.to_string(),
    }
}

/// The parameters of the report and of the reading method: the organization and the period.
fn period_params() -> Vec<FieldDecl> {
    vec![
        field("org", "Організація", reference("organization"), true),
        field("from", "Початок періоду", FieldKind::Date, true),
        field("to", "Кінець періоду", FieldKind::Date, true),
    ]
}

/// What the module declares.
fn declare(r: &mut ExtensionRegistrar) {
    r.section(SectionDecl {
        code: code(SECTION),
        label: "План витрат".to_string(),
        order: 900,
    });
    r.analytic_type(AnalyticTypeDecl {
        code: code(DIRECTION),
        label: "Напрям".to_string(),
        values: AnalyticValues::OwnList,
        cost_object: true,
        hierarchy: false,
        place: Some(Place {
            section: SECTION.to_string(),
            order: 10,
        }),
    });
    r.register(RegisterDecl {
        code: code(PLAN),
        label: "План витрат за об'єктами".to_string(),
        periodic: true,
        dimensions: vec![
            field("org", "Організація", reference("organization"), true),
            field(
                "costObject",
                "Об'єкт витрат",
                reference("analytic_object"),
                true,
            ),
        ],
        resources: vec![field("amount", "Планова сума", FieldKind::Amount, true)],
    });
    r.report(
        ReportDecl {
            code: code(PLAN_FACT),
            label: "План і факт витрат за об'єктами".to_string(),
            params: period_params(),
            place: Some(Place {
                section: SECTION.to_string(),
                order: 20,
            }),
        },
        plan::PlanFactReport,
    );
    r.query(
        MethodDecl {
            name: code(PLAN_FACT_GET),
            label: "План і факт витрат за об'єктами".to_string(),
            params: period_params(),
        },
        plan::PlanFactQuery,
    );
    r.command(
        MethodDecl {
            name: code(PLAN_SET),
            label: "Запис плану витрат об'єкта на місяць".to_string(),
            params: vec![
                field("org", "Організація", reference("organization"), true),
                field(
                    "costObject",
                    "Об'єкт витрат",
                    reference("analytic_object"),
                    true,
                ),
                field(
                    "month",
                    "Місяць (будь-яка дата місяця)",
                    FieldKind::Date,
                    true,
                ),
                field("amount", "Планова сума", FieldKind::Amount, true),
            ],
        },
        plan::PlanSet,
    );
    r.help_page(HelpPage {
        // A page address uses dashes where the code has `_`.
        slug: code(&MODULE.replace('_', "-")),
        title: "План витрат за об'єктами (приклад)".to_string(),
        markdown: include_str!("../../docs/sample.md").to_string(),
    });
}

impl ExtensionModule for SampleModule {
    fn manifest(&self) -> ModuleManifest {
        ModuleManifest {
            code: code(MODULE),
            label: "План витрат за об'єктами (приклад)".to_string(),
            summary: "План витрат за об'єктами витрат на місяць і порівняння з фактом рахунку 23"
                .to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            sdk: SDK,
        }
    }

    fn register(&self, r: &mut ExtensionRegistrar) {
        declare(r);
    }
}
