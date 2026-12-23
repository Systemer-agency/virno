//! Remembered verdicts, the derived data of the kind **Memo**: the verdict of a closed month's
//! check is kept, so a click in the interface stays cheap, with a single read path.
//!
//! A verdict is the result of an expensive judgement (the inputs of a closed month, the judgement
//! of a document), kept together with what makes it valid:
//!
//! * **the input classes it read** ([`Input`]): the core writers mark every class of a write in the
//!   seal of their transaction ([`crate::platform::ledger::writer`], `drv_core_change_marks`: «the
//!   largest change counter of the class dated up to the end of the month»). A read that the
//!   judgement could not classify (a read through the connection, which names no organization) is
//!   [`What::OtherOrgs`] and is never taken: correct by construction, only more expensive;
//! * **the stamp** ([`Stamp`]): the counters of the organization and of the global scope that the
//!   judgement saw, and the build of the judging code ([`Build`]).
//!
//! **Validity, from cheap to expensive** ([`check`]): another build → everything changed (a release
//! that changed the code of a judgement leaves no verdict of the old code behind); the counters now
//! equal the stamp → current (one query per click); a floor above the stamp
//! (`ledgerd bases derived clear`, a migration of the inputs) → everything changed; otherwise, a
//! class of the input with a mark newer than the stamp and dated up to the bound → that class
//! changed; none → current, and stamped again with the counters
//! now ([`Validity::Restamp`]), so the next click is the first step again.
//!
//! **Who writes** (enforced by a type, not by agreement): a writer transaction stores a verdict
//! after its seal through [`crate::platform::ledger::writer::SealedCtx::verdict`] (the data are
//! final, and the stamp is that of the seal). A read only *remembers* one ([`remember`]): the
//! dispatcher flushes what a snapshot read remembered through [`store`] after the read (on the
//! server as a write «if free»). Only a snapshot read remembers: the context of a dry run or of a
//! writer transaction has nothing to flush (a verdict computed on a state that is rolled back is
//! never kept, `dry_run_keeps_no_verdict`). Only [`store`] writes the tables (lint `writer-sql`,
//! the files of `writer: Derived`).
//!
//! **The reference computation.** A verdict equals the full computation now:
//! `OBLIK_VERDICT_VERIFY=1` also computes in full every verdict taken from the store and fails on a
//! difference, the rule `engine.verdicts_current` of `integrity.start` compares every stored
//! current verdict with the full computation, and the runner of the accounting scenarios does so
//! after every step.

pub(crate) mod capture;
pub mod document;
pub mod escalation;
pub mod memo;
pub mod store;

use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt;
use std::sync::OnceLock;

use kernel::Id;
use rusqlite::{Connection, OptionalExtension};

use crate::error::Result;
use crate::platform::ledger::writer::Seq;
use crate::platform::ledger::writer::changes::{FLOOR, InputClass, START_PERIOD};

pub use store::{flush_remembered, take_remembered};

/// A kind of mark classes, for a read that names no single class (`Card:*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Movements,
    Info,
    Card,
    Document,
    Module,
}

impl Kind {
    const fn prefix(self) -> &'static str {
        match self {
            Kind::Movements => "Movements",
            Kind::Info => "Info",
            Kind::Card => "Card",
            Kind::Document => "Document",
            Kind::Module => "Module",
        }
    }

    fn of_prefix(p: &str) -> Option<Kind> {
        [
            Kind::Movements,
            Kind::Info,
            Kind::Card,
            Kind::Document,
            Kind::Module,
        ]
        .into_iter()
        .find(|k| k.prefix() == p)
    }
}

/// What a judgement read: one mark class, every class of a kind, or any change.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum What {
    /// One class ([`InputClass`]).
    Class(InputClass),
    /// Every class of a kind (`Movements:*` is the ledger part of a closed month).
    Every(Kind),
    /// Any change of the organization or of the global scope: a method of the posting reads that is
    /// not classified (`capture::of_method`; the test `every_method_of_the_reads_is_classified`
    /// allows none), or a class this build does not know.
    AnyOfOrg,
    /// The rows of another organization (or of every one), or a read through the connection that
    /// names no organization (`capture::raw`: its SQL may read the rows of any organization). The
    /// stamp knows only the counters of the verdict's organization and of the database, so the
    /// verdict is never taken: it is judged again at every read (correct, only more expensive).
    OtherOrgs,
}

/// An input class that a judgement read, and whether only its changes dated up to the verdict's
/// bound matter (`dated`: the core reads the books of a closed month up to its end) or a change of
/// any date does (a read captured from module code, which may look past the month).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Input {
    pub what: What,
    pub dated: bool,
}

