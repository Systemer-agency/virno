//! The code space of the analytic types (the class «codes of model objects»). A code is stored in
//! the keys of the dimension sets ([`super::dim_set`]) and in the books, so it never changes.
//!
//! | who | form | examples |
//! |---|---|---|
//! | the core | `<snake_case>` | `division`, `counterparty`, `cost_object` |
//! | a module | `<code of the module>.<snake_case>` | `projects.project`, `retail.point` |
//! | a user | `user.t<n>`, where `n` is the database counter starting from 1 | `user.t1` |
//!
//! The module codes `user` and `core` are reserved ([`RESERVED_MODULE_CODES`]): the application
//! rejects a module with such a code, so a module's type code never reads as a user's or the
//! core's.

/// The codes no module may have: `user.*` are the types of the users, `core` names the core.
pub const RESERVED_MODULE_CODES: &[&str] = &["user", "core"];

/// The code of an analytic type: checked against the space of the codes (the module doc).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct AnalyticTypeCode(String);

/// Whether `s` is a segment `snake_case`: a lowercase Latin letter first, then lowercase letters,
/// digits and single underscores, not ending with one.
fn is_snake(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && !s.ends_with('_')
        && !s.contains("__")
}

impl AnalyticTypeCode {
    /// Parses `text` as a code, or says why it is not one (see the module documentation).
    pub fn parse(text: &str) -> Result<Self, String> {
        let bad = || {
            format!(
                "код виду аналітики «{text}»: код ядра — малі латинські літери, цифри й «_», код модуля — «<модуль>.<код>», код користувача — «user.t<номер>»"
            )
        };
        match text.split_once('.') {
            None if is_snake(text) => Ok(AnalyticTypeCode(text.to_string())),
            None => Err(bad()),
            Some(("user", n)) => {
                let number = n.strip_prefix('t').ok_or_else(bad)?;
                let valid = !number.is_empty()
                    && !number.starts_with('0')
                    && number.bytes().all(|b| b.is_ascii_digit());
                valid
                    .then(|| AnalyticTypeCode(text.to_string()))
                    .ok_or_else(bad)
            }
            Some(("core", _)) => Err(bad()),
            Some((module, rest)) if is_snake(module) && is_snake(rest) => {
                Ok(AnalyticTypeCode(text.to_string()))
            }
            Some(_) => Err(bad()),
        }
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// In JSON, the code is text.
impl serde::Serialize for AnalyticTypeCode {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// In JSON, the code is text, checked against the code space.
impl<'de> serde::Deserialize<'de> for AnalyticTypeCode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        AnalyticTypeCode::parse(&text).map_err(serde::de::Error::custom)
    }
}

impl schemars::JsonSchema for AnalyticTypeCode {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "AnalyticTypeCode".into()
    }
    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <String as schemars::JsonSchema>::json_schema(generator)
    }
}

impl std::fmt::Display for AnalyticTypeCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_of_the_core_the_modules_and_the_users() {
        for ok in [
            "division",
            "cost_object",
            "projects.project",
            "retail.point",
            "user.t1",
            "user.t42",
        ] {
            assert_eq!(AnalyticTypeCode::parse(ok).map(|c| c.0), Ok(ok.to_string()));
        }
        for bad in [
            "",
            "Division",
            "1division",
            "cost-object",
            "user.1",
            "user.t0",
            "user.t01",
            "user.tx",
            "core.division",
            "projects.Project",
            "projects.project.stage",
            "a__b",
            "a_",
        ] {
            assert!(AnalyticTypeCode::parse(bad).is_err(), "{bad}");
        }
    }
}
