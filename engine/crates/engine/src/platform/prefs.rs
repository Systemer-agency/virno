//! User preferences stored in the database (`ui.prefs.*`) and drafts of the «Нове підприємство»
//! wizard (`setup.draft.*`).
//!
//! Preferences are stored in the database, not in the browser: they survive a port change,
//! switching databases and restarts, and an organization id from another database never leaks into
//! this one. Keys:
//! * `selectedOrg`: the id of an organization in this database (or `null`);
//! * `workingPeriod`: `"YYYY-MM"`;
//! * `favoriteReports`: an array of report codes;
//! * `recentDocuments`: the documents the user opened recently, newest first, at most
//!   [`MAX_RECENT_DOCUMENTS`] items `{id, type, at}` (document id, type code, RFC 3339 timestamp),
//!   written by the client (a section's workplace, «Нещодавні»);
//! * `reportVariants.<code>`: saved parameters of a report (an object);
//! * `navCollapsed`, `showAllSections`, `showTechnicalCodes`, `notifyOthers` (a SnackBar about
//!   other users' changes): booleans;
//! * any other key made of letters, digits, `.`, `_`, `-` (≤ 100 characters), for client settings.
//!
//! A value is at most 64 KiB of JSON; `null` removes the key.

use crate::platform::write_guard;
use kernel::Id;
use rusqlite::OptionalExtension;
use serde_json::{Map, Value};

use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, FieldError, Result};

// The tables `sys_core_ui_prefs` and `pri_core_setup_drafts` belong to the core's base schema
// (`platform::schema`).

/// Maximum size of one preference value or wizard draft (serialized JSON).
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
/// Default key of the wizard draft.
pub const DEFAULT_DRAFT_KEY: &str = "new_org";

/// The most documents of `recentDocuments`.
pub const MAX_RECENT_DOCUMENTS: usize = 50;

/// Interface settings, the `values` of `ui.prefs.set`. This type is the single source of both the
/// parameter's schema and the input check: the shape of the known keys, key names, value sizes, the
/// number of recent documents, a report variant being an object, all reported at once
/// ([`UiPrefValues::errors`]). Only the check that needs the database (the organization belongs to
/// it) is done by [`org_problem`]. Any other client key is kept as is.
#[derive(Debug, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    title = "Налаштування інтерфейсу",
    description = "Ключ налаштування → значення; null — видалити. Відомі ключі перевіряються, інші ключі клієнта зберігаються як є: відкритий за змістом — вільні налаштування інтерфейсу клієнта",
    extend("additionalProperties" = true)
)]
// Independent tri-state interface preferences (None is the default), not a single state.
pub struct UiPrefValues {
    /// Вибрана організація
    #[serde(default)]
    pub selected_org: Option<Id>,
    /// Робочий період, РРРР-ММ
    #[serde(default)]
    pub working_period: Option<kernel::Period>,
    /// Коди обраних звітів
    #[serde(default)]
    pub favorite_reports: Option<Vec<String>>,
    /// Останні відкриті документи, найновіший першим (не більше 50)
    #[serde(default)]
    pub recent_documents: Option<Vec<RecentDocument>>,
    /// Бокове меню згорнуто
    #[serde(default)]
    pub nav_collapsed: Option<bool>,
    /// Показувати всі розділи
    #[serde(default)]
    pub show_all_sections: Option<bool>,
    /// Показувати технічні коди
    #[serde(default)]
    pub show_technical_codes: Option<bool>,
    /// Повідомляти про зміни інших користувачів
    #[serde(default)]
    pub notify_others: Option<bool>,
    /// Інший ключ клієнта (латинські літери, цифри, «.», «_», «-»; reportVariants.<код> — об'єкт параметрів): будь-яке значення JSON
    #[serde(flatten)]
    pub other: std::collections::BTreeMap<PrefKey, Value>,
}

/// The name of a client key (`reportVariants.<code>`, …): Latin letters, digits, `.`, `_`, `-`,
/// starting with a letter, at most 100 characters. The type rejects any other name, reporting the
/// error at that key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
#[repr(transparent)]
pub struct PrefKey(pub String);

impl<'de> serde::Deserialize<'de> for PrefKey {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let key = String::deserialize(d)?;
        if key_ok(&key) {
            Ok(PrefKey(key))
        } else {
            Err(serde::de::Error::custom(KEY_RULE))
        }
    }
}

impl schemars::JsonSchema for PrefKey {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "PrefKey".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"type": "string", "pattern": "^[A-Za-z][A-Za-z0-9._-]{0,99}$", "description": KEY_RULE})
    }
}

/// The naming rule for settings.
const KEY_RULE: &str =
    "Назва налаштування може містити лише латинські літери, цифри, «.», «_», «-»";

