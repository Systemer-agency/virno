//! LIVR error codes → Ukrainian field messages: the single translation table of an API.
//!
//! A message names the field by its label (`Поле «Назва»: …`) or, if there is no known label, by
//! its path (`Параметр «codes[1].kind»: …`). Items of lists and rows of tables get a row prefix:
//! `Позиції, рядок 3: поле «Розмір»: …`. Limits and allowed values come from the rules of the field
//! in the schema, and the value from the data.
//!
//! The kit translates the codes of the standard rules (LIVR 2.0 and 2.5). The codes of a service's
//! rules come with their declaration ([`crate::CustomRule::texts`]), and a service may refine a
//! standard text ([`crate::Refine`]). The order of precedence: the refinement of the service, the
//! text of its rule, the kit's table, then «некоректне значення (КОД)».

use livr::{ErrorTree, Errors};
use serde_json::{Map, Value};

use crate::field::{FieldError, field_pointer};
use crate::rules::Inputs;

/// Declares [`LivrCode`]: its values, `ALL`, `code` and `parse` from one list.
macro_rules! livr_codes {
    ($($(#[$doc:meta])* $value:ident = $code:literal,)*) => {
        /// An error code of a standard LIVR rule (2.0 and 2.5) or of a rule of the kit
        /// (`WRONG_IBAN`, `NOT_DIGITS`, the dates and times): the codes the kit translates itself.
        /// A code of a service's rule is not one of them ([`LivrCode::parse`] returns `None`).
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum LivrCode {
            $($(#[$doc])* $value,)*
        }

        impl LivrCode {
            /// All codes, in list order.
            pub const ALL: &'static [LivrCode] = &[$(LivrCode::$value,)*];

            /// The code on the wire (`TOO_LONG`).
            pub const fn code(self) -> &'static str {
                match self {
                    $(LivrCode::$value => $code,)*
                }
            }
        }
    };
}

livr_codes! {
    /// No value (`required`): the message itself says «Не заповнено».
    Required = "REQUIRED",
    /// An empty value (`not_empty`, `not_empty_list`): «Не заповнено» as well.
    CannotBeEmpty = "CANNOT_BE_EMPTY",
    /// No LIVR 2 rule returns it; the message is «некоректне значення (LIST_EXPECTED)».
    ListExpected = "LIST_EXPECTED",
    FormatError = "FORMAT_ERROR",
    NotInteger = "NOT_INTEGER",
    NotPositiveInteger = "NOT_POSITIVE_INTEGER",
    NotDecimal = "NOT_DECIMAL",
    NotNumber = "NOT_NUMBER",
    NotPositiveDecimal = "NOT_POSITIVE_DECIMAL",
    TooLow = "TOO_LOW",
    TooHigh = "TOO_HIGH",
    TooShort = "TOO_SHORT",
    TooLong = "TOO_LONG",
    WrongEmail = "WRONG_EMAIL",
    WrongUrl = "WRONG_URL",
    WrongDate = "WRONG_DATE",
    WrongIban = "WRONG_IBAN",
    WrongFormat = "WRONG_FORMAT",
    FieldsNotEqual = "FIELDS_NOT_EQUAL",
    NotAllowedValue = "NOT_ALLOWED_VALUE",
    WrongUuid = "WRONG_UUID",
    NotBoolean = "NOT_BOOLEAN",
    NotDigits = "NOT_DIGITS",
    TooManyDecimals = "TOO_MANY_DECIMALS",
    DateTooEarly = "DATE_TOO_EARLY",
    DateTooLate = "DATE_TOO_LATE",
    WrongDatetime = "WRONG_DATETIME",
    DatetimeTooEarly = "DATETIME_TOO_EARLY",
    DatetimeTooLate = "DATETIME_TOO_LATE",
    TooFewItems = "TOO_FEW_ITEMS",
    TooManyItems = "TOO_MANY_ITEMS",
    NotUniqueItems = "NOT_UNIQUE_ITEMS",
}

impl LivrCode {
    /// The value for a code; `None` for a code of a service's rule.
    pub fn parse(code: &str) -> Option<LivrCode> {
        Self::ALL.iter().copied().find(|k| k.code() == code)
    }

    /// Whether the field is not filled: the message then says «Не заповнено …» by itself, without
    /// the code's text.
    pub const fn is_unfilled(self) -> bool {
        matches!(self, LivrCode::Required | LivrCode::CannotBeEmpty)
    }
}

/// Whether `code` is a code of an unfilled field ([`LivrCode::is_unfilled`]).
fn unfilled(code: &str) -> bool {
    LivrCode::parse(code).is_some_and(LivrCode::is_unfilled)
}

/// The kind of a field, where it changes a message: a service that describes its fields by kinds (a
/// form, a document) provides it, the params of a method do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldHint {
    /// A text field: a value of the wrong type «очікується текст».
    Text,
    /// A choice from a closed list the form shows by names: no «(допустимі: …)» of codes.
    Choice,
    /// A reference to an object: a wrong identifier is «некоректне посилання».
    Reference,
    /// A yes/no field: «очікується так/ні» without the JSON literals.
    Flag,
}

/// How a field is named in messages.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldLabel {
    /// Human label (`Назва`); `None` → the message names the path.
    pub label: Option<String>,
    /// Row prefix for items of lists and table rows (`Позиції, рядок 3`).
    pub row: Option<String>,
    /// What the field is ([`FieldHint`]).
    pub hint: Option<FieldHint>,
}

/// One field error as the message texts see it: the code, the rules of the field in the schema, the
/// value in the data and what kind of field it is.
#[derive(Debug, Clone, Copy)]
pub struct Problem<'a> {
    code: &'a str,
    rules: Option<&'a Value>,
    value: Option<&'a Value>,
    hint: Option<FieldHint>,
}

impl<'a> Problem<'a> {
    /// The LIVR error code (`TOO_LONG`, a code of a rule of the service).
    pub fn code(&self) -> &'a str {
        self.code
    }

    /// The code as one the kit translates; `None` for a code of a service's rule.
    pub fn livr(&self) -> Option<LivrCode> {
        LivrCode::parse(self.code)
    }

    /// The value of the field in the data; `None` if absent.
    pub fn value(&self) -> Option<&'a Value> {
        self.value
    }

    /// The value as a message quotes it: a string as it is, an absent value or `null` empty,
    /// anything else as JSON.
    pub fn value_text(&self) -> String {
        value_text(self.value)
    }

    /// The first of the field's rules that has one of these names, with its arguments.
    pub fn rule(&self, names: &[&str]) -> Option<(&'a str, &'a Value)> {
        find_rule(self.rules, names)
    }

    /// What the field is.
    pub fn hint(&self) -> Option<FieldHint> {
        self.hint
    }
}

