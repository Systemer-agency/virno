//! The accounting policy options of the financial statements (stored under the key `statements` of
//! the policy), one typed struct [`StatementsPolicy`].
//!
//! | Option | Values | Default | Basis |
//! |---|---|---|---|
//! | `cashFlowMethod` | `direct` / `indirect` | `direct` | НП(С)БО 1 (форма № 3 / № 3-н) |
//! | `elementsExclude` | sub-accounts of 94 left out of the elements | `["943"]` (the core's list `engine::costs::element::BYPASS_ACCOUNTS`) | МР № 433 п. 3.37 (собівартість реалізованих запасів у розділі III не наводиться) |
//! | `editionOverride` | `{form: edition}` | — | — |
//!
//! The interest paid is not an option («окремий вибір в наказі про облікову політику не
//! потрібний»): the cash flow statement chooses its line by the use of the borrowed money on the
//! contract card ([`crate::extensions::loan_use`]). Its clause 14.2 stays a fixed clause of the
//! order under the same key, because the number issued in epoch 8 is not freed before the window of
//! a new epoch.
//!
//! All of them are options on the policy form: `elementsExclude` is a list of accounts
//! (`FieldMeta::multiple`), and `editionOverride` is a composite option with a part for each form
//! that has more than one edition (each an enumeration of that form's editions). `policy.set`
//! validates the values against the metadata, and the only reader ([`StatementsPolicy::of`]) fills
//! in the metadata defaults.
//!
//! The set of forms (`reportingFramework`) is a field of the organization, not of the policy. The
//! rule «двох років поспіль» of the category is not an option: Закон № 996-XIV ст. 2 ч. 2 makes it
//! mandatory.

use std::collections::BTreeMap;

use engine::AccountingPolicy;
use engine::Visibility;
use engine::app::{Policy, PolicyEntry};
use engine::meta::FieldKind;
use engine::policy::PolicySection;
use engine::prelude::{FieldMeta, ModuleBuilder, PolicyOrderSection};
use engine::typed::{Account, DocFields, FieldEnum, FieldSet, FieldValue};
use engine::{Error, Result};
use serde_json::{Map, Value, json};

/// Section 14 «Фінансова звітність» of the order on the accounting policy (a new section takes a
/// number above every issued one).
pub const SECTION_NO: u16 = 14;

/// Registers the section of the order, its options ([`StatementsPolicy`], [`clauses`]) and the
/// fixed clause 14.2 on the interest paid.
///
/// Clause 14.1 is how the cash flow statement is drawn up. Under НП(С)БО 1 «Загальні вимоги до
/// фінансової звітності», розд. II п. 9, enterprises «можуть обрати спосіб складання звіту про рух
/// грошових коштів за прямим або непрямим методом»: the law gives this choice, so it is an element
/// of the accounting policy (redaction of 23.12.2025). The other options of the area are settings
/// of the forms, not methods of accounting, so they are numbered but not printed
/// (`#[option(org_setting)]`).
///
/// Clause 14.1 applies to an organization that draws up the full statements (`reportingFramework`
/// `FULL`, forms № 1–5). A micro or small enterprise draws up «скорочена за показниками фінансова
/// звітність у складі балансу та звіту про фінансові результати» (Закон № 996-XIV ст. 11 ч. 3, ред.
/// від 01.04.2026; НП(С)БО 1 розд. II п. 2, ред. від 23.12.2025), which is the forms № 1-м/2-м or
/// № 1-мс/2-мс of НП(С)БО 25 розд. I п. 1 and has no cash flow statement. It «може самостійно
/// визначати доцільність складання» the full set of НП(С)БО 1 (розд. II п. 2), and then the card
/// says `FULL`. So the order of an organization with the simplified statements prints 14.1 as «не
/// застосовується», under the same condition as the menu item of the form № 3
/// (`reports::common::placement`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(PolicyOrderSection::new(
        super::MODULE,
        SECTION_NO,
        "Фінансова звітність",
    )));
    m.policy(Policy::typed::<StatementsPolicy>(clauses));
    // Clause 14.2 is a fixed clause for a method that the program keeps in one way. It uses the key
    // of the former option `interestPaidActivity`, because an issued number keeps its key.
    m.policy(Policy::statement(
        super::MODULE,
        INTEREST_CLAUSE_NO,
        INTEREST_CLAUSE,
        "Сплачені відсотки за кредитами й позиками у звіті про рух грошових коштів відображати за використанням позикових коштів, зазначеним у договорі: в операційній діяльності — у статті «Сплачені відсотки» (непрямий метод) або «Інші витрачання» (прямий метод), у фінансовій діяльності — у статті «Витрачання на сплату відсотків»",
        // НП(С)БО 1 розд. II п. 4, додаток 3: the additional articles 3360 and 3585 (redaction of
        // 23.12.2025); the division by the use of the loan follows МР № 433 п. 4.7.11, 4.33
        // (recommendations, not a norm).
        Some(engine::Basis::verified(
            "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
            "розд. II п. 4, додаток 3",
            2025,
            12,
            23,
        )),
    ));
    // Clause 14.3 is the rule of section III of the form № 2 (НП(С)БО 16 п. 21, redaction of
    // 03.11.2020; МР № 433 п. 3.37, which are recommendations, not a norm).
    m.policy(
        Policy::statement(
            super::MODULE,
            3,
            "expenseElementsMethod",
            ELEMENTS_CLAUSE,
            Some(engine::Basis::verified(
                "НП(С)БО 16 «Витрати»",
                "п. 21",
                2020,
                11,
                3,
            )),
        )
        // Not printed: it is the source of the figures of a form, not a method of accounting.
        .unprinted(),
    );
}

