//! The norms that a month used, and the closed month's stamp built from them: a closed month
//! becomes «потребує перезакриття» only when a norm it used has changed, and the reason names the
//! norm.
//!
//! * **The collector.** A document posting (the saved recalculation whose figures the posting
//!   carries, the build, the calculators and the hooks after it: `WriteCtx::save_document`,
//!   `WriteCtx::transition`, `WriteCtx::repost_primary`) and the steps of a closing run inside a
//!   scope «організація, місяць» ([`NormUsage::begin`]). Every read of a norm by its code
//!   ([`ReadCtx::norm_version`], [`ReadCtx::norm_month`], [`ReadCtx::norm_series`], the history
//!   [`ReadCtx::norm_versions`] of one code; every typed key reads through them) notes the code in
//!   the innermost scope of the thread ([`note`]). A read outside a scope (a report, a screen,
//!   `doc.recalculate`, a rule of the books, the list of the norms) notes nothing. The month is
//!   that of the document or closing, not the date on which the norm is read: the cost limit of a
//!   fixed asset on its day of commissioning in 2015 counts as used by the month of the document
//!   that reads it. With the code, the collector notes **the dates it was read on** ([`Read`]): a
//!   read on a date (the version in force on it, the value of a series for a month) widens the
//!   code's span of dates in the scope, and a read of the whole history (the versions of the norm,
//!   the production calendar) makes it «any date».
//! * **The table** `led_core_norm_usage (org_id, period, code, read_from, read_to)`: one row per
//!   code, no repeats. `read_from`/`read_to` are the first and last dates on which the month read
//!   the norm; both `NULL` means any date (a read of the history, or a row in a database of an
//!   older build that kept no dates: the migration `engine_e8_002`). The codes of a scope are
//!   written when it ends without an error ([`NormUsage::finish`]), inside the transaction of the
//!   call, so a dry run (the preview of a closing, the impact report, a read through `call_read`,
//!   the trial write of a version) rolls them back with everything else. Rows are never removed and
//!   their spans only widen (an unposted document keeps its codes): a norm too many marks a month
//!   needlessly at worst, while a norm too few would hide a change of its input.
//! * **The stamp** of a closed month ([`NormStamp`]) keeps for each used norm its state at the end
//!   of the month. The rule for one norm ([`ReadCtx::norm_stamp`]) takes the versions in force
//!   after the layers are laid ([`super::norms::layered`]: from an act or a clarification, not
//!   withdrawn, the accountant's over the built-in one) that started by the last day of the month,
//!   and keeps for each version its «діє з» and value, and «діє по» only when it is not later than
//!   that day. A future version, a later end, a draft, the basis and the layer change nothing.
//! * **The comparison** goes by the codes of the stamp only ([`changes`]): a norm the month did not
//!   use, or one that did not exist when it was closed (a release that brings a new norm with
//!   versions in the past), leaves it current. It compares **values on dates**, not lists of
//!   versions: the value of the norm in force on each date on which the month read it (its span in
//!   `led_core_norm_usage`), when it was closed and now. The month stays current after a release
//!   that splits a version, moves the end of one version to the start of the next with the same
//!   value, changes the kind of the basis or the text, or corrects a value on dates the month never
//!   read (the term of the tax credit of 2015 for the months of 2025). A changed value on a date it
//!   read marks it, and the change names the first such date. Only the dates up to the last day of
//!   the month are compared, because the stamp is the state at the end of the month. So the day
//!   after a «діє по» on that last day (the built-in version of 2026 of
//!   `payroll.indexation_reset_month`, ended 31.12.2026, in the stamp of December 2026) is not a
//!   date of the month, even for a month that read the norm on any date.
//!
//! Portable to PostgreSQL: the table holds only `TEXT`, the write is
//! `INSERT … ON CONFLICT … DO NOTHING`, and the stamp is JSON text that Rust parses.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::Result;

/// One «організація, місяць» scope of the collector: the codes read in it so far, each with the
/// span of dates on which it was read (`None`: any date).
struct Scope {
    org: Id,
    period: Period,
    codes: HashMap<String, Option<ReadSpan>>,
}