/// `goods[2].qty` → `goods.qty`.
pub(crate) fn strip_indexes(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let mut depth = 0usize;
    for c in path.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// One part of a path into the data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Seg {
    Field(String),
    Index(usize),
}

/// `[Field(goods), Index(2), Field(qty)]` → `goods[2].qty`.
pub fn path_text(path: &[Seg]) -> String {
    let mut out = String::new();
    for seg in path {
        match seg {
            Seg::Field(name) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(name);
            }
            Seg::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

/// The `(name, args)` pairs of a field's rules (`"required"`, `{"max_length": 5}` or a list).
fn rule_list(rules: &Value) -> Vec<(&str, &Value)> {
    match rules {
        Value::String(name) => vec![(name.as_str(), &Value::Null)],
        Value::Object(m) => m.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        Value::Array(items) => items.iter().flat_map(rule_list).collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

/// The rules of a field; empty if the schema has none for it.
fn rules_of(rules: Option<&Value>) -> Vec<(&str, &Value)> {
    rules.into_iter().flat_map(rule_list).collect()
}

fn find_rule<'a>(rules: Option<&'a Value>, names: &[&str]) -> Option<(&'a str, &'a Value)> {
    rules_of(rules).into_iter().find(|(n, _)| names.contains(n))
}

/// The object schema of a `nested_object` field (or of the items of `list_of_objects`).
fn object_schema<'a>(rules: Option<&'a Value>, rule: &str) -> Option<&'a Map<String, Value>> {
    find_rule(rules, &[rule]).and_then(|(_, args)| match args {
        Value::Object(m) => Some(m),
        Value::Array(a) => a.first().and_then(Value::as_object),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    })
}

/// The rules of the items of a `list_of` field.
fn list_item_rules(rules: Option<&Value>) -> Option<&Value> {
    find_rule(rules, &["list_of"]).map(|(_, args)| args)
}

/// A numeric rule argument (as returned by [`number_arg`]) followed by the noun that agrees with it
/// ([`uk_words`]); a number that is not whole takes the form of «many».
fn counted(n: &str, forms: [&str; 3]) -> String {
    match n.parse::<u64>() {
        Ok(v) => uk_words::counted(v, forms),
        Err(_) => format!("{n} {}", forms[2]),
    }
}

/// The `index`-th numeric argument of a rule (`{"min_number": 5}`, `{"number_between": [1, 9]}`).
fn number_arg(args: &Value, index: usize) -> Option<String> {
    let v = match args {
        Value::Array(a) => a.get(index)?,
        // A single argument is the first one.
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            if index > 0 {
                return None;
            }
            args
        }
    };
    match v {
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => Some(s.clone()),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

fn value_at<'a>(data: &'a Value, path: &[Seg]) -> Option<&'a Value> {
    let mut v = data;
    for seg in path {
        v = match seg {
            Seg::Field(name) => v.get(name)?,
            Seg::Index(i) => v.get(*i)?,
        };
    }
    Some(v)
}

fn value_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// The options object of `iso_date` / `iso_datetime` (`{"min": …}` or `[{"min": …}]`).
fn rule_options<'a>(rules: Option<&'a Value>, rule: &str) -> Option<&'a Map<String, Value>> {
    find_rule(rules, &[rule]).and_then(|(_, args)| match args {
        Value::Object(m) => Some(m),
        Value::Array(a) => a.first().and_then(Value::as_object),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => None,
    })
}

/// A date bound of `iso_date` / `iso_datetime` for a message: the date as written, the relative
/// words in Ukrainian (`today` → «сьогоднішньої дати»). Bounds of `iso_datetime` are in UTC.
fn bound_text(rules: Option<&Value>, rule: &str, option: &str, utc: bool) -> Option<String> {
    let bound = rule_options(rules, rule)?.get(option)?.as_str()?;
    let relative = match bound {
        "today" => Some("сьогоднішньої дати"),
        "yesterday" => Some("вчорашньої дати"),
        "tomorrow" => Some("завтрашньої дати"),
        _ => None,
    };
    Some(match (relative, utc) {
        (Some(word), false) => word.to_string(),
        (Some(word), true) => format!("{word} (UTC)"),
        (None, true) if !bound.contains('T') => format!("{bound} (UTC)"),
        (None, _) => bound.to_string(),
    })
}

/// `(min, max)` of `list_length`: `N`, `[N]`, `[min, max]` or `{min, max}`.
fn list_length(rules: Option<&Value>) -> (Option<String>, Option<String>) {
    let Some((_, args)) = find_rule(rules, &["list_length"]) else {
        return (None, None);
    };
    let text = |v: Option<&Value>| match v {
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    match args {
        Value::Object(m) => (text(m.get("min")), text(m.get("max"))),
        Value::Array(a) => match a.as_slice() {
            [Value::Object(m), ..] => (text(m.get("min")), text(m.get("max"))),
            [exact] => (text(Some(exact)), text(Some(exact))),
            [min, max, ..] => (text(Some(min)), text(Some(max))),
            [] => (None, None),
        },
        exact @ (Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_)) => {
            (text(Some(exact)), text(Some(exact)))
        }
    }
}

