//! An organization's accounting policy as the platform sees it: a generic record with a validity
//! date (the information register [`ACCOUNTING_POLICY`]) read as JSON with typed accessors
//! ([`Policy`]), the options of the module sections shown on the policy form (`meta.policyOptions`)
//! and the issues that a policy check reports. The typed view of the accounting core
//! (`AccountingPolicy`), the checks that `policy.set` runs and the `policy.*` use cases belong to
//! the accounting layer.
//!
//! Every module keeps its options under its own code, only in the nested form (`policy.set` moves a
//! flat `"module.name"` key into its section):
//! `{"payroll": {"nightPercent": 20}, "inventory": {"nrvTestPeriod": "QUARTER"}}`. One typed reader
//! reads a section ([`section`]).
//!
//! * [`AppBuilder::policy_option`](crate::AppBuilder::policy_option) declares one option with a
//!   [`FieldMeta`]. `policy.set` checks its value against the metadata (kind, enumeration,
//!   account), reporting the path `policy.<module>.<name>`, and the client draws it on the policy
//!   form. An option of a flat section (`PolicyOrderSection::flat`) is a top-level key of the
//!   record: a field of the accounting core's typed policy, or a key of its `extra`
//!   (`fxNonOperatingAccounts`, checked against the metadata as well). A list of values is an
//!   option with `FieldMeta::multiple`, and a set of named values is a composite option
//!   (`FieldKind::Composite` with its parts; `statements.editionOverride`): both are on the form.
//! * [`PolicyKey`] declares a key of the record that is not a field of the form (a field of a typed
//!   section kept off it with its reason, `#[option(internal, reason)]`; the reason is its hint),
//!   with the same metadata (label, hint, type). `policy.set` rejects every key that is neither an
//!   option nor a declared key ([`unknown_keys`], 1001 `UNKNOWN_FIELD`). A nested structure is now
//!   a group of options on the form (`closing.doubtfulDebts`, [`section`]).
//! * `AppBuilder::policy_check` (an extension of the accounting layer) registers a check of the
//!   whole policy for rules the metadata cannot express (ст. 108 КЗпП: night work at least 20 %;
//!   ПКУ пп. 137.5: a payer over 40 mln may not keep a yearly period). Errors reject the policy
//!   (1001 with every field together), warnings are returned next to the saved policy.
//!
//! **The accounting policy order** («Наказ про облікову політику»). An option is a clause of the
//! order under a permanent number `section.clause` ([`PolicyClause`]): a module declares its
//! section ([`PolicyOrderSection`], `app.policy_section`) and numbers its options
//! (`FieldMeta::boolean(..).clause(3)`, `app.policy_clause`). The order states what the law leaves
//! to the enterprise (Методичні рекомендації № 635 п. 1.3, which are recommendations rather than a
//! requirement: methods with more than one variant in the normative acts, and estimates; a method
//! that the law fixes in one way is not a clause). So a method that has several variants in the law
//! but only one in the program is a fixed clause ([`PolicyStatement`]), and an option on which the
//! law leaves no choice has no clause (`app.policy_option`). The number belongs to the option, not
//! to the printed form: an option that the order does not print (a setting of the organization,
//! [`OptionClass::OrgSetting`]) or prints in a reference appendix
//! ([`PolicyOrderSection::appendix`]) is numbered all the same. The numbers are issued once per
//! format epoch: the lock of the clauses and its test reject a changed, reused or missing number. A
//! removed option frees its number only in the window of a new epoch, where the numbering starts
//! anew without gaps.

pub mod section;

pub use section::{
    OptionClass, OptionUse, PolicySection, RetiredValue, group_meta, is_group, normalize_flat_keys,
    read_group, read_section, retire, with_defaults, write_group, write_section,
};

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::ctx::ReadCtx;
use crate::error::{FieldError, Result};
use crate::meta::FieldMeta;
use crate::platform::integrity::Basis;
use crate::platform::ledger::info::ACCOUNTING_POLICY;
use crate::platform::meta::sections::{ProfileFacts, Visibility};

/// The policy record of an organization on a date: the stored JSON object (empty when nothing is
/// set), read by key. The layer above reads it into its typed view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Policy {
    /// The `valid_from` of the record in force (`None` if nothing is set on the date).
    pub valid_from: Option<NaiveDate>,
    pub(crate) value: Map<String, Value>,
}

impl Policy {
    /// The stored record (the accounting layer reads it into `AccountingPolicy`; a section is
    /// read only by `AccountingPolicy::section`).
    pub fn record(&self) -> &Map<String, Value> {
        &self.value
    }

    /// The edition that set the option `field` of the section `T`, used as the source of an
    /// explanation (`kernel::trace::Source::policy`), not as the value: the date of this record if
    /// it stores a value of the option, or `None` if the option is not set and takes the default
    /// from its metadata, which belongs to no edition. Read the value itself with
    /// `AccountingPolicy::section::<T>()`: the typed owner of the record looks it up by the key of
    /// `T`, so a module needs no string key.
    pub fn set_from<T: PolicySection>(&self, field: &str) -> Option<NaiveDate> {
        debug_assert!(
            T::use_of(field).is_some(),
            "{field} is not an option of the section {}",
            T::KEY
        );
        let stored = if T::FLAT {
            self.value.get(field)
        } else {
            self.value.get(T::KEY).and_then(|s| s.get(field))
        };
        stored
            .is_some_and(|v| !v.is_null())
            .then_some(self.valid_from)
            .flatten()
    }

