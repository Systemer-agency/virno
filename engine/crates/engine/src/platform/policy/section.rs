//! A section of the accounting policy is one structure: the options its owner reads are the options
//! of the policy form, and one reader reads it.
//!
//! * `#[derive(DocFields, PolicySection)]` with `#[policy(section = "<key>")]`: every field is an
//!   option of the form of its [`OptionClass`] or `#[option(internal, reason = "…")]` (anything
//!   else is a compile error, `engine-macros/src/policy.rs`). The metadata of the form are the
//!   metadata of the fields of that structure. A second structure could forget an option: for
//!   example, the method of the reserve for doubtful debts could be read by the closing but be
//!   missing from the form.
//! * [`read_section`] is the one way to read it: the stored section (the nested object
//!   `{<key>: {…}}`, never a flat `"<key>.<name>"` key, since `policy.set` normalizes those,
//!   [`normalize_flat_keys`]), with every unset option taking the default from its metadata (the
//!   typical values come only from the description of the options), then the rules of the section
//!   ([`PolicySection::problems`]). `AccountingPolicy::section` of the accounting layer calls it;
//!   the record itself is private.
//! * A group (`#[option(element, group)]`, a type with [`policy_group!`](crate::policy_group))
//!   keeps several options under one key (`closing.doubtfulDebts.{method, period, …}`): each part
//!   is an option of the form at its nested path ([`PolicyOption::group`](super::PolicyOption)).

use serde::Serialize;
use serde_json::{Map, Value};

use crate::error::{Error, FieldError, Result};
use crate::meta::{FieldKind, FieldMeta};
use crate::typed::FieldSet;

// The class of a policy option: where the order prints it (plain comments: the schema of
// `meta.model` keeps its budget).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OptionClass {
    // An element of the accounting policy, printed: a method with more than one variant that the
    // normative acts leave to the enterprise (Закон № 996-XIV ст. 1; МР № 635 п. 1.3).
    Element,
    // A decision of the taxpayer, printed in the block of tax decisions: it is made under the Tax
    // Code and is not an element of the accounting policy.
    TaxChoice,
    // A setting of the organization (a control of the program, a status set by an authority, a
    // detail), numbered but not printed unless the reference appendix prints it
    // (`printed_in_appendix`).
    OrgSetting,
}

impl OptionClass {
    /// Whether the order prints a clause of the class (in its own section or the tax block).
    pub fn printed(self) -> bool {
        match self {
            OptionClass::Element | OptionClass::TaxChoice => true,
            OptionClass::OrgSetting => false,
        }
    }

    /// The title of the group of this class's options on the policy form.
    pub fn label(self) -> &'static str {
        match self {
            OptionClass::Element => "Елементи облікової політики",
            OptionClass::TaxChoice => "Рішення платника податків",
            OptionClass::OrgSetting => "Налаштування організації",
        }
    }
}

/// How a field of a [`PolicySection`] is used (`#[option(…)]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OptionUse {
    /// On the policy form.
    Form {
        class: OptionClass,
        /// The wizard of a new organization asks for it because no default is safe for every
        /// profile (471 of a non-micro enterprise, the reserve for doubtful debts, the classes of
        /// expenses, the method of inventories, the threshold of МНМА, the period of the profit tax
        /// and the differences).
        setup: bool,
        /// A group of options under one key: each part is an option of the form.
        group: bool,
        /// Whether a setting of the organization changes the amounts of a tax, a contribution, a
        /// declaration row or an entry (`#[option(org_setting, amounts)]`) or not (`no_amounts`);
        /// `None` if not declared (an element and a decision of the taxpayer are by definition a
        /// choice of the method). A setting with a finite choice that changes the amounts is
        /// justified like an element: every value is a legal variant of a record of the register
        /// (`policyValues`). A finite setting declares one of the two marks.
        amounts: Option<bool>,
    },
    /// Kept off the form and read by its owner only, for the reason given.
    Internal { reason: &'static str },
}

