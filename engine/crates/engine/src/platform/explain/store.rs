//! Storage of explanations: three tables of the core's base schema (`platform::schema`), written
//! only by the platform (`write_guard::CORE_TABLES`) and never changed or deleted (triggers, as for
//! `pri_core_document_versions`).
//!
//! * `led_core_explanation_bodies`: the canonical JSON of a trace
//!   ([`kernel::trace::Trace::to_json`]) keyed by its SHA-256, so an unchanged trace of a later
//!   version is not stored again;
//! * `led_core_doc_explanation_sets`: the set of a document version: the version it was computed in
//!   (`calc_version`), `COMPUTED` or `CARRIED`, the version of chekchek;
//! * `led_core_doc_explanations`: the subjects of a set computed in `version` (= `calc_version`):
//!   the rule, where the trace was recorded, `EXPLAINED` or `NOT_REPRODUCED`, the result and the
//!   hash of the body (none for `NOT_REPRODUCED`, whose `result` is the number the calculation
//!   gives).
//!
//! `led_core_gl_entries.explain_subject` is the subject that explains an entry of a posting
//! ([`crate::gl::GlEntry::explains`]); the movements journal digest does not include it.
//!
//! The SQL is standard: no JSON functions, and `INSERT … ON CONFLICT DO NOTHING` is the same in
//! SQLite and PostgreSQL.

use kernel::Id;
use kernel::trace::{Trace, Unit, Value};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::write_guard::platform_write;

use super::subject::Subject;
use super::{ItemState, Origin, SetState};

/// The tables of the explanations (for `write_guard::CORE_TABLES` and `schema::GUARDED_TABLES`).
pub const TABLES: [&str; 3] = [
    "led_core_explanation_bodies",
    "led_core_doc_explanation_sets",
    "led_core_doc_explanations",
];

/// The explanation set of a version of a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplanationSet {
    pub doc: Id,
    pub version: i64,
    /// The version the subjects were computed in (`version` for a `COMPUTED` set).
    pub calc_version: i64,
    pub state: SetState,
    /// The chekchek version that computed them.
    pub program: String,
}

/// A subject of a set.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplanationItem {
    /// The address ([`Subject`]).
    pub subject: String,
    pub rule: String,
    pub origin: Origin,
    pub state: ItemState,
    /// The result of the trace; for `NOT_REPRODUCED`, the number the calculation gives.
    pub result: Value,
    /// The hash of the trace body (`None` for `NOT_REPRODUCED`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

impl ExplanationItem {
    pub fn parsed_subject(&self) -> Option<Subject> {
        // saturate: the platform writes the subjects of the items; one that does not parse matches
        // nothing
        Subject::parse(&self.subject).ok()
    }

    /// Whether the item has a trace that explains the value.
    pub fn is_explained(&self) -> bool {
        self.state == ItemState::Explained
    }
}

/// What a version of a document says about one subject ([`ReadCtx::explanation`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Lookup {
    /// The version has no set: it was not calculated with explanations (a type no rule
    /// explains, a version written before, the body of a system document changed).
    NoSet,
    /// The set has no such subject (`NOT_CALCULATED` of the API).
    NotCalculated { set: ExplanationSet },
    /// A filled value the calculation does not give again: `item.result` is its number.
    NotReproduced {
        set: ExplanationSet,
        item: ExplanationItem,
    },
    /// The trace of the value.
    Explained {
        set: ExplanationSet,
        item: ExplanationItem,
        trace: Box<Trace>,
    },
}

/// An item ready to be written: the address, the rule, where it was recorded, the state, the
/// result and the body of the trace with its hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NewItem {
    pub subject: String,
    pub rule: String,
    pub origin: Origin,
    pub state: ItemState,
    pub unit: Unit,
    pub result: String,
    /// `(hash, body)`; `None` for `NOT_REPRODUCED`.
    pub body: Option<(String, String)>,
}