    /// Whether the flag of the accounting core that turns off negative balance control for a
    /// register (`RegisterDef::unless_policy("allowNegativeStock")`) is set. `App::build` rejects a
    /// register whose flag is not a boolean option of the flat core section, so the key is a
    /// top-level boolean of the record; `false` if not set.
    pub fn negative_allowed(&self, flag: &str) -> crate::error::Result<bool> {
        // An unset flag is off: negative balance control is the rule, and allowing negative
        // balances is a choice the policy records (`allowNegativeStock` defaults to false). A
        // stored value that is not a flag is an error naming the option, rather than silently
        // leaving the control on.
        Ok(
            crate::fields::value::boolean(flag, NEGATIVE_FLAG_LABEL, self.value.get(flag))?
                // saturate: an unset flag is off (the default of the option, above)
                .unwrap_or(false),
        )
    }
}

impl Policy {
    /// The policy from a stored record of [`ACCOUNTING_POLICY`] valid from `from`. The policy form
    /// writes an object, and `null` sets nothing. Any other value is a damaged record: the result
    /// is an error naming its edition, not a policy with nothing set.
    pub(crate) fn of_record(from: NaiveDate, value: &Value) -> Result<Policy> {
        let value = match value {
            Value::Object(m) => m.clone(),
            Value::Null => Map::new(),
            Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
                return Err(crate::error::Error::internal(format!(
                    "облікова політика з {} пошкоджена: запис не є набором параметрів",
                    kernel::format_date_ua(from)
                )));
            }
        };
        Ok(Policy {
            valid_from: Some(from),
            value,
        })
    }
}

impl ReadCtx<'_> {
    /// The policy record of an organization in force on a date (empty when nothing is set).
    pub fn policy_record(&self, org: &Id, date: NaiveDate) -> Result<Policy> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "policy_record");
        match self.slice_last(ACCOUNTING_POLICY, Some(org), date, &[])? {
            None => Ok(Policy::default()),
            Some(rec) => Policy::of_record(rec.period, &rec.value),
        }
    }
}

/// Problems a module check found: errors reject the policy, warnings do not.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PolicyIssues {
    pub errors: Vec<FieldError>,
    /// Notices of catalogues only ([`PolicyIssues::notice`]).
    pub warnings: crate::notice::Notices,
}

impl PolicyIssues {
    /// An error with a field path such as `policy.payroll.nightPercent`.
    pub fn error(&mut self, field: impl Into<String>, message: impl Into<String>) -> &mut Self {
        self.errors.push(FieldError::new(field, message));
        self
    }

    /// A notice from a catalogue on a policy field (`policy.payroll.nightPercent`). Its kind in the
    /// catalogue decides the effect: an information or a warning lets the policy be saved; an error
    /// or a notice to confirm rejects it, with the code, cause and action from the catalogue (as
    /// [`crate::DocChecks::notice`]).
    pub fn notice(&mut self, n: crate::notice::Notice) -> &mut Self {
        if n.refuses() {
            self.errors.push(n.into_field_error());
        } else {
            self.warnings.put(n);
        }
        self
    }

    /// Takes the field errors of a [`crate::Error::Validation`] (a module that already
    /// validates its section, e.g. `PayrollPolicy::from_policy`); any other error is returned.
    pub fn absorb(&mut self, result: Result<()>) -> Result<()> {
        match result {
            Ok(()) => Ok(()),
            Err(crate::Error::Validation { messages }) => {
                self.errors.extend(messages);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }
}

/// An option of a section of the policy (`meta.policyOptions`).
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyOption {
    /// Key of the section: the module code, or the key of a section of the accounting core.
    pub module: String,
    /// Title of the section for the group header of the form.
    pub module_label: String,
    /// The option; its name is the key inside the section.
    pub field: FieldMeta,
    /// The value is a top-level key of the policy (`policy.<name>`), not of a section
    /// `policy.<module>.<name>`: an option of the accounting core.
    // [`PolicyOrderSection::flat`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat: bool,
    /// The clause of the accounting policy order; `None` if the option is not a clause: a detail of
    /// the order itself (its number, date, place) or an option on which the law leaves no choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clause: Option<PolicyClause>,
    // The class: the form groups by it (plain comments here and below: the schema of `meta.model`
    // keeps its budget).
    pub class: OptionClass,
    // The wizard asks for it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub setup: bool,
    // The group that holds the value: `policy.<module>.<group>.<name>` (`doubtfulDebts`:
    // `policy.closing.doubtfulDebts.method`); if none, the value is a key of the section.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The label of the group (`schema:Policy` uses it as the title of the group's object).
    #[serde(skip)]
    #[schemars(skip)]
    pub group_label: Option<String>,
    /// The typical value of a new organization by its profile ([`PolicyOption::default_for`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub profile_default: Option<ProfileDefault>,
    /// A setting of the organization changes the amounts (`#[option(org_setting, amounts)]`):
    /// its finite values are justified like those of an element.
    #[serde(skip)]
    #[schemars(skip)]
    pub amounts: Option<bool>,
}

/// The typical value of an option that depends on the profile of a new organization (a typical
/// value is declared only once, at its option). The function reads the facts of the profile, of an
/// organization on a date (`ProfileOn`) or of the wizard's draft, and returns the value; `None`
/// means the default from the metadata. Declared with [`NumberedOption::default_by`].
#[derive(Clone, Copy)]
pub struct ProfileDefault(pub fn(&dyn ProfileFacts) -> Option<Value>);

impl std::fmt::Debug for ProfileDefault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProfileDefault")
    }
}

impl PartialEq for ProfileDefault {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl PolicyOption {
    /// The name of the option's clause in the lock file, `section.name`. For the numbered option of
    /// a group it is the key of the group, since the clause covers the whole group
    /// (`closing.doubtfulDebts`, 12.4 in words).
    pub fn clause_key(&self) -> String {
        match &self.group {
            Some(g) => format!("{}.{g}", self.module),
            None => format!("{}.{}", self.module, self.field.name),
        }
    }