/// A value of an option that is no longer a legal variant (a value that the law does not allow is
/// removed, not justified). A stored record that keeps `from` at `path` reads as `to`
/// ([`read_section`]), and `policy.set` writes `to` with a warning that names `why`; the journal of
/// changes records the change (`SET_POLICY`). Declared by the section (`#[policy(retired = …)]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetiredValue {
    /// The path inside the section: `refundAfterExcess`, `doubtfulDebts.method`.
    pub path: &'static str,
    /// The code that is no longer a value of the option.
    pub from: &'static str,
    /// The legal code it reads as.
    pub to: &'static str,
    /// Why the value was removed: the norm (the warning of `policy.set`).
    pub why: &'static str,
}

/// Replaces every retired value of `retired` in `row` (a stored section) with its legal code and
/// returns the paths replaced.
pub fn retire(retired: &[RetiredValue], row: &mut Map<String, Value>) -> Vec<RetiredValue> {
    let mut done = Vec::new();
    for r in retired {
        // An option of the section or a part of a group (`group.name`).
        let (group, name) = match r.path.split_once('.') {
            Some((g, n)) => (Some(g), n),
            None => (None, r.path),
        };
        let holder = match group {
            None => Some(&mut *row),
            Some(g) => row.get_mut(g).and_then(Value::as_object_mut),
        };
        if let Some(h) = holder
            && h.get(name).and_then(Value::as_str) == Some(r.from)
        {
            h.insert(name.to_string(), Value::String(r.to.to_string()));
            done.push(*r);
        }
    }
    done
}

/// A section of the accounting policy as one structure (`#[derive(DocFields, PolicySection)]`).
pub trait PolicySection: FieldSet {
    /// The key of the section in the policy record (`closing`).
    const KEY: &'static str;
    /// The options are top-level keys of the record (the section of the accounting core).
    const FLAT: bool = false;
    /// The title of the option group on the form, for a section that is not part of the order
    /// (`#[policy(label = "Реквізити наказу")]`); if none, the title of the order section, else the
    /// module label.
    const LABEL: Option<&'static str> = None;
    /// The use of every field, by its JSON key, in the order of the structure.
    const USES: &'static [(&'static str, OptionUse)];
    /// The values that are no longer legal variants of the options ([`RetiredValue`]).
    const RETIRED: &'static [RetiredValue] = &[];

    /// The rules between options that the metadata of a single option cannot express, all reported
    /// together, with paths inside the section (`doubtfulDebts.agingBuckets`).
    fn problems(&self) -> Vec<FieldError> {
        Vec::new()
    }

    /// The use of the field `name`.
    fn use_of(name: &str) -> Option<OptionUse> {
        Self::USES.iter().find(|(n, _)| *n == name).map(|(_, u)| *u)
    }

    /// The metadata of the fields with their use, in the order of the structure.
    fn options() -> Vec<(FieldMeta, OptionUse)> {
        Self::field_metas()
            .into_iter()
            .filter_map(|f| Self::use_of(&f.name).map(|u| (f, u)))
            .collect()
    }
}

/// Fills the options of `fields` that are not set in `row` with the defaults from their metadata,
/// and the parts of a group inside its object (created when the group is not set). A value that is
/// set is kept; `null` counts as «not set».
pub fn with_defaults(fields: &[FieldMeta], row: &mut Map<String, Value>) {
    for f in fields {
        // A blank value (`null`, `""`) is «not set», as in the typed reading.
        let set = row
            .get(&f.name)
            .is_some_and(|v| !v.is_null() && v.as_str() != Some(""));
        if is_group(f) {
            let mut inner = match row.get(&f.name) {
                Some(Value::Object(o)) => o.clone(),
                // A value of another shape is kept for the reader to reject.
                Some(v) if !v.is_null() => continue,
                _ => Map::new(),
            };
            with_defaults(&f.parts, &mut inner);
            row.insert(f.name.clone(), Value::Object(inner));
        } else if !set && let Some(d) = &f.default {
            row.insert(f.name.clone(), d.clone());
        }
    }
}

/// Writes `value` as its stored object: the keys the structure writes, plus an explicit `false` for
/// a flag whose default is `true`. The structure leaves a blank value out, and an omitted flag
/// would read back as its default (`costs.class8Transit = false` read as `true`). The same applies
/// to the parts of a group.
pub fn write_section<T: FieldSet>(value: &T) -> Map<String, Value> {
    let mut row = Map::new();
    value.write(&mut row);
    keep_false_flags(&T::field_metas(), &mut row);
    row
}