impl Input {
    /// A class whose changes up to the bound matter.
    pub fn dated(what: What) -> Input {
        Input { what, dated: true }
    }

    /// A class whose changes of any date matter.
    pub fn any_date(what: What) -> Input {
        Input { what, dated: false }
    }

    /// The text of the input in the column `inputs`: its class code, `<kind>:*`, `*` or, for the
    /// other organizations, a tilde; `@any` follows an input of any date.
    pub fn code(&self) -> String {
        let what = match &self.what {
            What::Class(c) => c.code(),
            What::Every(k) => format!("{}:*", k.prefix()),
            What::AnyOfOrg => "*".into(),
            What::OtherOrgs => "~".into(),
        };
        if self.dated {
            what
        } else {
            format!("{what}@any")
        }
    }

    /// Parses an input from its [`Input::code`].
    pub fn parse(code: &str) -> Option<Input> {
        let (what, dated) = match code.strip_suffix("@any") {
            Some(w) => (w, false),
            None => (code, true),
        };
        let what = if what == "*" {
            What::AnyOfOrg
        } else if what == "~" {
            What::OtherOrgs
        } else if let Some(kind) = what.strip_suffix(":*").and_then(Kind::of_prefix) {
            What::Every(kind)
        } else {
            What::Class(InputClass::parse(what)?)
        };
        Some(Input { what, dated })
    }

    /// The `GLOB` pattern of the mark classes it stands for.
    fn glob(&self) -> String {
        match &self.what {
            What::Class(c) => glob_escape(&c.code()),
            What::Every(k) => format!("{}:*", k.prefix()),
            What::AnyOfOrg | What::OtherOrgs => "*".into(),
        }
    }

    /// Whether the books are read again when it changed.
    pub fn is_ledger(&self) -> bool {
        matches!(
            self.what,
            What::Class(InputClass::Entries | InputClass::Movements(_))
                | What::Every(Kind::Movements)
                | What::AnyOfOrg
                | What::OtherOrgs
        )
    }
}

impl fmt::Display for Input {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.code())
    }
}

/// Turns a class code into a `GLOB` pattern that matches only that code.
fn glob_escape(code: &str) -> String {
    let mut out = String::with_capacity(code.len());
    for ch in code.chars() {
        match ch {
            '*' | '?' | '[' => {
                out.push('[');
                out.push(ch);
                out.push(']');
            }
            c => out.push(c),
        }
    }
    out
}

/// A verdict's set of inputs in its stored form (`["Entries","Info:exchange_rates"]`).
pub fn inputs_json(inputs: &BTreeSet<Input>) -> String {
    serde_json::Value::Array(
        inputs
            .iter()
            .map(|i| serde_json::Value::String(i.code()))
            .collect(),
    )
    .to_string()
}

/// The inputs of their stored text; an unknown code reads as any change of any date (a class
/// renamed by a release: the verdict is judged again rather than taken).
pub fn inputs_of(text: &str) -> Result<BTreeSet<Input>> {
    let codes: Vec<String> = serde_json::from_str(text)?;
    Ok(codes
        .iter()
        // saturate: a class this build does not know (a stored verdict of another build) counts as
        // «any change of the organization»: the verdict is judged again, never taken wrongly
        .map(|c| Input::parse(c).unwrap_or(Input::any_date(What::AnyOfOrg)))
        .collect())
}

/// The build of the code that computed a verdict: the first 64 bits of the build revision
/// ([`crate::app::App::revision`], which names the server build, `server_build`, the commit of the
/// program, together with the migrations, the seeders, the versions of the derived declarations and
/// the schema). A verdict results from the code of a judgement (`DocumentType::judge`, the inputs
/// of a closed month), not only from its data, so one from another build is never taken (after
/// every update of the program the derived data are rebuilt; the stamp keeps this true even for a
/// verdict that another process of another build stored in the same database).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Build(u64);

impl Build {
    /// The build of `app`.
    pub fn of(app: &crate::app::App) -> Build {
        Build(app.revision_key())
    }

    /// The value for the `build` column of the verdict tables.
    pub fn stored(self) -> i64 {
        self.0.cast_signed()
    }

    /// The build from a value of the `build` column.
    pub fn from_stored(v: i64) -> Build {
        Build(v.cast_unsigned())
    }
}

/// What a verdict was computed at: the counters of its organization and of the global scope, and
/// the build of the code that computed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    pub org: Seq,
    pub global: Seq,
    pub build: Build,
}

