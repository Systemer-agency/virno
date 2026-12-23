//! The rule set of a closed period: the closing stores which rules (in which version) were in force
//! when the period was closed. A rule added or made stricter later (another `since`) reports its
//! violations in that period as findings, not as a block of the closing, until the period is
//! reopened. The closing of a reopened period stores the rule set of that moment
//! ([`WriteCtx::stamp_rule_set`]), and reopening removes it ([`WriteCtx::unstamp_rule_set`]).
//!
//! The stamps and the recorded findings (`led_core_integrity_findings.rule`) store rule codes.
//! Databases older than format epoch 8, which renamed the codes, are refused, so a stored code is
//! always a current one.

use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use super::meta::RuleMeta;
use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::Result;

/// The rules in force when a period was closed: `code@since` of every rule and their hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSetStamp {
    /// SHA-256 of the sorted entries ([`super::Registry::hash`]).
    pub hash: String,
    /// `code@since`, sorted.
    pub rules: Vec<String>,
}

impl RuleSetStamp {
    /// Whether the rule was in force (in this version) when the period was closed.
    pub fn contains(&self, meta: &RuleMeta) -> bool {
        self.rules.binary_search(&meta.stamp_entry()).is_ok()
    }
}

impl ReadCtx<'_> {
    /// The application's current rule set.
    pub fn current_rule_set(&self) -> RuleSetStamp {
        let registry = self.app().rule_registry();
        let mut rules: Vec<String> = registry.metas().iter().map(RuleMeta::stamp_entry).collect();
        rules.sort();
        RuleSetStamp {
            hash: registry.hash().to_string(),
            rules,
        }
    }

    /// The rule set stored when the period of an organization was closed; `None` if the period was
    /// not closed under a stamp.
    pub fn rule_set_stamp(&self, org: &Id, period: Period) -> Result<Option<RuleSetStamp>> {
        self.rule_set_stamp_of(org, &period.to_string())
    }

    pub(crate) fn rule_set_stamp_of(&self, org: &Id, month: &str) -> Result<Option<RuleSetStamp>> {
        let row: Option<(String, String)> = rusqlite::OptionalExtension::optional(
            self.conn()
                .prepare_cached(
                    "SELECT hash, rules FROM led_core_integrity_rule_sets WHERE org_id = ?1 AND period = ?2",
                )?
                .query_row(rusqlite::params![org, month], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                }),
        )?;
        // The stamp is written as a JSON list of `<code>@<since>`: another text is a damaged stamp,
        // not a stamp without rules.
        row.map(|(hash, rules)| -> Result<RuleSetStamp> {
            Ok(RuleSetStamp {
                hash,
                rules: serde_json::from_str::<Vec<String>>(&rules)?,
            })
        })
        .transpose()
    }
}

impl WriteCtx<'_> {
    /// Stores the current rule set as the one the organization's period is closed under (the
    /// closing calls it in the transaction that closes the period). Internal: only the closing of
    /// the core stamps a month.
    pub(crate) fn stamp_rule_set(&mut self, org: &Id, period: Period) -> Result<()> {
        let stamp = self.current_rule_set();
        let rules = serde_json::to_string(&stamp.rules).unwrap_or_else(|_| "[]".into());
        let at = now_ts();
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO led_core_integrity_rule_sets(org_id, period, hash, rules, stamped_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(org_id, period) DO UPDATE SET hash = excluded.hash,
                   rules = excluded.rules, stamped_at = excluded.stamped_at",
                rusqlite::params![org, period.to_string(), stamp.hash, rules, at],
            )
        })?;
        Ok(())
    }

    /// Forgets the rule set of a reopened period, so every rule applies there in full again.
    /// Internal, like [`WriteCtx::stamp_rule_set`].
    pub(crate) fn unstamp_rule_set(&mut self, org: &Id, period: Period) -> Result<()> {
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "DELETE FROM led_core_integrity_rule_sets WHERE org_id = ?1 AND period = ?2",
                rusqlite::params![org, period.to_string()],
            )
        })?;
        Ok(())
    }
}