/// How a norm was read (what [`note`] records with its code).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Read {
    /// The version in force on a date (for a series value for a month, on its first day).
    On(NaiveDate),
    /// The values of the dates `from..=to` (a series of months: their first days).
    Span(NaiveDate, NaiveDate),
    /// The whole history of the norm (its versions; the production calendar).
    Any,
}

impl Read {
    fn span(self) -> Option<ReadSpan> {
        match self {
            Read::On(d) => Some(ReadSpan { from: d, to: d }),
            Read::Span(a, b) => Some(ReadSpan {
                from: a.min(b),
                to: a.max(b),
            }),
            Read::Any => None,
        }
    }
}

/// The span of dates on which a month read a norm: from the first to the last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSpan {
    pub from: NaiveDate,
    pub to: NaiveDate,
}

/// The dates on which the month read each norm, by code: `None` means any date (a read of the
/// history, or a month in a database of an older build that kept no dates). A code without an entry
/// also means any date.
pub type NormReads = BTreeMap<String, Option<ReadSpan>>;

/// The span covering both reads; any date if either is any date.
fn widen(a: Option<ReadSpan>, b: Option<ReadSpan>) -> Option<ReadSpan> {
    match (a, b) {
        (Some(a), Some(b)) => Some(ReadSpan {
            from: a.from.min(b.from),
            to: a.to.max(b.to),
        }),
        _ => None,
    }
}

thread_local! {
    /// The open scopes of this thread, the innermost last.
    static SCOPES: RefCell<Vec<Scope>> = const { RefCell::new(Vec::new()) };
}

/// Notes that the norm `code` was read (`how`): into the innermost scope of the thread, if any.
pub(crate) fn note(code: &str, how: Read) {
    SCOPES.with(|scopes| {
        if let Some(top) = scopes.borrow_mut().last_mut() {
            match top.codes.get_mut(code) {
                Some(span) => *span = widen(*span, how.span()),
                None => {
                    top.codes.insert(code.to_string(), how.span());
                }
            }
        }
    });
}

/// A scope of the collector, open while the value is alive: the norm reads inside it count as used
/// by month `period` of organization `org`. A scope opened inside one of the same organization and
/// month adds to it (a document posting inside its save, the closing document inside the closing).
/// [`NormUsage::finish`] ends it and writes the codes; a scope dropped without it (an error) is
/// forgotten.
#[must_use = "the codes are written by `finish`"]
pub(crate) struct NormUsage {
    /// Whether this scope is on the stack (`false` if it adds to the outer scope of the same key or
    /// has ended).
    pushed: bool,
}

impl NormUsage {
    /// Opens a scope «`org`, `period`».
    pub(crate) fn begin(org: Id, period: Period) -> Self {
        SCOPES.with(|scopes| {
            let mut scopes = scopes.borrow_mut();
            if scopes
                .last()
                .is_some_and(|top| top.org == org && top.period == period)
            {
                return NormUsage { pushed: false };
            }
            scopes.push(Scope {
                org,
                period,
                codes: HashMap::new(),
            });
            NormUsage { pushed: true }
        })
    }

    /// Ends the scope and writes its codes that the month has not used yet (one row per code), and
    /// the widened date spans of the codes it already has.
    pub(crate) fn finish(mut self, ctx: &WriteCtx<'_>) -> Result<()> {
        if !self.pushed {
            return Ok(());
        }
        self.pushed = false;
        let Some(scope) = SCOPES.with(|scopes| scopes.borrow_mut().pop()) else {
            return Ok(());
        };
        if scope.codes.is_empty() {
            return Ok(());
        }
        // The codes already written, with their spans: most postings of a month add nothing, so no
        // write is prepared.
        let known = ctx.norm_reads(&scope.org, scope.period)?;
        let mut writes: Vec<(String, Option<ReadSpan>)> = scope
            .codes
            .into_iter()
            .filter_map(|(code, span)| match known.get(&code) {
                None => Some((code, span)),
                Some(was) => {
                    let wider = widen(*was, span);
                    (wider != *was).then_some((code, wider))
                }
            })
            .collect();
        writes.sort_by(|a, b| a.0.cmp(&b.0));
        for (code, span) in writes {
            let (from, to) = match span {
                Some(s) => (Some(s.from), Some(s.to)),
                None => (None, None),
            };
            // Never cached (write_guard): the connection cache would hand a statement allowed for
            // the platform to any caller with the same text.
            crate::platform::write_guard::platform_write(|| {
                ctx.conn().execute(
                    "INSERT INTO led_core_norm_usage (org_id, period, code, read_from, read_to)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT (org_id, period, code)
                     DO UPDATE SET read_from = excluded.read_from, read_to = excluded.read_to",
                    rusqlite::params![scope.org, scope.period, code, from, to],
                )
            })?;
        }
        Ok(())
    }
}

