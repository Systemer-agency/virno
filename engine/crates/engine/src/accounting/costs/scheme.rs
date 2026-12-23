//! The cost accounting scheme of the accounting policy (`policy.costs.scheme`, dated with the
//! policy): whether the enterprise opens the class 8 «Витрати за елементами» accounts alongside
//! class 9. Every enterprise keeps class 9, while class 8 is its own decision (Інструкція № 291
//! розд. I абз. 6, ред. наказу Мінфіну № 226 від 31.05.2019; МР № 635 п. 2.1, 2.8: «застосування
//! класів 8 та 9» is an element of the accounting policy):
//!
//! | Value | Scheme | Closing class 8 |
//! |---|---|---|
//! | `CLASS9` | expenses on 23 and class 9 only | a manual entry on 80–84 is still written off (by the mapping) and reported as a departure from the policy |
//! | `CLASS8_AND_9` | expenses by elements on 80–84 first, then by functions on 23 and 91–94 | monthly 80–84 → 23 / 91–94 (Інструкція № 291 клас 8 абз. 5) |
//!
//! The former redaction of class 8 also had the scheme «лише клас 8 зі списанням на 79»; order
//! № 226 of 31.05.2019 excluded it, and it is not offered (it survives only in the simplified chart
//! of order № 186). An organization without the option (a database created before the option
//! existed, the accounting scenarios, the demo templates that do not choose) keeps `CLASS9`. A new
//! legal entity from the wizard «Нове підприємство» gets [`NEW_ORGANIZATION_SCHEME`], the only
//! place the default is set.

use chrono::NaiveDate;
use serde_json::json;

use crate::accounting::policy::{AccountingPolicy, PolicyReadExt};
use crate::app::CoreBuilder;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::policy::PolicySection;
use crate::typed::{DocFields, FieldEnum};
use kernel::Id;

/// The section of the policy (`policy.costs.*`).
pub const SECTION: &str = CostOptions::KEY;
/// The option of the scheme (`policy.costs.scheme`).
pub const OPTION: &str = CostOptions::F.scheme.name();
/// The policy option for writing class 8 off through the technical account 899
/// (`policy.costs.class8Transit`).
pub const TRANSIT_OPTION: &str = CostOptions::F.class8_transit.name();
/// Class 8 is written off through the technical account 899 unless the policy says otherwise:
/// «проводки потрібно робити не напряму, а через 899» (rather than the SAP-like approach, «закриття
/// з технічних рахунків, і перевірка баланса всього 8-го класу»). Інструкція № 291 describes the
/// write-off «у кореспонденції з рахунком 23 і рахунками класу 9» and has no account 89, so the
/// direct write-off remains an option of the policy (розд. I: «кореспонденції рахунків, що не
/// наведена в Інструкції, встановлюється підприємством»; unverified: the Plan provides for no new
/// synthetic account, only sub-accounts).
pub const DEFAULT_TRANSIT: bool = true;

/// The scheme of a new legal entity from the wizard «Нове підприємство» («Компанії ведуть облік
/// одночасно по класах 8 і 9. Це найправильніша схема для української звітності»). This is the only
/// place the default is set; change it here.
pub const NEW_ORGANIZATION_SCHEME: CostScheme = CostScheme::Class8And9;

/// The cost accounting scheme. The type has no default: the default of the option is in its
/// metadata ([`CostOptions`]), and a new legal entity from the wizard gets
/// [`NEW_ORGANIZATION_SCHEME`].
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostScheme {
    /// 23 and class 9 only.
    #[value(code = "CLASS9", label = "Лише клас 9 «Витрати діяльності»")]
    Class9,
    /// Class 8 by elements, written off monthly to 23 and 91–94.
    #[value(
        code = "CLASS8_AND_9",
        label = "Класи 8 і 9: витрати за елементами (80–84) зі списанням на 23, 91–94"
    )]
    Class8And9,
}

impl CostScheme {
    /// Whether the scheme keeps the expenses by elements on class 8.
    pub fn keeps_class8(self) -> bool {
        self == CostScheme::Class8And9
    }

    pub fn of(policy: &AccountingPolicy) -> Result<CostScheme> {
        Ok(policy.section::<CostOptions>()?.scheme)
    }
}

