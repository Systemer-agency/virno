//! Accounting-policy options of the assets module: the section `assets` of the organization's dated
//! accounting policy, one typed structure [`AssetsPolicy`] that both gives the options of the
//! policy form and is read by the module:
//!
//! ```json
//! {"assets": {"assetThreshold": "20000.00", "mnmaMethod": "100", "yearBasis": "REPORTING"}}
//! ```
//!
//! * `assetThreshold`: the cost limit of fixed assets in accounting (НП(С)БО 7 п. 5.2). A cheaper
//!   object is a low-value non-current tangible asset. Blank means the tax cost limit of ПКУ
//!   пп. 14.1.138 in force on the date (the norm `assets.tax_threshold`: 20 000 грн since
//!   23.05.2020), not a number in the code ([`AssetsPolicy::threshold_on`]);
//! * `mnmaMethod`: `100` (default) or `50_50`, the depreciation of low-value assets (НП(С)БО 7
//!   п. 27, [`MnmaMethod`]). The register of tax groups 10, 11 follows it too: these groups are not
//!   fixed assets of ПКУ пп. 14.1.138 and take no part in the differences of ст. 138, so there is
//!   no separate tax method;
//! * `yearBasis`: `reporting` (default) or `usage`, the years of the annual amount of the
//!   reducing-balance methods (П(С)БО 7 п. 26 «на початок звітного року»).
//!
//! The core declares none of these options, so no other module reads them. The option
//! `taxMnmaMethod` (`100` / `50_50`) was removed (`OWNER`); its key is an unknown option of the
//! section like any other.
use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::DocFields;

use crate::domain::method::{MnmaMethod, YearBasis};

/// The section `assets` of the accounting policy: one structure with the options of the policy form
/// and what the module reads (`AccountingPolicy::section`), each a clause of section 8 of the order
/// under a permanent number ([`clauses`]).
#[derive(DocFields, PolicySection, Debug, Clone, Copy, PartialEq)]
#[policy(section = "assets", check = AssetsPolicy::problems_of)]
pub struct AssetsPolicy {
    /// The cost limit of fixed assets (НП(С)БО 7 п. 5.2): an object cheaper than it is a low-value
    /// non-current tangible asset. `None` means blank, that is, the tax limit on the date
    /// ([`AssetsPolicy::threshold_on`]). The metadata has no default, since a default would hide
    /// the tax limit of the date (6 000 грн before 23.05.2020).
    #[field(
        label = "Вартісна межа необоротних активів, грн",
        hint = "Об'єкти дешевші за межу — малоцінні необоротні матеріальні активи (НП(С)БО 7 п. 5.2)"
    )]
    #[option(element, setup)]
    pub asset_threshold: Option<Amount>,
    /// Accounting method of low-value assets (НП(С)БО 7 п. 27); the tax depreciation register of
    /// the groups 10, 11 follows it too.
    #[field(
        label = "Амортизація МНМА",
        default_value(json!(MnmaMethod::Full.code())),
        hint = "Метод амортизації малоцінних необоротних матеріальних активів (НП(С)БО 7 п. 27)"
    )]
    #[option(element, setup)]
    pub mnma_method: MnmaMethod,
    /// The years of the annual amount of the reducing-balance methods (П(С)БО 7 п. 26).
    #[field(
        label = "Роки для методів зменшення залишкової вартості",
        default_value(json!(YearBasis::Reporting.code())),
        hint = "Річна сума амортизації — від залишкової вартості на початок звітного року (НП(С)БО 7 п. 26) чи року використання об'єкта"
    )]
    #[option(element)]
    pub year_basis: YearBasis,
}

/// Key of the module's section of the policy.
pub const POLICY_KEY: &str = AssetsPolicy::KEY;

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Необоротні активи";

/// Section 8 of the order on the accounting policy. An organization without fixed assets gets it as
/// «не застосовується»: the section applies when its module does (`engine::assets::applies`,
/// `App::policy_section_applies`) and has no condition of its own.
pub fn order_section() -> PolicyOrderSection {
    PolicyOrderSection::new(POLICY_KEY, 8, SECTION_LABEL)
}

