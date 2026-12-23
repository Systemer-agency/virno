//! Custom LIVR rules for the value types of the API («Типи даних»): decimals as strings, dates,
//! months and account codes. These rules are the project's own, because no LIVR version defines
//! these types, and their formats follow the kernel parsers. The schemas also use LIVR 2.5 rules
//! (`uuid`, `boolean`, `required_if`, `when`, `iso_date {min, max}` …). These are built-in rules of
//! the `livr` crate (0.2), registered by [`Registry::default`].
//!
//! Like the built-in rules, every rule of the model skips empty values (`null`, `""`) and takes no
//! arguments. A valid value becomes its canonical string (`"1 200,5"` → `"1200.50"` for `amount`),
//! which [`Valid`](super::Valid) parses in typed inputs. Every LIVR validator of the project has
//! the same rules (the Flutter client implements them for dart-livr). [`RULES`] describes them for
//! `rpc.discover`, followed by the LIVR 2.5 rules that the schemas use. Those are built into the
//! library and not registered here, but `rpc.discover.customRules` still describes them (Ukrainian
//! texts, error codes) with the marker `"livr": "2.5"`, which means the released LIVR 2.5.
//!
//! Error codes: `WRONG_AMOUNT`, `WRONG_QTY`, `WRONG_PRICE`, `WRONG_RATE`, `WRONG_NUMBER`,
//! `NUMBER_OUT_OF_RANGE`, `WRONG_DATE`, `DATE_OUT_OF_RANGE`, `WRONG_PERIOD`, `WRONG_ACCOUNT` and
//! those of the analytics. The 2.5 rules give the codes of the draft (`WRONG_UUID`, `NOT_BOOLEAN`,
//! …), translated in the same place.

use std::borrow::Cow;
use std::fmt::Display;
use std::str::FromStr;
use std::sync::OnceLock;

use kernel::{Amount, Decimal, KernelError, Period, Price, Qty, Rate};
use livr::util::is_no_value;
use livr::{CompileCtx, Ctx, Outcome, Registry, Rule, SchemaError, Value, rule_fn};
use rpc_kit::{CodeText, CustomRule, Inputs, Problem, RuleSchema};

pub use rpc_kit::{LIVR_25_MARKER, RuleInfo};

/// The `NUMBER_OUT_OF_RANGE` text of the number rules: it gives the limit of the kernel type behind
/// the field's rule, as the kernel reports it.
fn out_of_range(p: &Problem<'_>) -> String {
    let limit = p
        .rule(&["amount", "qty", "price", "rate"])
        .and_then(|(rule, _)| number_limit(rule, &p.value_text()));
    match limit {
        Some(limit) => format!("значення перевищує допустиму межу ±{limit}"),
        None => "значення перевищує допустиму межу".into(),
    }
}

/// The limit of a number rule for a value out of range, as the kernel reports it.
fn number_limit(rule: &str, text: &str) -> Option<String> {
    let err = match rule {
        "amount" => text.parse::<Amount>().err(),
        "qty" => text.parse::<Qty>().err(),
        "price" => text.parse::<Price>().err(),
        "rate" => text.parse::<Rate>().err(),
        _ => None,
    };
    match err {
        Some(KernelError::OutOfRange { limit, .. }) => Some(limit),
        _ => None,
    }
}

/// `NUMBER_OUT_OF_RANGE` of the four number rules: one text ([`out_of_range`]).
static OUT_OF_RANGE: CodeText = CodeText {
    code: "NUMBER_OUT_OF_RANGE",
    text: out_of_range,
};