    /// The typical value of the option for a new organization with the profile `facts` (the wizard,
    /// `org.create`, `setup.profileDefault.get`): the value from the option's rule
    /// ([`ProfileDefault`]) if it gives one, else the default from its metadata, which is what a
    /// record without the option reads. This is the only declaration: no other place in the program
    /// spells out a typical value of an option.
    pub fn default_for(&self, facts: &dyn ProfileFacts) -> Option<Value> {
        self.profile_default
            .and_then(|d| (d.0)(facts))
            .or_else(|| self.field.default.clone())
    }

    /// The path of the option in the policy object (`policy.inventory.nrvTestPeriod`;
    /// `policy.inventoryMethod` for an option of a flat section;
    /// `policy.closing.doubtfulDebts.method` for an option of a group).
    pub fn path(&self) -> String {
        format!("policy.{}", self.key())
    }

    /// The key of the choice form for the option's values (`policy:<key>`): the section, or the
    /// group inside it (`closing.doubtfulDebts`), whose values a condition of choice reads.
    pub fn form_key(&self) -> String {
        match &self.group {
            Some(g) => format!("{}.{g}", self.module),
            None => self.module.clone(),
        }
    }

    /// The path inside the record, without `policy.` (`closing.doubtfulDebts.method`).
    pub fn key(&self) -> String {
        match (&self.group, self.flat) {
            (_, true) => self.field.name.clone(),
            (Some(g), false) => format!("{}.{g}.{}", self.module, self.field.name),
            (None, false) => format!("{}.{}", self.module, self.field.name),
        }
    }

    /// The object the value lives in: the record itself (a flat option), its section, the group
    /// inside the section.
    pub fn holder_in<'p>(&self, policy: &'p Map<String, Value>) -> Option<&'p Map<String, Value>> {
        if self.flat {
            return Some(policy);
        }
        let section = policy.get(&self.module)?.as_object()?;
        match &self.group {
            None => Some(section),
            Some(g) => section.get(g)?.as_object(),
        }
    }

    /// The value of the option in a policy object (`None` if the key is absent or `null`).
    pub fn value_in<'p>(&self, policy: &'p Map<String, Value>) -> Option<&'p Value> {
        self.holder_in(policy)?
            .get(&self.field.name)
            .filter(|v| !v.is_null())
    }
}

/// A section of the accounting policy order: the clauses of one policy section under a permanent
/// number and a title.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyOrderSection {
    /// Key of the section in the policy (`payroll`); the lock file names clauses by it.
    pub key: String,
    /// Permanent number of the section in the order.
    pub no: u16,
    /// Title of the section in the order.
    pub title: String,
    /// The options of the section are top-level keys of the policy record.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flat: bool,
    /// The organizations the section applies to, by their profile; for the others the order
    /// prints the section as «не застосовується».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    /// A note printed under the title of the section (what its clauses are when they are not
    /// elements of the accounting policy).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// Whether the order prints the section; if `false`, the section and its clauses keep their
    /// numbers but are left out of the order.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub printed: bool,
    /// The section is a reference appendix to the order, printed after its signatures: what
    /// the enterprise adopted elsewhere and the calculation applies (the conditions of pay),
    /// not elements of the accounting policy.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub appendix: bool,
}

fn yes() -> bool {
    true
}

fn is_true(v: &bool) -> bool {
    *v
}

impl PolicyOrderSection {
    pub fn new(key: &str, no: u16, title: &str) -> Self {
        PolicyOrderSection {
            key: key.to_string(),
            no,
            title: title.to_string(),
            flat: false,
            applies: None,
            note: String::new(),
            printed: true,
            appendix: false,
        }
    }

    /// The section is a reference appendix to the order.
    pub fn appendix(mut self) -> Self {
        self.appendix = true;
        self
    }

    /// A note printed under the section title.
    pub fn note(mut self, note: &str) -> Self {
        self.note = note.to_string();
        self
    }

    /// Sets whether the order prints the section (its numbers stay issued either way).
    pub fn printed(mut self, printed: bool) -> Self {
        self.printed = printed;
        self
    }

    /// The options of the section are top-level keys of the policy record (`policy.<name>`).
    pub fn flat(mut self) -> Self {
        self.flat = true;
        self
    }

    /// The section applies to the organizations whose profile satisfies the condition.
    pub fn applies(mut self, when: Visibility) -> Self {
        self.applies = Some(when);
        self
    }
}

/// The clause of the order an option is printed as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyClause {
    /// `section.clause` (`9.3`): permanent, never reused.
    pub number: String,
    /// The key of the order section that prints the clause: the section of the option, or another
    /// section of the order ([`NumberedOption::of_section`]).
    pub section: String,
    /// Number of the clause inside its section.
    #[serde(skip)]
    pub no: u16,
    /// The norm the option comes from, printed after the clause.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub norm: Option<Basis>,
    /// Whether the order prints the clause; if `false`, the option keeps its number but is left out
    /// of the order (a setting of the organization, [`OptionClass::OrgSetting`]).
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub printed: bool,
    /// What the order adds to a chosen value: the policy form shows the note as soon as the
    /// value is chosen, before the policy is saved.
    // [`NumberedOption::value_note`], [`NumberedOption::value_warning`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub value_notes: Vec<ValueNote>,
    // The text of the clause in the order, for when the label of the option on the form does not
    // name the method (`retail.markupScope`, [`NumberedOption::order_text`]); if none, the label of
    // the option is used (not a doc comment: the schema of `api.module meta` has a size budget)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order_text: Option<String>,
    /// The organizations the clause applies to, by their profile ([`NumberedOption::applies`]); for
    /// the others the order prints it as «не застосовується», like a clause hidden by its
    /// condition. Not a field of the form: the policy form shows the option to every organization.
    #[serde(skip)]
    #[schemars(skip)]
    pub applies: Option<Visibility>,
    /// A decision of the taxpayer, not an element of the accounting policy (Закон № 996-XIV
    /// ст. 1): the order prints it in its last block «Податковий облік (рішення
    /// платника податків)» under its permanent number (the class [`OptionClass::TaxChoice`]).
    #[serde(skip)]
    #[schemars(skip)]
    pub tax_decision: bool,
    /// The value of the clause in words, read from the section of the record, for an element whose
    /// options are several fields of the form (the method, the groups, the period and the accounts
    /// of the reserve for doubtful debts, 12.4): [`NumberedOption::describe`].
    #[serde(skip)]
    #[schemars(skip)]
    pub describe: Option<DescribeValue>,
}