impl Stamp {
    /// The current counters of `org` and of the global scope, as the connection sees them (inside a
    /// writer transaction, before or after its seal; in a snapshot, the snapshot's), and the build
    /// of `app`.
    pub fn now(app: &crate::app::App, conn: &Connection, org: &Id) -> Result<Stamp> {
        Ok(Stamp {
            org: counter(conn, &org.to_string())?,
            global: counter(conn, "")?,
            build: Build::of(app),
        })
    }
}

/// The counter of a scope (`''` is the global one); a scope never changed is at zero.
fn counter(conn: &Connection, scope: &str) -> Result<Seq> {
    if !store::seq_exists(conn)? {
        return Ok(Seq::ZERO);
    }
    let v: Option<i64> = conn
        .prepare_cached("SELECT seq FROM sys_core_change_seq WHERE org_id = ?1")?
        .query_row([scope], |r| r.get(0))
        .optional()?;
    // saturate: a scope has no row if no seal raised its counter (Seq::ZERO)
    Ok(Seq::from_stored(v.unwrap_or(0)))
}

/// The floor of a scope: the counter at the last clearing of the derived data (`@floor`).
fn floor(conn: &Connection, scope: &str) -> Result<Seq> {
    let v: Option<i64> = conn
        .prepare_cached(
            "SELECT seq FROM drv_core_change_marks WHERE org_id = ?1 AND class = ?2 AND period = ?3",
        )?
        .query_row(rusqlite::params![scope, FLOOR, START_PERIOD], |r| r.get(0))
        .optional()?;
    // saturate: a scope has no row if no seal raised its counter (Seq::ZERO)
    Ok(Seq::from_stored(v.unwrap_or(0)))
}

/// How far in time a judgement reads: up to a month (`YYYY-MM`, the inputs of a closed month) or
/// every date (a document: a sick leave dated in July changes the payroll of June).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound<'a> {
    UpTo(&'a str),
    Any,
}

impl Bound<'_> {
    fn period(&self) -> &str {
        match self {
            Bound::UpTo(p) => p,
            Bound::Any => "9999-99",
        }
    }
}

/// What [`check`] found about a stored verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Validity {
    /// The counters did not move: the verdict is current.
    Current,
    /// The counters moved, but no input of the verdict changed up to its bound: it is current and
    /// worth keeping with the new counters.
    Restamp(Stamp),
    /// These inputs changed (every input if below the floor).
    Changed(BTreeSet<Input>),
}

/// Whether one of `marks` (changes noted after a verdict of `org` was computed and sealed before it
/// was stamped) is of a class the verdict read (`inputs`) and, for a dated input, is dated up to
/// the month `bound` (`YYYY-MM`). Such a verdict would be stamped past a change it did not see, so
/// it is not kept (it is judged when read).
pub fn touched_by(
    inputs: &BTreeSet<Input>,
    org: &Id,
    bound: &str,
    marks: &[crate::platform::ledger::writer::Mark],
) -> bool {
    use crate::platform::ledger::writer::Scope;
    marks.iter().any(|m| {
        let ours = match m.scope {
            Scope::Global => true,
            Scope::Org(o) => o == *org,
        };
        ours && inputs.iter().any(|i| {
            let class = match &i.what {
                What::Class(c) => *c == m.class,
                What::Every(k) => m.class.code().starts_with(&format!("{}:", k.prefix())),
                What::AnyOfOrg | What::OtherOrgs => true,
            };
            class && (!i.dated || m.from.period().as_str() <= bound)
        })
    })
}

/// Whether a verdict of `org` with the stamp `stamp` that read `inputs` up to `bound` is still
/// valid for the build of `app` (module docs). The marks are read only if the counters moved.
pub fn check(
    app: &crate::app::App,
    conn: &Connection,
    org: &Id,
    stamp: Stamp,
    inputs: &BTreeSet<Input>,
    bound: Bound<'_>,
) -> Result<Validity> {
    check_at(conn, org, stamp, inputs, bound, Stamp::now(app, conn, org)?)
}