/// Adds an explicit `false` to `row` for each flag of `fields` whose default is `true` and which
/// `row` does not have; in the object of a group, for its parts.
fn keep_false_flags(fields: &[FieldMeta], row: &mut Map<String, Value>) {
    for f in fields {
        if is_group(f) {
            if let Some(Value::Object(inner)) = row.get_mut(&f.name) {
                keep_false_flags(&f.parts, inner);
            }
            continue;
        }
        if f.kind == FieldKind::Bool
            && f.default == Some(Value::Bool(true))
            && !row.contains_key(&f.name)
        {
            row.insert(f.name.clone(), Value::Bool(false));
        }
    }
}

/// Whether the field is a group of options (one object of named parts, not a list of them).
pub fn is_group(f: &FieldMeta) -> bool {
    f.kind == FieldKind::Composite && !f.multiple && !f.parts.is_empty()
}

/// Reads the section `T` from its stored object (`None` if the section is not set): fills what is
/// not set with the defaults from the metadata, then applies the rules of the section. The errors
/// name the paths `policy.<key>.<name>` (`policy.<name>` for a flat section).
pub fn read_section<T: PolicySection>(stored: Option<&Map<String, Value>>) -> Result<T> {
    // saturate: an unset section is an empty object, so every option takes the default from its
    // metadata (`with_defaults`); this is the documented meaning of `None`
    let mut row = stored.cloned().unwrap_or_default();
    // A value removed from the option reads as its legal code.
    retire(T::RETIRED, &mut row);
    with_defaults(&T::field_metas(), &mut row);
    let mut errors = Vec::new();
    let value = T::read_from(&row, &mut errors);
    let prefix = if T::FLAT {
        "policy".to_string()
    } else {
        format!("policy.{}", T::KEY)
    };
    if let Some(v) = &value {
        errors.extend(v.problems());
    }
    match value {
        Some(v) if errors.is_empty() => Ok(v),
        _ => Err(Error::Validation {
            messages: errors
                .into_iter()
                .map(|e| FieldError {
                    field: format!("{prefix}.{}", e.field),
                    pointer: None,
                    ..e
                })
                .collect(),
        }),
    }
}

/// The metadata of a group of options `G` under the key `name`: one object of its parts.
pub fn group_meta<G: FieldSet>(name: &str, label: &str) -> FieldMeta {
    let mut f = FieldMeta::new(name, label, FieldKind::Composite);
    f.parts = G::field_metas();
    f
}

/// Reads a group `G` from its value (`None` or `null` means not set, and the parts take their
/// defaults).
pub fn read_group<G: FieldSet>(key: &str, v: Option<&Value>) -> Result<G> {
    let mut row = match v {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(o)) => o.clone(),
        Some(_) => {
            return Err(Error::field(
                key,
                format!("Поле «{key}»: очікується набір параметрів"),
            ));
        }
    };
    with_defaults(&G::field_metas(), &mut row);
    let mut errors = Vec::new();
    let value = G::read_from(&row, &mut errors);
    match value {
        Some(g) if errors.is_empty() => Ok(g),
        _ => Err(Error::Validation {
            messages: errors
                .into_iter()
                .map(|e| FieldError {
                    field: format!("{key}.{}", e.field),
                    pointer: None,
                    ..e
                })
                .collect(),
        }),
    }
}

/// A group as JSON: the object of its parts ([`write_section`]).
pub fn write_group<G: FieldSet>(g: &G) -> Value {
    Value::Object(write_section(g))
}