/// The rules of the model, each declared once: the check, the texts of its codes, its schema
/// (a component of the OpenRPC document). `WRONG_DATE` of `date` is the kit's text of `iso_date`.
pub const MODEL: &[CustomRule] = &[
    CustomRule {
        info: RuleInfo::own(
            "amount",
            "Сума: число рядком або числом, кома чи крапка, пробіли між розрядами; не більше 2 знаків після коми після округлення, межа ±10 000 000 000 000; результат — рядок із 2 знаками («1200.50»)",
            &["WRONG_AMOUNT", "NUMBER_OUT_OF_RANGE"],
        ),
        check: |args, ctx| Ok(Box::new(amount(args, ctx)?)),
        texts: &[
            &CodeText {
                code: "WRONG_AMOUNT",
                text: |_| "некоректна сума".into(),
            },
            &OUT_OF_RANGE,
        ],
        schema: RuleSchema::Component("Amount", || shared("Amount")),
    },
    CustomRule {
        info: RuleInfo::own(
            "qty",
            "Кількість: як amount, 3 знаки після коми, межа ±1 000 000 000",
            &["WRONG_QTY", "NUMBER_OUT_OF_RANGE"],
        ),
        check: |args, ctx| Ok(Box::new(qty(args, ctx)?)),
        texts: &[
            &CodeText {
                code: "WRONG_QTY",
                text: |_| "некоректна кількість".into(),
            },
            &OUT_OF_RANGE,
        ],
        schema: RuleSchema::Component("Qty", || shared("Qty")),
    },
    CustomRule {
        info: RuleInfo::own(
            "price",
            "Ціна: як amount, 4 знаки після коми, межа ±1 000 000 000 000",
            &["WRONG_PRICE", "NUMBER_OUT_OF_RANGE"],
        ),
        check: |args, ctx| Ok(Box::new(price(args, ctx)?)),
        texts: &[
            &CodeText {
                code: "WRONG_PRICE",
                text: |_| "некоректна ціна".into(),
            },
            &OUT_OF_RANGE,
        ],
        schema: RuleSchema::Component("Price", || shared("Price")),
    },
    CustomRule {
        info: RuleInfo::own(
            "rate",
            "Курс або ставка: як amount, 4 знаки після коми, межа 1 000 000",
            &["WRONG_RATE", "NUMBER_OUT_OF_RANGE"],
        ),
        check: |args, ctx| Ok(Box::new(rate(args, ctx)?)),
        texts: &[
            &CodeText {
                code: "WRONG_RATE",
                text: |_| "некоректний курс".into(),
            },
            &OUT_OF_RANGE,
        ],
        schema: RuleSchema::Component("Rate", || shared("Rate")),
    },
    CustomRule {
        info: RuleInfo::own(
            "number",
            "Десяткове число довільної точності рядком або числом (кома чи крапка); результат — рядок",
            &["WRONG_NUMBER"],
        ),
        check: |args, ctx| Ok(Box::new(number(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_NUMBER",
            text: |_| "некоректне число".into(),
        }],
        schema: RuleSchema::Component("Decimal", || shared("Decimal")),
    },
    CustomRule {
        info: RuleInfo::own(
            "date",
            "Дата «РРРР-ММ-ДД» з роком від 1900 до 2200 (пробіли довкола відкидаються)",
            &["WRONG_DATE", "DATE_OUT_OF_RANGE"],
        ),
        check: |args, ctx| Ok(Box::new(date(args, ctx)?)),
        texts: &[&CodeText {
            code: "DATE_OUT_OF_RANGE",
            text: |p| {
                format!(
                    "дата «{}» поза допустимим діапазоном: рік має бути від {} до {}",
                    p.value_text(),
                    kernel::MIN_YEAR,
                    kernel::MAX_YEAR
                )
            },
        }],
        schema: RuleSchema::Component("Date", || shared("Date")),
    },
    CustomRule {
        info: RuleInfo::own("period", "Місяць «РРРР-ММ»", &["WRONG_PERIOD"]),
        check: |args, ctx| Ok(Box::new(period(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_PERIOD",
            text: |_| "некоректний місяць (очікується РРРР-ММ)".into(),
        }],
        schema: RuleSchema::Component("Period", || shared("Period")),
    },
    CustomRule {
        info: RuleInfo::own(
            "account",
            "Код рахунку плану рахунків: 2–6 цифр (рядком або числом); наявність рахунку перевіряє сервер",
            &["WRONG_ACCOUNT"],
        ),
        check: |args, ctx| Ok(Box::new(account(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_ACCOUNT",
            text: |_| "некоректний код рахунку".into(),
        }],
        schema: RuleSchema::Component("Account", || shared("Account")),
    },
    CustomRule {
        info: RuleInfo::own(
            "analytic_type_code",
            "Код виду аналітики: ядра — малі латинські літери, цифри й «_», модуля — «<модуль>.<код>», користувача — «user.t<номер>»; наявність виду перевіряє сервер",
            &["WRONG_ANALYTIC_TYPE_CODE"],
        ),
        check: |args, ctx| Ok(Box::new(analytic_type_code(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_ANALYTIC_TYPE_CODE",
            text: |_| "некоректний код виду аналітики".into(),
        }],
        schema: RuleSchema::Component("AnalyticTypeCode", || shared("AnalyticTypeCode")),
    },
    CustomRule {
        info: RuleInfo::own(
            "analytics",
            "Блок «Аналітика»: об'єкт «код виду аналітики → id значення»; порожнє значення відкидається; чи вид увімкнено в організації на дату документа й чи значення з довідника виду, перевіряє сервер",
            &["WRONG_ANALYTICS"],
        ),
        check: |args, ctx| Ok(Box::new(analytics(args, ctx)?)),
        texts: &[&CodeText {
            code: "WRONG_ANALYTICS",
            text: |_| {
                "аналітика — це перелік «вид аналітики → значення»: код виду й id елемента довідника"
                    .into()
            },
        }],
        schema: RuleSchema::Component("Analytics", || shared("Analytics")),
    },
    // An object field described by its declared type: `rpc_kit::ObjectParam`.
    rpc_kit::OBJECT,
];

/// The input language of the `ledgerd` API (`rpc-kit`): the rules of the model, the texts the
/// program refines ([`super::messages::refine`]), `uuid` as the component `Id` and the common
/// labels of parameter names ([`super::common_label`]).
pub const INPUTS: Inputs = Inputs::new(MODEL)
    .refine(super::messages::refine)
    .standard_schemas(&[("uuid", RuleSchema::Component("Id", || shared("Id")))])
    .common_labels(super::messages::common_label);

/// The rules listed in `rpc.discover.customRules`: the model's rules in declaration order, then the
/// library's LIVR 2.5 rules that the schemas use.
pub const RULES: &[RuleInfo] =
    &INPUTS.described::<{ MODEL.len() + rpc_kit::LIVR_25_RULES.len() }>();

/// Error codes of the fixed-scale number rules for a value that is not a number of the type.
fn number_text(value: &Value) -> Option<Cow<'_, str>> {
    match value {
        Value::String(s) => Some(Cow::Borrowed(s.as_str())),
        Value::Number(n) => Some(Cow::Owned(n.to_string())),
        Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => None,
    }
}

/// The value replaced by its canonical form, unchanged when it already is canonical.
fn canonical(value: &Value, text: String) -> Outcome {
    if value.as_str() == Some(text.as_str()) {
        Outcome::Valid
    } else {
        Outcome::Value(Value::String(text))
    }
}

/// A rule of a kernel number type (`Amount`, `Qty`, `Price`, `Rate`): the kernel parser decides
/// (separators, scale, limits), so the API accepts exactly what documents accept.
fn fixed_number<T>(value: &Value, wrong: &'static str) -> Outcome
where
    T: FromStr<Err = KernelError> + Display,
{
    if is_no_value(value) {
        return Outcome::Valid;
    }
    let Some(text) = number_text(value) else {
        return Outcome::code(wrong);
    };
    match text.parse::<T>() {
        Ok(v) => canonical(value, v.to_string()),
        Err(KernelError::OutOfRange { .. }) => Outcome::code("NUMBER_OUT_OF_RANGE"),
        Err(_) => Outcome::code(wrong),
    }
}

/// A decimal written like the engine reads `decimal` fields: spaces dropped, comma or dot.
pub(crate) fn parse_decimal(text: &str) -> Option<Decimal> {
    let normalized: String = text
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == ',' { '.' } else { c })
        .collect();
    normalized
        .parse::<Decimal>()
        .or_else(|_| Decimal::from_scientific(&normalized))
        // saturate: a text that is neither a decimal nor in scientific notation is not a number (the rule reports it)
        .ok()
}

/// Whether a trimmed text is an account code: 2–6 ASCII digits.
pub(crate) fn is_account_code(code: &str) -> bool {
    (2..=6).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_digit())
}

macro_rules! rule {
    ($(#[$doc:meta])* $name:ident, $check:expr) => {
        $(#[$doc])*
        pub fn $name(
            _args: &[Value],
            _ctx: &mut CompileCtx<'_>,
        ) -> Result<impl Rule + use<>, SchemaError> {
            Ok(rule_fn(|value: &Value, _ctx: &Ctx<'_>| -> Outcome {
                let check: fn(&Value) -> Outcome = $check;
                check(value)
            }))
        }
    };
}

rule!(
    /// `amount`: a sum of money (2 decimals).
    amount,
    |value| fixed_number::<Amount>(value, "WRONG_AMOUNT")
);

rule!(
    /// `qty`: a quantity (3 decimals).
    qty,
    |value| fixed_number::<Qty>(value, "WRONG_QTY")
);

rule!(
    /// `price`: a price (4 decimals).
    price,
    |value| fixed_number::<Price>(value, "WRONG_PRICE")
);

rule!(
    /// `rate`: an exchange rate or a percentage rate (4 decimals).
    rate,
    |value| fixed_number::<Rate>(value, "WRONG_RATE")
);

rule!(
    /// `number`: a decimal of any scale.
    number,
    |value| {
        if is_no_value(value) {
            return Outcome::Valid;
        }
        match number_text(value).and_then(|t| parse_decimal(&t)) {
            Some(d) => canonical(value, d.to_string()),
            None => Outcome::code("WRONG_NUMBER"),
        }
    }
);

rule!(
    /// `date`: `YYYY-MM-DD` within the supported years.
    date,
    |value| match value {
        v if is_no_value(v) => Outcome::Valid,
        Value::String(s) => match kernel::parse_date(s) {
            Ok(d) => canonical(value, d.format("%Y-%m-%d").to_string()),
            Err(KernelError::DateOutOfRange { .. }) => Outcome::code("DATE_OUT_OF_RANGE"),
            Err(_) => Outcome::code("WRONG_DATE"),
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Outcome::code("WRONG_DATE")
        }
    }
);

rule!(
    /// `period`: a month `YYYY-MM`.
    period,
    |value| match value {
        v if is_no_value(v) => Outcome::Valid,
        Value::String(s) => match s.parse::<Period>() {
            Ok(p) => canonical(value, p.to_string()),
            Err(_) => Outcome::code("WRONG_PERIOD"),
        },
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            Outcome::code("WRONG_PERIOD")
        }
    }
);

rule!(
    /// `account`: the format of an account code (its existence is a business check).
    account,
    |value| {
        if is_no_value(value) {
            return Outcome::Valid;
        }
        match number_text(value) {
            Some(t) if is_account_code(t.trim()) => canonical(value, t.trim().to_string()),
            _ => Outcome::code("WRONG_ACCOUNT"),
        }
    }
);

rule!(
    /// `analytic_type_code`: the grammar of an analytic type code
    /// ([`crate::platform::analytics::AnalyticTypeCode::parse`]). Whether the type exists and is in
    /// force is a business check.
    analytic_type_code,
    |value| {
        if is_no_value(value) {
            return Outcome::Valid;
        }
        match value {
            Value::String(s) => match crate::platform::analytics::AnalyticTypeCode::parse(s.trim()) {
                Ok(code) => canonical(value, code.as_str().to_string()),
                Err(_) => Outcome::code("WRONG_ANALYTIC_TYPE_CODE"),
            },
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                Outcome::code("WRONG_ANALYTIC_TYPE_CODE")
            }
        }
    }
);

rule!(
    /// `analytics`: the «Аналітика» block (`engine::analytics::Analytics`), an object that maps
    /// type codes ([`crate::platform::analytics::AnalyticTypeCode::parse`]) to the ids of their
    /// values. A blank value is dropped. Whether a type is turned on and a value belongs to its
    /// catalog is a business check on save.
    analytics,
    |value| {
        if is_no_value(value) {
            return Outcome::Valid;
        }
        let Value::Object(map) = value else {
            return Outcome::code("WRONG_ANALYTICS");
        };
        let mut out = serde_json::Map::new();
        for (code, v) in map {
            let Ok(code) = crate::platform::analytics::AnalyticTypeCode::parse(code.trim()) else {
                return Outcome::code("WRONG_ANALYTICS");
            };
            match v {
                Value::Null => {}
                Value::String(s) if s.trim().is_empty() => {}
                Value::String(s) => match kernel::Id::parse(s.trim()) {
                    Ok(id) => {
                        out.insert(code.as_str().to_string(), Value::String(id.to_string()));
                    }
                    Err(_) => return Outcome::code("WRONG_ANALYTICS"),
                },
                Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                    return Outcome::code("WRONG_ANALYTICS");
                }
            }
        }
        let out = Value::Object(out);
        if *value == out {
            Outcome::Valid
        } else {
            Outcome::Value(out)
        }
    }
);