/// The section «Облік витрат» of the policy (`policy.costs.*`).
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "costs")]
pub struct CostOptions {
    /// An organization without the option (the accounting scenarios, the demo templates that do not
    /// choose) keeps `CLASS9`; the wizard asks for it.
    #[field(
        label = "Рахунки обліку витрат",
        default_value(json!("CLASS9")),
        hint = "Інструкція № 291, клас 8: витрата спершу на 80–84, закриття місяця списує її на 23, 91–94 (рахунок витрат документа чи відповідність); 80–84 без сальдо"
    )]
    // The use of classes 8 and 9 is an element of the policy (МР № 635 п. 2.1 абз. 8).
    #[option(element, setup)]
    pub scheme: CostScheme,
    #[field(
        label = "Клас 8 — через рахунок 899",
        default_value(json!(DEFAULT_TRANSIT)),
        hint = "Дт 899 Кт 80–84, Дт 23/91–94 Кт 899; інакше напряму"
    )]
    // Not an element of the accounting policy: it is processing technology and an additional system
    // of accounts (Закон № 996-XIV ст. 8 ч. 5 абз. 5), not a method (абз. 2). The balances and the
    // statements are the same, and 899 is zero after the closing.
    #[option(org_setting, no_amounts)]
    pub class8_transit: bool,
}

pub fn cost_scheme(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<CostScheme> {
    CostScheme::of(&ctx.policy(org, date)?)
}

/// Whether the policy writes class 8 off through the technical account 899 ([`DEFAULT_TRANSIT`]).
pub fn transit_of(policy: &AccountingPolicy) -> Result<bool> {
    Ok(policy.section::<CostOptions>()?.class8_transit)
}

/// Whether the organization writes class 8 off through 899 on the date.
pub fn class8_transit(ctx: &ReadCtx<'_>, org: &Id, date: NaiveDate) -> Result<bool> {
    transit_of(&ctx.policy(org, date)?)
}

/// Sets the scheme of a policy (the wizard «Нове підприємство»): the other option of the section
/// keeps its value.
pub fn set_scheme(policy: &mut AccountingPolicy, scheme: CostScheme) -> Result<()> {
    let mut options = policy.section::<CostOptions>()?;
    options.scheme = scheme;
    policy.set_section(&options);
    Ok(())
}

/// Registers the options on the policy form: section 2 of the order on the accounting policy.
pub(super) fn register(app: &mut CoreBuilder<'_>) {
    app.policy(crate::app::Policy::section(
        crate::platform::policy::PolicyOrderSection::new(SECTION, 2, "Облік витрат"),
    ));
    app.policy(crate::app::Policy::typed::<CostOptions>(|_, f| {
        let f2 = CostOptions::F;
        if f.name == f2.scheme.name() {
            // «Рахунки класу 9 … ведуться всіма підприємствами з відкриттям за власним рішенням
            // рахунків класу 8» (Інструкція № 291, розд. I абз. 6, ред. від 23.12.2025)
            f.clause(1)
                .norm_verified("Інструкція № 291", "розд. I абз. 6", 2025, 12, 23)
                // A new legal entity: classes 8 and 9; a record without the option reads the
                // default of the metadata, class 9.
                .default_by(crate::platform::policy::ProfileDefault(|p| {
                    (!p.holds(crate::ProfileFlag::Fop))
                        .then(|| json!(NEW_ORGANIZATION_SCHEME.code()))
                }))
                .into()
        } else {
            // 899 is not an account of the Plan: the enterprise «затверджує … технологію обробки
            // облікової інформації, додаткову систему рахунків і регістрів аналітичного обліку»
            // (Закон № 996-XIV ст. 8 ч. 5 абз. 5, redaction of 01.04.2026). So it is a setting of
            // the organization, numbered 2.2 and not printed as an element of the policy (абз. 2):
            // the balances and the statements are the same either way.
            f.clause(2)
                .norm_verified("Закон № 996-XIV", "ст. 8 ч. 5 абз. 5", 2026, 4, 1)
                .into()
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scheme_of_the_policy() {
        let mut p = AccountingPolicy::default();
        assert_eq!(CostScheme::of(&p).unwrap(), CostScheme::Class9);
        set_scheme(&mut p, CostScheme::Class8And9).unwrap();
        assert_eq!(
            serde_json::to_value(&p).unwrap()["costs"]["scheme"],
            json!("CLASS8_AND_9")
        );
        assert_eq!(CostScheme::of(&p).unwrap(), CostScheme::Class8And9);
        assert!(CostScheme::Class8And9.keeps_class8());
        assert!(!CostScheme::Class9.keeps_class8());
        // Through 899 unless the policy says otherwise.
        assert!(transit_of(&p).unwrap());
        let direct: AccountingPolicy =
            serde_json::from_value(json!({"costs": {"class8Transit": false}})).unwrap();
        assert!(!transit_of(&direct).unwrap());
    }
}