/// Fixed clause 14.3. It keeps the number of the former option `expenseElementsMethod`, because no
/// number is freed before a new epoch.
pub const ELEMENTS_CLAUSE: &str = "Елементи операційних витрат у розділі III Звіту про фінансові результати визначати за дебетовими оборотами рахунків класів 8 і 9 разом, без внутрішнього обороту між ними (списання з рахунків класу 8 на рахунки класу 9 і 23 повторно не враховується), за будь-якої схеми рахунків витрат";

/// The number of the fixed clause of the interest paid in section 14 (the number of the former
/// option).
const INTEREST_CLAUSE_NO: u16 = 2;
/// The name of the fixed clause 14.2: the key `statements.interestPaidActivity` of the lock.
const INTEREST_CLAUSE: &str = "interestPaidActivity";

/// The clauses of the options: 14.1 `cashFlowMethod` (printed), then 14.3–14.5 in the order of
/// the fields (14.2 is the fixed clause of the interest paid).
pub fn clauses(_group: Option<&str>, meta: FieldMeta) -> PolicyEntry {
    let f = StatementsPolicy::F;
    let name = meta.name.clone();
    if name == f.cash_flow_method.name() {
        return meta
            .clause(1)
            .applies(Visibility::flag(engine::ProfileFlag::FullStatements))
            .norm_verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. II п. 9",
                2025,
                12,
                23,
            )
            .into();
    }
    // The clause number is the position of the option among the fields after `cashFlowMethod`, past
    // the fixed clause. Every option is a field; an entry that is not one gets no number.
    let Some((no, _)) = (INTEREST_CLAUSE_NO + 1..)
        .zip(StatementsPolicy::field_metas().into_iter().skip(1))
        .find(|(_, x)| x.name == name)
    else {
        return meta.into();
    };
    let meta = if name == f.elements_exclude.name() {
        // The default is the list of the core (`engine::costs::element::BYPASS_ACCOUNTS`).
        let hint = format!(
            "Собівартість реалізованих запасів у розділі III не наводиться (МР № 433 п. 3.37); не задано — {}",
            default_elements_exclude().join(", ")
        );
        meta.hint(&hint)
    } else {
        meta
    };
    meta.clause(no).into()
}