impl PolicyClause {
    /// What the order adds to the value `value` of the option.
    pub fn value_note(&self, value: &Value) -> Option<&str> {
        let text = match value.as_str() {
            Some(s) => s.to_owned(),
            None => value.to_string(),
        };
        self.value_notes
            .iter()
            .find(|n| n.value == text)
            .map(|n| n.note.as_str())
    }
}

/// What the order adds to one value of an option (`clause.valueNotes[]`): the legal ground for that
/// choice, or what the program does when the option is not set (`"null"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ValueNote {
    /// The JSON text of the value: `"false"`, `"AVERAGE"`, `"null"` (a string value as it is).
    pub value: String,
    /// The text, printed in the order after the value.
    pub note: String,
    /// `WARNING`: the choice needs the accountant's attention (the policy form shows the note as a
    /// warning). Absent: the note is for reference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<NoteTone>,
}

/// The tone of a [`ValueNote`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum NoteTone {
    /// The choice needs the accountant's attention: the law allows it only to some enterprises, or
    /// it understates an amount.
    Warning,
}

/// An option with the number of its clause, as a module declares it
/// (`FieldMeta::….clause(3).norm("КЗпП", "ст. 108")`).
#[derive(Debug, Clone, PartialEq)]
pub struct NumberedOption {
    /// Number of the clause inside its section.
    pub no: u16,
    pub field: FieldMeta,
    pub norm: Option<Basis>,
    /// The section of the order the clause is printed in when it is not the section the value
    /// is kept in.
    pub section: Option<String>,
    /// What the option is ([`NumberedOption::class`]). `None` means the class that its field
    /// declares in a typed section (`#[option(…)]`), else an element.
    pub class: Option<OptionClass>,
    /// What the order adds to a chosen value.
    pub value_notes: Vec<ValueNote>,
    /// The text of the clause in the order ([`NumberedOption::order_text`]).
    pub order_text: Option<String>,
    /// The organizations the clause applies to ([`NumberedOption::applies`]).
    pub applies: Option<Visibility>,
    /// The value of the clause in words ([`NumberedOption::describe`]).
    pub describe: Option<DescribeValue>,
    /// The wizard of a new organization asks for the option ([`NumberedOption::setup`]).
    pub setup: bool,
    /// A setting of the organization the reference appendix prints
    /// ([`NumberedOption::printed_in_appendix`]).
    pub printed_in_appendix: bool,
    /// The typical value by the profile of a new organization ([`NumberedOption::default_by`]).
    pub profile_default: Option<ProfileDefault>,
    /// Whether an organization setting in an untyped section changes the amounts
    /// ([`NumberedOption::amounts`]; for a typed section, `OptionUse::Form::amounts`).
    pub amounts: Option<bool>,
}

impl NumberedOption {
    /// Whether an organization setting of an untyped section (`class(OrgSetting)`) changes the
    /// amounts of a tax, a contribution or an entry: the counterpart of the `amounts` /
    /// `no_amounts` mark of a typed section.
    pub fn amounts(mut self, amounts: bool) -> Self {
        self.amounts = Some(amounts);
        self
    }

    /// Prints the clause in the section `section` of the order, while the value stays in the policy
    /// section where the option is registered (the conditions of pay of the payroll section are
    /// printed apart from its elements of the accounting policy).
    pub fn of_section(mut self, section: &str) -> Self {
        self.section = Some(section.to_string());
        self
    }

    /// The class of an option of an untyped section (the accounting core): an element of the policy
    /// (the default); a decision of the taxpayer, which the order prints in its block of tax
    /// decisions; or a setting of the organization, numbered but not printed, because the law
    /// leaves no choice for it or it is a control of the program. The number belongs to the option,
    /// not to the printed form. An option of a typed section takes the class of its field.
    pub fn class(mut self, class: OptionClass) -> Self {
        self.class = Some(class);
        self
    }

    /// The rule for the typical value of the option for a new organization by its profile; the
    /// program reads it from no other place ([`PolicyOption::default_for`]).
    pub fn default_by(mut self, rule: ProfileDefault) -> Self {
        self.profile_default = Some(rule);
        self
    }

    /// A setting of the organization (not an element of the policy) that the reference appendix of
    /// the order prints: a condition of pay adopted by the enterprise (13.1–13.3) or a rule of the
    /// HR calculation (10.3–10.6). Without this, a setting is numbered but not printed, even in an
    /// appendix; an element and a decision of the taxpayer are printed regardless.
    pub fn printed_in_appendix(mut self) -> Self {
        self.printed_in_appendix = true;
        self
    }

    /// The wizard of a new organization asks for an option of an untyped section (the accounting
    /// core: the method of inventories) when no default is safe for every profile. An option of a
    /// typed section takes this from its field (`#[option(…, setup)]`).
    pub fn setup(mut self) -> Self {
        self.setup = true;
        self
    }

    /// Makes the order print the value of the clause in words, read from the section of the record
    /// (`{name: …}` of the section). It is for an element made of several options of the form, such
    /// as the method, the groups, the period and the accounts of the reserve for doubtful debts
    /// (12.4).
    pub fn describe(mut self, describe: DescribeValue) -> Self {
        self.describe = Some(describe);
        self
    }

    /// The clause applies to the organizations whose profile satisfies the condition. For the
    /// others the order prints it as «не застосовується» and keeps its number, as with a section
    /// that does not apply ([`PolicyOrderSection::applies`]) or a clause hidden by its condition
    /// (`visibleWhen`). The method of the cash flow statement means nothing to an organization that
    /// does not prepare that statement (14.1, the simplified statements of НП(С)БО 25).
    pub fn applies(mut self, when: Visibility) -> Self {
        self.applies = Some(when);
        self
    }

