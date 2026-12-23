//! The LIVR rules a service validates its input with: the standard ones (LIVR 2.0 and the LIVR 2.5
//! ones built into the `livr` crate 0.2) and the service's own, each declared once by a
//! [`CustomRule`]: the check, the texts of its error codes, its JSON Schema.
//!
//! A service has one [`Inputs`]: its own rules and what it adds to the texts, the schemas and the
//! labels of the kit. The kit itself knows none of a service's rules.

use livr::{CompileCtx, Registry, Rule, RuleBuilder, SchemaError, Value};
use serde::Serialize;

use crate::messages::Problem;

/// The version of LIVR the schemas target: the LIVR 2 rules plus the rules of LIVR 2.5, built
/// into `livr` 0.2 (the Dart package `livr` 0.2 too).
pub const LIVR_VERSION: &str = "2.5";

/// The rules of LIVR 2.0 that the schemas may use. The LIVR 2.5 ones are [`LIVR_25_RULES`].
pub const LIVR_STANDARD_RULES: &[&str] = &[
    "required",
    "not_empty",
    "not_empty_list",
    "any_object",
    "string",
    "eq",
    "one_of",
    "max_length",
    "min_length",
    "length_between",
    "length_equal",
    "like",
    "integer",
    "positive_integer",
    "decimal",
    "positive_decimal",
    "max_number",
    "min_number",
    "number_between",
    "email",
    "url",
    "iso_date",
    "equal_to_field",
    "nested_object",
    "variable_object",
    "list_of",
    "list_of_objects",
    "list_of_different_objects",
    "or",
    "trim",
    "to_lc",
    "to_uc",
    "remove",
    "leave_only",
    "default",
];

/// The marker of the LIVR 2.5 rules in the published descriptions of the rules (`"livr": "2.5"`).
pub const LIVR_25_MARKER: &str = "2.5";

/// The description of a rule for the clients of a service (`rpc.discover`, `customRules`). It
/// covers the service's own rules and the LIVR 2.5 ones, so that a client knows their Ukrainian
/// meaning and codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RuleInfo {
    pub name: &'static str,
    /// What the rule accepts and what it outputs (Ukrainian).
    pub description: &'static str,
    /// Error codes the rule returns.
    pub errors: &'static [&'static str],
    /// `"2.5"` for a rule of LIVR 2.5 (built into the library, described for clients),
    /// absent for the rules of a service.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub livr: Option<&'static str>,
}

impl RuleInfo {
    /// The description of a rule of a service.
    pub const fn own(
        name: &'static str,
        description: &'static str,
        errors: &'static [&'static str],
    ) -> Self {
        RuleInfo {
            name,
            description,
            errors,
            livr: None,
        }
    }

    /// A rule of LIVR 2.5: built into the library, described for clients.
    const fn livr_25(
        name: &'static str,
        description: &'static str,
        errors: &'static [&'static str],
    ) -> Self {
        RuleInfo {
            name,
            description,
            errors,
            livr: Some(LIVR_25_MARKER),
        }
    }
}