impl Drop for NormUsage {
    fn drop(&mut self) {
        if self.pushed {
            SCOPES.with(|scopes| scopes.borrow_mut().pop());
        }
    }
}

/// A version of a norm in the stamp of a closed month.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StampVersion {
    /// «Діє з».
    pub from: NaiveDate,
    pub value: String,
    /// «Діє по», only if it is not later than the last day of the month.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<NaiveDate>,
}

/// The stamp of a closed month: for each norm it used (by code), the norm's state at the end of the
/// month (an empty list: no version had started by then). Stored as JSON text in
/// `pri_core_closing_periods.norms`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NormStamp(pub BTreeMap<String, Vec<StampVersion>>);

/// A used norm whose value has changed since the month was closed, on a date on which the month
/// read it: the first such change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormChange {
    pub code: String,
    /// The day from which the value changed, for the first date on which the month read the norm
    /// and the value differs (a version's «діє з» in either state, or the day after a «діє по»).
    pub from: NaiveDate,
    /// The value from that day when the month was closed (`None` if there was none).
    pub before: Option<String>,
    /// The value from that day now (`None` if there is none).
    pub after: Option<String>,
    /// The dates on which the month read the norm (`None`: any date).
    pub read: Option<ReadSpan>,
}

/// The changes in the norms of the stamp `stored` compared with their state `now`, by code, on the
/// dates on which the month read each of them (`reads`; a code without an entry means any date).
/// Only the codes of `stored` are compared, so a norm that the month did not use, or that did not
/// exist when it was closed, changes nothing. Only the values are compared: two states that give
/// the same value on every date read are the same, however their versions are cut. Only the dates
/// up to `last`, the last day of the stamp's month, are compared: the stamp is the state at the end
/// of the month (no version started after it, no «діє по» later than it), so a later date has no
/// separate value there. The day after a «діє по» on the last day of the month therefore does not
/// count as a change in the month (the end 31.12.2026 of the built-in 2026 version and a December
/// 2026 that read the norm on any date).
pub fn changes(
    stored: &NormStamp,
    now: &NormStamp,
    reads: &NormReads,
    last: NaiveDate,
) -> Vec<NormChange> {
    let mut out = Vec::new();
    for (code, before) in &stored.0 {
        // A code of the stamp that the current state lacks has no version now.
        let after: &[StampVersion] = match now.0.get(code) {
            Some(list) => list,
            None => &[],
        };
        if before.as_slice() == after {
            continue;
        }
        let read = reads.get(code).copied().flatten();
        if let Some(from) = first_difference(before, after, read, last) {
            out.push(NormChange {
                code: code.clone(),
                from,
                before: value_on(before, from).map(str::to_string),
                after: value_on(after, from).map(str::to_string),
                read,
            });
        }
    }
    out
}

