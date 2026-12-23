//! The codes of a module and of what it declares (the four classes of names): the module is
//! `snake_case`, its objects `<module>.<snake_case>`, its methods `<module>.camelName`, fields
//! camelCase. A code can only be obtained through its parser (`FromStr`, or `TryFrom<String>`,
//! which deserialization uses), so every value of the type is a valid code. The registrar
//! ([`crate::registrar::ExtensionRegistrar`]), which knows the module, checks that the code is in
//! the module's namespace.

use serde::{Deserialize, Serialize};

/// Why a text is no code of its class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeError {
    /// The class of the code (`код модуля`, `код об'єкта`, …).
    pub class: &'static str,
    /// The text refused.
    pub text: String,
    /// The shape expected.
    pub expected: &'static str,
}

impl std::fmt::Display for CodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "«{}» — не {}: очікується {}",
            self.text, self.class, self.expected
        )
    }
}

impl std::error::Error for CodeError {}

/// `[a-z][a-z0-9_]*` without `__` and without `_` at the end.
fn is_snake(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some('a'..='z'))
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !text.contains("__")
        && !text.ends_with('_')
}

/// `[a-z][a-zA-Z0-9]*`.
fn is_camel(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some('a'..='z')) && text.chars().all(|c| c.is_ascii_alphanumeric())
}

/// `[a-z0-9]+(-[a-z0-9]+)*`.
fn is_slug(text: &str) -> bool {
    !text.is_empty()
        && text.split('-').all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

macro_rules! code_type {
    ($(#[$doc:meta])* $name:ident, $class:literal, $expected:literal, $check:expr) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[derive(schemars::JsonSchema)]
        #[serde(try_from = "String", into = "String")]
        #[schemars(with = "String")]
        #[repr(transparent)]
        pub struct $name(String);

        impl $name {
            /// The code as text.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = CodeError;
            fn try_from(text: String) -> Result<Self, CodeError> {
                let check: fn(&str) -> bool = $check;
                if check(&text) {
                    Ok($name(text))
                } else {
                    Err(CodeError {
                        class: $class,
                        text,
                        expected: $expected,
                    })
                }
            }
        }

        impl std::str::FromStr for $name {
            type Err = CodeError;
            fn from_str(text: &str) -> Result<Self, CodeError> {
                Self::try_from(text.to_string())
            }
        }

        impl From<$name> for String {
            fn from(code: $name) -> String {
                code.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

code_type!(
    /// The code of a module (`projects`), which is also its namespace.
    ModuleCode,
    "код модуля",
    "snake_case латиницею (projects)",
    |t| is_snake(t) && t.len() <= 32
);

code_type!(
    /// The code of a module's object (a catalog, a register, a report, an analytic type, a menu
    /// section): `<module>.<snake_case>` (`projects.project`).
    ObjectCode,
    "код об'єкта модуля",
    "<модуль>.<snake_case> (projects.project)",
    |t| t.split_once('.').is_some_and(|(m, o)| is_snake(m) && is_snake(o))
);

code_type!(
    /// The name of a method of a module: `<module>.camelName`, with further camelCase segments
    /// (`projects.result.get`).
    MethodName,
    "назва методу модуля",
    "<модуль>.camelName (projects.result.get)",
    |t| t
        .split_once('.')
        .is_some_and(|(m, rest)| is_snake(m) && rest.split('.').all(is_camel))
);

code_type!(
    /// The code of a declared field (`hourlyRate`).
    FieldCode,
    "код поля",
    "camelCase (hourlyRate)",
    is_camel
);

code_type!(
    /// The address of a module's help page (`projects-result`).
    HelpSlug,
    "адреса сторінки довідки",
    "латиниця, цифри й дефіси (projects-result)",
    is_slug
);

impl ObjectCode {
    /// The module of the code: the part before the dot.
    pub fn module(&self) -> &str {
        self.0.split_once('.').map_or("", |(m, _)| m)
    }
}

impl MethodName {
    /// The module of the method: the part before the first dot.
    pub fn module(&self) -> &str {
        self.0.split_once('.').map_or("", |(m, _)| m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_obtained_only_through_their_parsers() {
        assert!("projects".parse::<ModuleCode>().is_ok());
        for bad in ["", "Projects", "1st", "a__b", "a_", "a-b"] {
            assert!(bad.parse::<ModuleCode>().is_err(), "{bad}");
        }
        let object: ObjectCode = "projects.project".parse().unwrap();
        assert_eq!(object.module(), "projects");
        for bad in [
            "projects",
            "projects.",
            ".project",
            "projects.Project",
            "a.b.c",
        ] {
            assert!(bad.parse::<ObjectCode>().is_err(), "{bad}");
        }
        let method: MethodName = "projects.result.get".parse().unwrap();
        assert_eq!(method.module(), "projects");
        for bad in [
            "projects",
            "projects.Result",
            "projects.result_get",
            "Projects.get",
        ] {
            assert!(bad.parse::<MethodName>().is_err(), "{bad}");
        }
        assert!("hourlyRate".parse::<FieldCode>().is_ok());
        assert!("hourly_rate".parse::<FieldCode>().is_err());
        assert!("projects-result".parse::<HelpSlug>().is_ok());
        assert!("projects--result".parse::<HelpSlug>().is_err());
    }

    #[test]
    fn a_code_reads_back_from_json_through_its_parser() {
        let code: ObjectCode = serde_json::from_str("\"projects.project\"").unwrap();
        assert_eq!(
            serde_json::to_string(&code).unwrap(),
            "\"projects.project\""
        );
        assert!(serde_json::from_str::<ObjectCode>("\"projects\"").is_err());
    }
}
