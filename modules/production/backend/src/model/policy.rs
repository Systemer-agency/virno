//! Options of the production accounting policy: the `production` section of the policy, one typed
//! structure [`ProductionPolicy`]; every option the module reads is an option of the policy form.
//!
//! ```json
//! {"production": {"defaultDivision": "<id>",
//!   "outputValuation": "PLANNED_THEN_ACTUAL", "fixedOverheadMethod": "CAPACITY_RATIO",
//!   "defectExcessAccount": "901", "maxLevel": 5}}
//! ```
//!
//! Whether the module runs for an organization is not a policy option: it is decided
//! (`engine::closing::applicability::module_runs`) by the organization's profile flag
//! `hasProduction` or its posted production documents up to the end of the month (the data of the
//! area).
//!
//! * `outputValuation`: the only method in this release. The output is valued at the planned cost
//!   during the month and corrected to the actual cost at its end (НП(С)БО 9 п. 21; МР 2 п. 2.20).
//!   Without a planned cost the output is received in quantity at zero.
//! * `fixedOverheadMethod`: `CAPACITY_RATIO` (k = min(1, Cфакт / Cнорм)) or `NORMATIVE_RATE` (rate
//!   = normative fixed overhead / normal capacity) (НП(С)БО 16 п. 16).
//! * `defectExcessAccount`: where losses from defects above the norms go. It is 901 for a division
//!   producing goods and 903 for a division of works and services, decided by the kind of its
//!   output, not by this option (НП(С)БО 16 п. 11; Інструкція № 291, субрах. 901, 903). The value
//!   903 is retired ([`RETIRED`]).

use crate::rules::notices::ProductionNotice;
use engine::acc;
use engine::app::{Policy, PolicyEntry};
use engine::core_catalogs::{DivisionData, DivisionKind};
use engine::kinds::Division;
use engine::notice::Notice;
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Kind, Ref};
use engine::{PolicyCheckRequest, PolicyIssues};

/// Method of allocating the fixed overhead (НП(С)БО 16 п. 16). No default of the type:
/// the default is the metadata of the option ([`ProductionPolicy`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixedOverheadMethod {
    /// k = min(1, actual / normal capacity); allocated F × k, the rest to the cost of sales.
    #[value(
        code = "CAPACITY_RATIO",
        label = "За коефіцієнтом нормальної потужності"
    )]
    CapacityRatio,
    /// rate = normative fixed overhead / normal capacity; allocated min(F, rate × actual).
    #[value(code = "NORMATIVE_RATE", label = "За нормативною ставкою")]
    NormativeRate,
}

/// Where a division producing goods books its defect losses above the norms (НП(С)БО 16 п. 11):
/// субрах. 901 «Собівартість реалізованої готової продукції» of Інструкція № 291. A division of
/// works and services books them to 903, by the kind of its output.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefectExcessAccount {
    #[value(code = "901", label = "901 — собівартість готової продукції")]
    FinishedGoods,
}

impl DefectExcessAccount {
    /// The account of the entry.
    pub fn account(self) -> engine::typed::Account {
        match self {
            DefectExcessAccount::FinishedGoods => acc::COST_OF_FINISHED_GOODS_SOLD.account(),
        }
    }
}

/// The values removed from the options of the section: a stored record reads the legal code,
/// `policy.set` writes it with a warning.
pub const RETIRED: &[engine::policy::RetiredValue] = &[engine::policy::RetiredValue {
    path: "defectExcessAccount",
    from: "903",
    to: "901",
    why: "Інструкція № 291: собівартість реалізованої готової продукції — субрахунок 901; підрозділ робіт і послуг програма веде на 903 сама",
}];

/// How the output is valued. The only method in this release: at the planned cost during the month,
/// corrected to the actual cost at its end (НП(С)БО 9 п. 21; МР 2 п. 2.20).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputValuation {
    #[value(
        code = "PLANNED_THEN_ACTUAL",
        label = "За плановою собівартістю з коригуванням до фактичної"
    )]
    PlannedThenActual,
}