/// The LIVR 2.5 rules the schemas use: built into the library, described for clients.
pub const LIVR_25_RULES: &[RuleInfo] = &[
    RuleInfo::livr_25(
        "boolean",
        "Булеве значення: true, false, 1, 0, «1», «0», «true», «false»; результат — true або false",
        &["NOT_BOOLEAN", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "uuid",
        "UUID «8-4-4-4-12» шістнадцятковими цифрами (RFC 9562): версія 1–8 і варіант RFC, а також нульовий і максимальний UUID; з аргументами («v7») — лише ці версії; регістр не змінюється",
        &["WRONG_UUID", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "required_if",
        "Поле обов'язкове, коли всі вказані поля (посилання «поле» або «a/b/0») мають задані значення",
        &["REQUIRED"],
    ),
    RuleInfo::livr_25(
        "when",
        "Правила поля залежно від іншого поля: [посилання, умова, правила якщо так, правила якщо ні] або [посилання, {значення: правила}]",
        &["NOT_ALLOWED_VALUE"],
    ),
    RuleInfo::livr_25(
        "not_one_of",
        "Значення не дорівнює жодному із заборонених (порівняння рядками)",
        &["NOT_ALLOWED_VALUE", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "digits",
        "Лише цифри 0–9 (нулі на початку зберігаються); результат — рядок",
        &["NOT_DIGITS", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "max_decimals",
        "Число (числом або рядком «-12.5») з не більш як N знаками після коми, нулі в кінці не враховуються; результат — число",
        &["TOO_MANY_DECIMALS", "NOT_NUMBER", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "iso_date",
        "Дата «РРРР-ММ-ДД»; з параметрами {min, max} — у межах (дата або today, yesterday, tomorrow за UTC, межі включно)",
        &[
            "WRONG_DATE",
            "DATE_TOO_EARLY",
            "DATE_TOO_LATE",
            "FORMAT_ERROR",
        ],
    ),
    RuleInfo::livr_25(
        "iso_datetime",
        "Дата й час зі зсувом («2026-10-29T10:00+02:00»); результат — момент в UTC «РРРР-ММ-ДДTгг:хх:сс.мммZ»; межі {min, max}: момент, дата або today, yesterday, tomorrow",
        &[
            "WRONG_DATETIME",
            "DATETIME_TOO_EARLY",
            "DATETIME_TOO_LATE",
            "FORMAT_ERROR",
        ],
    ),
    RuleInfo::livr_25(
        "iban",
        "Номер рахунку IBAN (ISO 13616): великі літери й цифри без пробілів, 15–34 знаки, контрольна сума mod 97",
        &["WRONG_IBAN", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "list_length",
        "Кількість елементів списку: точна (N), від і до ([min, max]) або {min, max}",
        &["TOO_FEW_ITEMS", "TOO_MANY_ITEMS", "FORMAT_ERROR"],
    ),
    RuleInfo::livr_25(
        "unique",
        "Елементи списку не повторюються (порівняння рядками); з ключами — об'єкти з різними значеннями ключів",
        &["NOT_UNIQUE_ITEMS", "FORMAT_ERROR"],
    ),
];

/// The check of a rule: builds the rule from its arguments in the schema (`livr::RuleBuilder` as a
/// function). A service function returning `impl Rule` is passed through a closure:
/// `|args, ctx| Ok(Box::new(even(args, ctx)?))`.
pub type Check = fn(&[Value], &mut CompileCtx<'_>) -> Result<Box<dyn Rule>, SchemaError>;

/// The message text for an error code of a rule (lowercase, after «Поле «…»: »).
pub type Text = fn(&Problem<'_>) -> String;

/// The text of one error code that a rule declares. A code that several rules of a service return
/// (a number out of range in four number types) has one text, a `static` that they all point to;
/// two different texts for one code are a finding of [`Inputs::declaration_findings`].
#[derive(Clone, Copy)]
pub struct CodeText {
    pub code: &'static str,
    pub text: Text,
}

impl std::fmt::Debug for CodeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CodeText")
            .field("code", &self.code)
            .finish_non_exhaustive()
    }
}

/// A text that a service gives instead of the kit's for a code it refines (`Some`), or `None` for
/// the usual text. It runs first, for every code (such as an IBAN problem named by the service's
/// own policy).
pub type Refine = fn(&Problem<'_>) -> Option<String>;

/// How a rule becomes JSON Schema.
#[derive(Debug, Clone, Copy)]
pub enum RuleSchema {
    /// `$ref` to `#/components/schemas/<name>`: a value type that the service describes once, with
    /// its name and the body of the component, so that a document of the kit references no
    /// component it does not have ([`crate::openrpc::document`]).
    Component(&'static str, fn() -> Value),
    /// JSON Schema cannot express the rule: it stays in `x-livr` only.
    Passthrough,
    /// The schema of the field is the type declared for it ([`crate::ObjectParam`]): the rule
    /// `object` ([`crate::OBJECT`]).
    Object,
}

impl PartialEq for RuleSchema {
    /// Components are compared by name (a body is a function, and the same body means the same
    /// name).
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (RuleSchema::Component(a, _), RuleSchema::Component(b, _)) => a == b,
            (RuleSchema::Passthrough, RuleSchema::Passthrough)
            | (RuleSchema::Object, RuleSchema::Object) => true,
            (RuleSchema::Component(..), RuleSchema::Passthrough | RuleSchema::Object)
            | (RuleSchema::Passthrough, RuleSchema::Component(..) | RuleSchema::Object)
            | (RuleSchema::Object, RuleSchema::Component(..) | RuleSchema::Passthrough) => false,
        }
    }
}

impl Eq for RuleSchema {}

/// A rule of a service, declared once: its name and description, its check, the texts of its error
/// codes and its JSON Schema. The codes are those of [`RuleInfo::errors`]; a code that the kit
/// already translates (`WRONG_DATE`) needs no text from the rule. A rule's text applies only to a
/// field that has the rule: it never replaces the text of a standard rule on another field.
#[derive(Clone, Copy)]
pub struct CustomRule {
    /// The name, the description and the codes (`customRules` of `rpc.discover`).
    pub info: RuleInfo,
    /// The check.
    pub check: Check,
    /// The texts of the rule's codes that the kit does not translate. A text of a code that the kit
    /// translates is a finding of
    /// [`Inputs::declaration_findings`](crate::Inputs::declaration_findings).
    pub texts: &'static [&'static CodeText],
    /// The JSON Schema of a field with the rule.
    pub schema: RuleSchema,
}

impl std::fmt::Debug for CustomRule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CustomRule")
            .field("info", &self.info)
            .field("schema", &self.schema)
            .finish_non_exhaustive()
    }
}

/// The input language of one service: its own LIVR rules ([`CustomRule`]), the texts it refines
/// ([`Refine`]), the JSON Schema of the standard rules it describes with its own components, and
/// the common labels of its parameter names. It is a constant:
/// `const INPUTS: Inputs = Inputs::new(&[…])`.
#[derive(Debug, Clone, Copy)]
pub struct Inputs {
    pub(crate) rules: &'static [CustomRule],
    pub(crate) refine: Option<Refine>,
    pub(crate) standard_schemas: &'static [(&'static str, RuleSchema)],
    pub(crate) common_label: Option<fn(&str) -> Option<&'static str>>,
}

/// A rule description that fills an array before [`Inputs::described`] writes it.
const NO_RULE: RuleInfo = RuleInfo::own("", "", &[]);

impl Inputs {
    /// A service with these custom rules.
    pub const fn new(rules: &'static [CustomRule]) -> Self {
        Inputs {
            rules,
            refine: None,
            standard_schemas: &[],
            common_label: None,
        }
    }

    /// Texts the service gives instead of the kit's ([`Refine`]).
    pub const fn refine(self, refine: Refine) -> Self {
        Inputs {
            refine: Some(refine),
            ..self
        }
    }

    /// Standard rules that the service describes with its own schema (`uuid` → its component `Id`);
    /// without it a standard rule has the kit's schema (`uuid` → a string with the format `uuid`).
    pub const fn standard_schemas(self, schemas: &'static [(&'static str, RuleSchema)]) -> Self {
        Inputs {
            standard_schemas: schemas,
            ..self
        }
    }

    /// The common labels of parameter names (the last segment of a path), after the labels of a
    /// method ([`crate::InputCtx::label`]).
    pub const fn common_labels(self, label: fn(&str) -> Option<&'static str>) -> Self {
        Inputs {
            common_label: Some(label),
            ..self
        }
    }

    /// The rules of the service.
    pub const fn rules(&self) -> &'static [CustomRule] {
        self.rules
    }

    /// The descriptions for `rpc.discover.customRules`: the service's rules in declaration order,
    /// then [`LIVR_25_RULES`]. `N` is their number: a wrong one does not compile.
    pub const fn described<const N: usize>(&self) -> [RuleInfo; N] {
        let own = self.rules.len();
        assert!(
            own + LIVR_25_RULES.len() == N,
            "N is the number of the own rules plus LIVR_25_RULES"
        );
        let mut out = [NO_RULE; N];
        let mut i = 0;
        while i < own {
            out[i] = self.rules[i].info;
            i += 1;
        }
        while i < N {
            out[i] = LIVR_25_RULES[i - own];
            i += 1;
        }
        out
    }

    /// The names of all LIVR rules that the service's schemas may use (`livrRules`): the LIVR 2.0
    /// rules, the service's rules and the LIVR 2.5 ones, without duplicates (`iso_date` is in both
    /// 2.0 and 2.5).
    pub fn rule_names(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = LIVR_STANDARD_RULES.to_vec();
        for name in self.infos().map(|r| r.name) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
        out
    }

    /// The descriptions of the service's rules and of the LIVR 2.5 ones.
    pub(crate) fn infos(&self) -> impl Iterator<Item = &'static RuleInfo> {
        self.rules
            .iter()
            .map(|r| &r.info)
            .chain(LIVR_25_RULES.iter())
    }

    /// The rule of the service with this name.
    pub(crate) fn rule(&self, name: &str) -> Option<&'static CustomRule> {
        self.rules.iter().find(|r| r.info.name == name)
    }

    /// The registry for validators of schemas built at run time: the built-in rules (LIVR 2.0 and
    /// 2.5) plus the rules of the service. If the declarations are defective, returns all the
    /// findings instead ([`Inputs::declaration_findings`]): a service with a defect in its rule
    /// declarations has no registry to validate with. Each call builds a new registry, so a service
    /// keeps one (`OnceLock`).
    pub fn registry(&self) -> Result<Registry, Vec<String>> {
        let findings = self.declaration_findings();
        if !findings.is_empty() {
            return Err(findings);
        }
        let mut r = Registry::default();
        for rule in self.rules {
            r.register_rule(rule.info.name, Builder(rule.check));
        }
        Ok(r)
    }
}