    /// The order states the clause with `text` instead of the option label, for a label written for
    /// the form («Середній відсоток торгової націнки») that does not name the method the enterprise
    /// chose (20.1). The order prints «<text>: <value>».
    pub fn order_text(mut self, text: &str) -> Self {
        self.order_text = Some(text.to_string());
        self
    }

    /// The text the order adds after the value `value` (its JSON text: `"false"`, `"YEAR"`): the
    /// legal ground for that choice. For `"null"`, it is the text the order prints when the option
    /// is not set and has no default: what the program does then.
    pub fn value_note(mut self, value: &str, note: &str) -> Self {
        self.value_notes.push(ValueNote {
            value: value.to_string(),
            note: note.to_string(),
            tone: None,
        });
        self
    }

    /// [`NumberedOption::value_note`] for a choice that needs the accountant's attention: the
    /// policy form shows the note as a warning (`tone: WARNING`), and the order prints it like any
    /// other note.
    pub fn value_warning(mut self, value: &str, note: &str) -> Self {
        self.value_notes.push(ValueNote {
            value: value.to_string(),
            note: note.to_string(),
            tone: Some(NoteTone::Warning),
        });
        self
    }

    /// The norm the option comes from, not yet checked against the primary source (**unverified**).
    pub fn norm(mut self, act: &str, article: &str) -> Self {
        self.norm = Some(Basis::new(act, article));
        self
    }

    /// The norm checked against the redaction `y-m-d` of the act.
    pub fn norm_verified(mut self, act: &str, article: &str, y: i32, m: u32, d: u32) -> Self {
        self.norm = Some(Basis::verified(act, article, y, m, d));
        self
    }
}

impl FieldMeta {
    /// The option as clause `no` of its section of the accounting policy order.
    pub fn clause(self, no: u16) -> NumberedOption {
        NumberedOption {
            no,
            field: self,
            norm: None,
            section: None,
            class: None,
            value_notes: Vec::new(),
            order_text: None,
            applies: None,
            describe: None,
            setup: false,
            printed_in_appendix: false,
            profile_default: None,
            amounts: None,
        }
    }
}

/// What a clause without an option says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StatementKind {
    /// A method that the program keeps in one way: the text is the same for every organization. It
    /// is the only kind, because a removed option leaves no clause (the numbering of the order
    /// starts anew in the window of a format epoch), so the kind stays in the API
    /// (`meta.policyOptions`) only for the clients.
    Fixed,
}

/// The value of a clause in words ([`NumberedOption::describe`]): the function reads the section of
/// the policy record (`{name: …}` of the module, with the defaults of its options filled in) and
/// states what the enterprise chose, for an element made of several options of the form (the
/// reserve for doubtful debts, 12.4). Every option it reads is an option of the form (no clause
/// describes a value the form cannot set).
#[derive(Clone, Copy)]
pub struct DescribeValue(pub fn(&Map<String, Value>) -> String);

impl std::fmt::Debug for DescribeValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DescribeValue")
    }
}

impl PartialEq for DescribeValue {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl Eq for DescribeValue {}

/// A clause of the order that is not an option: a fixed text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PolicyStatement {
    /// Key of the section.
    pub section: String,
    /// Name of the clause inside the section; the lock file names it `section.name`.
    pub name: String,
    /// `section.clause` (`1.8`).
    pub number: String,
    /// Number of the clause inside its section.
    #[serde(skip)]
    pub no: u16,
    pub kind: StatementKind,
    /// The text of a fixed clause.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub norm: Option<Basis>,
    /// Whether the order prints the clause ([`crate::app::Policy::unprinted`] turns this off). It
    /// is not sent in the API, since, like the `printed` of an option's clause, it matters only to
    /// the order.
    #[serde(skip)]
    #[schemars(skip)]
    pub printed: bool,
}

/// A key of the policy record that is not a field of the policy form (`meta.policyOptions`): a
/// field of a typed section kept off the form with its reason (`#[option(internal, reason)]`), or a
/// key that a test module reads. It has the same metadata as an option (a label, a hint and a type,
/// `policy.<section>.<name>` in `schema:Policy`), so `policy.set` knows it: a key that is neither
/// an option nor a declared key is rejected (1001, [`unknown_keys`]). Everything else the program
/// reads is an option of the form: a value, a list (`FieldMeta::multiple`) or a set of named values
/// (a composite option). The owner of a key reads and checks its value; the metadata does not check
/// it.
#[derive(Debug, Clone, PartialEq)]
pub struct PolicyKey {
    /// The section of the record (`closing`); `None` for a top-level key of the record.
    pub section: Option<String>,
    /// The name, the label, the hint, and the kind of the value.
    pub field: FieldMeta,
    pub shape: KeyShape,
}

/// What the value of a [`PolicyKey`] is.
#[derive(Debug, Clone, PartialEq)]
pub enum KeyShape {
    /// A single value of the field's kind.
    Value,
    /// A nested structure its owner reads and checks itself (a test module).
    Structure,
}

impl PolicyKey {
    /// A key of the section `section`.
    pub fn in_section(section: &str, field: FieldMeta) -> Self {
        PolicyKey {
            section: Some(section.to_string()),
            field,
            shape: KeyShape::Value,
        }
    }

    /// A key at the top level of the record.
    pub fn top(field: FieldMeta) -> Self {
        PolicyKey {
            section: None,
            field,
            shape: KeyShape::Value,
        }
    }

    /// The value is a nested structure its owner reads and checks (a test module).
    pub fn structure(mut self) -> Self {
        self.shape = KeyShape::Structure;
        self
    }