impl crate::usecase::ParsedObject for UiPrefValues {
    const TEXTS: &'static [(&'static str, &'static str)] = &[(
        "recentDocuments[].at",
        "Нещодавні документи: момент відкриття — дата й час за RFC 3339 (2026-12-16T10:00:00+02:00)",
    )];

    /// The input check of `ui.prefs.set`: the shape of the keys (from the type) and the value rules
    /// that need no database ([`pref_problem`]). Returns every error at once.
    fn errors(value: &Value, path: &str) -> Vec<FieldError> {
        let mut errors = rpc_kit::shape::with_texts(
            rpc_kit::shape::errors_of::<Self>(value, path),
            path,
            Self::TEXTS,
        );
        let Some(values) = value.as_object() else {
            return errors;
        };
        for (k, v) in values {
            let at = format!("{path}.{k}");
            if errors.iter().any(|e| inside(&e.field, &at)) {
                continue;
            }
            if let Some(problem) = pref_problem(k, v) {
                errors.push(FieldError::new(at, problem));
            }
        }
        errors
    }
}

/// Whether the error of `field` is that of the key `at` or of a value inside it.
fn inside(field: &str, at: &str) -> bool {
    field
        .strip_prefix(at)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('.') || rest.starts_with('['))
}

/// A document of `recentDocuments`.
#[derive(Debug, Clone, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(title = "Нещодавній документ")]
pub struct RecentDocument {
    /// Ідентифікатор документа
    pub id: Id,
    /// Код виду документа
    #[serde(rename = "type")]
    pub doc_type: String,
    /// Момент відкриття (RFC 3339)
    #[schemars(with = "crate::usecase::refs::Timestamp")]
    pub at: chrono::DateTime<chrono::FixedOffset>,
}

/// The problem with `recentDocuments` beyond its shape, or `None`: the number of documents and the
/// type code.
fn recent_documents_problem(value: &Value) -> Option<String> {
    let Ok(items) = serde_json::from_value::<Vec<RecentDocument>>(value.clone()) else {
        // The shape is the type's: its errors are at their fields.
        return None;
    };
    if items.len() > MAX_RECENT_DOCUMENTS {
        return Some(format!(
            "Нещодавні документи — не більше {MAX_RECENT_DOCUMENTS} записів"
        ));
    }
    items
        .iter()
        .position(|d| d.doc_type.is_empty() || d.doc_type.len() > 100)
        .map(|i| {
            format!(
                "Нещодавні документи, запис {}: type — код типу документа",
                i + 1
            )
        })
}