/// Clause 8.2 of the order: the law gives several methods of depreciation (НП(С)БО 7 п. 26) and the
/// module keeps the choice in one way: per object, in its card
/// ([`crate::domain::method::METHODS`]). МР № 635 п. 2.1 (recommendations) names the methods of
/// depreciation as an element of the policy; what the law fixes in one way (monthly accrual from
/// the month after commissioning, п. 29) is not a clause (п. 1.3). The norm is checked against the
/// redaction of 29.07.2022: п. 26 (the five methods of fixed assets «крім інших необоротних
/// матеріальних активів»), п. 27 (for the objects of пп. 5.2 only the straight-line and the
/// production method; low-value assets and library funds have a clause of their own, 8.4
/// `mnmaMethod`) and п. 28 (the enterprise chooses the method itself). Intangible assets take the
/// same methods by НП(С)БО 8 п. 27 (redaction of 17.02.2023). The text follows п. 27, and the card
/// rejects the other three methods for the accounts 113–117 (an accounting scenario covers this).
fn register_statements(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::statement(
        POLICY_KEY,
        2,
        "depreciation",
        "Метод амортизації основних засобів і нематеріальних активів обирати для кожного об'єкта під час введення в експлуатацію й зазначати в його інвентарній картці: прямолінійний, зменшення залишкової вартості, прискореного зменшення залишкової вартості, кумулятивний або виробничий; для інших необоротних матеріальних активів, крім малоцінних необоротних матеріальних активів і бібліотечних фондів, — прямолінійний або виробничий",
        Some(engine::Basis::verified(
            "НП(С)БО 7 «Основні засоби»",
            "п. 26–28",
            2022,
            7,
            29,
        )),
    ));
}

/// What the order says of a blank `assetThreshold` (8.3): the limit the program applies then.
pub const ASSET_THRESHOLD_BY_TAX: &str =
    "як вартісна межа пп. 14.1.138 ПКУ, чинна на дату введення об'єкта в експлуатацію";

/// The clauses of section 8 of the order, each option under a permanent number: 8.1 `yearBasis`,
/// 8.3 `assetThreshold` and 8.4 `mnmaMethod`. The norms of 8.3 and 8.4 are checked against the text
/// as amended on 29.07.2022.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = AssetsPolicy::F;
    let name = o.name.clone();
    if name == f.asset_threshold.name() {
        o.clause(3)
            .norm_verified("НП(С)БО 7 «Основні засоби»", "п. 5.2", 2022, 7, 29)
            // If blank, the tax cost limit in force on the date applies (a dated norm, not a number
            // in the code; `AssetsPolicy::threshold_on`), and the order says so instead of «не
            // встановлено».
            .value_note("null", ASSET_THRESHOLD_BY_TAX)
            .into()
    } else if name == f.mnma_method.name() {
        o.clause(4)
            .norm_verified("НП(С)БО 7 «Основні засоби»", "п. 27", 2022, 7, 29)
            .into()
    } else {
        o.clause(1)
            // The choice comes from the standard itself: п. 26 пп. 2, 3 speak of «залишкової
            // вартості об'єкта на початок звітного року», п. 29 абз. 2 of «суми амортизації за
            // повний рік корисного використання» (redaction of 29.07.2022).
            .norm_verified("НП(С)БО 7 «Основні засоби»", "п. 26, 29", 2022, 7, 29)
            .into()
    }
}

/// Registers the section: section 8 of the order, the typed options and the fixed clause 8.2.
/// `policy.set` and `org.create` refuse a section the reader refuses (paths `policy.assets.…`).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(order_section()));
    m.policy(Policy::typed::<AssetsPolicy>(clauses));
    register_statements(m);
}

impl AssetsPolicy {
    /// The cost limit of fixed assets in accounting on `date`: the option of the policy or, if it
    /// is blank, the tax cost limit of ПКУ пп. 14.1.138 in force on the date (the norm
    /// `assets.tax_threshold`). Before the first version of the norm (ПКУ розд. III applies from
    /// 01.04.2011) the limit has to be entered in the policy.
    pub fn threshold_on(&self, ctx: &dyn PostingReads, date: Date) -> Result<Amount> {
        if let Some(a) = self.asset_threshold {
            return Ok(a);
        }
        crate::model::groups::TAX_THRESHOLD
            .on(ctx, date)?
            .ok_or_else(|| {
                Error::business(format!(
                    "На {} податкову вартісну межу основних засобів (пп. 14.1.138 ПКУ) не задано: укажіть вартісну межу необоротних активів в обліковій політиці (розділ «{SECTION_LABEL}»)",
                    kernel::format_date_ua(date)
                ))
            })
    }