/// The body of the shared schema `name` in the OpenRPC document (`openrpc::components::shared`):
/// the schema that a model rule with this component declares.
fn shared(name: &str) -> Value {
    match crate::platform::api::openrpc::components::shared().remove(name) {
        Some(body) => body,
        // A component the document does not have: the test of the declarations names it.
        None => Value::Null,
    }
}

/// The library's built-in LIVR 2.5 `uuid` rule as a builder. `input!` declares it under its own
/// name only to type its output as `Valid<Id>`; the checks, the arguments (`"v7"`) and the error
/// codes are the library's.
pub fn uuid(args: &[Value], _ctx: &mut CompileCtx<'_>) -> Result<impl Rule + use<>, SchemaError> {
    let rules = serde_json::json!({ "uuid": args });
    let chain = CompileCtx::new(Registry::builtin()).compile_field(&rules)?;
    Ok(rule_fn(move |value: &Value, ctx: &Ctx<'_>| {
        chain.check(value, ctx)
    }))
}

/// The built-in rules (LIVR 2.0 and 2.5) plus the custom ones: the registry for every validator
/// built at run time (documents, catalogs). Returns an internal error if the model's rules are
/// declared with a defect ([`rpc_kit::Inputs::registry`]; the test
/// `every_rule_of_the_model_has_a_check_texts_and_a_schema` reports it first).
pub fn registry() -> crate::error::Result<&'static Registry> {
    static REGISTRY: OnceLock<std::result::Result<Registry, String>> = OnceLock::new();
    REGISTRY
        .get_or_init(|| INPUTS.registry().map_err(|findings| findings.join("; ")))
        .as_ref()
        .map_err(|findings| {
            crate::error::Error::internal(format!(
                "правила входу оголошено з помилками: {findings}"
            ))
        })
}