/// The `production` section of the accounting policy: every option the module reads is an option of
/// the policy form, and each is a clause of section 5 of the order under a permanent number
/// ([`clauses`]). Clauses 5.1, 5.3 and 5.5 are settings of the closing steps, not elements of the
/// accounting policy: they are numbered but not printed.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "production", check = ProductionPolicy::problems_of, retired = RETIRED)]
pub struct ProductionPolicy {
    /// The division for entries on 23 / 91 that have none.
    #[field(
        label = "Типовий підрозділ",
        meta = crate::model::fields::division_choices,
        hint = "Куди потрапляють проводки на 23 і 91 без підрозділу (зарплата, амортизація, послуги)"
    )]
    #[option(org_setting)]
    pub default_division: Option<Ref<Division>>,
    #[field(
        label = "Розподіл постійних ЗВВ",
        default_value(json!(FixedOverheadMethod::CapacityRatio.code())),
        hint = "НП(С)БО 16 п. 16: нерозподілені постійні ЗВВ — у собівартість реалізації"
    )]
    #[option(element)]
    pub fixed_overhead_method: FixedOverheadMethod,
    /// Not an element of the accounting policy: НП(С)БО 16 п. 11 sends the costs above the norms to
    /// the cost of sales in only one way, and the sub-account follows the kind of the output
    /// (Інструкція № 291: 901 for finished goods, 903 for works and services), not the enterprise's
    /// choice.
    #[field(
        label = "Рахунок наднормативного браку",
        default_value(json!(DefectExcessAccount::FinishedGoods.code())),
        hint = "НП(С)БО 16 п. 11: наднормативні втрати не входять у собівартість продукції"
    )]
    #[option(org_setting, amounts)]
    // not-a-cost-address: an account chosen by the rule of the output kind (901 / 903), not the
    // place where an expense goes; «Типовий підрозділ» is a default for the documents
    pub defect_excess_account: DefectExcessAccount,
    /// The only method; without a planned cost the output is received in quantity at zero.
    #[field(
        label = "Оцінка випуску",
        default_value(json!(OutputValuation::PlannedThenActual.code())),
        hint = "НП(С)БО 9 п. 21: облік випуску за нормативними затратами з приведенням до фактичних наприкінці місяця"
    )]
    #[option(element)]
    pub output_valuation: OutputValuation,
    /// Deepest closing level of divisions (1…5, [`ProductionPolicy::problems_of`]).
    #[field(
        label = "Найглибший рівень закриття підрозділів",
        default_value(json!(5)),
        hint = "Від 1 до 5"
    )]
    #[option(org_setting)]
    pub max_level: i64,
}

impl ProductionPolicy {
    /// The section of a policy, read by the one reader, `AccountingPolicy::section`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<ProductionPolicy>()
    }

    /// The rules of the section beyond the metadata of one option: the range of `maxLevel`.
    fn problems_of(&self) -> Vec<FieldError> {
        if (1..=MAX_CLOSING_LEVEL).contains(&self.max_level) {
            return Vec::new();
        }
        vec![FieldError::new(
            Self::F.max_level.name(),
            format!(
                "Облікова політика: найглибший рівень закриття = {} — допустимо від 1 до {MAX_CLOSING_LEVEL}",
                self.max_level
            ),
        )]
    }
}

/// The deepest closing level of divisions the module has.
pub const MAX_CLOSING_LEVEL: i64 = 5;

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Виробництво";

/// Section 5 of the order on the accounting policy; an organization without production gets
/// it as «не застосовується».
pub fn order_section() -> PolicyOrderSection {
    // The section applies as its module does (`App::policy_section_applies`).
    PolicyOrderSection::new(crate::model::MODULE, 5, SECTION_LABEL)
}

/// The clauses of section 5 of the order: each option under a permanent number; the norms are
/// checked against the primary sources.
pub fn clauses(_: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = ProductionPolicy::F;
    let name = o.name.clone();
    if name == f.default_division.name() {
        o.clause(1).into()
    } else if name == f.fixed_overhead_method.name() {
        o.clause(2)
            .norm_verified("НП(С)БО 16 «Витрати»", "п. 16", 2020, 11, 3)
            .into()
    } else if name == f.defect_excess_account.name() {
        o.clause(3)
            .norm_verified("НП(С)БО 16 «Витрати»", "п. 11", 2020, 11, 3)
            .into()
    } else if name == f.output_valuation.name() {
        o.clause(4)
            .norm_verified("НП(С)БО 9 «Запаси»", "п. 21", 2023, 1, 1)
            .into()
    } else {
        // `maxLevel`
        o.clause(5).into()
    }
}

/// Registers the section on the policy form: its options are checked by `policy.set` with the
/// reader of [`ProductionPolicy`], the default division by [`check`].
pub fn register_options(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::typed::<ProductionPolicy>(clauses));
}