    /// Path of the key in the policy object (`policy.retail.markupScope`).
    pub fn path(&self) -> String {
        match &self.section {
            Some(s) => format!("policy.{s}.{}", self.field.name),
            None => format!("policy.{}", self.field.name),
        }
    }

    /// The type of the value in words, for the accountant and the API (`набір параметрів`).
    pub fn type_label(&self) -> String {
        match &self.shape {
            KeyShape::Value => kind_label(self.field.kind).to_string(),
            KeyShape::Structure => "набір параметрів".to_string(),
        }
    }
}

/// One value of a kind of field in words (the type of a [`PolicyKey`]).
fn kind_label(kind: crate::meta::FieldKind) -> &'static str {
    use crate::meta::FieldKind as K;
    match kind {
        K::String | K::Text => "текст",
        K::Int => "ціле число",
        K::Decimal => "число",
        K::Amount => "сума",
        K::Qty => "кількість",
        K::Price => "ціна",
        K::Rate => "ставка",
        K::Date => "дата",
        K::Period => "місяць",
        K::Bool => "так/ні",
        K::Enum => "значення з переліку",
        K::Ref => "посилання",
        K::Account => "рахунок",
        K::Composite => "складене значення",
        K::Analytics => "значення аналітики",
        K::CostAddress => "адреса витрат",
        K::AnalyticsSplit => "розподіл рядка",
    }
}

/// What the policy record may hold, by the metadata of the application: the options of the
/// form ([`PolicyOption`]) and the declared keys ([`PolicyKey`]).
pub struct KnownKeys<'a> {
    options: Vec<&'a PolicyOption>,
    keys: Vec<&'a PolicyKey>,
    sections: &'a [PolicyOrderSection],
    /// `(code, label)` of the modules: the title of a section of keys only (`retail`).
    modules: Vec<(&'a str, &'a str)>,
}

impl<'a> KnownKeys<'a> {
    pub fn new(
        options: impl Iterator<Item = &'a PolicyOption>,
        keys: impl Iterator<Item = &'a PolicyKey>,
        sections: &'a [PolicyOrderSection],
        modules: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        KnownKeys {
            options: options.collect(),
            keys: keys.collect(),
            sections,
            modules: modules.collect(),
        }
    }

    /// Whether `section` is a section of the record: an option or a key lives in it.
    fn is_section(&self, section: &str) -> bool {
        self.options.iter().any(|o| !o.flat && o.module == section)
            || self
                .keys
                .iter()
                .any(|k| k.section.as_deref() == Some(section))
    }

    /// Whether `name` is an option, a group of options or a key of the section `section`.
    fn in_section(&self, section: &str, name: &str) -> bool {
        self.options.iter().any(|o| {
            !o.flat
                && o.module == section
                && match &o.group {
                    Some(g) => g == name,
                    None => o.field.name == name,
                }
        }) || self
            .keys
            .iter()
            .any(|k| k.section.as_deref() == Some(section) && k.field.name == name)
    }

    /// Whether `name` is a group of options of the section `section`.
    fn is_group(&self, section: &str, name: &str) -> bool {
        self.options
            .iter()
            .any(|o| !o.flat && o.module == section && o.group.as_deref() == Some(name))
    }

    /// Whether `part` is an option of the group `group` of the section `section`.
    fn in_group(&self, section: &str, group: &str, part: &str) -> bool {
        self.options.iter().any(|o| {
            !o.flat
                && o.module == section
                && o.group.as_deref() == Some(group)
                && o.field.name == part
        })
    }

    /// Whether `name` is a key at the top level of the record: a declared key, or an option of a
    /// flat section kept in `extra` (`fxNonOperatingAccounts`).
    fn is_top(&self, name: &str) -> bool {
        self.keys
            .iter()
            .any(|k| k.section.is_none() && k.field.name == name)
            || self.options.iter().any(|o| o.flat && o.field.name == name)
    }

    /// The title of a section for a message: taken from its options on the form, else from the
    /// section of the order, else from the module with that code, else the key itself.
    pub fn section_label(&self, section: &str) -> String {
        self.options
            .iter()
            .find(|o| !o.flat && o.module == section)
            .map(|o| o.module_label.clone())
            .or_else(|| {
                self.sections
                    .iter()
                    .find(|s| s.key == section)
                    .map(|s| s.title.clone())
            })
            .or_else(|| {
                self.modules
                    .iter()
                    .find(|(code, _)| *code == section)
                    .map(|(_, label)| label.to_string())
            })
            .unwrap_or_else(|| section.to_string())
    }
}

/// The error of a key of the policy record that no option and no key declares.
fn unknown(path: String, message: String) -> FieldError {
    FieldError::new(path, message).with_code(crate::platform::meta::unknown_keys::UNKNOWN_FIELD)
}

/// Rejects the keys in the module part of a policy record (`extra`: everything but the typed
/// options of the accounting core) that the application does not know: a top-level key that is
/// neither a section, nor a declared key, nor an option of a flat section, nor a flat
/// `section.name` of a known option; and a key of a section that is neither an option nor a
/// declared key of it. Each gives a 1001 error `UNKNOWN_FIELD` with its path
/// (`policy.trade.minBaseControl`) and is removed from `extra`, so the owners' checks see only the
/// keys they know. The value of a known key is not checked here: the metadata checks the options,
/// and the owners check their keys.
pub fn unknown_keys(known: &KnownKeys<'_>, extra: &mut Map<String, Value>) -> Vec<FieldError> {
    let mut errors = Vec::new();
    let mut drop_top: Vec<String> = Vec::new();
    for (k, v) in extra.iter_mut() {
        if known.is_top(k) {
            continue;
        }
        if known.is_section(k) {
            if let Value::Object(inner) = v {
                inner.retain(|name, _| {
                    let ok = known.in_section(k, name);
                    if !ok {
                        errors.push(unknown(
                            format!("policy.{k}.{name}"),
                            format!(
                                "Облікова політика, розділ «{}»: невідомий параметр «{name}»",
                                known.section_label(k)
                            ),
                        ));
                    }
                    ok
                });
                // A group may hold only its options.
                for (name, g) in inner.iter_mut() {
                    if !known.is_group(k, name) {
                        continue;
                    }
                    if let Value::Object(parts) = g {
                        parts.retain(|part, _| {
                            let ok = known.in_group(k, name, part);
                            if !ok {
                                errors.push(unknown(
                                    format!("policy.{k}.{name}.{part}"),
                                    format!(
                                        "Облікова політика, розділ «{}»: невідомий параметр «{name}.{part}»",
                                        known.section_label(k)
                                    ),
                                ));
                            }
                            ok
                        });
                    }
                }
            }
            continue;
        }
        if let Some((section, name)) = k.split_once('.')
            && known.in_section(section, name)
        {
            continue;
        }
        errors.push(unknown(
            format!("policy.{k}"),
            format!("Облікова політика: невідомий параметр «{k}»"),
        ));
        drop_top.push(k.clone());
    }
    for k in drop_top {
        extra.remove(&k);
    }
    errors
}