/// The metadata of the option `editionOverride`: a composite field with a part for each form that
/// has more than one edition (`1-м`, `2-м`, `1-мс`, `2-мс`), each an enumeration of that form's
/// editions. The calculation reads a value such as `{"1-м": "2026.1"}`. A form without a part has
/// only one edition.
fn edition_override(mut meta: FieldMeta) -> FieldMeta {
    let editions = super::edition::all();
    let mut forms: Vec<&str> = Vec::new();
    for e in editions {
        if !forms.contains(&e.form.as_str()) {
            forms.push(&e.form);
        }
    }
    forms.retain(|form| editions.iter().filter(|e| e.form == *form).count() > 1);
    forms.sort_by_key(|form| FORM_ORDER.iter().position(|f| f == form));
    meta.kind = FieldKind::Composite;
    meta.parts = forms
        .into_iter()
        .map(|form| {
            let mut of_form: Vec<&super::edition::Edition> =
                editions.iter().filter(|e| e.form == form).collect();
            of_form.sort_by_key(|e| e.valid_from);
            let labels: Vec<(String, String)> = of_form
                .iter()
                .enumerate()
                .map(|(n, e)| {
                    // The first edition of a form is in force from the start of the books; a date
                    // is shown where an edition replaced the previous one.
                    let from = if n == 0 {
                        String::new()
                    } else {
                        format!(" (з {})", kernel::format_date_ua(e.valid_from))
                    };
                    (
                        e.edition.clone(),
                        format!("№ {form} — видання {}{from}", e.edition),
                    )
                })
                .collect();
            let values: Vec<(&str, &str)> = labels
                .iter()
                .map(|(v, l)| (v.as_str(), l.as_str()))
                .collect();
            FieldMeta::enumeration(form, &format!("Форма № {form}"), &values)
                .hint("Не задано — видання, чинне на кінець звітного періоду")
        })
        .collect();
    meta
}

/// The order of the forms in the option `editionOverride`: the small and micro enterprises first.
const FORM_ORDER: [&str; 10] = ["1-м", "2-м", "1-мс", "2-мс", "1", "2", "3", "3-н", "4", "5"];

/// The editions of the forms that the policy names instead of those in force at the end of the
/// reporting period (`editionOverride`): form → edition. The metadata is a composite with a part
/// for each form that has more than one edition ([`edition_override`]); `policy.set` rejects a form
/// or an edition that the metadata does not offer, and `edition::select` rejects an edition of
/// another form.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EditionOverride(BTreeMap<String, String>);

impl EditionOverride {
    /// The edition named for a form.
    pub fn get(&self, form: &str) -> Option<&str> {
        self.0.get(form).map(String::as_str)
    }
}

impl FieldValue for EditionOverride {
    const KINDS: &'static [FieldKind] = &[FieldKind::Composite];

    fn field_meta(name: &str, label: &str) -> FieldMeta {
        edition_override(FieldMeta::new(name, label, FieldKind::Composite))
    }

    /// An object that maps forms to editions; blank (missing, `null`, `{}` or every part blank)
    /// gives `None`.
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        let o = match v {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::Object(o)) => o,
            Some(_) => {
                return Err(Error::field(
                    key,
                    format!("Поле «{key}»: очікується набір параметрів"),
                ));
            }
        };
        let mut out = BTreeMap::new();
        for (form, edition) in o {
            match edition {
                Value::Null => {}
                Value::String(s) if s.trim().is_empty() => {}
                Value::String(s) => {
                    out.insert(form.clone(), s.trim().to_string());
                }
                Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                    return Err(Error::field(
                        format!("{key}.{form}"),
                        format!("Форма № {form}: очікується код видання"),
                    ));
                }
            }
        }
        Ok(if out.is_empty() {
            None
        } else {
            Some(EditionOverride(out))
        })
    }

    fn write_value(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(k, v)| (k.clone(), Value::String(v.clone())))
                .collect::<Map<String, Value>>(),
        )
    }
}

/// The method of the cash flow statement (НП(С)БО 1 розд. II п. 9). No default of the type:
/// the default is in the metadata of the option.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CashFlowMethod {
    #[value(code = "DIRECT", label = "Прямим методом (форма № 3)")]
    Direct,
    #[value(code = "INDIRECT", label = "Непрямим методом (форма № 3-н)")]
    Indirect,
}

/// The activity in which the borrowed money of a contract is used. It sets the line of the cash
/// flow statement for the interest paid under the contract ([`crate::extensions::loan_use`]) and is
/// operating by default. It is a field of the contract card, not an option of the policy.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InterestActivity {
    /// МР № 433 п. 4.7.11: form № 3-н uses 3585 «Сплачені відсотки», and form № 3 uses 3190 «Інші
    /// витрачання» (п. 4.6.25).
    #[default]
    #[value(code = "OPERATING", label = "Операційна діяльність")]
    Operating,
    /// МР № 433 п. 4.33: 3360 «Витрачання на сплату відсотків» in both forms.
    #[value(code = "FINANCING", label = "Фінансова діяльність")]
    Financing,
}