/// The day from which the two states of a norm give different values, for the first date in `read`
/// (`None`: any date) where they differ. The value of a state changes only on a «діє з» and on the
/// day after a «діє по», so only those days (and the first day read) need comparing. The day
/// returned is the start of the stretch of unchanged values that contains that date: the
/// accountant's «з якого дня», even if the month read the norm later in it. No date after `last`
/// (the last day of the stamp's month) is compared.
fn first_difference(
    before: &[StampVersion],
    after: &[StampVersion],
    read: Option<ReadSpan>,
    last: NaiveDate,
) -> Option<NaiveDate> {
    let breaks: BTreeSet<NaiveDate> = before
        .iter()
        .chain(after)
        .flat_map(|v| [Some(v.from), v.to.and_then(|to| to.succ_opt())])
        .flatten()
        .collect();
    let mut days = breaks.clone();
    if let Some(span) = read {
        days.insert(span.from);
        days.retain(|d| span.from <= *d && *d <= span.to);
    }
    days.retain(|d| *d <= last);
    let first = days
        .into_iter()
        .find(|d| !same_value(value_on(before, *d), value_on(after, *d)))?;
    // Both values are constant from the last break up to that date.
    breaks.range(..=first).next_back().copied().or(Some(first))
}

/// The value of a norm state on `date`: that of the latest-started version whose interval holds it
/// (`super::norms::in_force_among` over a stamp).
fn value_on(list: &[StampVersion], date: NaiveDate) -> Option<&str> {
    list.iter()
        .filter(|v| v.from <= date && v.to.is_none_or(|to| to >= date))
        .max_by_key(|v| v.from)
        .map(|v| v.value.as_str())
}

/// Whether two values of a norm are the same: the same text, the same number however it is written
/// (`8647` and `8647.00`), or the same JSON however it is spaced (a list).
fn same_value(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.trim() == b.trim()
                || matches!(
                    (super::norms::parse_decimal(a), super::norms::parse_decimal(b)),
                    (Some(x), Some(y)) if x == y
                )
                || matches!(
                    (
                        serde_json::from_str::<serde_json::Value>(a),
                        serde_json::from_str::<serde_json::Value>(b),
                    ),
                    (Ok(x), Ok(y)) if x == y
                )
        }
        _ => false,
    }
}

impl ReadCtx<'_> {
    /// The codes of the norms the month `period` of the organization `org` used so far, sorted.
    pub fn used_norms(&self, org: &Id, period: Period) -> Result<Vec<String>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT code FROM led_core_norm_usage WHERE org_id = ?1 AND period = ?2 ORDER BY code",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, period], |r| r.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The dates the month `period` of the organization `org` read each norm it used on, by code.
    pub fn norm_reads(&self, org: &Id, period: Period) -> Result<NormReads> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT code, read_from, read_to FROM led_core_norm_usage
              WHERE org_id = ?1 AND period = ?2 ORDER BY code",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, period], |r| {
            let from: Option<NaiveDate> = r.get(1)?;
            let to: Option<NaiveDate> = r.get(2)?;
            let span = match (from, to) {
                (Some(from), Some(to)) => Some(ReadSpan { from, to }),
                // A row written by an older build, or a read of the history.
                _ => None,
            };
            Ok((r.get::<_, String>(0)?, span))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The state of the norms `codes` at the end of day `last` (by the rule of the module doc): the
    /// stamp of a month closed on that day. A code with no version started by then gets an empty
    /// list.
    pub fn norm_stamp(&self, codes: &[String], last: NaiveDate) -> Result<NormStamp> {
        // Only the versions of these codes, each read by the table's key: a closed month is judged
        // by a few rows of its norms, not by every version of every norm.
        let mut versions = Vec::new();
        for code in codes.iter().collect::<BTreeSet<_>>() {
            versions.extend(self.norm_version_rows(Some(code))?);
        }
        Ok(norm_stamp_of(&versions, codes, last))
    }

    /// The versions of the norms `codes` as they are stored, each read once: the rows from which
    /// [`norm_stamp_of`] builds every month's stamp (computing the state of a year's closed months
    /// reads each norm once, not once per month).
    pub fn norm_versions_of(
        &self,
        codes: &BTreeSet<String>,
    ) -> Result<Vec<crate::platform::ledger::norms::NormVersion>> {
        let mut versions = Vec::new();
        for code in codes {
            versions.extend(self.norm_version_rows(Some(code))?);
        }
        Ok(versions)
    }
}