impl NewItem {
    /// The columns that tell whether two sets are the same (bodies are compared only by hash).
    fn key(&self) -> (&str, &str, Origin, ItemState, Unit, &str, Option<&str>) {
        (
            &self.subject,
            &self.rule,
            self.origin,
            self.state,
            self.unit,
            &self.result,
            self.body.as_ref().map(|(h, _)| h.as_str()),
        )
    }
}

fn bad(what: &str, text: &str) -> Error {
    Error::internal(format!(
        "у сховищі пояснень некоректне значення {what}: «{text}»"
    ))
}

fn set_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<(Id, i64, i64, String, String)> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
}

fn to_set(
    (doc, version, calc_version, state, program): (Id, i64, i64, String, String),
) -> Result<ExplanationSet> {
    Ok(ExplanationSet {
        doc,
        version,
        calc_version,
        state: SetState::parse(&state).ok_or_else(|| bad("state", &state))?,
        program,
    })
}

const SET_COLS: &str = "doc_id, version, calc_version, state, program";

impl ReadCtx<'_> {
    /// The set of version `version` of a document, or `None` if the version has no set.
    pub fn explanation_set(&self, doc: &Id, version: i64) -> Result<Option<ExplanationSet>> {
        self.conn()
            .prepare_cached(&format!(
                "SELECT {SET_COLS} FROM led_core_doc_explanation_sets WHERE doc_id = ?1 AND version = ?2"
            ))?
            .query_row(params![doc, version], set_of)
            .optional()?
            .map(to_set)
            .transpose()
    }

    /// The sets of all versions of a document, ordered by version.
    pub fn explanation_sets(&self, doc: &Id) -> Result<Vec<ExplanationSet>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {SET_COLS} FROM led_core_doc_explanation_sets WHERE doc_id = ?1 ORDER BY version"
        ))?;
        let rows = stmt.query_map([doc], set_of)?;
        rows.map(|r| to_set(r?)).collect()
    }

    /// Every set in the database, ordered by document and version (for the global checks of the
    /// runner).
    pub fn all_explanation_sets(&self) -> Result<Vec<ExplanationSet>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {SET_COLS} FROM led_core_doc_explanation_sets ORDER BY doc_id, version"
        ))?;
        let rows = stmt.query_map([], set_of)?;
        rows.map(|r| to_set(r?)).collect()
    }

    /// The subjects of a set (those of its `calc_version`), in the order of the document
    /// ([`Subject::natural_cmp`]).
    pub fn explanation_items(&self, set: &ExplanationSet) -> Result<Vec<ExplanationItem>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT subject, rule, origin, state, unit, result, hash FROM led_core_doc_explanations
             WHERE doc_id = ?1 AND version = ?2",
        )?;
        let rows = stmt.query_map(params![set.doc, set.calc_version], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        let mut items = Vec::new();
        for row in rows {
            let (subject, rule, origin, state, unit, result, hash) = row?;
            let unit_code = Unit::from_code(&unit).ok_or_else(|| bad("unit", &unit))?;
            items.push(ExplanationItem {
                origin: Origin::parse(&origin).ok_or_else(|| bad("origin", &origin))?,
                state: ItemState::parse(&state).ok_or_else(|| bad("state", &state))?,
                result: Value::parse(unit_code, &result).map_err(|_| bad("result", &result))?,
                subject,
                rule,
                hash,
            });
        }
        // Each address parsed once: the list of a payroll has a thousand of them.
        let mut keyed: Vec<(Option<Subject>, ExplanationItem)> =
            items.into_iter().map(|i| (i.parsed_subject(), i)).collect();
        keyed.sort_by(|(x, a), (y, b)| match (x, y) {
            (Some(x), Some(y)) => x.natural_cmp(y),
            _ => a.subject.cmp(&b.subject),
        });
        Ok(keyed.into_iter().map(|(_, i)| i).collect())
    }

    /// The trace stored under `hash`.
    pub fn explanation_trace(&self, hash: &str) -> Result<Option<Trace>> {
        let body: Option<String> = self
            .conn()
            .prepare_cached("SELECT body FROM led_core_explanation_bodies WHERE hash = ?1")?
            .query_row([hash], |r| r.get(0))
            .optional()?;
        body.map(|b| {
            Trace::from_json(&b)
                .map_err(|e| Error::internal(format!("пояснення {hash} не читається: {e}")))
        })
        .transpose()
    }

    /// Whether the set of version `version` of a document has `subject`, explained or not
    /// reproduced: the answer about it (`explain::Explanations`) is the explanation or the number
    /// the calculation gives. `false` if the version has no set or the set lacks the subject.
    pub fn explanation_has(&self, doc: &Id, version: i64, subject: &str) -> Result<bool> {
        let Some(set) = self.explanation_set(doc, version)? else {
            return Ok(false);
        };
        Ok(self
            .conn()
            .prepare_cached("SELECT 1 FROM led_core_doc_explanations WHERE doc_id = ?1 AND version = ?2 AND subject = ?3")?
            .query_row(params![doc, set.calc_version, subject],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// What version `version` of a document says about `subject`.
    pub fn explanation(&self, doc: &Id, version: i64, subject: &str) -> Result<Lookup> {
        let Some(set) = self.explanation_set(doc, version)? else {
            return Ok(Lookup::NoSet);
        };
        let row: Option<(String, String, String, String, String, Option<String>)> = self
            .conn()
            .prepare_cached(
                "SELECT rule, origin, state, unit, result, hash FROM led_core_doc_explanations
                 WHERE doc_id = ?1 AND version = ?2 AND subject = ?3",
            )?
            .query_row(params![doc, set.calc_version, subject], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                ))
            })
            .optional()?;
        let Some((rule, origin, state, unit, result, hash)) = row else {
            return Ok(Lookup::NotCalculated { set });
        };
        let unit_code = Unit::from_code(&unit).ok_or_else(|| bad("unit", &unit))?;
        let item = ExplanationItem {
            subject: subject.to_string(),
            rule,
            origin: Origin::parse(&origin).ok_or_else(|| bad("origin", &origin))?,
            state: ItemState::parse(&state).ok_or_else(|| bad("state", &state))?,
            result: Value::parse(unit_code, &result).map_err(|_| bad("result", &result))?,
            hash,
        };
        match (&item.state, item.hash.clone()) {
            (ItemState::Explained, Some(hash)) => {
                let trace = self
                    .explanation_trace(&hash)?
                    .ok_or_else(|| Error::internal(format!("немає тіла пояснення {hash}")))?;
                Ok(Lookup::Explained {
                    set,
                    item,
                    trace: Box::new(trace),
                })
            }
            _ => Ok(Lookup::NotReproduced { set, item }),
        }
    }

    /// The stored items of the set of version `calc_version`, for comparing a new set with it.
    fn stored_items(&self, doc: &Id, calc_version: i64) -> Result<Vec<NewItem>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT subject, rule, origin, state, unit, result, hash FROM led_core_doc_explanations
             WHERE doc_id = ?1 AND version = ?2 ORDER BY subject",
        )?;
        let rows = stmt.query_map(params![doc, calc_version], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (subject, rule, origin, state, unit, result, hash) = row?;
            out.push(NewItem {
                subject,
                rule,
                origin: Origin::parse(&origin).ok_or_else(|| bad("origin", &origin))?,
                state: ItemState::parse(&state).ok_or_else(|| bad("state", &state))?,
                unit: Unit::from_code(&unit).ok_or_else(|| bad("unit", &unit))?,
                result,
                body: hash.map(|h| (h, String::new())),
            });
        }
        Ok(out)
    }

    /// The items of a previous version's set that came from `origin`, with their bodies (the filled
    /// values carried over to a version whose filled tables did not change).
    pub(crate) fn items_of_origin(
        &self,
        set: &ExplanationSet,
        origin: Origin,
    ) -> Result<Vec<NewItem>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT e.subject, e.rule, e.state, e.unit, e.result, e.hash, b.body
               FROM led_core_doc_explanations e LEFT JOIN led_core_explanation_bodies b ON b.hash = e.hash
              WHERE e.doc_id = ?1 AND e.version = ?2 AND e.origin = ?3",
        )?;
        let rows = stmt.query_map(params![set.doc, set.calc_version, origin.code()], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (subject, rule, state, unit, result, hash, body) = row?;
            let body = match (hash, body) {
                (Some(h), Some(b)) => Some((h, b)),
                (Some(h), None) => {
                    return Err(Error::internal(format!("немає тіла пояснення {h}")));
                }
                (None, _) => None,
            };
            out.push(NewItem {
                subject,
                rule,
                origin,
                state: ItemState::parse(&state).ok_or_else(|| bad("state", &state))?,
                unit: Unit::from_code(&unit).ok_or_else(|| bad("unit", &unit))?,
                result,
                body,
            });
        }
        Ok(out)
    }
}