/// A validator of a schema built at run time, with the custom rules.
pub fn validator(schema: &Value) -> crate::error::Result<livr::Validator> {
    livr::Validator::builder(schema)
        .registry(registry()?)
        .build()
        .map_err(|e| {
            crate::error::Error::internal(format!("некоректна схема LIVR: {}", e.message()))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(rule: &str, value: Value) -> std::result::Result<Value, String> {
        let v = validator(&json!({ "v": rule })).unwrap();
        v.validate(&json!({ "v": value }))
            .map(|out| out.get("v").cloned().unwrap_or(Value::Null))
            .map_err(|e| {
                e.field("v")
                    .and_then(|t| t.as_code())
                    .unwrap_or("")
                    .to_string()
            })
    }

    /// Every rule of the model is declared once with its check, the texts of its codes and its
    /// schema (`rpc-kit`): the check and the schema are fields of the declaration, the texts
    /// are checked here.
    #[test]
    fn every_rule_of_the_model_has_a_check_texts_and_a_schema() {
        assert!(
            INPUTS.declaration_findings().is_empty(),
            "{:?}",
            INPUTS.declaration_findings()
        );
        for r in MODEL {
            assert!(registry().unwrap().contains(r.info.name), "{}", r.info.name);
            assert_eq!(
                crate::platform::api::openrpc::livr::mapping(r.info.name),
                Some(rpc_kit::Mapping::Schema),
                "{}",
                r.info.name
            );
        }
    }

    /// The rules that `input!` declares for typed outputs are the model's rules and `uuid` (the
    /// library rule typed as `Valid<Id>`): a model rule that `input!` lacks could not be used in a
    /// typed input, and a rule that only `input!` has would have no texts or schema.
    #[test]
    fn input_declares_the_rules_of_the_model() {
        let source = include_str!("../usecase.rs");
        let mut declared: Vec<&str> = source
            .lines()
            .filter_map(|l| l.trim().strip_prefix("#[rule("))
            .filter_map(|l| l.split_once(" = $crate::usecase::"))
            // The model's rules and `object` of rpc-kit, but not the forbidden `any_object`, whose
            // output does not convert from LIVR.
            .filter(|(_, path)| {
                path.starts_with("rules::") || path.starts_with("rpc_kit_object_rule")
            })
            .map(|(name, _)| name)
            .collect();
        declared.sort_unstable();
        let mut model: Vec<&str> = MODEL.iter().map(|r| r.info.name).chain(["uuid"]).collect();
        model.sort_unstable();
        assert_eq!(declared, model);
    }

    /// Every rule named in the input schemas of the core methods (`TestApp` without the modules) is
    /// in `livr_rule_names()`. `every_rule_of_the_model_has_a_check_texts_and_a_schema` and
    /// `every_rule_of_the_registry_is_mapped` verify that the rules have a check, texts and a
    /// schema. The module methods are covered by `generator_has_no_findings` of
    /// `server --test api_docs` (an unknown rule is a finding).
    #[test]
    fn every_rule_named_in_the_schemas_is_known() {
        fn names<'a>(rules: &'a Value, out: &mut Vec<&'a str>) {
            match rules {
                Value::String(name) => out.push(name),
                Value::Array(items) => items.iter().for_each(|r| names(r, out)),
                Value::Object(m) => {
                    for (name, args) in m {
                        out.push(name);
                        match name.as_str() {
                            "nested_object" | "list_of_objects" => {
                                let fields = match args {
                                    Value::Array(a) => a.first(),
                                    other => Some(other),
                                };
                                if let Some(Value::Object(fields)) = fields {
                                    fields.values().for_each(|r| names(r, out));
                                }
                            }
                            "list_of" | "or" => names(args, out),
                            _ => {}
                        }
                    }
                }
                Value::Null | Value::Bool(_) | Value::Number(_) => {}
            }
        }
        let t = crate::testing::TestApp::builder().build();
        let known = crate::usecase::livr_rule_names();
        let mut seen = 0;
        for m in crate::usecase::methods(&t.app) {
            let Value::Object(fields) = &m.info().input else {
                continue;
            };
            let mut used = Vec::new();
            fields.values().for_each(|r| names(r, &mut used));
            for name in used {
                seen += 1;
                assert!(known.contains(&name), "{}: {name}", m.name());
            }
        }
        assert!(seen > 100, "{seen}");
    }

    /// `Valid` (`rpc-kit`) parses the canonical strings of the rules into the kernel types.
    #[test]
    fn valid_parses_canonical_strings_and_serializes_the_value() {
        use super::super::Valid;
        use livr::{FromLivr, FromLivrRef};
        let a = Valid::<Amount>::from_livr(json!("12.50")).unwrap();
        assert_eq!(*a, "12.5".parse::<Amount>().unwrap());
        assert_eq!(serde_json::to_value(a).unwrap(), json!("12.50"));
        assert!(Valid::<kernel::Id>::from_livr_ref(&json!(5)).is_err());
        let id = kernel::Id::new();
        let v = Valid::<kernel::Id>::from_livr(json!(id.to_string())).unwrap();
        assert_eq!(v.into_inner(), id);
        assert_eq!(format!("{v:?}"), format!("{id:?}"));
    }

    #[test]
    fn every_rule_is_described_and_registered() {
        for r in RULES {
            assert!(registry().unwrap().contains(r.name), "{}", r.name);
        }
        // The eight kernel types, `analytic_type_code`, `analytics` and `object`.
        assert_eq!(RULES.iter().filter(|r| r.livr.is_none()).count(), 11);
    }

    /// A model rule must not replace a library rule (the names of LIVR 2.0 and 2.5 are built into
    /// the `livr` crate), and a rule marked as LIVR 2.5 must be one of the library's rules.
    #[test]
    fn custom_rules_do_not_take_names_of_livr_rules() {
        for r in RULES {
            assert_eq!(
                Registry::builtin().contains(r.name),
                r.livr.is_some(),
                "{}",
                r.name
            );
        }
    }

    /// The standard rules the schemas may use, LIVR 2.5 ones included, are built into the
    /// library.
    #[test]
    fn standard_rules_are_built_in() {
        for name in crate::usecase::LIVR_STANDARD_RULES {
            assert!(Registry::builtin().contains(name), "{name}");
        }
    }

    #[test]
    fn numbers_follow_the_kernel_types() {
        assert_eq!(check("amount", json!("1 200,5")), Ok(json!("1200.50")));
        assert_eq!(check("amount", json!(12)), Ok(json!("12.00")));
        assert_eq!(check("amount", json!("")), Ok(json!("")));
        assert_eq!(check("amount", json!("abc")), Err("WRONG_AMOUNT".into()));
        assert_eq!(check("amount", json!(true)), Err("WRONG_AMOUNT".into()));
        assert_eq!(
            check("amount", json!("10000000000000.01")),
            Err("NUMBER_OUT_OF_RANGE".into())
        );
        assert_eq!(check("qty", json!("2")), Ok(json!("2.000")));
        assert_eq!(check("price", json!("1.5")), Ok(json!("1.5000")));
        assert_eq!(
            check("rate", json!("1000000.0001")),
            Err("NUMBER_OUT_OF_RANGE".into())
        );
        assert_eq!(check("number", json!("0,125")), Ok(json!("0.125")));
        assert_eq!(check("number", json!("x")), Err("WRONG_NUMBER".into()));
    }

    #[test]
    fn identifiers_dates_months_accounts_booleans() {
        let id = kernel::Id::new();
        // LIVR 2.5 `uuid`: the case of the input is kept
        let upper = id.to_string().to_uppercase();
        assert_eq!(check("uuid", json!(upper)), Ok(json!(upper)));
        assert_eq!(check("uuid", json!("x")), Err("WRONG_UUID".into()));
        assert_eq!(check("uuid", json!(5)), Err("WRONG_UUID".into()));
        assert_eq!(
            check("date", json!(" 2026-03-01 ")),
            Ok(json!("2026-03-01"))
        );
        assert_eq!(check("date", json!("2026-02-30")), Err("WRONG_DATE".into()));
        assert_eq!(
            check("date", json!("1899-12-31")),
            Err("DATE_OUT_OF_RANGE".into())
        );
        assert_eq!(check("period", json!("2026-03")), Ok(json!("2026-03")));
        assert_eq!(
            check("period", json!("2026-13")),
            Err("WRONG_PERIOD".into())
        );
        assert_eq!(check("account", json!(361)), Ok(json!("361")));
        assert_eq!(check("account", json!(" 6411 ")), Ok(json!("6411")));
        assert_eq!(check("account", json!("36a")), Err("WRONG_ACCOUNT".into()));
        for code in ["cost_object", "projects.project", "user.t12"] {
            assert_eq!(check("analytic_type_code", json!(code)), Ok(json!(code)));
        }
        assert_eq!(
            check("analytic_type_code", json!(" user.t1 ")),
            Ok(json!("user.t1"))
        );
        for bad in [
            json!("User.t1"),
            json!("user.t0"),
            json!("core.x"),
            json!("a__b"),
            json!(7),
        ] {
            assert_eq!(
                check("analytic_type_code", bad.clone()),
                Err("WRONG_ANALYTIC_TYPE_CODE".into()),
                "{bad}"
            );
        }
        assert_eq!(check("boolean", json!(false)), Ok(json!(false)));
        assert_eq!(check("boolean", json!("1")), Ok(json!(true)));
        assert_eq!(check("boolean", json!("так")), Err("NOT_BOOLEAN".into()));
        assert_eq!(check("boolean", Value::Null), Ok(Value::Null));
    }

    /// A rule of the model with a component declares its body: the shared schema of the document
    /// (`openrpc::components::shared`), so the document of the kit references no component it
    /// does not have.
    #[test]
    fn every_component_of_a_rule_has_its_body() {
        let shared = crate::platform::api::openrpc::components::shared();
        let mut seen = 0;
        for name in [
            "Amount", "Qty", "Price", "Rate", "Decimal", "Date", "Period", "Account", "Id",
        ] {
            let body = INPUTS.component(name).map(|b| b());
            assert!(body.as_ref().is_some_and(|b| !b.is_null()), "{name}");
            assert_eq!(body.as_ref(), shared.get(name), "{name}");
            seen += 1;
        }
        assert_eq!(seen, 9);
    }
}