/// The values `one_of` or `eq` allow, as a message lists them.
fn allowed_values(rules: Option<&Value>) -> Vec<String> {
    let Some((_, args)) = find_rule(rules, &["one_of", "eq"]) else {
        return Vec::new();
    };
    match args {
        Value::Array(a) => match a.as_slice() {
            [Value::Array(inner)] => inner.iter().map(|v| value_text(Some(v))).collect(),
            items => items.iter().map(|v| value_text(Some(v))).collect(),
        },
        other @ (Value::Null
        | Value::Bool(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Object(_)) => {
            vec![value_text(Some(other))]
        }
    }
}

/// The kit's text of a standard code (lowercase, after «Поле «…»: »). `None` if the code is not of
/// a standard rule or has no text here (`REQUIRED`, `CANNOT_BE_EMPTY`, `LIST_EXPECTED`).
fn standard_text(p: &Problem<'_>) -> Option<String> {
    let text = p.value_text();
    let rules = p.rules;
    let code = p.livr()?;
    Some(match code {
        LivrCode::FormatError => {
            let names: Vec<&str> = rules_of(rules).into_iter().map(|(n, _)| n).collect();
            if names.contains(&"string") || p.hint == Some(FieldHint::Text) {
                "очікується текст".into()
            } else if names
                .iter()
                .any(|n| matches!(*n, "any_object" | "nested_object" | "variable_object"))
            {
                "очікується об'єкт".into()
            } else if names.iter().any(|n| {
                matches!(
                    *n,
                    "list_of"
                        | "list_of_objects"
                        | "list_of_different_objects"
                        | "not_empty_list"
                        | "list_length"
                        | "unique"
                )
            }) {
                "очікується список".into()
            } else {
                "некоректний формат значення".into()
            }
        }
        LivrCode::NotInteger => "очікується ціле число".into(),
        LivrCode::NotPositiveInteger => "очікується ціле додатне число".into(),
        LivrCode::NotDecimal | LivrCode::NotNumber => "очікується число".into(),
        LivrCode::NotPositiveDecimal => "очікується додатне число".into(),
        LivrCode::TooLow => match find_rule(rules, &["min_number", "number_between"])
            .and_then(|(_, args)| number_arg(args, 0))
        {
            Some(min) => format!("значення має бути не менше {min}"),
            None => "значення замале".into(),
        },
        LivrCode::TooHigh => match find_rule(rules, &["max_number", "number_between"])
            .and_then(|(name, args)| number_arg(args, usize::from(name == "number_between")))
        {
            Some(max) => format!("значення має бути не більше {max}"),
            None => "значення завелике".into(),
        },
        LivrCode::TooShort => match find_rule(rules, &["min_length", "length_between", "length_equal"])
            .and_then(|(_, args)| number_arg(args, 0))
        {
            Some(n) => format!("має бути щонайменше {}", counted(&n, ["символ", "символи", "символів"])),
            None => "занадто короткий текст".into(),
        },
        LivrCode::TooLong => match find_rule(rules, &["max_length", "length_between", "length_equal"])
            .and_then(|(name, args)| number_arg(args, usize::from(name == "length_between")))
        {
            Some(n) => format!("має бути не більше {}", counted(&n, ["символу", "символів", "символів"])),
            None => "занадто довгий текст".into(),
        },
        LivrCode::WrongEmail => "некоректна адреса електронної пошти".into(),
        LivrCode::WrongUrl => "некоректна веб-адреса".into(),
        LivrCode::WrongDate => "некоректна дата (очікується РРРР-ММ-ДД)".into(),
        LivrCode::WrongIban => "некоректний номер рахунку IBAN".into(),
        LivrCode::WrongFormat => "значення не відповідає формату".into(),
        LivrCode::FieldsNotEqual => "значення не збігаються".into(),
        LivrCode::NotAllowedValue => {
            let allowed = allowed_values(rules);
            if allowed.is_empty() || p.hint == Some(FieldHint::Choice) {
                format!("недопустиме значення «{text}»")
            } else {
                format!(
                    "недопустиме значення «{text}» (допустимі: {})",
                    allowed.join(", ")
                )
            }
        }
        LivrCode::WrongUuid if p.hint == Some(FieldHint::Reference) => "некоректне посилання".into(),
        LivrCode::WrongUuid => "некоректний ідентифікатор".into(),
        LivrCode::NotBoolean if p.hint == Some(FieldHint::Flag) => "очікується так/ні".into(),
        LivrCode::NotBoolean => "очікується так/ні (true або false)".into(),
        LivrCode::NotDigits => "очікуються лише цифри".into(),
        LivrCode::TooManyDecimals => match find_rule(rules, &["max_decimals"])
            .and_then(|(_, args)| number_arg(args, 0))
        {
            Some(n) => format!(
                "має бути не більше {} після коми",
                counted(&n, ["знака", "знаків", "знаків"])
            ),
            None => "забагато знаків після коми".into(),
        },
        LivrCode::DateTooEarly => match bound_text(rules, "iso_date", "min", false) {
            Some(min) => format!("дата має бути не раніше {min}"),
            None => "дата занадто рання".into(),
        },
        LivrCode::DateTooLate => match bound_text(rules, "iso_date", "max", false) {
            Some(max) => format!("дата має бути не пізніше {max}"),
            None => "дата занадто пізня".into(),
        },
        LivrCode::WrongDatetime => {
            "некоректні дата й час (очікується РРРР-ММ-ДДTгг:хх зі зсувом, наприклад 2026-10-29T10:00+02:00)"
                .into()
        }
        LivrCode::DatetimeTooEarly => match bound_text(rules, "iso_datetime", "min", true) {
            Some(min) => format!("дата й час мають бути не раніше {min}"),
            None => "дата й час занадто ранні".into(),
        },
        LivrCode::DatetimeTooLate => match bound_text(rules, "iso_datetime", "max", true) {
            Some(max) => format!("дата й час мають бути не пізніше {max}"),
            None => "дата й час занадто пізні".into(),
        },
        LivrCode::TooFewItems => match list_length(rules).0 {
            Some(n) => format!("кількість елементів має бути не менше {n}"),
            None => "замало елементів".into(),
        },
        LivrCode::TooManyItems => match list_length(rules).1 {
            Some(n) => format!("кількість елементів має бути не більше {n}"),
            None => "забагато елементів".into(),
        },
        LivrCode::NotUniqueItems => "елементи списку повторюються".into(),
        LivrCode::Required | LivrCode::CannotBeEmpty | LivrCode::ListExpected => return None,
    })
}

/// The text for a code declared by a rule of the service. If a rule of the field produced the code,
/// that rule provides the text; if it is a standard rule, the text is left to the kit. Only if no
/// rule of the field produced the code (it came from inside `or` or `list_of`) and the kit has no
/// text for it, the text comes from the service rule that returns the code (one text per code:
/// [`Inputs::declaration_findings`]).
fn own_text(inputs: &Inputs, p: &Problem<'_>) -> Option<String> {
    let text = match rule_of_code(inputs, p.code, p.rules) {
        Some((name, _)) => inputs.rule(name)?.texts.iter().find(|t| t.code == p.code)?,
        None if standard_text(p).is_some() => return None,
        None => inputs
            .rules
            .iter()
            .find_map(|r| r.texts.iter().find(|t| t.code == p.code))?,
    };
    Some((text.text)(p))
}

/// The problem text of a code (lowercase, after «Поле «…»: »).
fn problem(inputs: &Inputs, p: &Problem<'_>) -> String {
    if let Some(text) = inputs.refine.and_then(|refine| refine(p)) {
        return text;
    }
    if let Some(text) = own_text(inputs, p) {
        return text;
    }
    match standard_text(p) {
        Some(text) => text,
        None => format!("некоректне значення ({})", p.code),
    }
}

/// The message of one error.
fn message(inputs: &Inputs, path: &str, label: &FieldLabel, p: &Problem<'_>) -> String {
    let required = unfilled(p.code);
    let text = match (&label.label, required) {
        (Some(l), true) => format!("Не заповнено поле «{l}»"),
        (None, true) => format!("Не заповнено параметр «{path}»"),
        (Some(l), false) => format!("Поле «{l}»: {}", problem(inputs, p)),
        (None, false) => format!("Параметр «{path}»: {}", problem(inputs, p)),
    };
    match &label.row {
        Some(row) => format!("{row}: {}", lowercase_first(&text)),
        None => text,
    }
}

/// The rules of an object value (for items of `list_of_objects`).
fn object_rule() -> &'static Value {
    static RULE: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
    RULE.get_or_init(|| Value::String("any_object".into()))
}