/// What [`WriteCtx::seal`](crate::ctx::WriteCtx) writes for the set of the new version.
#[derive(Debug, Default)]
pub(crate) enum SetWrite {
    /// Nothing: the version has no set (the body of a system document changed without a
    /// recalculation).
    #[default]
    Nothing,
    /// The body did not change (posting, unposting, the deletion mark, a repost): carry the set of
    /// the previous version, if it has one.
    Carry,
    /// The items computed for the new version ([`super::record`]). `always` writes a set even with
    /// no items (a type that some rule explains).
    Computed { items: Vec<NewItem>, always: bool },
}

impl WriteCtx<'_> {
    /// Writes the set of the version `doc.version` (stage 9 of the pipeline, after the version
    /// itself).
    pub(crate) fn write_explanation_set(
        &mut self,
        doc: &crate::document::Document,
        what: SetWrite,
    ) -> Result<()> {
        let previous = if doc.version > 1 {
            self.explanation_set(&doc.id, doc.version - 1)?
        } else {
            None
        };
        match what {
            SetWrite::Nothing => Ok(()),
            SetWrite::Carry => match previous {
                Some(p) => self.insert_set(&doc.id, doc.version, p.calc_version, &p.program),
                None => Ok(()),
            },
            SetWrite::Computed { mut items, always } => {
                if items.is_empty() && !always && previous.is_none() {
                    return Ok(());
                }
                items.sort_by(|a, b| a.subject.cmp(&b.subject));
                if let Some(p) = &previous {
                    let stored = self.stored_items(&doc.id, p.calc_version)?;
                    let same = stored.len() == items.len()
                        && stored.iter().zip(&items).all(|(a, b)| a.key() == b.key());
                    if same {
                        return self.insert_set(&doc.id, doc.version, p.calc_version, &p.program);
                    }
                }
                for item in &items {
                    self.insert_item(&doc.id, doc.version, item)?;
                }
                let program = self.app().version().to_string();
                self.insert_set(&doc.id, doc.version, doc.version, &program)
            }
        }
    }

    fn insert_set(
        &mut self,
        doc: &Id,
        version: i64,
        calc_version: i64,
        program: &str,
    ) -> Result<()> {
        let state = if calc_version == version {
            SetState::Computed
        } else {
            SetState::Carried
        };
        platform_write(|| {
            self.conn().execute(
                "INSERT INTO led_core_doc_explanation_sets(doc_id, version, calc_version, state, program)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![doc, version, calc_version, state.code(), program],
            )
        })?;
        Ok(())
    }

    fn insert_item(&mut self, doc: &Id, version: i64, item: &NewItem) -> Result<()> {
        if let Some((hash, body)) = &item.body {
            platform_write(|| {
                self.conn().execute(
                    "INSERT INTO led_core_explanation_bodies(hash, body) VALUES (?1, ?2)
                     ON CONFLICT DO NOTHING",
                    params![hash, body],
                )
            })?;
        }
        platform_write(|| {
            self.conn().execute(
                "INSERT INTO led_core_doc_explanations(doc_id, version, subject, rule, origin, state, unit, result, hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    doc,
                    version,
                    item.subject,
                    item.rule,
                    item.origin.code(),
                    item.state.code(),
                    item.unit.code(),
                    item.result,
                    item.body.as_ref().map(|(h, _)| h.as_str()),
                ],
            )
        })?;
        Ok(())
    }
}
