//! Accounting policy options of the cash module: the `cash` section of the organization's dated
//! accounting policy. One typed structure, [`CashPolicy`], holds both the options of the policy
//! form and what the module reads: `{"cash": {"cashLimitControl": "ERROR", …}}`. An unknown value
//! is an error of the setting, not a silent default, because the accountant must see that the
//! policy says something the program does not understand (`policy.set` rejects it, reporting every
//! error at once, with paths `policy.cash.<name>`).

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};

/// Code of the module section of the policy.
pub const POLICY_KEY: &str = CashPolicy::KEY;

/// Registers the `cash` section of the accounting policy: typed options on the policy form, read by
/// a single reader that `policy.set` runs before it writes the policy. It reports every error at
/// once (1001, paths `policy.cash.<name>`).
pub fn register(m: &mut ModuleBuilder<'_>) {
    // Declares section 6 of the order on the accounting policy.
    m.policy(Policy::section(PolicyOrderSection::new(
        POLICY_KEY,
        6,
        SECTION_LABEL,
    )));
    m.policy(Policy::typed::<CashPolicy>(clauses));
    // Clause 6.5: НП(С)БО 21 п. 8 lets the enterprise determine the exchange difference on the date
    // of an operation «в її межах або за всією статтею (відповідно до облікової політики)»; the
    // program does it within the operation (`engine::fx::money`). The standard fixes both dates,
    // that of the operation and that of the balance, so they are not a clause (МР № 635 п. 1.3,
    // recommendations). The norm is checked against the redaction of 05.11.2024.
    m.policy(Policy::statement(
        POLICY_KEY,
        5,
        "exchangeDifferences",
        "Курсові різниці за монетарними статтями в іноземній валюті на дату здійснення господарської операції визначати в межах суми операції",
        Some(engine::Basis::verified(
            "НП(С)БО 21 «Вплив змін валютних курсів»",
            "п. 8",
            2024,
            11,
            5,
        )),
    ));
    // Clause 6.6: the first sentence of НП(С)БО 21 п. 5 sets the initial recognition at the NBU
    // rate at the start of the operation day. The second sentence lets the enterprise
    // («Підприємство може») record cashless operations «в сумі, визначеній в документах банку» (the
    // right exists since the redaction of наказ № 754 від 14.07.2014; наказ № 460 removed the
    // condition about the tax and customs law). The program always applies the first sentence and
    // has no option for the second, so the order names the choice that the standard leaves to the
    // enterprise (Закон № 996-XIV ст. 8 ч. 5). Checked against the redaction of 05.11.2024 on
    // 20.11.2026.
    m.policy(Policy::statement(
        POLICY_KEY,
        6,
        "fxInitialRecognition",
        "Операції в іноземній валюті під час первісного визнання відображати за офіційним курсом НБУ на початок дня дати операції; право відображати безготівкові операції в сумі, визначеній у документах банку, не застосовується",
        Some(engine::Basis::verified(
            "НП(С)БО 21 «Вплив змін валютних курсів»",
            "п. 5",
            2024,
            11,
            5,
        )),
    ));
}

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Банк і каса";

/// How a control that the law makes mandatory is enforced in documents.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    /// The document is posted; the API returns a warning and the closing step reports it.
    #[value(code = "WARNING", label = "Попередження")]
    Warning,
    /// The document is not saved as posted (validation error 1001).
    #[value(code = "ERROR", label = "Заборонити проведення")]
    Error,
    /// No check in documents (the closing step still reports the case).
    #[value(code = "OFF", label = "Не перевіряти в документах")]
    Off,
}

