//! `analytics.rule.set {org, validFrom, rules}` writes a new edition of an organization's analytics
//! rules from a date, with the rule of every type given. A type that is on before the date and not
//! given is turned off from that date. `crate::accounting::analytics::org::set_rules` handles the
//! ceiling of the core, the limit of the types and the entries after the date.

use crate::accounting::analytics::org::{TypeRule, set_rules};
use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::analytics::org_rules::{AccountRule, DefaultSource, Presence, RuleBody};
use crate::usecase::Command;

use super::rule_list::{RuleListOutput, rules_on};

crate::input! {
    #[derive(Debug)]
    pub struct RuleSetInput {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        rules: ["required", {"list_of_objects": {
            analyticType: ["required", "analytic_type_code"],
            enabled: ["required", "boolean"],
            accounts: {"list_of_objects": {
                mask: ["required", "account"],
                presence: ["required", {"one_of": Presence}],
            }},
            defaultValue: "uuid",
            defaultField: "string",
            derivedFromCostObject: [{"default": false}, "boolean"],
            derivedFromSubconto: "string",
        }}],
    }
}

crate::receipt! {
    /// What `analytics.rule.set` wrote: the edition of the organization's rules from the date.
    pub struct RulesWritten {
        pub org: kernel::Id,
        pub valid_from: chrono::NaiveDate,
    }
}

pub struct RuleSet;

impl Command for RuleSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const NAME: &'static str = "analytics.rule.set";
    /// The same permission as the accounting policy.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::accounting::access::SETUP);
    const DESCRIPTION: &'static str = "Нова редакція правил аналітики з дати";
    const DETAILS: &'static str = "Правило кожного названого виду з дати: рахунки з обов'язковістю, типове значення; вид, увімкнений раніше й не названий, з цієї дати вимикається. Рахунки — у межах стелі програми, до 8 видів одночасно; проводки після дати, яких нове правило не дозволяє, — відмова з переліком документів.";
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("validFrom", "Діє з"),
        ("rules", "Правила"),
        ("rules.analyticType", "Вид аналітики"),
        ("rules.enabled", "Увімкнено"),
        ("rules.accounts", "Рахунки"),
        ("rules.accounts.mask", "Рахунок"),
        ("rules.accounts.presence", "Наявність"),
        ("rules.defaultValue", "Типове значення"),
        ("rules.defaultField", "Типове значення з поля документа"),
        ("rules.derivedFromCostObject", "Похідний від об'єкта витрат"),
        (
            "rules.derivedFromSubconto",
            "Похідний від аналітики рахунку",
        ),
    ];
    type Input = RuleSetInput;
    type Output = RulesWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<RuleListOutput>()
    }

    /// The rules in force from the date, as `analytics.rule.list` returns them.
    fn respond(
        &self,
        done: &RulesWritten,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(rules_on(
            ctx,
            &done.org,
            done.valid_from,
        )?)?)
    }

    fn execute(&self, input: RuleSetInput, ctx: &mut WriteCtx<'_>) -> Result<RulesWritten> {
        let mut errors = Vec::new();
        let mut rules = Vec::new();
        for (i, r) in input.rules.into_iter().enumerate() {
            let code = match AnalyticTypeCode::parse(r.analytic_type.as_str()) {
                Ok(c) => c,
                Err(e) => {
                    errors.push(FieldError::new(format!("rules.{i}.analyticType"), e));
                    continue;
                }
            };
            let default = match (r.default_value, r.default_field) {
                (Some(v), None) => DefaultSource::Value { value: *v },
                (None, Some(f)) => DefaultSource::Field {
                    field: f.to_string(),
                },
                (None, None) => DefaultSource::None,
                (Some(_), Some(_)) => {
                    errors.push(FieldError::new(
                        format!("rules.{i}.defaultField"),
                        "Типове значення — або значення, або поле документа",
                    ));
                    continue;
                }
            };
            // With no accounts the type is used nowhere (a rule that turns it off).
            let accounts = r
                .accounts
                .into_iter()
                .flatten()
                .map(|a| AccountRule {
                    mask: a.mask.to_string(),
                    presence: a.presence.get(),
                })
                .collect::<Vec<_>>();
            rules.push(TypeRule {
                analytic_type: code,
                body: RuleBody {
                    enabled: r.enabled,
                    accounts,
                    default,
                    derived_from_cost_object: r.derived_from_cost_object,
                    derived_from_subconto: r.derived_from_subconto.map(|s| s.to_string()),
                },
            });
        }
        Error::check(errors)?;
        let from = *input.valid_from;
        set_rules(ctx, &input.org, from, rules)?;
        // The fields of the block «Аналітика» and the page of the rules read them again
        // (`analyticsFieldsProvider` of the client).
        ctx.notify(
            crate::audit::AuditEntity::Organization,
            *input.org,
            "SET_ANALYTICS_RULES",
        );
        Ok(RulesWritten {
            org: *input.org,
            valid_from: from,
        })
    }
}