/// The greatest value that a setting of the program allows for a number option
/// (`FieldConstraints::max_setting`): the value and the label of the setting.
pub type SettingMax = (i64, String);

/// Errors for the numbers in `section` (the object of a section of the policy) that are outside the
/// limits of their fields, with the paths `<prefix>.<name>`. The limits are
/// `FieldConstraints::min/max` (`#[field(range(1, 90))]`, `min(0)`) and the greatest value given by
/// a setting of the program (`max_setting`, resolved by `setting_max` from its code). With both
/// limits the message is «Поле «…»: від 1 до 90», with one it is «не менше 0» / «не більше 90»; the
/// code is `TOO_LOW` / `TOO_HIGH`. This is the only check of the limits for every option of
/// `policy.set`: a module does not check the limits of its metadata again. A value that is not a
/// number is an error of its kind, not of its limits.
pub fn number_limits(
    fields: &[FieldMeta],
    section: &Map<String, Value>,
    prefix: &str,
    setting_max: &mut dyn FnMut(&str) -> Result<SettingMax>,
) -> Result<Vec<FieldError>> {
    use rust_decimal::Decimal;
    let mut out = Vec::new();
    for f in fields {
        let Some(c) = f.constraints.as_ref() else {
            continue;
        };
        if c.min.is_none() && c.max.is_none() && c.max_setting.is_none() {
            continue;
        }
        let number = match section.get(&f.name) {
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::String(s)) => s.trim().replace(',', "."),
            None | Some(Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_)) => {
                continue;
            }
        };
        let Ok(n) = number.parse::<Decimal>() else {
            continue;
        };
        let (max, setting) = match &c.max_setting {
            Some(code) => {
                let (max, label) = setting_max(code)?;
                (Some(max), Some(label))
            }
            None => (c.max, None),
        };
        let low = c.min.filter(|min| n < Decimal::from(*min));
        let high = max.filter(|max| n > Decimal::from(*max));
        if low.is_none() && high.is_none() {
            continue;
        }
        let bounds = match (c.min, max) {
            (Some(min), Some(max)) => format!("від {min} до {max}"),
            (Some(min), None) => format!("не менше {min}"),
            (None, Some(max)) => format!("не більше {max}"),
            (None, None) => continue,
        };
        let source = match (&setting, high) {
            (Some(label), Some(_)) => format!(" (налаштування програми «{label}»)"),
            _ => String::new(),
        };
        let e = FieldError::new(
            format!("{prefix}.{}", f.name),
            format!("Поле «{}»: {bounds}{source}", f.label),
        );
        out.push(match (low, high) {
            (Some(min), _) => e
                .with_code("TOO_LOW")
                .with_rule("min_number", Value::from(min)),
            (None, Some(max)) => e
                .with_code("TOO_HIGH")
                .with_rule("max_number", Value::from(max)),
            (None, None) => continue,
        });
    }
    Ok(out)
}

/// A clause of the order in its place: a numbered option (the option and its clause, which
/// `App::policy_clauses` takes from it; an option without a clause is not a clause of the order) or
/// a statement of a section.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ClauseRef<'a> {
    Option(&'a PolicyOption, &'a PolicyClause),
    Statement(&'a PolicyStatement),
}

impl<'a> ClauseRef<'a> {
    /// The clause of `option`; `None` if the option is not numbered.
    pub fn of_option(option: &'a PolicyOption) -> Option<Self> {
        option.clause.as_ref().map(|c| ClauseRef::Option(option, c))
    }

    /// Number of the clause inside its section.
    pub fn no(&self) -> u16 {
        match self {
            ClauseRef::Option(_, c) => c.no,
            ClauseRef::Statement(s) => s.no,
        }
    }

    /// `section.clause`.
    pub fn number(&self) -> &str {
        match self {
            ClauseRef::Option(_, c) => &c.number,
            ClauseRef::Statement(s) => &s.number,
        }
    }

    /// The name of the clause in the lock file: `section.name`.
    pub fn key(&self) -> String {
        match self {
            ClauseRef::Option(o, _) => o.clause_key(),
            ClauseRef::Statement(s) => format!("{}.{}", s.section, s.name),
        }
    }

    /// Whether the order prints the clause (a setting of the organization keeps its number
    /// unprinted).
    pub fn is_printed(&self) -> bool {
        match self {
            ClauseRef::Option(_, c) => c.printed,
            ClauseRef::Statement(s) => s.printed,
        }
    }
}