/// One flattened error: its path, its code and the rules of its field.
type Flat<'a> = (Vec<Seg>, &'a str, Option<&'a Value>);

/// The errors of a tree in the order of the schema.
fn flatten<'a>(
    tree: &'a ErrorTree,
    rules: Option<&'a Value>,
    path: &mut Vec<Seg>,
    out: &mut Vec<Flat<'a>>,
) {
    match tree {
        ErrorTree::Code(code) => out.push((path.clone(), code.as_str(), rules)),
        ErrorTree::Object(fields) => {
            let schema = object_schema(rules, "nested_object");
            walk_object(fields, schema, path, out);
        }
        ErrorTree::List(items) => {
            let item_object = object_schema(rules, "list_of_objects");
            let item_rules = list_item_rules(rules);
            for (i, item) in items.iter().enumerate() {
                let Some(item) = item else { continue };
                path.push(Seg::Index(i));
                match (item, item_object) {
                    (ErrorTree::Object(fields), Some(schema)) => {
                        walk_object(fields, Some(schema), path, out);
                    }
                    // An item of `list_of_objects` that is not an object.
                    (ErrorTree::Code(code), Some(_)) => {
                        out.push((path.clone(), code.as_str(), Some(object_rule())));
                    }
                    _ => flatten(item, item_rules, path, out),
                }
                path.pop();
            }
        }
    }
}

fn walk_object<'a>(
    fields: &'a std::collections::BTreeMap<String, ErrorTree>,
    schema: Option<&'a Map<String, Value>>,
    path: &mut Vec<Seg>,
    out: &mut Vec<Flat<'a>>,
) {
    let mut keys: Vec<&String> = Vec::with_capacity(fields.len());
    if let Some(schema) = schema {
        keys.extend(schema.keys().filter(|k| fields.contains_key(*k)));
    }
    let rest: Vec<&String> = fields.keys().filter(|k| !keys.contains(k)).collect();
    keys.extend(rest);
    for key in keys {
        let tree = &fields[key];
        path.push(Seg::Field(key.clone()));
        flatten(tree, schema.and_then(|s| s.get(key)), path, out);
        path.pop();
    }
}

/// The nearest list item of a path: the path of the list and the index (`goods`, 2 for
/// `goods[2].qty`).
fn list_row(path: &[Seg]) -> Option<(String, usize)> {
    let pos = path.iter().rposition(|s| matches!(s, Seg::Index(_)))?;
    let Seg::Index(i) = path[pos] else {
        return None;
    };
    Some((path_text(&path[..pos]), i))
}

/// The text of the errors of a validation whose data was not an object.
pub(crate) const PARAMS_NOT_OBJECT_FIELD: &str = "Параметри мають бути об'єктом";

/// Errors of a LIVR validation as field messages.
///
/// `label(path)` names a field by the segments of its full path (`goods[2].qty`).
pub fn translate_with(
    inputs: &Inputs,
    errors: &Errors,
    schema: &Value,
    data: &Value,
    label: &dyn Fn(&[Seg]) -> FieldLabel,
) -> Vec<FieldError> {
    let Errors::Fields(fields) = errors else {
        return vec![FieldError::new("", PARAMS_NOT_OBJECT_FIELD)];
    };
    let mut flat = Vec::new();
    walk_object(fields, schema.as_object(), &mut Vec::new(), &mut flat);
    flat.into_iter()
        .map(|(path, code, rules)| {
            let text = path_text(&path);
            let l = label(&path);
            let problem = Problem {
                code,
                rules,
                value: value_at(data, &path),
                hint: l.hint,
            };
            let mut e = FieldError::new(text.clone(), message(inputs, &text, &l, &problem))
                .with_code(code)
                .with_pointer(field_pointer(&text));
            if let Some((rule, args)) = rule_of_code(inputs, code, rules) {
                e = e.with_rule(rule, args.clone());
            }
            e
        })
        .collect()
}

/// The built-in LIVR rules that give an error code (LIVR 2.0 specification).
const BUILTIN_CODES: &[(&str, &[&str])] = &[
    ("REQUIRED", &["required"]),
    ("CANNOT_BE_EMPTY", &["not_empty", "not_empty_list"]),
    ("NOT_ALLOWED_VALUE", &["one_of", "eq"]),
    (
        "TOO_LONG",
        &["max_length", "length_between", "length_equal"],
    ),
    (
        "TOO_SHORT",
        &["min_length", "length_between", "length_equal"],
    ),
    ("TOO_HIGH", &["max_number", "number_between"]),
    ("TOO_LOW", &["min_number", "number_between"]),
    ("NOT_INTEGER", &["integer", "positive_integer"]),
    ("NOT_POSITIVE_INTEGER", &["positive_integer"]),
    ("NOT_DECIMAL", &["decimal", "positive_decimal"]),
    ("NOT_POSITIVE_DECIMAL", &["positive_decimal"]),
    ("WRONG_EMAIL", &["email"]),
    ("WRONG_URL", &["url"]),
    ("WRONG_DATE", &["iso_date"]),
    ("WRONG_FORMAT", &["like"]),
    ("FIELDS_NOT_EQUAL", &["equal_to_field"]),
    (
        "LIST_EXPECTED",
        &["not_empty_list", "list_of", "list_of_objects"],
    ),
    (
        "FORMAT_ERROR",
        &[
            "string",
            "nested_object",
            "variable_object",
            "any_object",
            "list_of",
            "list_of_objects",
            "list_of_different_objects",
            "one_of",
            "eq",
            "max_length",
            "min_length",
            "length_between",
            "length_equal",
            "like",
            "integer",
            "decimal",
            "max_number",
            "min_number",
            "number_between",
        ],
    ),
];

