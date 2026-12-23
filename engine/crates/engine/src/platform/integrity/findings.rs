//! Findings that the rules report without blocking, kept in the table
//! `led_core_integrity_findings`: those of a rule with the outcome `Warn`/`Info`, of a blocking
//! rule whose violation the commit tolerated (it was there before the transaction, or the rule
//! belongs to a module whose documents were touched only by recalculation, so it blocks the closing
//! instead) and of a newer rule in a closed period. The commit writes the findings of the recorders
//! it touched, replacing their previous ones (reposting refreshes them, unposting clears them), and
//! a closing step writes the findings of its month ([`super::RuleScope`]). So the state of the
//! rules is visible on any database without a full check, and the closing reads what it must not
//! skip.

use chrono::NaiveDate;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::CheckCtx;
use super::meta::{Gate, Outcome};
use super::run::{Evaluated, Titles, month_of};
use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::Result;
use crate::platform::closing::Link;

/// A finding as `integrity.start` lists it (`findings`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "IntegrityFinding")]
#[serde(rename_all = "camelCase")]
pub struct FindingRow {
    /// The rule code.
    pub rule: String,
    pub label: String,
    /// The effective outcome (`WARN`, `INFO`; `BUG`/`BUSINESS` of a finding the commit
    /// tolerated, listed by the closing).
    pub outcome: Outcome,
    pub gate: Gate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub org: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<Id>,
    #[serde(rename = "document$", default, skip_serializing_if = "Option::is_none")]
    pub document_title: Option<String>,
    /// `YYYY-MM` of the date the finding is about.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<String>,
    pub key: Value,
    pub message: String,
    pub details: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<NaiveDate>,
    /// A commit or a closing recorded it in `led_core_integrity_findings`.
    pub recorded: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_seen: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_seen: Option<String>,
}

impl FindingRow {
    pub(crate) fn of(ctx: &CheckCtx<'_>, e: &Evaluated, titles: &mut Titles) -> Result<Self> {
        let meta = ctx.read.app().rule_registry().meta(e.rule);
        let f = &e.finding;
        Ok(FindingRow {
            rule: meta.code.clone(),
            label: meta.label.clone(),
            outcome: e.outcome,
            gate: meta.gate,
            org: f.org,
            document: f.document,
            document_title: titles.of(ctx, f.document)?,
            period: f.at.map(month_of),
            key: f.effective_key(),
            message: f.message.clone(),
            details: f.details.clone(),
            cause: f.cause.clone(),
            fix: f.fix.clone(),
            link: f.link.clone(),
            deadline: f.deadline,
            recorded: false,
            first_seen: None,
            last_seen: None,
        })
    }
}

impl FindingRow {
    /// A recorded finding of a rule the write API checks itself (`Invariant::write_time`), as
    /// `integrity.start` lists it: the check cannot evaluate such a rule, it shows what
    /// the writes recorded.
    pub(crate) fn recorded(
        ctx: &CheckCtx<'_>,
        f: &StoredFinding,
        titles: &mut Titles,
    ) -> Result<Option<Self>> {
        let registry = ctx.read.app().rule_registry();
        let Some(i) = registry.position(&f.rule) else {
            return Ok(None);
        };
        let meta = registry.meta(i);
        Ok(Some(FindingRow {
            rule: meta.code.clone(),
            label: meta.label.clone(),
            outcome: f.outcome,
            gate: meta.gate,
            org: (f.org != Id::from_u128(0)).then_some(f.org),
            document: f.recorder,
            document_title: titles.of(ctx, f.recorder)?,
            period: (!f.period.is_empty()).then(|| f.period.clone()),
            // The column holds canonical JSON (`null` when the finding has no key).
            key: serde_json::from_str(&f.key)?,
            message: f.message.clone(),
            details: f.details.clone(),
            cause: f.cause.clone(),
            fix: f.fix.clone(),
            link: f.link.clone(),
            deadline: f.deadline,
            recorded: true,
            first_seen: Some(f.first_seen.clone()),
            last_seen: Some(f.last_seen.clone()),
        }))
    }
}