fn key_ok(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 100
        && key.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// The problem with one preference beyond its shape that can be found without the database, or
/// `None`: the value size, the recent documents, a report variant. The message is for the client
/// developer as well as the user (the client shows it when a setting cannot be saved).
fn pref_problem(key: &str, value: &Value) -> Option<String> {
    if value.is_null() {
        return None;
    }
    if value.to_string().len() > MAX_VALUE_BYTES {
        return Some("Значення налаштування завелике (понад 64 КБ)".to_string());
    }
    match key {
        "recentDocuments" => recent_documents_problem(value),
        k if k.starts_with("reportVariants.") => (!value.is_object())
            .then(|| "Варіант звіту зберігається як набір параметрів".to_string()),
        _ => None,
    }
}

/// The only preference rule that needs the database: the selected organization belongs to it.
fn org_problem(ctx: &ReadCtx<'_>, key: &str, value: &Value) -> Result<Option<String>> {
    if key != "selectedOrg" {
        return Ok(None);
    }
    let Some(Ok(id)) = value.as_str().map(Id::parse) else {
        // Null clears the key; a value that is not an id is the type's error.
        return Ok(None);
    };
    Ok(match ctx.catalog_item_opt(&id)? {
        Some(item) if item.catalog_type == "organization" => None,
        _ => Some("Організацію не знайдено в цій базі".to_string()),
    })
}

impl ReadCtx<'_> {
    /// Stored preferences (all, or the listed keys).
    ///
    /// Preferences are personal: a user's own values (`pri_core_user_prefs`) override the shared
    /// values of the database (`sys_core_ui_prefs`), which «Система» (requests without a session,
    /// the single-user mode) keeps writing. A new user therefore inherits the working period and
    /// favourites the database already has.
    pub fn ui_prefs(&self, keys: Option<&[String]>) -> Result<Map<String, Value>> {
        let mut out = Map::new();
        let mut read = |sql: &str, params: &[&dyn rusqlite::ToSql]| -> Result<()> {
            let mut stmt = self.conn().prepare(sql)?;
            let rows = stmt.query_map(params, |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (k, v) = row?;
                if keys.is_some_and(|ks| !ks.contains(&k)) {
                    continue;
                }
                // saturate: an interface preference that is not JSON reads as null: it is a
                // preference, not accounting data
                out.insert(k, serde_json::from_str(&v).unwrap_or(Value::Null));
            }
            Ok(())
        };
        read("SELECT key, value FROM sys_core_ui_prefs ORDER BY key", &[])?;
        if !self.actor().is_system() {
            read(
                "SELECT key, value FROM pri_core_user_prefs WHERE user_id = ?1 ORDER BY key",
                &[&self.actor().user_id],
            )?;
        }
        out.sort_keys();
        Ok(out)
    }

    /// A stored wizard draft and the time it was saved.
    pub fn setup_draft(&self, key: &str) -> Result<Option<(Value, String)>> {
        let row: Option<(String, String)> = self
            .conn()
            .prepare_cached("SELECT draft, updated_at FROM pri_core_setup_drafts WHERE key = ?1")?
            .query_row([key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        // saturate: an interface preference that is not JSON reads as null: it is a preference, not
        // accounting data
        Ok(row.map(|(d, t)| (serde_json::from_str(&d).unwrap_or(Value::Null), t)))
    }
}

impl WriteCtx<'_> {
    /// Sets preferences (`null` removes a key). All values are checked first: either all are
    /// saved or none (1001 with a message per key).
    pub fn set_ui_prefs(&mut self, values: &Map<String, Value>) -> Result<()> {
        // The input check of `ui.prefs.set` (every error that needs no database, all at once) runs
        // here too, for callers inside the program (the wizard step); the database check follows.
        let mut errors = <UiPrefValues as crate::usecase::ParsedObject>::errors(
            &Value::Object(values.clone()),
            "values",
        );
        for (k, v) in values {
            let at = format!("values.{k}");
            if errors.iter().any(|e| inside(&e.field, &at)) {
                continue;
            }
            if let Some(problem) = org_problem(&self.read(), k, v)? {
                errors.push(FieldError::new(at, problem));
            }
        }
        Error::check(errors)?;
        let ts = now_ts();
        let personal = (!self.actor().is_system()).then_some(self.actor().user_id);
        for (k, v) in values {
            if let Some(user) = personal {
                if v.is_null() {
                    write_guard::platform_write(|| {
                        self.conn().execute(
                            "DELETE FROM pri_core_user_prefs WHERE user_id = ?1 AND key = ?2",
                            rusqlite::params![user, k],
                        )
                    })?;
                } else {
                    write_guard::platform_write(|| {
                        self.conn().execute(
                        "INSERT INTO pri_core_user_prefs(user_id, key, value, updated_at) VALUES (?1, ?2, ?3, ?4)
                         ON CONFLICT(user_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                        rusqlite::params![user, k, v.to_string(), ts],
                    )
                    })?;
                }
                continue;
            }
            if v.is_null() {
                write_guard::platform_write(|| {
                    self.conn()
                        .execute("DELETE FROM sys_core_ui_prefs WHERE key = ?1", [k])
                })?;
            } else {
                write_guard::platform_write(|| {
                    self.conn().execute(
                    "INSERT INTO sys_core_ui_prefs(key, value, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                    rusqlite::params![k, v.to_string(), ts],
                )
                })?;
            }
        }
        if !values.is_empty() {
            self.notify(crate::audit::AuditEntity::UiPrefs, "", "CHANGED");
        }
        Ok(())
    }

    /// Saves (`Some`) or clears (`None`) a wizard draft.
    pub fn set_setup_draft(&mut self, key: &str, draft: Option<&Value>) -> Result<()> {
        if !key_ok(key) {
            return Err(Error::field(
                "key",
                "Ключ чернетки може містити лише латинські літери, цифри, «.», «_», «-»",
            ));
        }
        match draft {
            Some(d) if !d.is_null() => {
                let text = d.to_string();
                if text.len() > 4 * MAX_VALUE_BYTES {
                    return Err(Error::field(
                        "draft",
                        "Чернетка майстра завелика (понад 256 КБ)",
                    ));
                }
                write_guard::platform_write(|| {
                    self.conn().execute(
                    "INSERT INTO pri_core_setup_drafts(key, draft, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE SET draft = excluded.draft, updated_at = excluded.updated_at",
                    rusqlite::params![key, text, now_ts()],
                )
                })?;
            }
            _ => {
                write_guard::platform_write(|| {
                    self.conn()
                        .execute("DELETE FROM pri_core_setup_drafts WHERE key = ?1", [key])
                })?;
            }
        }
        Ok(())
    }
}

/// The result of `ui.prefs.get` and `ui.prefs.set`.
#[derive(Debug, Clone, PartialEq, serde::Serialize, schemars::JsonSchema)]
pub struct UiPrefs {
    /// The settings by their keys (see the module docs: `selectedOrg`, `workingPeriod`,
    /// `favoriteReports`, `reportVariants.<code>`, … and any key of the client).
    #[schemars(with = "crate::usecase::refs::FreeForm")]
    pub values: Map<String, Value>,
}

/// `ui.prefs.get` result.
pub fn prefs_json(values: Map<String, Value>) -> UiPrefs {
    UiPrefs { values }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;
    use serde_json::json;

    #[test]
    fn prefs_round_trip_and_validation() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Тест»");
        let mut v = Map::new();
        v.insert("selectedOrg".into(), json!(org));
        v.insert("workingPeriod".into(), json!("2026-03"));
        v.insert("favoriteReports".into(), json!(["trial_balance"]));
        t.write(|ctx| ctx.set_ui_prefs(&v));
        let got = t.read(|ctx| ctx.ui_prefs(None));
        assert_eq!(got["workingPeriod"], json!("2026-03"));
        assert_eq!(got["selectedOrg"], json!(org));
        let only = t.read(|ctx| ctx.ui_prefs(Some(&["workingPeriod".to_string()])));
        assert_eq!(only.len(), 1);

        let mut bad = Map::new();
        bad.insert("workingPeriod".into(), json!("03.2026"));
        bad.insert("selectedOrg".into(), json!(Id::new()));
        bad.insert("navCollapsed".into(), json!("так"));
        bad.insert("bad key".into(), json!(1));
        let err = t.try_write(|ctx| ctx.set_ui_prefs(&bad)).unwrap_err();
        let Error::Validation { messages } = err else {
            panic!("validation expected")
        };
        assert_eq!(messages.len(), 4, "{messages:?}");
        // nothing was saved
        assert_eq!(
            t.read(|ctx| ctx.ui_prefs(None))["workingPeriod"],
            json!("2026-03")
        );

        let mut del = Map::new();
        del.insert("workingPeriod".into(), Value::Null);
        t.write(|ctx| ctx.set_ui_prefs(&del));
        assert!(
            !t.read(|ctx| ctx.ui_prefs(None))
                .contains_key("workingPeriod")
        );
    }

    #[test]
    fn recent_documents_are_checked() {
        let mut t = TestApp::new();
        let id = Id::new().to_string();
        let ok = json!([{"id": id, "type": "manual_operation", "at": "2026-12-02T10:15:00.000Z"}]);
        let mut v = Map::new();
        v.insert("recentDocuments".into(), ok.clone());
        t.write(|ctx| ctx.set_ui_prefs(&v));
        assert_eq!(t.read(|ctx| ctx.ui_prefs(None))["recentDocuments"], ok);
        let bad = [
            json!({"id": id}),
            json!([{"id": "x", "type": "t", "at": "2026-12-02T10:15:00Z"}]),
            json!([{"id": id, "type": "", "at": "2026-12-02T10:15:00Z"}]),
            json!([{"id": id, "type": "t", "at": "вчора"}]),
            json!([{"id": id, "type": "t", "at": "2026-12-02T10:15:00Z", "number": "1"}]),
            Value::Array(
                (0..=MAX_RECENT_DOCUMENTS)
                    .map(|_| json!({"id": id, "type": "t", "at": "2026-12-02T10:15:00Z"}))
                    .collect(),
            ),
        ];
        for value in bad {
            let mut v = Map::new();
            v.insert("recentDocuments".into(), value.clone());
            let err = t.try_write(|ctx| ctx.set_ui_prefs(&v)).unwrap_err();
            let Error::Validation { messages } = err else {
                panic!("validation expected for {value}")
            };
            // Shape errors point at the record's field (from the type), the others at the list.
            assert!(
                messages[0].field.starts_with("values.recentDocuments"),
                "{value}: {messages:?}"
            );
        }
    }

    #[test]
    fn drafts() {
        let mut t = TestApp::new();
        assert!(t.read(|ctx| ctx.setup_draft("new_org")).is_none());
        t.write(|ctx| ctx.set_setup_draft("new_org", Some(&json!({"step": 3}))));
        let (d, _) = t.read(|ctx| ctx.setup_draft("new_org")).unwrap();
        assert_eq!(d, json!({"step": 3}));
        t.write(|ctx| ctx.set_setup_draft("new_org", None));
        assert!(t.read(|ctx| ctx.setup_draft("new_org")).is_none());
        assert!(t.try_write(|ctx| ctx.set_setup_draft("a b", None)).is_err());
    }
}