/// The rule of the field that produced `code`, with its arguments: the first rule of the field that
/// can return it (a built-in rule by [`BUILTIN_CODES`], a LIVR 2.5 rule or a rule of the service by
/// its declared errors). `None` if no rule of the field matches (the code came from inside an alias
/// or an `or`).
fn rule_of_code<'a>(
    inputs: &Inputs,
    code: &str,
    rules: Option<&'a Value>,
) -> Option<(&'a str, &'a Value)> {
    let gives = |name: &str| {
        BUILTIN_CODES
            .iter()
            .any(|(c, names)| *c == code && names.contains(&name))
            || inputs
                .infos()
                .any(|r| r.name == name && r.errors.contains(&code))
    };
    rules_of(rules).into_iter().find(|(name, _)| gives(name))
}

/// Names a field by its path text and the list and index of its nearest list item.
pub(crate) type LabelByPath<'a> = dyn Fn(&str, Option<(&str, usize)>) -> FieldLabel + 'a;

/// [`translate_with`] for labels by path text.
pub(crate) fn translate(
    inputs: &Inputs,
    errors: &Errors,
    schema: &Value,
    data: &Value,
    label: &LabelByPath<'_>,
) -> Vec<FieldError> {
    translate_with(inputs, errors, schema, data, &|path| {
        let row = list_row(path);
        label(
            &path_text(path),
            row.as_ref().map(|(list, i)| (list.as_str(), *i)),
        )
    })
}

impl Inputs {
    /// Defects in the declarations of the service's rules, one per line. An empty result means that
    /// every rule has its own name, a description and a text for each of its codes (its own or the
    /// kit's), and no text for a code it does not return. The check and the schema of a rule are
    /// fields of [`crate::CustomRule`], so a rule without them does not compile. A service runs
    /// this in a test.
    pub fn declaration_findings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (i, rule) in self.rules.iter().enumerate() {
            let name = rule.info.name;
            if livr::Registry::builtin().contains(name) {
                out.push(format!("{name}: the name of a built-in LIVR rule"));
            }
            if self.rules[..i].iter().any(|r| r.info.name == name) {
                out.push(format!("{name}: declared twice"));
            }
            if name.is_empty() || rule.info.description.is_empty() {
                out.push(format!("{name}: no name or no description"));
            }
            for code in rule.info.errors {
                let p = Problem {
                    code,
                    rules: None,
                    value: None,
                    hint: None,
                };
                let own = rule.texts.iter().any(|t| t.code == *code);
                if !own && standard_text(&p).is_none() && !unfilled(code) {
                    out.push(format!("{name}: no text of the code {code}"));
                }
            }
            for t in rule.texts {
                let code = t.code;
                if !rule.info.errors.contains(&code) {
                    out.push(format!(
                        "{name}: a text of the code {code} it does not give"
                    ));
                }
                // LIVR does not say which rule of a field failed: for a code that both a standard
                // rule and a service rule return, the text would depend on the order of the rules
                if translated_by_the_kit(code) {
                    out.push(format!(
                        "{name}: its own text of the code {code}, which the kit translates; give a \
                         code of its own or refine the text with Refine"
                    ));
                }
                let other = self.rules[..i].iter().find(|r| {
                    r.texts
                        .iter()
                        .any(|o| o.code == code && !std::ptr::eq(*o, *t))
                });
                if let Some(other) = other {
                    out.push(format!(
                        "{name}: a text of the code {code} other than that of {}; one code, one \
                         `static` CodeText",
                        other.info.name
                    ));
                }
            }
        }
        out
    }
}

/// Whether the kit translates `code` itself: through its table, or as `REQUIRED` /
/// `CANNOT_BE_EMPTY`, for which the message itself says «Не заповнено».
fn translated_by_the_kit(code: &str) -> bool {
    let p = Problem {
        code,
        rules: None,
        value: None,
        hint: None,
    };
    unfilled(code) || standard_text(&p).is_some()
}