/// The values of the former option `expenseElementsMethod` (a key kept off the form, read by
/// nothing): a database that stored one can still write its policy.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementsMethod {
    /// Classes 8 and 9 together («Компанії ведуть облік одночасно по класах 8 і 9»): the debit
    /// turnovers of 80–84 plus those of 23, 24 and 91–94 by corresponding account, without the
    /// internal transfers (the write-off of class 8 to 23 and 91–94 is not counted twice).
    /// `queries::compute::expense_elements` is the only rule.
    #[value(
        code = "AUTO",
        label = "За рахунками класів 8 і 9 разом (без подвійного рахунку)"
    )]
    Auto,
    #[value(code = "CLASS8", label = "За рахунками класу 8")]
    Class8,
    #[value(
        code = "CLASS9",
        label = "За рахунками класу 9 і кореспондуючими рахунками"
    )]
    Class9,
}

/// The section `statements` of the accounting policy: every option that the calculation reads is an
/// option on the policy form. These are `cashFlowMethod` (clause 14.1, an element) and the settings
/// of the forms, clauses 14.4–14.5 (the list of accounts `elementsExclude` and the composite
/// `editionOverride`). 14.2 and 14.3 are fixed clauses; the former `expenseElementsMethod` is a key
/// kept off the form.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "statements")]
pub struct StatementsPolicy {
    #[field(
        label = "Звіт про рух грошових коштів складати",
        hint = "Прямий або непрямий метод — на вибір (НП(С)БО 1 розд. II п. 9)",
        default_value(json!(CashFlowMethod::Direct.code()))
    )]
    #[option(element)]
    pub cash_flow_method: CashFlowMethod,
    /// The former option «Елементи операційних витрат (розділ III форми № 2)». It is not a choice:
    /// the elements are those the enterprise incurred, without the internal turnover (НП(С)БО 16
    /// п. 21; МР № 433 п. 3.37), whichever scheme of the cost accounts it keeps. Classes 8 and 9
    /// are taken together (the rule [`ElementsMethod::Auto`]), because «лише клас 8» under the
    /// scheme «лише клас 9», or the reverse, would leave section III empty. The key stays declared
    /// so that the policy of a database that set it can still be written; nothing reads its value,
    /// and clause 14.3 keeps its number ([`ELEMENTS_CLAUSE`]).
    #[field(label = "Елементи операційних витрат (не діє)")]
    #[option(
        internal,
        reason = "Не діє з 12.12.2026: елементи операційних витрат розділу III форми № 2 визначаються за рахунками класів 8 і 9 разом, без внутрішнього обороту, за будь-якої схеми рахунків витрат (НП(С)БО 16 п. 21; МР № 433 п. 3.37)"
    )]
    pub expense_elements_method: Option<ElementsMethod>,
    /// Sub-accounts of 94 left out of the elements. The default is the core's list (943, which
    /// bypasses class 8); `[]` (read as `None`) puts every sub-account in the elements.
    #[field(
        label = "Субрахунки 94, яких немає в елементах операційних витрат",
        default_value(json!(engine::costs::element::BYPASS_ACCOUNTS))
    )]
    #[option(org_setting)]
    pub elements_exclude: Option<Vec<Account>>,
    #[field(
        label = "Видання форм фінансової звітності",
        hint = "Видання форми замість чинного на кінець звітного періоду"
    )]
    #[option(org_setting)]
    pub edition_override: Option<EditionOverride>,
}

/// The default of `elementsExclude`: the accounts that bypass class 8 (`943`).
pub fn default_elements_exclude() -> Vec<String> {
    engine::costs::element::BYPASS_ACCOUNTS
        .iter()
        .map(|s| s.to_string())
        .collect()
}

impl StatementsPolicy {
    /// The options of a policy; `AccountingPolicy::section` is the only reader.
    pub fn of(policy: &AccountingPolicy) -> Result<StatementsPolicy> {
        policy.section::<StatementsPolicy>()
    }

    /// The sub-accounts of 94 left out of the elements of the operating expenses.
    pub fn excluded_accounts(&self) -> &[Account] {
        // saturate: if no accounts are set, there are none
        self.elements_exclude.as_deref().unwrap_or_default()
    }

    /// The edition named by the policy for a form, if any.
    pub fn edition_for(&self, form: &str) -> Option<&str> {
        self.edition_override.as_ref().and_then(|e| e.get(form))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::TypedRow;
    use serde_json::json;

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json("statements", section);
        p
    }