/// [`check`] with the current counters `now` of `org` already read ([`Stamp::now`], with the build
/// of this process): a read that checks the verdicts of many months of one organization reads them
/// once.
pub fn check_at(
    conn: &Connection,
    org: &Id,
    stamp: Stamp,
    inputs: &BTreeSet<Input>,
    bound: Bound<'_>,
    now: Stamp,
) -> Result<Validity> {
    let org_key = org.to_string();
    // Inside a transaction with changes not yet sealed, the counters and marks show the state
    // before those changes: a kept verdict is taken there only if none of them touches a class it
    // read (the step «Перевірка зарплати» of a closing reads the verdicts of the documents paid by
    // the average after the earlier steps wrote their entries); if the changes are not known for
    // sure, nothing kept is taken.
    if crate::platform::ledger::writer::changes::changes_unsealed(conn) {
        match crate::platform::ledger::writer::changes::unsealed_marks(conn) {
            Some(marks) if !touched_by(inputs, org, bound.period(), &marks) => {}
            _ => return Ok(Validity::Changed(inputs.clone())),
        }
    }
    // Computed by the code of another build (a release that changed a judgement): never taken.
    if stamp.build != now.build {
        return Ok(Validity::Changed(inputs.clone()));
    }
    // Another organization's rows: its counter is not in the stamp.
    if inputs.iter().any(|i| i.what == What::OtherOrgs) {
        return Ok(Validity::Changed(inputs.clone()));
    }
    if now == stamp {
        return Ok(Validity::Current);
    }
    if stamp.org < floor(conn, &org_key)? || stamp.global < floor(conn, "")? {
        return Ok(Validity::Changed(inputs.clone()));
    }
    let mut changed = BTreeSet::new();
    let mut newest = conn.prepare_cached(
        "SELECT max(seq) FROM drv_core_change_marks
          WHERE org_id = ?1 AND class GLOB ?2 AND class <> '@floor' AND period <= ?3",
    )?;
    for input in inputs {
        let glob = input.glob();
        let period = if input.dated {
            bound.period()
        } else {
            Bound::Any.period()
        };
        let org_max: Option<i64> =
            newest.query_row(rusqlite::params![org_key, glob, period], |r| r.get(0))?;
        let global_max: Option<i64> =
            newest.query_row(rusqlite::params!["", glob, period], |r| r.get(0))?;
        if org_max.is_some_and(|s| s > stamp.org.get())
            || global_max.is_some_and(|s| s > stamp.global.get())
        {
            changed.insert(input.clone());
        }
    }
    Ok(if changed.is_empty() {
        Validity::Restamp(now)
    } else {
        Validity::Changed(changed)
    })
}