/// The label of the accounting policy option that turns off negative balance control for a register
/// (the error for a damaged stored value names it).
const NEGATIVE_FLAG_LABEL: &str = "Дозволити від'ємні залишки запасів";

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The record may hold the options of the sections, the declared keys of a section and at the
    /// top level, an option of a flat section kept in `extra`, and the flat `section.name` of a
    /// known option; anything else is rejected with its path and removed.
    #[test]
    fn unknown_keys_are_refused_and_removed() {
        let option = |module: &str, name: &str, flat: bool| PolicyOption {
            module: module.into(),
            module_label: "Продаж".into(),
            field: FieldMeta::boolean(name, name),
            flat,
            clause: None,
            class: OptionClass::Element,
            setup: false,
            group: None,
            group_label: None,
            profile_default: None,
            amounts: None,
        };
        let options = [
            option("trade", "limitationCounting", false),
            option("item_accounts", "goodsStock", false),
            option("core", "fxNonOperatingAccounts", true),
        ];
        let keys = [
            PolicyKey::in_section("closing", FieldMeta::string("doubtfulDebts", "x")).structure(),
            PolicyKey::in_section("retail", FieldMeta::boolean("markupScope", "x")),
            PolicyKey::top(FieldMeta::string("testKey", "Тест")),
        ];
        let known = KnownKeys::new(
            options.iter(),
            keys.iter(),
            &[],
            [("retail", "Роздрібна торгівля")].into_iter(),
        );
        let mut extra = json!({
            "trade": {"limitationCounting": "STRICT", "minBaseControl": false},
            "trade.limitationCounting": "STRICT",
            "trade.other": 1,
            "closing": {"doubtfulDebts": {"method": "AGING"}, "x": null},
            "item_accounts": {"goodsStock": "281", "revenue": "702"},
            "fxNonOperatingAccounts": ["14"],
            "testKey": 1,
            "retail": {"markupScop": "ITEM"},
            "largeTaxpayer": true
        })
        .as_object()
        .unwrap()
        .clone();
        let mut errors: Vec<(String, String)> = unknown_keys(&known, &mut extra)
            .into_iter()
            .inspect(|e| assert_eq!(e.code.as_deref(), Some("UNKNOWN_FIELD")))
            .map(|e| (e.field, e.message))
            .collect();
        errors.sort();
        let paths: Vec<&str> = errors.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(
            paths,
            [
                "policy.closing.x",
                "policy.item_accounts.revenue",
                "policy.largeTaxpayer",
                "policy.retail.markupScop",
                "policy.trade.minBaseControl",
                "policy.trade.other",
            ]
        );
        assert!(
            errors[3].1.contains("розділ «Роздрібна торгівля»"),
            "{errors:?}"
        );
        assert!(errors[4].1.contains("розділ «Продаж»"), "{errors:?}");
        assert_eq!(
            Value::Object(extra),
            json!({
                "trade": {"limitationCounting": "STRICT"},
                "trade.limitationCounting": "STRICT",
                "closing": {"doubtfulDebts": {"method": "AGING"}},
                "item_accounts": {"goodsStock": "281"},
                "fxNonOperatingAccounts": ["14"],
                "testKey": 1,
                "retail": {}
            })
        );
    }

    #[test]
    fn numbers_out_of_their_limits() {
        let fields = [
            FieldMeta::int("days", "Днів").range(1, 90),
            FieldMeta::amount("tolerance", "Допуск").min(0),
            FieldMeta::int("free", "Без меж"),
            FieldMeta::decimal("dues", "Внески, %")
                .min(0)
                .max_setting(&DUES_MAX.def()),
        ];
        let check = |v: Value| {
            let mut setting = |code: &str| -> Result<SettingMax> {
                assert_eq!(code, "test.max_percent");
                Ok((15, "Найбільший відсоток".to_string()))
            };
            number_limits(
                &fields,
                v.as_object().unwrap(),
                "policy.retail",
                &mut setting,
            )
            .unwrap()
            .into_iter()
            .map(|e| (e.field, e.message))
            .collect::<Vec<_>>()
        };
        assert!(check(json!({"days": 90, "tolerance": "0.00", "free": -5})).is_empty());
        assert_eq!(
            check(json!({"days": 0, "tolerance": "-0,01"})),
            [
                (
                    "policy.retail.days".to_string(),
                    "Поле «Днів»: від 1 до 90".to_string()
                ),
                (
                    "policy.retail.tolerance".to_string(),
                    "Поле «Допуск»: не менше 0".to_string()
                ),
            ]
        );
        assert_eq!(check(json!({"days": 91}))[0].1, "Поле «Днів»: від 1 до 90");
        // A value that is not a number is an error of its kind, not of the limits.
        assert!(check(json!({"days": "x"})).is_empty());
        // The greatest value of a setting of the program: its value, its label.
        assert!(check(json!({"dues": "15"})).is_empty());
        assert_eq!(
            check(json!({"dues": "15.5"}))[0].1,
            "Поле «Внески, %»: від 0 до 15 (налаштування програми «Найбільший відсоток»)"
        );
        assert_eq!(
            check(json!({"dues": -1}))[0].1,
            "Поле «Внески, %»: від 0 до 15"
        );
    }

    const DUES_MAX: crate::platform::settings::Setting<kernel::Percent> =
        crate::platform::settings::Setting::percent(
            crate::platform::settings::about("test.max_percent", "Найбільший відсоток", "—"),
            10,
            crate::platform::settings::bounds(1, 100),
        );

    #[test]
    fn the_type_of_a_key_in_words() {
        let key = |f| PolicyKey::top(f);
        assert_eq!(key(FieldMeta::boolean("a", "a")).type_label(), "так/ні");
        assert_eq!(
            key(FieldMeta::string("a", "a")).structure().type_label(),
            "набір параметрів"
        );
    }

    #[test]
    fn absorb_takes_field_errors_only() {
        let mut i = PolicyIssues::default();
        i.absorb(crate::Error::check(vec![FieldError::new(
            "policy.payroll.x",
            "y",
        )]))
        .unwrap();
        assert_eq!(i.errors.len(), 1);
        assert!(i.absorb(Err(crate::Error::business("z"))).is_err());
    }
}