/// The `policy.set` check of the section that needs the database: it catches a default division
/// that is not a division of the organization. The section reader ([`ProductionPolicy`]) checks the
/// values of the options.
pub fn check(
    ctx: &dyn PostingReads,
    req: &PolicyCheckRequest<'_>,
    issues: &mut PolicyIssues,
) -> Result<()> {
    // The section reader rejects the errors of the section.
    let Ok(p) = ProductionPolicy::from_policy(req.policy) else {
        return Ok(());
    };
    if let Some(division) = p.default_division
        && let Some(item) = ctx.catalog_item_opt(&division.id())?
    {
        let path = format!(
            "policy.{}.{}",
            ProductionPolicy::KEY,
            ProductionPolicy::F.default_division.name()
        );
        if item.catalog_type != Division::CODE {
            issues.error(
                path,
                "Типовий підрозділ має бути елементом довідника «Підрозділи»",
            );
        } else if item.org.is_some_and(|o| o != req.org) {
            issues.error(
                path,
                format!("Підрозділ «{}» належить іншій організації", item.name),
            );
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        } else if item.data_draft::<DivisionData>().value.kind == Some(DivisionKind::Auxiliary) {
            // The entries without a division are costs of the main production.
            issues.notice(
                Notice::new(
                    ProductionNotice::DefaultDivisionAuxiliary,
                    format!(
                        "Підрозділ «{}» — допоміжний: проводки без підрозділу стануть витратами допоміжного виробництва",
                        item.name
                    ),
                )
                .at(path),
            );
        }
    }
    Ok(())
}

/// The production policy of an organization on a date.
pub fn production_policy(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<ProductionPolicy> {
    ProductionPolicy::from_policy(&ctx.policy(org, date)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::TypedRow;

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(ProductionPolicy::KEY, section);
        p
    }

    #[test]
    fn defaults_and_explicit_options() {
        let p = ProductionPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(p.default_division, None);
        assert_eq!(p.fixed_overhead_method, FixedOverheadMethod::CapacityRatio);
        assert_eq!(p.defect_excess_account.account().code(), "901");
        assert_eq!(p.output_valuation, OutputValuation::PlannedThenActual);
        assert_eq!(p.max_level, 5);
        let f = ProductionPolicy::F;
        let mut section = Row::new();
        section.write(f.fixed_overhead_method, FixedOverheadMethod::NormativeRate);
        section.write(f.max_level, 3);
        // 903 is retired: a stored record reads as 901
        section.insert("defectExcessAccount".into(), json!("903"));
        let p = ProductionPolicy::from_policy(&policy(Value::Object(section))).unwrap();
        assert_eq!(p.fixed_overhead_method, FixedOverheadMethod::NormativeRate);
        assert_eq!(p.defect_excess_account.account().code(), "901");
        assert_eq!(p.max_level, 3);
    }

    /// A wrong option is an error of the section with its path (all reported at once), not a
    /// fallback to the default.
    #[test]
    fn wrong_options_are_errors_with_their_paths() {
        let fields = |v: Value| -> Vec<String> {
            match ProductionPolicy::from_policy(&policy(v)).unwrap_err() {
                Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
                e => panic!("{e}"),
            }
        };
        let f = ProductionPolicy::F;
        let mut section = Row::new();
        for (field, v) in [
            (f.fixed_overhead_method.name(), "magic"),
            (f.defect_excess_account.name(), "949"),
            (f.output_valuation.name(), "actual"),
            (f.default_division.name(), "x"),
        ] {
            section.insert(field.to_string(), Value::from(v));
        }
        let mut wrong = fields(Value::Object(section));
        wrong.sort();
        assert_eq!(
            wrong,
            [
                "policy.production.defaultDivision",
                "policy.production.defectExcessAccount",
                "policy.production.fixedOverheadMethod",
                "policy.production.outputValuation",
            ]
        );
        let level = |n: i64| {
            let mut section = Row::new();
            section.write_explicit(ProductionPolicy::F.max_level, n);
            Value::Object(section)
        };
        assert_eq!(fields(level(9)), ["policy.production.maxLevel"]);
        assert_eq!(fields(level(0)), ["policy.production.maxLevel"]);
    }

    /// Every option the module reads is on the form, in the order of the clauses.
    #[test]
    fn every_option_of_the_section_is_on_the_form() {
        use engine::typed::FieldSet;
        let uses = ProductionPolicy::options();
        assert_eq!(uses.len(), ProductionPolicy::field_metas().len());
        let names: Vec<&str> = uses.iter().map(|(f, _)| f.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "defaultDivision",
                "fixedOverheadMethod",
                "defectExcessAccount",
                "outputValuation",
                "maxLevel"
            ]
        );
    }
}