/// Whether the kit's table translates `code`. It covers the codes of [`BUILTIN_CODES`] and of the
/// LIVR 2.5 rules, except `REQUIRED`, `CANNOT_BE_EMPTY` (the message itself says «Не заповнено»)
/// and `LIST_EXPECTED` (no LIVR 2 rule returns it; «некоректне значення (LIST_EXPECTED)»).
#[cfg(test)]
pub(crate) fn translated(code: &str) -> bool {
    let p = Problem {
        code,
        rules: None,
        value: None,
        hint: None,
    };
    standard_text(&p).is_some()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

    use super::*;
    use crate::rules::LIVR_25_RULES;
    use crate::testing::{INPUTS, label_of};
    use serde_json::json;

    fn run(schema: Value, data: Value) -> Vec<(String, String)> {
        let v = livr::Validator::builder(&schema)
            .registry(&INPUTS.registry().unwrap())
            .build()
            .unwrap();
        run_with(v, schema, data)
    }

    /// [`run`] with the current time of `today` fixed.
    fn run_at(now: std::time::SystemTime, schema: Value, data: Value) -> Vec<(String, String)> {
        let registry = INPUTS.registry().unwrap();
        let v = livr::Validator::builder(&schema)
            .registry(&registry)
            .now(now)
            .build()
            .unwrap();
        run_with(v, schema, data)
    }

    fn run_with(v: livr::Validator, schema: Value, data: Value) -> Vec<(String, String)> {
        let errors = v.validate(&data).unwrap_err();
        translate(&INPUTS, &errors, &schema, &data, &|path, row| FieldLabel {
            label: label_of(path),
            row: row.map(|(l, i)| format!("{l}, рядок {}", i + 1)),
            hint: None,
        })
        .into_iter()
        .map(|e| (e.field, e.message))
        .collect()
    }

    /// The message of the problem of one field with these rules and this value.
    fn one(rules: Value, value: Value) -> String {
        let errors = run(json!({ "v": rules }), json!({ "v": value }));
        assert_eq!(errors.len(), 1, "{errors:?}");
        errors[0].1.clone()
    }

    #[test]
    fn messages_follow_the_order_of_the_schema() {
        let errors = run(
            json!({
                "zeta": ["required", "string"],
                "org": ["required", "uuid"],
                "limit": ["integer", {"number_between": [1, 100]}],
                "kind": {"one_of": ["a", "b"]},
                "goods": {"list_of_objects": {"qty": ["required", "even"], "price": "even"}},
                "tags": {"list_of": [{"max_length": 3}]},
            }),
            json!({"org": "1", "limit": 500, "kind": "c", "goods": [{"qty": 2}, {"price": 3}],
                   "tags": ["ab", "abcd"]}),
        );
        assert_eq!(
            errors,
            vec![
                ("zeta".into(), "Не заповнено параметр «zeta»".into()),
                (
                    "org".into(),
                    "Поле «Організація»: некоректний ідентифікатор".into()
                ),
                (
                    "limit".into(),
                    "Поле «Кількість рядків»: значення має бути не більше 100".into()
                ),
                (
                    "kind".into(),
                    "Поле «Вид»: недопустиме значення «c» (допустимі: a, b)".into()
                ),
                (
                    "goods[1].qty".into(),
                    "goods, рядок 2: не заповнено поле «Кількість»".into()
                ),
                (
                    "goods[1].price".into(),
                    "goods, рядок 2: параметр «goods[1].price»: непарне число 3".into()
                ),
                (
                    "tags[1]".into(),
                    "tags, рядок 2: параметр «tags[1]»: має бути не більше 3 символів".into()
                ),
            ]
        );
    }

    #[test]
    fn format_errors_name_the_expected_type() {
        let errors = run(
            json!({"name": "string", "doc": "any_object", "rows": {"list_of": "string"},
                   "x": "integer"}),
            json!({"name": {"a": 1}, "doc": 5, "rows": 7, "x": [1]}),
        );
        assert_eq!(errors[0].1, "Поле «Найменування»: очікується текст");
        assert_eq!(errors[1].1, "Поле «Документ»: очікується об'єкт");
        assert_eq!(errors[2].1, "Параметр «rows»: очікується список");
        assert_eq!(errors[3].1, "Параметр «x»: некоректний формат значення");
    }

    /// Every LIVR 2.0 code with the text the API returns.
    #[test]
    fn livr_2_codes_have_ukrainian_texts() {
        let cases = [
            (json!("integer"), json!("1.5"), "очікується ціле число"),
            (
                json!("positive_integer"),
                json!(-1),
                "очікується ціле додатне число",
            ),
            (json!("decimal"), json!("x"), "очікується число"),
            (
                json!("positive_decimal"),
                json!(-1.5),
                "очікується додатне число",
            ),
            (
                json!({"min_number": 5}),
                json!(1),
                "значення має бути не менше 5",
            ),
            (
                json!({"number_between": [1, 9]}),
                json!(10),
                "значення має бути не більше 9",
            ),
            (
                json!({"min_length": 2}),
                json!("a"),
                "має бути щонайменше 2 символи",
            ),
            (
                json!({"length_equal": 1}),
                json!("ab"),
                "має бути не більше 1 символу",
            ),
            (
                json!({"length_between": [1, 5]}),
                json!("abcdef"),
                "має бути не більше 5 символів",
            ),
            (
                json!("email"),
                json!("x@"),
                "некоректна адреса електронної пошти",
            ),
            (json!("url"), json!("ftp:x"), "некоректна веб-адреса"),
            (
                json!("iso_date"),
                json!("2026-02-30"),
                "некоректна дата (очікується РРРР-ММ-ДД)",
            ),
            (
                json!({"like": "^a"}),
                json!("b"),
                "значення не відповідає формату",
            ),
            (
                json!({"eq": "x"}),
                json!("y"),
                "недопустиме значення «y» (допустимі: x)",
            ),
        ];
        for (rules, value, want) in cases {
            assert_eq!(
                one(rules.clone(), value),
                format!("Параметр «v»: {want}"),
                "{rules}"
            );
        }
        let errors = run(
            json!({"a": "string", "b": {"equal_to_field": "a"}, "c": "not_empty"}),
            json!({"a": "x", "b": "y", "c": ""}),
        );
        assert_eq!(errors[0].1, "Параметр «b»: значення не збігаються");
        assert_eq!(errors[1].1, "Не заповнено параметр «c»");
    }

    #[test]
    fn livr_2_5_codes_have_ukrainian_texts() {
        // 2026-10-18T00:00:00Z
        let now = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_792_281_600);
        let errors = run_at(
            now,
            json!({
                "id": "uuid",
                "amount": {"max_decimals": 2},
                "code": "digits",
                "from": {"iso_date": {"min": "2026-01-01"}},
                "to": {"iso_date": {"max": "today"}},
                "at": {"iso_datetime": {"max": "2026-01-01"}},
                "codes": {"list_length": [1, 3]},
                "tags": "unique",
                "bankAccount": "iban",
                "status": {"not_one_of": ["DELETED"]},
                "post": "boolean",
                "moment": "iso_datetime",
                "from2": {"iso_datetime": {"min": "tomorrow"}},
                "many": {"list_length": {"max": 1}},
                "dec": {"max_decimals": 2},
            }),
            json!({"id": "x", "amount": "1.234", "code": "12a", "from": "2025-12-31",
                   "to": "2026-10-19", "at": "2026-01-02T00:00Z", "codes": [],
                   "tags": ["a", "a"], "bankAccount": "UA00", "status": "DELETED",
                   "post": "так", "moment": "2026-10-29", "from2": "2026-10-18T10:00Z",
                   "many": [1, 2], "dec": "x"}),
        );
        let messages: Vec<&str> = errors.iter().map(|(_, m)| m.as_str()).collect();
        assert_eq!(
            messages,
            vec![
                "Поле «Ідентифікатор»: некоректний ідентифікатор",
                "Поле «Сума»: має бути не більше 2 знаків після коми",
                "Поле «Код»: очікуються лише цифри",
                "Поле «Початок періоду»: дата має бути не раніше 2026-01-01",
                "Поле «Кінець періоду»: дата має бути не пізніше сьогоднішньої дати",
                "Параметр «at»: дата й час мають бути не пізніше 2026-01-01 (UTC)",
                "Поле «Коди»: кількість елементів має бути не менше 1",
                "Параметр «tags»: елементи списку повторюються",
                "Поле «Банківський рахунок»: некоректний номер рахунку IBAN",
                "Поле «Стан»: недопустиме значення «DELETED»",
                "Поле «Провести»: очікується так/ні (true або false)",
                "Параметр «moment»: некоректні дата й час (очікується РРРР-ММ-ДДTгг:хх зі зсувом, \
                 наприклад 2026-10-29T10:00+02:00)",
                "Параметр «from2»: дата й час мають бути не раніше завтрашньої дати (UTC)",
                "Параметр «many»: кількість елементів має бути не більше 1",
                "Параметр «dec»: очікується число",
            ]
        );
    }

    /// Each code of a rule of LIVR 2.5 has a text in the kit's table.
    #[test]
    fn every_code_of_the_standard_rules_is_translated() {
        for r in LIVR_25_RULES {
            for code in r.errors {
                assert!(
                    matches!(*code, "REQUIRED") || translated(code),
                    "{}: {code}",
                    r.name
                );
            }
        }
        for (code, _) in BUILTIN_CODES {
            assert!(
                matches!(*code, "REQUIRED" | "CANNOT_BE_EMPTY" | "LIST_EXPECTED")
                    || translated(code),
                "{code}"
            );
        }
        // An unknown code is named.
        assert_eq!(
            problem(
                &INPUTS,
                &Problem {
                    code: "LIST_EXPECTED",
                    rules: None,
                    value: None,
                    hint: None
                }
            ),
            "некоректне значення (LIST_EXPECTED)"
        );
    }

    /// A form's hint about its field changes the text of four codes.
    #[test]
    fn hints_of_a_form_change_the_texts() {
        let schema =
            json!({"a": "string", "b": {"one_of": ["X", "Y"]}, "c": "uuid", "d": "boolean"});
        let data = json!({"a": {"x": 1}, "b": "Z", "c": "x", "d": "так"});
        let v = livr::Validator::builder(&schema).build().unwrap();
        let errors = v.validate(&data).unwrap_err();
        let hints = |path: &str| match path {
            "a" => FieldHint::Text,
            "b" => FieldHint::Choice,
            "c" => FieldHint::Reference,
            _ => FieldHint::Flag,
        };
        let messages: Vec<String> =
            translate(&INPUTS, &errors, &schema, &data, &|path, _| FieldLabel {
                label: Some(path.to_uppercase()),
                row: None,
                hint: Some(hints(path)),
            })
            .into_iter()
            .map(|e| e.message)
            .collect();
        assert_eq!(
            messages,
            vec![
                "Поле «A»: очікується текст",
                "Поле «B»: недопустиме значення «Z»",
                "Поле «C»: некоректне посилання",
                "Поле «D»: очікується так/ні",
            ]
        );
        // A field that is a text by its kind but has no `string` rule.
        let schema = json!({"a": {"max_length": 3}});
        let errors = livr::Validator::builder(&schema)
            .build()
            .unwrap()
            .validate(&json!({"a": [1]}))
            .unwrap_err();
        let text = translate(&INPUTS, &errors, &schema, &json!({"a": [1]}), &|_, _| {
            FieldLabel {
                label: None,
                row: None,
                hint: Some(FieldHint::Text),
            }
        });
        assert_eq!(text[0].message, "Параметр «a»: очікується текст");
    }

    /// The texts of a rule of the service come with its declaration; a refinement of the
    /// service runs first.
    #[test]
    fn a_rule_of_the_service_brings_its_texts() {
        assert_eq!(
            one(json!("even"), json!(3)),
            "Параметр «v»: непарне число 3"
        );
        // A code of the rule `code`: its text names the value.
        assert_eq!(
            one(json!("code"), json!("ab")),
            "Параметр «v»: код «ab» має бути з 3 латинських літер"
        );
        // The refinement of a standard code: `like` of three capitals.
        assert_eq!(
            one(json!({"like": "^[A-Z]{3}$"}), json!("x")),
            "Параметр «v»: очікується код з трьох великих літер"
        );
    }

    #[test]
    fn declarations_of_rules_are_checked() {
        assert!(
            INPUTS.declaration_findings().is_empty(),
            "{:?}",
            INPUTS.declaration_findings()
        );
        let rule = INPUTS.rules()[0];
        let wrong =
            |info: crate::RuleInfo, texts: &'static [&'static crate::CodeText]| crate::CustomRule {
                info,
                texts,
                ..rule
            };
        static SHARED: crate::CodeText = crate::CodeText {
            code: "NOT_EVEN",
            text: |_| "непарне".into(),
        };
        static ODD: crate::CodeText = crate::CodeText {
            code: "ODD",
            text: |_| String::new(),
        };
        static OTHER: crate::CodeText = crate::CodeText {
            code: "NOT_EVEN",
            text: |_| "інший текст".into(),
        };
        static EVEN_TEXTS: [&crate::CodeText; 2] = [&SHARED, &ODD];
        static TWIN_TEXTS: [&crate::CodeText; 1] = [&SHARED];
        static OTHER_TEXTS: [&crate::CodeText; 1] = [&OTHER];
        static RULES: std::sync::OnceLock<Vec<crate::CustomRule>> = std::sync::OnceLock::new();
        let rules = RULES.get_or_init(|| {
            vec![
                wrong(
                    crate::RuleInfo::own("uuid", "Ідентифікатор", &["WRONG_UUID"]),
                    &[],
                ),
                wrong(
                    crate::RuleInfo::own("even", "", &["NOT_EVEN", "WRONG_DATE"]),
                    &[],
                ),
                wrong(
                    crate::RuleInfo::own("even", "Парне", &["NOT_EVEN"]),
                    &EVEN_TEXTS,
                ),
                // One code of two rules with one text: no finding.
                wrong(
                    crate::RuleInfo::own("twin", "Близнюк", &["NOT_EVEN"]),
                    &TWIN_TEXTS,
                ),
                wrong(
                    crate::RuleInfo::own("other", "Інше", &["NOT_EVEN"]),
                    &OTHER_TEXTS,
                ),
            ]
        });
        assert_eq!(
            Inputs::new(rules).declaration_findings(),
            vec![
                "uuid: the name of a built-in LIVR rule",
                "even: no name or no description",
                "even: no text of the code NOT_EVEN",
                "even: declared twice",
                "even: a text of the code ODD it does not give",
                "other: a text of the code NOT_EVEN other than that of even; one code, one \
                 `static` CodeText",
            ]
        );
    }

    /// A service rule's text applies only to a field that has that rule, in whatever order the
    /// field lists its rules: the probe (a standard `like` and a service rule on one field, in both
    /// orders) returns the failed rule's text and `rule`. A service code from inside `or` gets the
    /// text of the rule that returns it.
    #[test]
    fn a_text_of_a_rule_stays_in_its_fields() {
        let schema = json!({
            "phone": {"like": "^\\d+$"},
            "label": "tag",
            "pair": {"or": ["even", "even"]},
            "likeThenTag": [{"like": "^[a-z0-9]+$"}, "tag"],
            "tagThenLike": ["tag", {"like": "^\\d+$"}],
        });
        let data = json!({"phone": "abc", "label": "a1", "pair": 3, "likeThenTag": "12",
                          "tagThenLike": "ab"});
        let errors = livr::Validator::builder(&schema)
            .registry(&INPUTS.registry().unwrap())
            .build()
            .unwrap()
            .validate(&data)
            .unwrap_err();
        let got: Vec<(String, String, Value)> =
            translate(&INPUTS, &errors, &schema, &data, &|_, _| {
                FieldLabel::default()
            })
            .iter()
            .map(|e| {
                let d = e.details_json();
                (e.field.clone(), e.message.clone(), d["rule"].clone())
            })
            .collect();
        assert_eq!(
            got,
            vec![
                (
                    "phone".into(),
                    "Параметр «phone»: значення не відповідає формату".into(),
                    json!("like")
                ),
                (
                    "label".into(),
                    "Параметр «label»: некоректний тег".into(),
                    json!("tag")
                ),
                (
                    "pair".into(),
                    "Параметр «pair»: непарне число 3".into(),
                    Value::Null
                ),
                (
                    "likeThenTag".into(),
                    "Параметр «likeThenTag»: некоректний тег".into(),
                    json!("tag")
                ),
                (
                    "tagThenLike".into(),
                    "Параметр «tagThenLike»: значення не відповідає формату".into(),
                    json!("like")
                ),
            ]
        );
    }

    /// A service rule's text for a code that the kit translates is a declaration finding, because
    /// LIVR does not say which rule of a field returned the code.
    #[test]
    fn an_own_text_of_a_standard_code_is_refused() {
        static STANDARD: crate::CodeText = crate::CodeText {
            code: "WRONG_FORMAT",
            text: |_| "некоректний тег".into(),
        };
        static REQUIRED: crate::CodeText = crate::CodeText {
            code: "REQUIRED",
            text: |_| "обов'язкове".into(),
        };
        static TEXTS: [&crate::CodeText; 2] = [&STANDARD, &REQUIRED];
        static RULES: std::sync::OnceLock<Vec<crate::CustomRule>> = std::sync::OnceLock::new();
        let rule = INPUTS.rules()[0];
        let rules = RULES.get_or_init(|| {
            vec![
                crate::CustomRule {
                    info: crate::RuleInfo::own("word", "Слово", &["WRONG_FORMAT", "REQUIRED"]),
                    texts: &TEXTS,
                    ..rule
                },
                // A standard code without its own text is allowed (`WRONG_DATE` of a date).
                crate::CustomRule {
                    info: crate::RuleInfo::own("day", "День", &["WRONG_DATE"]),
                    texts: &[],
                    ..rule
                },
            ]
        });
        assert_eq!(
            Inputs::new(rules).declaration_findings(),
            vec![
                "word: its own text of the code WRONG_FORMAT, which the kit translates; give a \
                 code of its own or refine the text with Refine",
                "word: its own text of the code REQUIRED, which the kit translates; give a code \
                 of its own or refine the text with Refine",
            ]
        );
    }

    #[test]
    fn details_of_livr_3_name_the_rule() {
        let schema = json!({"a": ["required"], "b": [{"max_length": 2}], "c": "even",
                            "rows": {"list_of_objects": {"q": "even"}}});
        let data = json!({"b": "abc", "c": 1, "rows": [{"q": 4}, {"q": 5}]});
        let errors = livr::Validator::builder(&schema)
            .registry(&INPUTS.registry().unwrap())
            .build()
            .unwrap()
            .validate(&data)
            .unwrap_err();
        let details: Vec<Value> = translate(&INPUTS, &errors, &schema, &data, &|_, _| {
            FieldLabel::default()
        })
        .iter()
        .map(FieldError::details_json)
        .collect();
        assert_eq!(
            details[0],
            json!({"field": "a", "message": "Не заповнено параметр «a»", "code": "REQUIRED",
                   "rule": "required", "params": null, "pointer": "/a"})
        );
        assert_eq!(details[1]["rule"], "max_length");
        assert_eq!(details[1]["params"], 2);
        assert_eq!(details[2]["rule"], "even");
        assert_eq!(details[2]["code"], "NOT_EVEN");
        assert_eq!(details[3]["field"], "rows[1].q");
        assert_eq!(details[3]["pointer"], "/rows/1/q");
    }

    #[test]
    fn data_that_is_not_an_object() {
        let schema = json!({"a": "string"});
        let errors = livr::Validator::builder(&schema)
            .build()
            .unwrap()
            .validate(&json!([1]))
            .unwrap_err();
        let out = translate(&INPUTS, &errors, &schema, &json!([1]), &|_, _| {
            FieldLabel::default()
        });
        assert_eq!(
            out,
            vec![FieldError::new("", "Параметри мають бути об'єктом")]
        );
    }

    #[test]
    fn paths_and_indexes() {
        assert_eq!(strip_indexes("goods[12].qty"), "goods.qty");
        assert_eq!(
            path_text(&[
                Seg::Field("a".into()),
                Seg::Index(2),
                Seg::Field("b".into())
            ]),
            "a[2].b"
        );
        assert_eq!(
            list_row(&[
                Seg::Field("a".into()),
                Seg::Index(2),
                Seg::Field("b".into())
            ]),
            Some(("a".into(), 2))
        );
        assert_eq!(lowercase_first("Не заповнено"), "не заповнено");
        assert_eq!(lowercase_first(""), "");
    }
}