/// A row of `led_core_integrity_findings`.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredFinding {
    /// The code of the rule as it was stored.
    pub rule: String,
    pub org: Id,
    /// `None` for a finding about the balances of the organization (a state rule).
    pub recorder: Option<Id>,
    /// Canonical JSON of the key.
    pub key: String,
    /// `YYYY-MM`, empty when unknown.
    pub period: String,
    pub outcome: Outcome,
    pub message: String,
    pub details: Value,
    pub cause: Option<String>,
    pub fix: Option<String>,
    pub link: Option<Link>,
    pub deadline: Option<NaiveDate>,
    pub first_seen: String,
    pub last_seen: String,
}

impl StoredFinding {
    /// The row of an evaluated finding (times are set when it is written).
    pub(crate) fn of(ctx: &CheckCtx<'_>, e: &Evaluated) -> Self {
        let meta = ctx.read.app().rule_registry().meta(e.rule);
        let f = &e.finding;
        StoredFinding {
            rule: meta.code.clone(),
            // saturate: a finding without an organization is stored under the zero id (`org_id` is NOT NULL); `FindingRow::recorded` maps it back to none
            org: f.org.unwrap_or(Id::from_u128(0)),
            recorder: f.document,
            key: e.key.clone(),
            // saturate: a finding without a date has no period; the column stores '' for it
            period: f.at.map(month_of).unwrap_or_default(),
            outcome: e.outcome,
            message: f.message.clone(),
            details: f.details.clone(),
            cause: f.cause.clone(),
            fix: f.fix.clone(),
            link: f.link.clone(),
            deadline: f.deadline,
            first_seen: String::new(),
            last_seen: String::new(),
        }
    }

    /// Whether the row records the finding listed by a check.
    pub fn matches(&self, row: &FindingRow) -> bool {
        self.rule == row.rule
            && Some(self.org) == row.org
            && self.recorder == row.document
            && serde_json::from_str::<Value>(&self.key).is_ok_and(|k| k == row.key)
    }

    /// Whether the outcome stops the closing of its month.
    pub fn blocks(&self) -> bool {
        self.outcome.blocks()
    }
}

/// Which findings to read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FindingFilter {
    pub org: Option<Id>,
    pub recorder: Option<Id>,
    pub rule: Option<String>,
    /// `YYYY-MM`.
    pub period: Option<String>,
    /// `YYYY-MM`: the findings of this month and later, and those of no month (the panel
    /// «Потребує уваги» reads the open months only).
    pub from_period: Option<String>,
}

/// Which rows a refresh replaces.
#[derive(Debug, Clone)]
pub(crate) enum Replace<'a> {
    /// The findings of a recorder (of every rule, or of the given rules).
    Recorder(Id, Option<&'a [String]>),
    /// The findings about an organization's balances for a month (no recorder), of the given rules.
    Period(Id, String, &'a [String]),
}

const COLS: &str = "rule, org_id, recorder_id, key, period, outcome, message, details, cause, fix, link, deadline, first_seen, last_seen";

/// The error for a column of a stored finding that does not hold what the platform writes there:
/// the row is damaged, so reading it fails instead of returning a finding with a substituted value.
fn damaged(col: usize, e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(col, rusqlite::types::Type::Text, e.into())
}

fn row_to_finding(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredFinding> {
    let recorder: String = r.get(2)?;
    let outcome: String = r.get(5)?;
    let details: String = r.get(7)?;
    let link: Option<String> = r.get(10)?;
    let rule: String = r.get(0)?;
    // `''` means a finding without a recorder (the balances of a period), as `replace_findings`
    // writes it
    let recorder = if recorder.is_empty() {
        None
    } else {
        Some(Id::parse(&recorder).map_err(|e| damaged(2, e))?)
    };
    let Some(outcome) = Outcome::parse(&outcome) else {
        return Err(damaged(
            5,
            format!("невідомий наслідок правила «{outcome}» у знахідці правила «{rule}»"),
        ));
    };
    Ok(StoredFinding {
        rule,
        org: r.get(1)?,
        recorder,
        key: r.get(3)?,
        period: r.get(4)?,
        outcome,
        message: r.get(6)?,
        details: serde_json::from_str(&details).map_err(|e| damaged(7, e))?,
        cause: r.get(8)?,
        fix: r.get(9)?,
        link: link
            .map(|l| serde_json::from_str(&l))
            .transpose()
            .map_err(|e| damaged(10, e))?,
        deadline: r.get(11)?,
        first_seen: r.get(12)?,
        last_seen: r.get(13)?,
    })
}

impl ReadCtx<'_> {
    /// The recorded findings (`led_core_integrity_findings`) by a filter, in the order they were written.
    pub fn integrity_findings(&self, filter: &FindingFilter) -> Result<Vec<StoredFinding>> {
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {COLS} FROM led_core_integrity_findings
              WHERE (?1 IS NULL OR org_id = ?1) AND (?2 IS NULL OR recorder_id = ?2)
                AND (?3 IS NULL OR rule = ?3) AND (?4 IS NULL OR period = ?4)
                AND (?5 IS NULL OR period = '' OR period >= ?5)
              ORDER BY id"
        ))?;
        let rows = stmt.query_map(
            rusqlite::params![
                filter.org,
                filter.recorder.map(|r| r.to_string()),
                filter.rule,
                filter.period,
                filter.from_period
            ],
            row_to_finding,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether any finding is recorded (a commit without findings then writes nothing).
    pub(crate) fn has_integrity_findings(&self) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM led_core_integrity_findings)")?
            .query_row([], |r| r.get(0))?)
    }
}