/// The [`Check`] of a rule as the builder of the registry.
struct Builder(Check);

impl RuleBuilder for Builder {
    #[inline]
    fn build(
        &self,
        args: &[Value],
        ctx: &mut CompileCtx<'_>,
    ) -> Result<Box<dyn Rule>, SchemaError> {
        (self.0)(args, ctx)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;
    use crate::testing::{INPUTS, OWN_AND_LIVR_25};

    /// The standard rules that the schemas may use, including the LIVR 2.5 ones, are built into the
    /// library; a rule marked as LIVR 2.5 is one of them.
    #[test]
    fn standard_rules_are_built_in() {
        for name in LIVR_STANDARD_RULES {
            assert!(Registry::builtin().contains(name), "{name}");
        }
        for r in LIVR_25_RULES {
            assert!(Registry::builtin().contains(r.name), "{}", r.name);
            assert_eq!(r.livr, Some(LIVR_25_MARKER));
        }
    }

    #[test]
    fn the_rules_of_a_service_come_first_then_livr_25() {
        let described: [RuleInfo; OWN_AND_LIVR_25] = INPUTS.described();
        assert_eq!(described[0].name, "even");
        assert_eq!(described[1].name, "code");
        assert_eq!(described[2].name, "tag");
        assert_eq!(described[3], LIVR_25_RULES[0]);
        assert_eq!(
            serde_json::to_value(described[0]).unwrap(),
            serde_json::json!({"name": "even", "description": "Парне ціле число",
                               "errors": ["NOT_EVEN"]})
        );
        assert_eq!(
            serde_json::to_value(LIVR_25_RULES[0]).unwrap()["livr"],
            "2.5"
        );
        let names = INPUTS.rule_names();
        assert_eq!(names.first(), Some(&"required"));
        assert!(names.contains(&"even") && names.contains(&"iban"));
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "no repeats");
        for n in &names {
            assert!(INPUTS.registry().unwrap().contains(n), "{n}");
        }
    }
}