/// The account of the loss when currency is bought above the НБУ rate. Інструкція № 291, рах. 94:
/// on 942 «узагальнюється інформація про витрати на купівлю-продаж іноземної валюти, зокрема
/// від'ємна різниця між ціною купівлі-продажу іноземної валюти та її балансовою вартістю», while
/// 949 is for the expenses «які не знайшли відображення на інших субрахунках рахунку 94» (redaction
/// of 23.12.2025). So 949 is not a variant: a stored 949 reads as 942 ([`RETIRED`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LossAccount {
    #[value(
        code = "942",
        label = "942 «Витрати на купівлю-продаж іноземної валюти»"
    )]
    A942,
}

/// The values removed from the options of the section: a stored record reads the legal code,
/// `policy.set` writes it with a warning.
pub const RETIRED: &[engine::policy::RetiredValue] = &[engine::policy::RetiredValue {
    path: "currencyPurchaseLossAccount",
    from: "949",
    to: "942",
    why: "Інструкція № 291: від'ємна різниця між ціною купівлі-продажу іноземної валюти та її балансовою вартістю — субрахунок 942",
}];

/// The `cash` section of the accounting policy. Every field is an option of the policy form and a
/// clause of section 6 of the order under a permanent number ([`clauses`]). They are controls of
/// the program, not elements of the accounting policy, because the law sets each rule in only one
/// way (numbered, not printed).
#[derive(DocFields, PolicySection, Debug, Clone, Copy, PartialEq, Eq)]
#[policy(section = "cash", retired = RETIRED)]
pub struct CashPolicy {
    /// The cash settlement limit per day (п. 6 розд. II Положення НБУ № 148).
    #[field(
        label = "Гранична сума готівкових розрахунків за день",
        default_value(json!(Control::Warning.code())),
        hint = "10 000,00 грн між суб'єктами господарювання, 50 000,00 грн з фізичною особою (п. 6 розд. II Положення НБУ № 148)"
    )]
    #[option(org_setting, no_amounts)]
    pub cash_limit_control: Control,
    /// An advance to an accountable person who has not reported for the previous one
    /// (Положення НБУ № 148, розд. II).
    #[field(
        label = "Видача під звіт без звіту за попередній аванс",
        default_value(json!(Control::Warning.code())),
        hint = "Положення НБУ № 148, розд. II: наступний аванс — після звіту за попередній"
    )]
    #[option(org_setting, no_amounts)]
    pub accountable_control: Control,
    /// The account of the loss when currency is bought above the НБУ rate ([`LossAccount`]): the
    /// Instruction itself names the sub-account, 942.
    #[field(
        label = "Рахунок різниці, якщо валюту куплено дорожче за курс НБУ",
        default_value(json!(LossAccount::A942.code())),
        hint = "Інструкція № 291: від'ємна різниця купівлі валюти — субрахунок 942"
    )]
    #[option(org_setting, amounts)]
    pub currency_purchase_loss_account: LossAccount,
    /// A settlement in a foreign currency with a resident counterparty (Закон № 2473-VIII, ст. 5
    /// ч. 2: «усі розрахунки на території України проводяться виключно у гривні», except the
    /// operations of п. 1–6).
    #[field(
        label = "Розрахунки в іноземній валюті з резидентом",
        default_value(json!(Control::Warning.code())),
        hint = "Закон № 2473-VIII, ст. 5 ч. 2: розрахунки на території України — у гривні, крім операцій п. 1–6"
    )]
    #[option(org_setting, no_amounts)]
    pub resident_fx_control: Control,
}

/// The clauses of section 6 of the order, each option under a permanent number. Their norms are
/// those of the hints and are not yet checked against the primary sources for the order
/// (unverified), except those marked verified.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = CashPolicy::F;
    let name = o.name.clone();
    if name == f.cash_limit_control.name() {
        o.clause(1)
            .norm_verified("Положення НБУ № 148", "розд. II п. 6", 2024, 8, 29)
            .into()
    } else if name == f.accountable_control.name() {
        o.clause(2)
            .norm_verified("Положення НБУ № 148", "розд. II п. 19", 2024, 8, 29)
            .into()
    } else if name == f.currency_purchase_loss_account.name() {
        // Інструкція № 291 itself names the sub-account: 942 «зокрема від'ємна різниця між ціною
        // купівлі-продажу іноземної валюти та її балансовою вартістю». A method with only one
        // variant is not a clause (МР № 635 п. 1.3).
        o.clause(3).into()
    } else {
        // `residentFxControl`
        o.clause(4)
            .norm_verified("Закон № 2473-VIII", "ст. 5 ч. 2", 2026, 6, 26)
            .into()
    }
}