/// The rows of the kept-verdict tables ([`kept`]), put back by [`restore_kept`].
#[cfg(any(test, feature = "test-stubs"))]
pub struct Kept(Vec<(&'static str, Vec<Vec<rusqlite::types::Value>>)>);

/// The kept verdicts of the database as they are (the runner reads «the first click» after a step
/// and puts the verdicts back, so the next step of the case measures its own first click).
#[cfg(any(test, feature = "test-stubs"))]
pub fn kept(conn: &rusqlite::Connection) -> Result<Kept> {
    use crate::platform::storage::tables;
    let mut out = Vec::new();
    for t in [
        tables::CLOSING_VERDICTS,
        tables::DOCUMENT_VERDICTS,
        tables::READ_MEMOS,
    ] {
        if !::store::table_exists(conn, t)? {
            continue;
        }
        let mut stmt = conn.prepare(&format!(
            "SELECT * FROM {}",
            crate::platform::sql::table(t.name())
        ))?;
        let n = stmt.column_count();
        let rows = stmt
            .query_map([], |r| {
                (0..n)
                    .map(|i| r.get::<_, rusqlite::types::Value>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        out.push((t.name(), rows));
    }
    Ok(Kept(out))
}

/// Puts back the kept verdicts of [`kept`].
#[cfg(any(test, feature = "test-stubs"))]
pub fn restore_kept(conn: &rusqlite::Connection, kept: &Kept) -> Result<()> {
    for (table, rows) in &kept.0 {
        crate::platform::write_guard::platform_write(|| -> rusqlite::Result<()> {
            conn.execute(
                &format!("DELETE FROM {}", crate::platform::sql::table(table)),
                [],
            )?;
            for row in rows {
                let marks = vec!["?"; row.len()].join(", ");
                conn.execute(
                    &format!(
                        "INSERT INTO {} VALUES ({marks})",
                        crate::platform::sql::table(table)
                    ),
                    rusqlite::params_from_iter(row.iter()),
                )?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// Whether every verdict taken from the store is computed in full too and compared: the process was
/// started with `OBLIK_VERDICT_VERIFY=1`, or this thread runs inside [`verified`] (the runner of
/// the accounting scenarios runs every scenario so).
pub fn verify() -> bool {
    static VERIFY: OnceLock<bool> = OnceLock::new();
    *VERIFY.get_or_init(|| std::env::var("OBLIK_VERDICT_VERIFY").is_ok_and(|v| v == "1"))
        || VERIFIED.with(Cell::get)
}

/// Runs `f` with every verdict taken from the store on this thread also computed in full and
/// compared ([`verify`]). The runner of the accounting scenarios runs every scenario this way and
/// checks that a kept verdict equals the judgement now: an input class that a new judgement forgot
/// to note fails a scenario instead of reaching a user. It costs only where a kept verdict is
/// taken.
#[cfg(any(test, feature = "test-stubs"))]
pub fn verified<R>(f: impl FnOnce() -> R) -> R {
    let before = VERIFIED.with(|v| v.replace(true));
    #[repr(transparent)]
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            VERIFIED.with(|v| v.set(self.0));
        }
    }
    let _restore = Restore(before);
    f()
}

/// The judgement counters of this thread, which the tests of «read again — nothing is computed»
/// read. Computations of the verification mode are not counted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Ledger readings made for the inputs of closed months (one per reading, of any months).
    pub closing_ledger_reads: u64,
    /// Closed months whose non-ledger inputs were computed again.
    pub closing_section_recomputes: u64,
    /// Judgements of documents computed.
    pub document_judgements: u64,
    /// Verdicts taken from the store without a computation.
    pub verdict_hits: u64,
    /// Remembered reads computed ([`memo`]).
    pub memo_computes: u64,
    /// Remembered reads taken from the store without a computation.
    pub memo_hits: u64,
    /// Remembered reads computed that read the rows of another organization or a read nobody
    /// classified: never taken, so not kept ([`memo`]).
    pub memo_unkept: u64,
}

thread_local! {
    static STATS: Cell<Stats> = const { Cell::new(Stats {
        closing_ledger_reads: 0,
        closing_section_recomputes: 0,
        document_judgements: 0,
        verdict_hits: 0,
        memo_computes: 0,
        memo_hits: 0,
        memo_unkept: 0,
    }) };
    /// Set inside a computation of the verification mode: nothing is counted.
    static VERIFYING: Cell<bool> = const { Cell::new(false) };
    /// The verification mode is on for this thread ([`verified`]).
    static VERIFIED: Cell<bool> = const { Cell::new(false) };
}

/// The counters of this thread since [`reset_stats`].
pub fn stats() -> Stats {
    STATS.with(Cell::get)
}

/// Sets the counters of this thread to zero.
pub fn reset_stats() {
    STATS.with(|s| s.set(Stats::default()));
}

pub(crate) fn count(f: impl FnOnce(&mut Stats)) {
    if VERIFYING.with(Cell::get) {
        return;
    }
    STATS.with(|s| {
        let mut v = s.get();
        f(&mut v);
        s.set(v);
    });
}

/// Runs `f` (a computation of the verification mode) without counting it.
pub(crate) fn verifying<R>(f: impl FnOnce() -> R) -> R {
    let before = VERIFYING.with(|v| v.replace(true));
    let out = f();
    VERIFYING.with(|v| v.set(before));
    out
}

pub use store::Remembered;

/// Remembers a verdict computed by a read (`ctx`): kept by the dispatcher after the read when the
/// read is of a snapshot ([`store`]); dropped otherwise.
pub(crate) fn remember(conn: &Connection, verdict: Remembered) {
    store::remember(conn, verdict);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_reads_back_from_its_code() {
        for i in [
            Input::dated(What::Class(InputClass::Entries)),
            Input::any_date(What::Class(InputClass::Card("vehicles".into()))),
            Input::dated(What::Every(Kind::Movements)),
            Input::any_date(What::Every(Kind::Card)),
            Input::dated(What::AnyOfOrg),
            Input::any_date(What::AnyOfOrg),
            Input::any_date(What::OtherOrgs),
        ] {
            assert_eq!(Input::parse(&i.code()), Some(i.clone()), "{i}");
        }
        let set: BTreeSet<Input> = [
            Input::dated(What::Every(Kind::Movements)),
            Input::any_date(What::Class(InputClass::Norms)),
        ]
        .into();
        assert_eq!(inputs_of(&inputs_json(&set)).expect("parse"), set);
        assert_eq!(
            inputs_of(r#"["Renamed:x"]"#).expect("parse"),
            [Input::any_date(What::AnyOfOrg)].into()
        );
    }

    #[test]
    fn a_class_pattern_matches_only_itself() {
        assert_eq!(glob_escape("Card:a*b"), "Card:a[*]b");
    }
}