/// Implements [`FieldValue`](crate::typed::FieldValue) for a group of options of the policy (a
/// structure with `DocFields`): the value is the object of its parts, and its metadata is a
/// composite of them; a group that is not set reads as the defaults of its parts. A list of groups
/// (`Vec<G>`) is a table on the policy form (`closing.doubtfulDebts.agingBuckets`).
#[macro_export]
macro_rules! policy_group {
    ($ty:ty) => {
        impl $crate::typed::FieldValue for $ty {
            const NEVER_REQUIRED: bool = true;
            const KINDS: &'static [$crate::meta::FieldKind] = &[$crate::meta::FieldKind::Composite];
            fn field_meta(name: &str, label: &str) -> $crate::meta::FieldMeta {
                $crate::policy::group_meta::<$ty>(name, label)
            }
            fn read_value(
                key: &str,
                v: ::core::option::Option<&$crate::typed::__private::serde_json::Value>,
            ) -> $crate::error::Result<::core::option::Option<Self>> {
                $crate::policy::read_group::<$ty>(key, v).map(::core::option::Option::Some)
            }
            fn write_value(&self) -> $crate::typed::__private::serde_json::Value {
                $crate::policy::write_group(self)
            }
            fn blank() -> ::core::option::Option<Self> {
                // saturate: a group whose defaults cannot be read has no blank value (`None`);
                // reading its stored value (`read_value`) reports the errors
                $crate::policy::read_group::<$ty>("", ::core::option::Option::None).ok()
            }
        }
    };
}

/// Moves the flat keys of the module sections (`"closing.deferredTax": true`) into their sections
/// (`{"closing": {"deferredTax": true}}`). `policy.set`, `org.create`, the wizard and an import
/// write only the nested form, so a stored policy has one form of every key and one reader. A value
/// set in the nested form wins over the flat one. `known` says whether `section` is a section of
/// the record (a top-level key with a dot that is not a section stays as it is, and the check of
/// the keys rejects it).
pub fn normalize_flat_keys(record: &mut Map<String, Value>, known: &dyn Fn(&str) -> bool) {
    let flat: Vec<String> = record
        .keys()
        .filter(|k| k.split_once('.').is_some_and(|(s, _)| known(s)))
        .cloned()
        .collect();
    for k in flat {
        let Some(v) = record.remove(&k) else {
            continue;
        };
        let Some((section, name)) = k.split_once('.') else {
            continue;
        };
        let entry = record
            .entry(section.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        match entry {
            Value::Object(s) => {
                if s.get(name).is_none_or(Value::is_null) && !v.is_null() {
                    s.insert(name.to_string(), v);
                }
            }
            // A section of another shape is rejected by the check of the section; the flat key is
            // put back so that its error is not lost.
            Value::Null
            | Value::Bool(_)
            | Value::Number(_)
            | Value::String(_)
            | Value::Array(_) => {
                record.insert(k, v);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn flat_keys_go_into_their_sections_and_nested_wins() {
        let mut r = json!({
            "closing.deferredTax": false,
            "closing.deferredTaxOnLosses": false,
            "closing": {"deferredTax": true},
            "inventory.nrvTestPeriod": "YEAR",
            "fxNonOperatingAccounts": ["14"],
            "x.y": 1
        })
        .as_object()
        .unwrap()
        .clone();
        normalize_flat_keys(&mut r, &|s| matches!(s, "closing" | "inventory"));
        assert_eq!(
            Value::Object(r),
            json!({
                "closing": {"deferredTax": true, "deferredTaxOnLosses": false},
                "inventory": {"nrvTestPeriod": "YEAR"},
                "fxNonOperatingAccounts": ["14"],
                "x.y": 1
            })
        );
    }

    #[test]
    fn defaults_fill_options_and_groups() {
        let mut group = FieldMeta::new("doubtfulDebts", "Резерв", FieldKind::Composite);
        group.parts = vec![
            FieldMeta::string("period", "Період").default_value(json!("YEAR")),
            FieldMeta::string("method", "Метод"),
        ];
        let fields = vec![
            FieldMeta::boolean("flag", "Ознака").default_value(json!(false)),
            group,
        ];
        let mut row = json!({"flag": true, "doubtfulDebts": {"method": "ABSOLUTE"}})
            .as_object()
            .unwrap()
            .clone();
        with_defaults(&fields, &mut row);
        assert_eq!(
            Value::Object(row),
            json!({"flag": true, "doubtfulDebts": {"method": "ABSOLUTE", "period": "YEAR"}})
        );
        let mut empty = Map::new();
        with_defaults(&fields, &mut empty);
        assert_eq!(
            Value::Object(empty),
            json!({"flag": false, "doubtfulDebts": {"period": "YEAR"}})
        );
    }
}