impl CashPolicy {
    /// Reads the options of an accounting policy through the only reader,
    /// `AccountingPolicy::section`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<CashPolicy>()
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

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(POLICY_KEY, section);
        p
    }

    /// The section as the database stores it: the option codes by field, including a retired or
    /// damaged code.
    fn stored(values: &[(&str, &str)]) -> AccountingPolicy {
        let mut row = Row::new();
        for (field, code) in values {
            row.insert((*field).to_string(), Value::String((*code).to_string()));
        }
        policy(Value::Object(row))
    }

    #[test]
    fn defaults_without_settings() {
        let p = CashPolicy::from_policy(&AccountingPolicy::default()).unwrap();
        assert_eq!(p.cash_limit_control, Control::Warning);
        assert_eq!(p.accountable_control, Control::Warning);
        // Інструкція № 291 names 942
        assert_eq!(p.currency_purchase_loss_account, LossAccount::A942);
        assert_eq!(p.resident_fx_control, Control::Warning);
    }

    #[test]
    fn options_of_the_section() {
        let f = CashPolicy::F;
        let p = CashPolicy::from_policy(&stored(&[
            (f.cash_limit_control.name(), "ERROR"),
            (f.currency_purchase_loss_account.name(), "949"),
            (f.accountable_control.name(), "OFF"),
            (f.resident_fx_control.name(), "ERROR"),
        ]))
        .unwrap();
        assert_eq!(p.cash_limit_control, Control::Error);
        assert_eq!(p.accountable_control, Control::Off);
        // 949 is retired: a stored record reads as 942
        assert_eq!(p.currency_purchase_loss_account, LossAccount::A942);
        assert_eq!(p.resident_fx_control, Control::Error);
    }

    #[test]
    fn invalid_values_are_reported_together_with_their_paths() {
        let f = CashPolicy::F;
        let e = CashPolicy::from_policy(&stored(&[
            (f.cash_limit_control.name(), "block"),
            (f.currency_purchase_loss_account.name(), "714"),
            (f.resident_fx_control.name(), "yes"),
        ]))
        .unwrap_err();
        let fields: Vec<String> = match e {
            Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
            e => panic!("{e}"),
        };
        assert_eq!(
            fields,
            [
                "policy.cash.cashLimitControl",
                "policy.cash.currencyPurchaseLossAccount",
                "policy.cash.residentFxControl"
            ]
        );
    }

    #[test]
    fn the_clauses_of_the_section() {
        let clauses: Vec<(String, u16, bool)> = CashPolicy::options()
            .into_iter()
            .filter_map(|(o, u)| match clauses(None, o) {
                PolicyEntry::Numbered(n) => Some((
                    n.field.name,
                    n.no,
                    matches!(
                        u,
                        engine::policy::OptionUse::Form {
                            class: engine::policy::OptionClass::OrgSetting,
                            setup: false,
                            group: false,
                            ..
                        }
                    ),
                )),
                PolicyEntry::Plain(_) => None,
            })
            .collect();
        assert_eq!(
            clauses,
            [
                ("cashLimitControl".to_string(), 1, true),
                ("accountableControl".to_string(), 2, true),
                ("currencyPurchaseLossAccount".to_string(), 3, true),
                ("residentFxControl".to_string(), 4, true)
            ]
        );
        assert_eq!(CashPolicy::field_metas().len(), 4);
    }
}