/// [`ReadCtx::norm_stamp`] from the stored versions `versions` (of the codes `codes` at least, as
/// [`ReadCtx::norm_versions_of`] reads them; the rows of other codes are left out).
pub fn norm_stamp_of(
    versions: &[crate::platform::ledger::norms::NormVersion],
    codes: &[String],
    last: NaiveDate,
) -> NormStamp {
    let mut out: BTreeMap<String, Vec<StampVersion>> =
        codes.iter().map(|c| (c.clone(), Vec::new())).collect();
    if out.is_empty() {
        return NormStamp(out);
    }
    let versions: Vec<_> = versions
        .iter()
        .filter(|v| v.valid_from <= last && out.contains_key(&v.code))
        .cloned()
        .collect();
    for v in super::norms::layered(&versions) {
        out.entry(v.code).or_default().push(StampVersion {
            from: v.valid_from,
            value: v.value,
            to: v.valid_to.filter(|to| *to <= last),
        });
    }
    NormStamp(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn v(from: &str, value: &str, to: Option<&str>) -> StampVersion {
        StampVersion {
            from: d(from),
            value: value.to_string(),
            to: to.map(d),
        }
    }

    fn stamp(rows: &[(&str, Vec<StampVersion>)]) -> NormStamp {
        NormStamp(
            rows.iter()
                .map(|(c, l)| (c.to_string(), l.clone()))
                .collect(),
        )
    }

    /// [super::changes] for a month whose last day is after every date in these stamps.
    fn changes(stored: &NormStamp, now: &NormStamp, reads: &NormReads) -> Vec<NormChange> {
        super::changes(stored, now, reads, d("2099-12-31"))
    }

    /// Any date: the reads of a month that kept none.
    fn any() -> NormReads {
        NormReads::new()
    }

    fn read(code: &str, from: &str, to: &str) -> NormReads {
        [(
            code.to_string(),
            Some(ReadSpan {
                from: d(from),
                to: d(to),
            }),
        )]
        .into_iter()
        .collect()
    }

    #[test]
    fn only_the_codes_of_the_stamp_are_compared() {
        let stored = stamp(&[("min_wage", vec![v("2026-01-01", "8647.00", None)])]);
        let now = stamp(&[
            ("min_wage", vec![v("2026-01-01", "8647.00", None)]),
            ("fop.g3_rate_novat", vec![v("2020-01-01", "5", None)]),
        ]);
        assert!(changes(&stored, &now, &any()).is_empty());
        // A code of the stamp that is missing now is compared with no versions.
        assert_eq!(
            changes(&stored, &NormStamp::default(), &any()),
            vec![NormChange {
                code: "min_wage".into(),
                from: d("2026-01-01"),
                before: Some("8647.00".into()),
                after: None,
                read: None,
            }]
        );
    }

    #[test]
    fn the_first_date_whose_value_differs_is_named() {
        let stored = stamp(&[(
            "min_wage",
            vec![
                v("2025-01-01", "8000.00", None),
                v("2026-01-01", "8647.00", None),
            ],
        )]);
        let changed = stamp(&[(
            "min_wage",
            vec![
                v("2025-01-01", "8000.00", None),
                v("2026-01-01", "9000.00", None),
            ],
        )]);
        assert_eq!(
            changes(&stored, &changed, &any()),
            vec![NormChange {
                code: "min_wage".into(),
                from: d("2026-01-01"),
                before: Some("8647.00".into()),
                after: Some("9000.00".into()),
                read: None,
            }]
        );
        let added = stamp(&[(
            "min_wage",
            vec![
                v("2025-01-01", "8000.00", None),
                v("2025-07-01", "8300.00", None),
                v("2026-01-01", "8647.00", None),
            ],
        )]);
        let c = changes(&stored, &added, &any());
        assert_eq!(
            (c[0].from, c[0].before.as_deref(), c[0].after.as_deref()),
            (d("2025-07-01"), Some("8000.00"), Some("8300.00"))
        );
        // An end of a version with a gap after it: no value from the day after the end.
        let ended = stamp(&[(
            "min_wage",
            vec![
                v("2025-01-01", "8000.00", Some("2025-09-30")),
                v("2026-01-01", "8647.00", None),
            ],
        )]);
        let c = changes(&stored, &ended, &any());
        assert_eq!(
            (c[0].from, c[0].before.as_deref(), c[0].after.as_deref()),
            (d("2025-10-01"), Some("8000.00"), None)
        );
    }

    /// The change of a value read on the last day of a month is named from the day it starts.
    #[test]
    fn the_change_is_named_from_the_day_its_value_starts() {
        let stored = stamp(&[("min_wage", vec![v("2026-01-01", "8647.00", None)])]);
        let now = stamp(&[(
            "min_wage",
            vec![
                v("2026-01-01", "8647.00", None),
                v("2026-03-01", "9000.00", None),
            ],
        )]);
        let reads = read("min_wage", "2026-03-31", "2026-03-31");
        let c = changes(&stored, &now, &reads);
        assert_eq!(
            (c[0].from, c[0].before.as_deref(), c[0].after.as_deref()),
            (d("2026-03-01"), Some("8647.00"), Some("9000.00"))
        );
        // Read only in February: the March value is not an input of the month.
        let reads = read("min_wage", "2026-02-01", "2026-02-28");
        assert_eq!(changes(&stored, &now, &reads), vec![]);
    }

    /// Versions cut differently but giving the same value on every date (a version ending the day
    /// before the next one starts, a version split in two, the same number written differently, the
    /// same list spaced differently) are the same state.
    #[test]
    fn the_same_values_cut_otherwise_are_no_change() {
        let stored = stamp(&[
            (
                "min_wage",
                vec![
                    v("2025-01-01", "8000.00", None),
                    v("2026-01-01", "8647.00", None),
                ],
            ),
            (
                "holidays",
                vec![v("2020-01-01", r#"["01-01", "03-08"]"#, None)],
            ),
        ]);
        let now = stamp(&[
            (
                "min_wage",
                vec![
                    v("2025-01-01", "8000", Some("2025-06-30")),
                    v("2025-07-01", "8000.00", Some("2025-12-31")),
                    v("2026-01-01", "8647.00", None),
                ],
            ),
            (
                "holidays",
                vec![v("2020-01-01", r#"["01-01","03-08"]"#, None)],
            ),
        ]);
        assert_eq!(changes(&stored, &now, &any()), vec![]);
    }

    /// A release gives the built-in versions of `payroll.indexation_reset_month` their «діє по»,
    /// each the day before the next version starts. A month stamp made by 0.15.0 had no ends, while
    /// the current state has the ends that are not later than the last day of the month. No value
    /// changes on any date of the month, read or not, so no month is marked. December 2026 keeps
    /// the end 31.12.2026 of the version of 2026 (its last day): the day after it is not a date of
    /// the month. Without that horizon, a December that read the norm on any date would be marked
    /// from 01.01.2027.
    #[test]
    fn an_end_the_day_before_the_next_version_is_no_change() {
        let code = "payroll.indexation_reset_month";
        let of_0_15_0 = stamp(&[(
            code,
            vec![
                v("2024-01-01", "2023-12", None),
                v("2025-01-01", "2025-01", None),
                v("2026-01-01", "2026-01", None),
            ],
        )]);
        let december = d("2026-12-31");
        let now = stamp(&[(
            code,
            vec![
                v("2024-01-01", "2023-12", Some("2024-12-31")),
                v("2025-01-01", "2025-01", Some("2025-12-31")),
                v("2026-01-01", "2026-01", Some("2026-12-31")),
            ],
        )]);
        assert_eq!(super::changes(&of_0_15_0, &now, &any(), december), vec![]);
        assert_eq!(
            super::changes(
                &of_0_15_0,
                &now,
                &read(code, "2026-12-01", "2026-12-01"),
                december
            ),
            vec![]
        );
        // The same stamps compared up to a later day: from 01.01.2027 there is no value now.
        let c = changes(&of_0_15_0, &now, &any());
        assert_eq!(
            (c[0].from, c[0].before.as_deref(), c[0].after.as_deref()),
            (d("2027-01-01"), Some("2026-01"), None)
        );
        // A gap after an end inside the stamp is a change: from the day after it there is no value.
        let gap = stamp(&[(
            code,
            vec![
                v("2024-01-01", "2023-12", Some("2024-11-30")),
                v("2025-01-01", "2025-01", Some("2025-12-31")),
                v("2026-01-01", "2026-01", Some("2026-12-31")),
            ],
        )]);
        let c = super::changes(&of_0_15_0, &gap, &any(), december);
        assert_eq!(
            (c[0].from, c[0].before.as_deref(), c[0].after.as_deref()),
            (d("2024-12-01"), Some("2023-12"), None)
        );
    }

    /// `vat.tax_credit_days` and `vat.reg_max_days` of a release that corrected their history of
    /// 2011–2015: a change on dates the month did not read leaves it current; a change on a date it
    /// read is reported with that date.
    #[test]
    fn only_the_dates_the_month_read_are_compared() {
        let stored = stamp(&[
            (
                "vat.tax_credit_days",
                vec![
                    v("2011-01-01", "365", Some("2015-07-28")),
                    v("2015-07-29", "365", Some("2017-12-02")),
                    v("2017-12-03", "1095", Some("2021-12-31")),
                    v("2022-01-01", "365", None),
                ],
            ),
            ("vat.reg_max_days", vec![v("2011-01-01", "1095", None)]),
        ]);
        let now = stamp(&[
            (
                "vat.tax_credit_days",
                vec![
                    v("2011-01-01", "365", Some("2014-12-31")),
                    v("2015-01-01", "180", Some("2015-07-28")),
                    v("2015-07-29", "365", Some("2017-12-02")),
                    v("2017-12-03", "1095", Some("2021-12-31")),
                    v("2022-01-01", "365", None),
                ],
            ),
            (
                "vat.reg_max_days",
                vec![
                    v("2015-07-01", "1095", Some("2021-12-31")),
                    v("2022-01-01", "1095", None),
                ],
            ),
        ]);
        // A month of 2025 that read the norms on the dates of its tax invoices.
        let mut reads = read("vat.tax_credit_days", "2024-12-20", "2025-03-31");
        reads.extend(read("vat.reg_max_days", "2025-03-01", "2025-03-31"));
        assert_eq!(changes(&stored, &now, &reads), vec![]);
        // A month that read the term on an invoice of 2015: named from the day the value changed.
        let reads = read("vat.tax_credit_days", "2015-03-10", "2025-03-31");
        let c = changes(&stored, &now, &reads);
        assert_eq!(c.len(), 2, "{c:?}");
        assert_eq!(
            c[1],
            NormChange {
                code: "vat.tax_credit_days".into(),
                from: d("2015-01-01"),
                before: Some("365".into()),
                after: Some("180".into()),
                read: Some(ReadSpan {
                    from: d("2015-03-10"),
                    to: d("2025-03-31"),
                }),
            }
        );
        // A month that kept no dates (a database of an older build) counts as any date: both norms.
        let c = changes(&stored, &now, &any());
        assert_eq!(
            c.iter()
                .map(|c| (c.code.as_str(), c.from.to_string()))
                .collect::<Vec<_>>(),
            [
                ("vat.reg_max_days", "2011-01-01".to_string()),
                ("vat.tax_credit_days", "2015-01-01".to_string())
            ]
        );
    }

    #[test]
    fn a_scope_of_the_same_key_adds_to_the_outer_one() {
        let org = Id::new();
        let march = Period::new(2026, 3).unwrap();
        let outer = NormUsage::begin(org, march);
        note("min_wage", Read::On(d("2026-03-10")));
        let inner = NormUsage::begin(org, march);
        note("esv_rate", Read::On(d("2026-03-31")));
        note("min_wage", Read::On(d("2025-12-31")));
        assert!(!inner.pushed);
        drop(inner);
        let other = NormUsage::begin(org, Period::new(2026, 4).unwrap());
        note("pdfo_rate", Read::Any);
        drop(other);
        let codes: BTreeMap<String, Option<ReadSpan>> = SCOPES.with(|s| {
            s.borrow()
                .last()
                .map(|top| top.codes.iter().map(|(c, r)| (c.clone(), *r)).collect())
                .unwrap_or_default()
        });
        let span = |a: &str, b: &str| {
            Some(ReadSpan {
                from: d(a),
                to: d(b),
            })
        };
        assert_eq!(
            codes,
            [
                ("esv_rate".to_string(), span("2026-03-31", "2026-03-31")),
                ("min_wage".to_string(), span("2025-12-31", "2026-03-10")),
            ]
            .into_iter()
            .collect()
        );
        drop(outer);
        assert!(SCOPES.with(|s| s.borrow().is_empty()));
        // Outside a scope nothing is noted.
        note("min_wage", Read::Any);
        assert!(SCOPES.with(|s| s.borrow().is_empty()));
    }

    /// Codes go to the month of the operation, not to the month of the date on which the norm is
    /// read (the cost limit of a fixed asset on its day of commissioning in 2015 is used by the
    /// month of the document). There is one row per code, its span of dates only widens and a read
    /// of the history makes it any date. An error forgets the scope; a read outside a scope and a
    /// dry run write nothing.
    #[test]
    fn the_codes_go_to_the_month_of_the_operation() {
        let mut t = crate::testing::TestApp::new();
        let org = t.org("ТОВ «Ужиті норми»");
        let march = Period::new(2026, 3).unwrap();
        let used = |t: &crate::testing::TestApp| t.read(|ctx| ctx.used_norms(&org, march));
        let reads = |t: &crate::testing::TestApp| t.read(|ctx| ctx.norm_reads(&org, march));
        t.write(|ctx| {
            let usage = NormUsage::begin(org, march);
            ctx.norm_version("min_wage", d("2015-01-01"))?;
            ctx.norm_version("min_wage", d("2026-03-10"))?;
            ctx.norm_versions(Some("esv_rate"))?;
            usage.finish(ctx)?;
            // A reading outside a scope (a report, a screen).
            ctx.norm_version("pdfo_rate", d("2026-03-10"))?;
            // A scope that ends with an error is forgotten.
            let failed = NormUsage::begin(org, march);
            ctx.norm_version("military_levy_rate", d("2026-03-10"))?;
            drop(failed);
            // A dry run rolls the rows back.
            ctx.probe(|c| {
                let usage = NormUsage::begin(org, march);
                c.norm_version("cash.limit_business", d("2026-03-10"))?;
                c.norm_version("min_wage", d("2010-01-01"))?;
                usage.finish(c)
            })?;
            // The same code again adds no row; a date inside the span changes nothing.
            let again = NormUsage::begin(org, march);
            ctx.norm_version("min_wage", d("2026-03-01"))?;
            again.finish(ctx)
        });
        assert_eq!(used(&t), ["esv_rate", "min_wage"]);
        let span = |a: &str, b: &str| {
            Some(ReadSpan {
                from: d(a),
                to: d(b),
            })
        };
        assert_eq!(
            reads(&t),
            [
                ("esv_rate".to_string(), None),
                ("min_wage".to_string(), span("2015-01-01", "2026-03-10")),
            ]
            .into_iter()
            .collect()
        );
        // A later posting of the month widens the span; the history makes it any date.
        t.write(|ctx| {
            let usage = NormUsage::begin(org, march);
            ctx.norm_version("min_wage", d("2026-03-31"))?;
            usage.finish(ctx)
        });
        assert_eq!(reads(&t)["min_wage"], span("2015-01-01", "2026-03-31"));
        t.write(|ctx| {
            let usage = NormUsage::begin(org, march);
            ctx.norm_versions(Some("min_wage"))?;
            ctx.norm_version("min_wage", d("2026-03-31"))?;
            usage.finish(ctx)
        });
        assert_eq!(reads(&t)["min_wage"], None);
        assert!(
            t.read(|ctx| ctx.used_norms(&org, Period::new(2015, 1).unwrap()))
                .is_empty()
        );
    }
}