    /// The options of an accounting policy (the only reader, `AccountingPolicy::section`).
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<AssetsPolicy>()
    }

    /// The rules of the section beyond the metadata of a single option.
    fn problems_of(&self) -> Vec<FieldError> {
        if self.asset_threshold.is_some_and(|a| a.is_negative()) {
            return vec![FieldError::new(
                Self::F.asset_threshold.name(),
                "Поріг суттєвості для ОЗ не може бути від'ємним",
            )];
        }
        Vec::new()
    }

    /// Options of an organization on a date.
    pub fn for_org(ctx: &dyn engine::BoundedReads, org: &Id, date: Date) -> Result<Self> {
        Self::from_policy(&ctx.policy(org, date)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    /// The section as the database stores it: the values of the options by their fields, a retired
    /// or damaged value included.
    fn stored(values: &[(&str, Value)]) -> Value {
        Value::Object(
            values
                .iter()
                .map(|(field, v)| ((*field).to_string(), v.clone()))
                .collect(),
        )
    }

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, section);
        p
    }

    #[test]
    fn defaults_and_overrides() {
        let a = AssetsPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(a.year_basis, YearBasis::Reporting);
        assert_eq!(a.mnma_method, MnmaMethod::Full);
        assert_eq!(a.asset_threshold, None);
        // An accounting scenario covers the values of the options and their rejections.
        let f = AssetsPolicy::F;
        let a = AssetsPolicy::from_policy(&policy(stored(&[(
            f.year_basis.name(),
            Value::from("USAGE"),
        )])))
        .unwrap();
        assert_eq!(a.year_basis, YearBasis::Usage);
        let a = AssetsPolicy::from_policy(&policy(stored(&[
            (f.asset_threshold.name(), Value::from("25000.00")),
            (f.mnma_method.name(), Value::from("50_50")),
        ])))
        .unwrap();
        assert_eq!(a.asset_threshold, Some("25000.00".parse().unwrap()));
        assert_eq!(a.mnma_method, MnmaMethod::Half);
    }

    #[test]
    fn every_problem_is_reported_with_its_path() {
        let fields = |v: Value| -> Vec<(String, String)> {
            match AssetsPolicy::from_policy(&policy(v)).unwrap_err() {
                Error::Validation { messages } => {
                    messages.into_iter().map(|e| (e.field, e.message)).collect()
                }
                e => panic!("{e}"),
            }
        };
        let f = AssetsPolicy::F;
        let one = |field: &str, v: &str| stored(&[(field, Value::from(v))]);
        let e = fields(one(f.year_basis.name(), "fiscal"));
        assert_eq!(e[0].0, "policy.assets.yearBasis");
        assert!(e[0].1.contains("fiscal"), "{e:?}");
        assert_eq!(
            fields(one(f.asset_threshold.name(), "-1")),
            [(
                "policy.assets.assetThreshold".to_string(),
                "Поріг суттєвості для ОЗ не може бути від'ємним".to_string()
            )]
        );
        assert_eq!(
            fields(one(f.mnma_method.name(), "30"))[0].0,
            "policy.assets.mnmaMethod"
        );
    }

    /// Every option the module reads is on the form; the wizard asks for the threshold and the МНМА
    /// method.
    #[test]
    fn every_option_is_on_the_form() {
        let uses: Vec<(String, engine::policy::OptionUse)> = AssetsPolicy::options()
            .into_iter()
            .map(|(f, u)| (f.name, u))
            .collect();
        let form = |setup| engine::policy::OptionUse::Form {
            class: engine::policy::OptionClass::Element,
            setup,
            group: false,
            amounts: None,
        };
        assert_eq!(
            uses,
            [
                ("assetThreshold".to_string(), form(true)),
                ("mnmaMethod".to_string(), form(true)),
                ("yearBasis".to_string(), form(false)),
            ]
        );
    }

    #[test]
    fn the_clauses_of_the_section() {
        let clauses: Vec<(String, u16)> = AssetsPolicy::field_metas()
            .into_iter()
            .filter_map(|o| match clauses(None, o) {
                PolicyEntry::Numbered(n) => Some((n.field.name, n.no)),
                PolicyEntry::Plain(_) => None,
            })
            .collect();
        assert_eq!(
            clauses,
            [
                ("assetThreshold".to_string(), 3),
                ("mnmaMethod".to_string(), 4),
                ("yearBasis".to_string(), 1)
            ]
        );
    }
}