    /// Every key that the calculation reads is an option of the form, and the former
    /// `expenseElementsMethod` is the only internal key; 14.1 is the method of the cash flow
    /// statement, and 14.2 and 14.3 are the fixed clauses.
    #[test]
    fn every_key_read_is_an_option() {
        let uses = StatementsPolicy::options();
        assert_eq!(uses.len(), StatementsPolicy::field_metas().len());
        let internal: Vec<String> = uses
            .iter()
            .filter(|(_, u)| matches!(u, engine::policy::OptionUse::Internal { .. }))
            .map(|(f, _)| f.name.clone())
            .collect();
        assert_eq!(internal, ["expenseElementsMethod"]);
        let numbers: Vec<u16> = StatementsPolicy::field_metas()
            .into_iter()
            .map(|f| match clauses(None, f) {
                PolicyEntry::Numbered(n) => n.no,
                PolicyEntry::Plain(_) => 0,
            })
            .collect();
        assert_eq!(numbers, [1, 3, 4, 5]);
    }

    /// `editionOverride` has a part for each form with more than one edition, and its values are
    /// the editions of the form; `elementsExclude` is a list of accounts.
    #[test]
    fn the_composite_and_the_list_options() {
        let by = |name: &str| {
            StatementsPolicy::field_metas()
                .into_iter()
                .find(|o| o.name == name)
                .unwrap()
        };
        let editions = by("editionOverride");
        assert_eq!(editions.kind, FieldKind::Composite);
        let parts: Vec<&str> = editions.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(parts, ["1-м", "2-м", "1-мс", "2-мс"]);
        let values: Vec<&str> = editions.parts[0]
            .enum_values
            .iter()
            .flatten()
            .map(|v| v.value.as_str())
            .collect();
        assert_eq!(values, ["2026.1", "2027.1"]);
        assert!(by("elementsExclude").multiple);
        assert_eq!(by("elementsExclude").kind, engine::meta::FieldKind::Account);
    }

    #[test]
    fn options_and_defaults() {
        let s = StatementsPolicy::of(&policy(json!({
            "cashFlowMethod": "INDIRECT", "elementsExclude": ["943", " 942 "],
            "editionOverride": {"2-м": "2027.1"}
        })))
        .unwrap();
        assert_eq!(s.cash_flow_method, CashFlowMethod::Indirect);
        let codes: Vec<&str> = s.excluded_accounts().iter().map(Account::code).collect();
        assert_eq!(codes, ["943", "942"]);
        assert_eq!(s.edition_for("2-м"), Some("2027.1"));
        assert_eq!(s.edition_for("1-м"), None);
        let d = StatementsPolicy::of(&AccountingPolicy::default()).unwrap();
        assert_eq!(d.cash_flow_method, CashFlowMethod::Direct);
        assert_eq!(d.expense_elements_method, None);
        assert_eq!(d.edition_override, None);
        let codes: Vec<&str> = d.excluded_accounts().iter().map(Account::code).collect();
        assert_eq!(codes, default_elements_exclude());
        assert_eq!(codes, ["943"]);
        // `[]` puts every sub-account in the elements.
        let mut section = Map::new();
        section.write_explicit(StatementsPolicy::F.elements_exclude, Vec::new());
        let all = StatementsPolicy::of(&policy(Value::Object(section))).unwrap();
        assert!(all.excluded_accounts().is_empty());
        // The interest paid is not an option: the contract card sets it, operating by default.
        assert_eq!(InterestActivity::default(), InterestActivity::Operating);
    }

    /// An unknown value is an error of its field, not the default (`policy.set`
    /// refuses it by the metadata first).
    #[test]
    fn invalid_values_are_errors_of_their_fields() {
        let fields = |v: Value| -> Vec<String> {
            match StatementsPolicy::of(&policy(v)).unwrap_err() {
                Error::Validation { messages } => messages.into_iter().map(|e| e.field).collect(),
                e => panic!("{e}"),
            }
        };
        // The stored values as they are, under the names of the options.
        let stored = |pairs: Vec<(&str, Value)>| -> Value {
            Value::Object(pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect())
        };
        let f = StatementsPolicy::F;
        assert_eq!(
            fields(stored(vec![
                (f.cash_flow_method.name(), Value::from("x")),
                (f.edition_override.name(), Value::from("2026.1")),
            ])),
            [
                "policy.statements.cashFlowMethod",
                "policy.statements.editionOverride"
            ]
        );
        assert_eq!(
            fields(stored(vec![(
                f.edition_override.name(),
                stored(vec![("1-м", Value::from(2026))]),
            )])),
            ["policy.statements.editionOverride.1-м"]
        );
    }
}