impl WriteCtx<'_> {
    /// Replaces the findings of `scope` with `rows`: a finding with the same rule, recorder and key
    /// keeps the time it was first seen, and every row gets the current time as the last seen.
    pub(crate) fn replace_findings(
        &mut self,
        scope: Replace<'_>,
        rows: Vec<StoredFinding>,
    ) -> Result<()> {
        let existing = match &scope {
            Replace::Recorder(id, _) => self.integrity_findings(&FindingFilter {
                recorder: Some(*id),
                ..Default::default()
            })?,
            Replace::Period(org, period, _) => self
                .integrity_findings(&FindingFilter {
                    org: Some(*org),
                    period: Some(period.clone()),
                    ..Default::default()
                })?
                .into_iter()
                .filter(|f| f.recorder.is_none())
                .collect(),
        };
        let in_scope = |rule: &str| match &scope {
            Replace::Recorder(_, None) => true,
            Replace::Recorder(_, Some(rules)) | Replace::Period(_, _, rules) => {
                rules.iter().any(|r| r == rule)
            }
        };
        let existing: Vec<StoredFinding> =
            existing.into_iter().filter(|f| in_scope(&f.rule)).collect();
        if existing.is_empty() && rows.is_empty() {
            return Ok(());
        }
        for f in &existing {
            crate::platform::write_guard::platform_write(|| {
                self.conn().execute(
                    "DELETE FROM led_core_integrity_findings WHERE rule = ?1 AND org_id = ?2
                       AND recorder_id = ?3 AND key = ?4 AND period = ?5",
                    rusqlite::params![
                        f.rule,
                        f.org,
                        // saturate: a finding without a recorder is stored as '' (`recorder_id` NOT NULL DEFAULT ''); `row_to_finding` reads '' back as none
                        f.recorder.map(|r| r.to_string()).unwrap_or_default(),
                        f.key,
                        f.period
                    ],
                )
            })?;
        }
        let now = now_ts();
        for mut f in rows {
            f.first_seen = existing
                .iter()
                .find(|e| e.rule == f.rule && e.recorder == f.recorder && e.key == f.key)
                .map_or_else(|| now.clone(), |e| e.first_seen.clone());
            f.last_seen = now.clone();
            let link = f.link.as_ref().map(serde_json::to_string).transpose()?;
            crate::platform::write_guard::platform_write(|| {
                self.conn().execute(
                    &format!(
                        "INSERT INTO led_core_integrity_findings({COLS})
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
                    ),
                    rusqlite::params![
                        f.rule,
                        f.org,
                        // saturate: a finding without a recorder is stored as '' (`recorder_id` NOT NULL DEFAULT ''); `row_to_finding` reads '' back as none
                        f.recorder.map(|r| r.to_string()).unwrap_or_default(),
                        f.key,
                        f.period,
                        f.outcome.code(),
                        f.message,
                        f.details.to_string(),
                        f.cause,
                        f.fix,
                        link,
                        f.deadline,
                        f.first_seen,
                        f.last_seen
                    ],
                )
            })?;
        }
        Ok(())
    }
}
