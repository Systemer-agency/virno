//! Re-closes, after a program upgrade, the closed months whose only change is a value of a built-in
//! norm, so that upgrading existing databases goes unnoticed.
//!
//! A release may correct a past value of a built-in norm that a closed month read (the consumer
//! price index of 2022–2026, read by payroll indexation). The norm stamp then marks that month and
//! every later closed month «потребує перезакриття», and the next month cannot be closed until they
//! are closed again. The accountant would reopen the first such month and close the months again
//! one by one. The chain here does the same, one month per call (`closing.afterUpdate.step`,
//! [`step`]), so a call holds the database for only one reopening or one closing:
//!
//! 1. **The plan** ([`plan`]): the first closed month in which a norm it used changed its value on
//!    a date the month read it on ([`super::months_with_changed_norms`]: a few rows per month), and
//!    the closed months from it on. Automatically (the server after an upgrade,
//!    `ledgerd bases reclose-after-update`), only months changed by the built-in norms alone are
//!    closed again. A month is the accountant's if its other inputs changed since it was closed
//!    (the accountant posted, changed or deleted a document of it), or if a changed norm has an
//!    accountant's version from that month or earlier (`pri_core_norm_versions.origin = 'USER'`,
//!    withdrawn ones too, since the change may be the accountant's). The months before it are
//!    closed again, and it and the later months are left to the accountant with the reason
//!    ([`Plan::Partial`]). If such a month is first in the chain, or a month before the chain
//!    itself needs a re-closing, the chain is left alone and nothing is reopened ([`Plan::Left`]).
//!    [`Scope::Any`] (seeding a demo database, «Дозаповнити демо-дані», which the accountant asked
//!    for) closes the chain again regardless of what changed.
//!
//!    **Nothing is opened before the closing of the whole chain has passed** ([`rehearse`]): the
//!    chain is reopened and closed in one transaction that is always rolled back. A month may no
//!    longer close for a reason that is not an input of it (an employee's card changed after the
//!    closing, and the payroll of the month no longer agrees with it); then every month stays
//!    closed as it was, and the reason, with the step and the document, stays on the months
//!    ([`super::trial::refused`]) and goes to the server journal ([`Did::Left`]).
//! 2. **The reopening**, one month per call, from the last month of the chain back to its first
//!    (`closing.month.reopen` with [`REASON`], recorded in the closing journal and the journal of
//!    changes; a month of a year with filed statements gets the reason it needs). A call unposts
//!    one closing document, not the 19 of a full database at once. The chain is written into the
//!    database (`sys_core_base_meta`, [`key`]): the months and whether each was closed with the
//!    lock date.
//! 3. **The closings**, one month per call, in order (`closing.month.close` with the lock the month
//!    had). A month the accountant closed meanwhile counts as done; a month of the chain reopened
//!    meanwhile stops the chain (the accountant is working on it); a closing that fails after all
//!    (the data changed while the chain ran) ends the chain with its reason, and the months after
//!    it stay open, as after a failed closing from the screen: they say that the program opened
//!    them ([`opened_again`]). A partial chain stops before the month it leaves: the months from it on stay open
//!    (reopening a month reopens every later one, so they cannot stay closed), and the chain stays
//!    in the database as left ([`left`]). The next automatic step says the reason again (the server
//!    after each start, the list of databases on the login screen), `closing.month.list` names it
//!    on those months, a month the accountant closes counts as done, and [`Scope::Any`] (demo
//!    seeding) closes the rest.
//!
//! Nothing is recalculated: the documents keep their postings, and a closing gives the entries it
//! gave unless a closing step itself reads the changed norm.
//!
//! **A corrected closing step** begins a chain the same way. In earlier releases, the step
//! «Списання рахунків класу 8» through 899 wrote off the expenses of the previous month again and
//! reversed them ([`months_with_class8_regross`]): the balances were right, but the turnovers of
//! the month were inflated. The first closed month whose closing has such a pair starts the chain
//! (together with the first month of a changed norm, the earlier of the two), and its reopening
//! records [`REASON_CLASS8`]. A marker in the database ([`class8_key`]), written at the first check
//! of the organization whatever it found, makes the check run once: a month closed by the corrected
//! step has no such pair except for a rare legal one (a credit of 80–84 larger than the month's
//! debits), and the marker keeps such a month from being reopened at a later start.
//!
//! **The closing of the sales deductions 704** works the same way. In earlier releases, the step
//! «Закриття доходів і витрат» wrote 704 off to a revenue sub-account (Дт 70x Кт 704, to 701 when
//! the item had no revenue in the month); the corrected step writes it off to 79 (Дт 791 Кт 704,
//! Інструкція № 291, субрахунок 704). The first closed month with such an entry
//! ([`super::steps::months_with_deductions_closed_to_revenue`]) starts the chain (the earliest of
//! the corrections and the changed norms), its reopening records [`REASON_SALES_DEDUCTIONS`], and
//! its own marker ([`sales_deductions_key`]) makes the check once per organization.
//!
//! The chain is stored in the database, so a server stopped midway continues it after restarting,
//! and demo seeding and the server continue the same chain. A chain that ended on a month whose
//! closing failed does not begin again at the next start: the markers of the corrections are
//! written when the chain begins, and the months it reopened are the accountant's.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;

use kernel::{Id, Period};
use serde::{Deserialize, Serialize};

use super::fingerprint::Staleness;
use super::orchestrator::{
    ClosingState, PeriodRow, ReopenReport, close_month, failure_cause, load_rows, reopen_month,
    staleness_of,
};
use super::usecases::MonthClosed;
use crate::accounting::format::period_title;
use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::ledger::norms::Origin;
use crate::platform::sql::{self, Sql};
use crate::platform::writers::Rank;

/// The reason of the reopening the chain records (`closing.month.reopen {reason}`).
pub const REASON: &str = "Оновлення програми змінило значення вбудованих норм, які брали розрахунки закритих місяців: програма перезакриває ці місяці";

/// The reopening reason for a chain begun by the corrected write-off of class 8
/// ([`months_with_class8_regross`]).
pub const REASON_CLASS8: &str = "Оновлення програми виправило крок «Списання рахунків класу 8»: він повторно списував суми попереднього місяця й повертав їх зворотними проводками через 899, тож обороти рахунків класів 8 і 9 за місяць були завищені. Програма перезакриває ці місяці";

/// The reopening reason for a chain begun by the corrected closing of the sales deductions 704
/// ([`super::steps::months_with_deductions_closed_to_revenue`]).
pub const REASON_SALES_DEDUCTIONS: &str = "Оновлення програми виправило крок «Закриття доходів і витрат»: вирахування з доходу (субрахунок 704) закривалися на субрахунок доходу (701–703), а не на рахунок 79, як вимагає Інструкція № 291 (субрахунок 704). Програма перезакриває ці місяці";

/// The reopening reason for a chain begun by a trial re-closing ([`super::trial`]) whose closing
/// differed only by the versions of the closing steps; the step labels follow.
pub const REASON_STEPS: &str = "Оновлення програми змінило розрахунок кроків закриття, і результат закритих місяців інший. Програма перезакриває ці місяці. Кроки";

/// The prefix of the `sys_core_base_meta` key that marks an organization whose months were checked
/// for the closing of 704 of an older release ([`sales_deductions_key`]).
pub const SALES_DEDUCTIONS_PREFIX: &str = "closing.fix.sales_deductions_704.";

/// The `sys_core_base_meta` key of the marker of `org`: its closed months were checked for an older
/// release's closing of the sales deductions 704, and the chain that closes them again was begun.
pub fn sales_deductions_key(org: &Id) -> String {
    format!("{SALES_DEDUCTIONS_PREFIX}{org}")
}

/// The prefix of the `sys_core_base_meta` key that marks an organization whose months were checked
/// for the write-off of class 8 of an older release ([`class8_key`]).
pub const CLASS8_PREFIX: &str = "closing.fix.class8_899.";

/// The `sys_core_base_meta` key of the marker of `org`: its closed months were checked for an older
/// release's write-off of class 8, and the chain that closes them again was begun.
pub fn class8_key(org: &Id) -> String {
    format!("{CLASS8_PREFIX}{org}")
}

/// The prefix of the `sys_core_base_meta` key that stores an organization's chain ([`key`]).
pub const KEY_PREFIX: &str = "closing.after_update.";

/// The `sys_core_base_meta` key of the chain of `org`.
pub fn key(org: &Id) -> String {
    format!("{KEY_PREFIX}{org}")
}

/// Which stale months a chain closes again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Only months changed by the built-in norms alone (the server, the console).
    Builtin,
    /// Every closed month from the first one whose norm changed (the demo seeding).
    Any,
}

/// A month of a chain: the period and whether it was closed with the lock date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainMonth {
    pub period: Period,
    pub lock: bool,
}

/// The month a partial chain leaves to the accountant, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftMonth {
    pub period: Period,
    pub reason: String,
}

/// An organization's chain, stored in the database while it runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Chain {
    months: Vec<ChainMonth>,
    /// How many months of the chain are reopened, from its last one back.
    #[serde(default)]
    reopened: usize,
    /// How many months of the chain are closed again.
    done: usize,
    /// For a partial chain ([`Plan::Partial`]), how many of its months the program closes again
    /// (the rest, from [`Chain::left`] on, is the accountant's); `None` means all of them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    until: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    left: Option<LeftMonth>,
    /// The chain was begun by the corrected write-off of class 8 ([`REASON_CLASS8`]); `norms` means
    /// a changed built-in norm began it as well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    class8: bool,
    /// The chain was begun by the corrected closing of the sales deductions 704
    /// ([`REASON_SALES_DEDUCTIONS`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    sales_deductions: bool,
    #[serde(default = "yes", skip_serializing_if = "Clone::clone")]
    norms: bool,
    /// For a chain begun by a trial re-closing whose closing differed only by the versions of the
    /// steps ([`REASON_STEPS`]): the labels of the steps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    steps: Vec<String>,
}

fn yes() -> bool {
    true
}

impl Chain {
    /// The reopening reason of its months ([`REASON`], [`REASON_CLASS8`],
    /// [`REASON_SALES_DEDUCTIONS`]): one for each thing that began it.
    fn reason(&self) -> String {
        let fixes = [
            (self.class8, REASON_CLASS8),
            (self.sales_deductions, REASON_SALES_DEDUCTIONS),
        ];
        let mut parts: Vec<String> = Vec::new();
        if self.norms || !(fixes.iter().any(|(on, _)| *on) || !self.steps.is_empty()) {
            parts.push(REASON.to_string());
        }
        parts.extend(
            fixes
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, r)| (*r).to_string()),
        );
        if !self.steps.is_empty() {
            let labels: Vec<String> = self.steps.iter().map(|l| format!("«{l}»")).collect();
            parts.push(format!("{REASON_STEPS}: {}", labels.join(", ")));
        }
        parts.join(". ")
    }

    /// How many months of the chain `scope` closes again.
    fn until(&self, scope: Scope) -> usize {
        match (scope, self.until) {
            (Scope::Builtin, Some(n)) => n.min(self.months.len()),
            _ => self.months.len(),
        }
    }
}

/// What [`plan`] found for an organization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// No norm has changed any closed month: there is nothing to close again.
    Current,
    /// The months to close again, from the first stale one (reopened from the last one back).
    Reclose(Vec<ChainMonth>),
    /// The months of the chain are reopened, the first `until` of them closed again; the month
    /// `left.period` (the `until`-th) and the later ones are left open to the accountant.
    Partial {
        months: Vec<ChainMonth>,
        until: usize,
        left: LeftMonth,
    },
    /// Stale months left as they are: the first month that stops the chain and why.
    Left { period: Period, reason: String },
}

/// The norms that have a version of the accountant (any, withdrawn too): the code and the earliest
/// «діє з» of its versions.
pub(super) fn user_norms(ctx: &ReadCtx<'_>) -> Result<BTreeMap<String, NaiveDate>> {
    let mut out: BTreeMap<String, NaiveDate> = BTreeMap::new();
    for v in ctx.norm_layer(Origin::User)? {
        out.entry(v.code)
            .and_modify(|d| *d = (*d).min(v.valid_from))
            .or_insert(v.valid_from);
    }
    Ok(out)
}

/// The changed norm of month `period` whose change may be the accountant's: the norm has an
/// accountant's version from the month's last day or earlier (a version from a later month does not
/// affect this month: the months before it are the program's).
pub(super) fn user_change<'a>(
    stale: &'a Staleness,
    user: &BTreeMap<String, NaiveDate>,
    period: Period,
) -> Option<&'a crate::platform::ledger::norm_usage::NormChange> {
    stale.norms.iter().find(|c| {
        user.get(&c.code)
            .is_some_and(|from| *from <= period.last_day())
    })
}

/// The closed months of `org` with their lock flag, in order.
fn closed_with_lock(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<ChainMonth>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT period, locked FROM pri_core_closing_periods
          WHERE org_id = ?1 AND state = ?2 ORDER BY period",
    )?;
    let rows = stmt.query_map(rusqlite::params![org, ClosingState::Closed.sql()], |r| {
        Ok(ChainMonth {
            period: r.get(0)?,
            lock: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The label of norm `code` for the user.
fn norm_label(ctx: &ReadCtx<'_>, code: &str) -> String {
    match ctx.app().norm_def(code) {
        Some(def) => def.label.to_string(),
        None => code.to_string(),
    }
}

/// Why a stale month stops an automatic chain (`None` if only built-in norms changed it): what
/// changed, without what to do about it.
fn stops(
    ctx: &ReadCtx<'_>,
    stale: &Staleness,
    user: &BTreeMap<String, NaiveDate>,
    period: Period,
) -> Option<String> {
    let month = period.label_ua();
    if stale.inputs {
        return Some(format!(
            "дані за {month} змінено після закриття (документи, курси, облікова політика)"
        ));
    }
    user_change(stale, user, period).map(|c| {
        let label = norm_label(ctx, &c.code);
        format!("норма «{label}», яку брали розрахунки за {month}, має власні версії бухгалтера")
    })
}

/// The reason for a chain left untouched: nothing is reopened, and the stale months stay closed.
fn left_whole(why: &str) -> String {
    format!("{why}: перезакрийте місяці в «Закритті періоду»")
}

/// The reason of a partial chain: the months before `period` are closed again, `period` and the
/// later ones are left open to the accountant.
fn left_partial(why: &str, period: Period) -> String {
    let month = period.label_ua();
    let before = period.prev().label_ua();
    format!(
        "{why}. Програма перезакрила місяці по {before} включно, а {month} і пізніші лишила відкритими: перевірте їх і закрийте в «Закритті періоду»"
    )
}

/// The chain of `org` ([`Scope`]), as point 1 of the module documentation describes.
pub fn plan(ctx: &ReadCtx<'_>, org: &Id, scope: Scope) -> Result<Plan> {
    let stale = super::months_with_changed_norms(ctx, org)?;
    let class8 = class8_pending(ctx, org)?;
    let deductions = sales_deductions_pending(ctx, org)?;
    let Some(first) = stale
        .iter()
        .chain(&class8)
        .chain(&deductions)
        .min()
        .copied()
    else {
        return Ok(Plan::Current);
    };
    plan_from(ctx, org, scope, first)
}

/// The chain of `org` from its first month `first` ([`plan`]; the trial re-closing that found the
/// closing of `first` changed by the program alone, [`super::trial`]).
fn plan_from(ctx: &ReadCtx<'_>, org: &Id, scope: Scope, first: Period) -> Result<Plan> {
    let months: Vec<ChainMonth> = closed_with_lock(ctx, org)?
        .into_iter()
        .filter(|m| m.period >= first)
        .collect();
    if scope == Scope::Any {
        return Ok(Plan::Reclose(months));
    }
    let user = user_norms(ctx)?;
    let rows = load_rows(ctx, org)?;
    // The month before the chain must stay current: the closing of the first month checks it.
    let prev = first.prev();
    for row in rows
        .iter()
        .filter(|r| r.state == ClosingState::Closed && (r.period == prev || r.period >= first))
    {
        let stale = staleness_of(ctx, org, row)?;
        if row.period == prev {
            if !stale.is_current() {
                return Ok(Plan::Left {
                    period: prev,
                    reason: format!(
                        "{} теж потребує перезакриття, і не лише через вбудовані норми: перезакрийте місяці в «Закритті періоду»",
                        prev.label_ua()
                    ),
                });
            }
            continue;
        }
        if let Some(why) = stops(ctx, &stale, &user, row.period) {
            // The months before it changed by the built-in norms alone: closed again.
            let until = months.iter().take_while(|m| m.period < row.period).count();
            if until == 0 {
                return Ok(Plan::Left {
                    period: row.period,
                    reason: left_whole(&why),
                });
            }
            return Ok(Plan::Partial {
                months,
                until,
                left: LeftMonth {
                    period: row.period,
                    reason: left_partial(&why, row.period),
                },
            });
        }
    }
    Ok(Plan::Reclose(months))
}

/// The closed months of `org` (in order) whose step «Списання рахунків класу 8» wrote off a balance
/// of 80–84 through 899 and reversed part of it on the same account and subconto («Дт 899 Кт 811»
/// and «Дт 811 Кт 899» in one closing). This is the write-off of earlier releases, which wrote off
/// the expenses of the previous month again. Reads a few rows of the closing document per month
/// (`led_core_gl_entries__ix_recorder`).
pub fn months_with_class8_regross(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let sql = SQL.get_or_init(|| {
        // The debit of `b` is the credit of `a`: the account and each of its three subconto
        // (`GlEntry::dr_sub`).
        let reversed = Sql::join(
            std::iter::once(Sql::lit("b.dr_account = a.cr_account")).chain(
                (1..=3_usize)
                    .map(|n| crate::sql!("b.dr_sub{} IS a.cr_sub{}", sql::int(n), sql::int(n))),
            ),
            " AND ",
        );
        format!(
            "SELECT DISTINCT p.period FROM pri_core_closing_periods p
               JOIN led_core_gl_entries a ON a.recorder_id = p.doc_id AND a.source = ?2 AND a.dr_account = ?3
               JOIN led_core_gl_entries b ON b.recorder_id = p.doc_id AND b.source = ?2 AND b.cr_account = ?3
                    AND {}
              WHERE p.org_id = ?1 AND p.state = ?4
                AND substr(a.cr_account, 1, 2) IN ('80', '81', '82', '83', '84')
              ORDER BY 1",
            reversed.sql_text()
        )
    });
    let mut stmt = ctx.conn().prepare_cached(sql)?;
    let rows = stmt.query_map(
        rusqlite::params![
            org,
            super::steps::code::CLASS8_WRITEOFF,
            crate::accounting::costs::TRANSIT_ACCOUNT,
            ClosingState::Closed.sql()
        ],
        |r| r.get::<_, Period>(0),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether the marker `key` of a corrected closing step is in the database, that is, the closed
/// months of the organization were checked for an older release's closing ([`class8_key`],
/// [`sales_deductions_key`]).
fn checked(ctx: &ReadCtx<'_>, key: &str) -> Result<bool> {
    use rusqlite::OptionalExtension;
    Ok(ctx
        .conn()
        .prepare_cached("SELECT 1 FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([key], |_| Ok(()))
        .optional()?
        .is_some())
}

/// [`months_with_class8_regross`] for `org`, unless its marker says the months have already been
/// checked.
fn class8_pending(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    if checked(ctx, &class8_key(org))? {
        return Ok(Vec::new());
    }
    months_with_class8_regross(ctx, org)
}

/// [`super::steps::months_with_deductions_closed_to_revenue`] for `org`, unless its marker says the
/// months have already been checked.
fn sales_deductions_pending(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    if checked(ctx, &sales_deductions_key(org))? {
        return Ok(Vec::new());
    }
    super::steps::months_with_deductions_closed_to_revenue(ctx, org)
}

/// Some closed month of `org` waits for a [`step`]: a changed built-in norm or version of a closing
/// step, the write-off of class 8 or the closing of 704 of an older release.
pub fn pending(ctx: &ReadCtx<'_>, org: &Id) -> Result<bool> {
    Ok(super::fingerprint::changed_by_the_program(ctx, org)?
        || !class8_pending(ctx, org)?.is_empty()
        || !sales_deductions_pending(ctx, org)?.is_empty())
}

/// Writes the marker `key` of a corrected closing step ([`checked`]).
fn mark(ctx: &WriteCtx<'_>, key: &str) -> Result<()> {
    crate::platform::base_meta::put(ctx.conn(), key, "1")
}

/// The chain of `org` stored in the database, if one is running.
fn load(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<Chain>> {
    use rusqlite::OptionalExtension;
    let text: Option<String> = ctx
        .conn()
        .prepare_cached("SELECT value FROM sys_core_base_meta WHERE key = ?1")?
        .query_row([key(org)], |r| r.get(0))
        .optional()?;
    Ok(match text {
        Some(t) => Some(serde_json::from_str(&t)?),
        None => None,
    })
}

fn save(ctx: &WriteCtx<'_>, org: &Id, chain: &Chain) -> Result<()> {
    let text = serde_json::to_string(chain)?;
    crate::platform::base_meta::put(ctx.conn(), &key(org), &text)
}

fn remove(ctx: &WriteCtx<'_>, org: &Id) -> Result<()> {
    crate::platform::base_meta::remove(ctx.conn(), &key(org))
}

/// The params of `closing.month.close` of a month of the chain.
#[derive(Serialize)]
struct CloseParams {
    org: Id,
    period: Period,
    lock: bool,
}

/// The params of `closing.month.reopen` of a month of the chain.
#[derive(Serialize)]
struct ReopenParams {
    org: Id,
    period: Period,
    reason: String,
}

/// A chain of `org` runs ([`step`] continues it), or a partial one left its last months.
pub fn running(ctx: &ReadCtx<'_>, org: &Id) -> Result<bool> {
    Ok(load(ctx, org)?.is_some())
}

/// The month that a partial chain of `org` left to the accountant, and why, once the program has
/// closed the months before it ([`Plan::Partial`]): the months from it on stay open until the
/// accountant (or the demo seeding) closes them.
pub fn left(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<LeftMonth>> {
    Ok(load(ctx, org)?.and_then(|c| {
        let until = c.until(Scope::Builtin);
        (c.reopened >= c.months.len() && c.done >= until)
            .then_some(c.left)
            .flatten()
    }))
}

/// Whether any organization of the database has a chain that is running or has left its last months
/// (seeding a demo database is not complete while one does).
pub fn any_running(ctx: &ReadCtx<'_>) -> Result<bool> {
    let n: i64 = ctx.conn().query_row(
        "SELECT count(*) FROM sys_core_base_meta WHERE key LIKE ?1",
        [format!("{KEY_PREFIX}%")],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// The months that a chain opened and that are not closed again, with what their note says.
pub(super) struct OpenedAgain {
    /// The months in order.
    months: Vec<Period>,
    /// The chain is still in the database: the server goes on with it.
    running: bool,
}

/// The open months of `org` that were last reopened by a chain, not by the accountant: the reason
/// of the reopening in the journal of changes says so (also in a database where an earlier release
/// left them open). `rows` are the closing records of the organization.
pub(super) fn opened_again(ctx: &ReadCtx<'_>, org: &Id, rows: &[PeriodRow]) -> Result<OpenedAgain> {
    use rusqlite::OptionalExtension;
    let mut months = Vec::new();
    for row in rows.iter().filter(|r| r.state != ClosingState::Closed) {
        let details: Option<String> = ctx
            .conn()
            .prepare_cached(
                "SELECT details FROM pri_core_audit_entries
                  WHERE entity = ?1 AND entity_id = ?2 AND action = 'REOPEN_MONTH'
                  ORDER BY id DESC LIMIT 1",
            )?
            .query_row(
                rusqlite::params![
                    crate::audit::AuditEntity::Period.code(),
                    format!("{org}:{}", row.period)
                ],
                |r| r.get(0),
            )
            .optional()?;
        let details: Option<serde_json::Value> = details
            .map(|d| serde_json::from_str(&d))
            .transpose()
            .map_err(|e| {
                crate::error::Error::internal(format!(
                    "деталі запису журналу змін про місяць {} не є JSON: {e}",
                    row.period
                ))
            })?;
        let reason = details.as_ref().and_then(|d| d["reason"].as_str());
        if reason.is_some_and(|r| {
            [REASON, REASON_CLASS8, REASON_SALES_DEDUCTIONS, REASON_STEPS]
                .iter()
                .any(|own| r.starts_with(own))
        }) {
            months.push(row.period);
        }
    }
    Ok(OpenedAgain {
        running: !months.is_empty() && running(ctx, org)?,
        months,
    })
}

impl OpenedAgain {
    /// The note of the open month `period`; `None` if no chain opened it.
    pub(super) fn note(&self, period: Period) -> Option<String> {
        let first = self
            .months
            .first()
            .filter(|_| self.months.contains(&period))?;
        Some(if self.running {
            "Місяць відкрила програма після оновлення, щоб закрити його ще раз, і ще не закрила. Якщо за кілька хвилин він не закриється, перезапустіть програму: вона продовжить".to_string()
        } else {
            format!(
                "Місяць відкрила програма після оновлення, щоб закрити його ще раз, і не змогла закрити {}: причина — у кроках закриття того місяця. Виправте її й закрийте відкриті місяці по черзі, починаючи з нього",
                first.label_ua()
            )
        })
    }
}

/// What one [`step`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Did {
    /// Nothing to do: no chain is running and no norm has changed any closed month.
    Nothing,
    /// A month of the chain reopened (the chain reopens its months from the last one back, a
    /// month a step: the reopening of a month unposts its closing document).
    Reopened(Period),
    /// A month of the chain closed again (or found closed by the accountant).
    Closed(Period),
    /// A stale closed month whose trial re-closing produced the same closing, row for row: it is
    /// current again and is not reopened ([`super::trial`]). The next stale month may follow.
    Kept(Period),
    /// The stale months are left: the month that stops the chain and why.
    Left { period: Period, reason: String },
    /// A month of the chain failed to close: the chain has ended, and the months after it stay
    /// open.
    Failed { period: Period, reason: String },
    /// A month the chain had closed again was reopened meanwhile: the chain stopped there.
    Stopped { period: Period, reason: String },
}

/// The outcome of one [`step`] of `org`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub did: Did,
    /// The number of months of the chain that the program closes again (0: no chain; for a partial
    /// chain, the months before the one it leaves).
    pub months: usize,
    /// The number of months of the chain closed again so far.
    pub done: usize,
    /// A partial chain has closed its last month: the next step reports which months it leaves.
    pub left_next: bool,
}

impl Step {
    /// The chain goes on: call [`step`] again.
    pub fn more(&self) -> bool {
        match self.did {
            Did::Reopened(_) | Did::Kept(_) => true,
            Did::Closed(_) => self.done < self.months || self.left_next,
            Did::Nothing | Did::Left { .. } | Did::Failed { .. } | Did::Stopped { .. } => false,
        }
    }

    fn of(did: Did, months: usize, done: usize) -> Step {
        Step {
            did,
            months,
            done,
            left_next: false,
        }
    }
}

/// One step of the chain of `org`: begins it (the plan, the reopening) or closes its next month.
pub fn step(ctx: &mut WriteCtx<'_>, org: &Id, scope: Scope) -> Result<Step> {
    super::orchestrator::ensure_org(ctx, org)?;
    let Some(mut chain) = load(ctx, org)? else {
        return begin(ctx, org, scope);
    };
    let closed: BTreeSet<Period> = super::recorded_closed_months(&ctx.read(), org)?
        .into_iter()
        .collect();
    let months = chain.months.len();
    if chain.reopened < months {
        return reopen_next(ctx, org, chain, &closed);
    }
    let until = chain.until(scope);
    // The chain closed this month again and someone reopened it: the accountant is working on it
    // now.
    if let Some(m) = chain.months[..chain.done.min(months)]
        .iter()
        .find(|m| !closed.contains(&m.period))
    {
        remove(ctx, org)?;
        return Ok(Step::of(
            Did::Stopped {
                period: m.period,
                reason: format!(
                    "{} відкрито, поки програма перезакривала місяці після оновлення: перезакриття зупинено, решту місяців закрийте в «Закритті періоду»",
                    m.period.label_ua()
                ),
            },
            until,
            chain.done,
        ));
    }
    if chain.done >= until {
        return left_step(ctx, org, chain, &closed);
    }
    let Some(next) = chain.months.get(chain.done).copied() else {
        remove(ctx, org)?;
        return Ok(Step::of(Did::Nothing, until, chain.done));
    };
    if !closed.contains(&next.period) {
        let report: MonthClosed = serde_json::from_value(ctx.call_method(
            "closing.month.close",
            serde_json::to_value(CloseParams {
                org: *org,
                period: next.period,
                lock: next.lock,
            })?,
        )?)?;
        if !report.closed {
            remove(ctx, org)?;
            return Ok(Step::of(
                Did::Failed {
                    period: next.period,
                    reason: report
                        .error
                        .unwrap_or_else(|| format!("{} не закрито", next.period.label_ua())),
                },
                until,
                chain.done,
            ));
        }
    }
    chain.done += 1;
    let left_next = chain.done >= until && until < months;
    if chain.done >= until && !left_next {
        remove(ctx, org)?;
    } else {
        save(ctx, org, &chain)?;
    }
    Ok(Step {
        did: Did::Closed(next.period),
        months: until,
        done: chain.done,
        left_next,
    })
}

/// A partial chain whose months before the left one have been closed again ([`Plan::Partial`]): the
/// months from the left one on are the accountant's. Those the accountant has closed since count as
/// done. Once every month is closed, the chain is over; otherwise the step reports again why they
/// are left. The chain stays in the database, so the server also reports it after its next start.
fn left_step(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    mut chain: Chain,
    closed: &BTreeSet<Period>,
) -> Result<Step> {
    let until = chain.until(Scope::Builtin);
    let months = chain.months.len();
    while chain
        .months
        .get(chain.done)
        .is_some_and(|m| closed.contains(&m.period))
    {
        chain.done += 1;
    }
    let left = match chain.left.clone() {
        Some(l) if chain.done < months => l,
        // Every month is closed (or the chain has no left month): nothing remains.
        _ => {
            remove(ctx, org)?;
            return Ok(Step::of(Did::Nothing, until, until));
        }
    };
    save(ctx, org, &chain)?;
    Ok(Step::of(
        Did::Left {
            period: left.period,
            reason: left.reason,
        },
        until,
        until,
    ))
}

/// The first step of a chain: [`plan`], then the reopening of its first month.
fn begin(ctx: &mut WriteCtx<'_>, org: &Id, scope: Scope) -> Result<Step> {
    // The closings of an older release (the write-off of class 8, the closing of 704) are checked
    // once per organization, whatever the check finds. The months it finds are closed again now or
    // left to the accountant, who closes them again. A month closed later by the corrected step is
    // never mistaken for one of them, and a chain that ended on a failed closing does not start
    // again.
    let (class8_mark, deductions_mark) = (class8_key(org), sales_deductions_key(org));
    let class8 = !class8_pending(&ctx.read(), org)?.is_empty();
    let sales_deductions = !sales_deductions_pending(&ctx.read(), org)?.is_empty();
    let norms = !super::months_with_changed_norms(&ctx.read(), org)?.is_empty();
    let plan = plan(ctx, org, scope)?;
    for key in [&class8_mark, &deductions_mark] {
        if !checked(&ctx.read(), key)? {
            mark(ctx, key)?;
        }
    }
    let (months, until, left) = match plan {
        Plan::Current => return trial_step(ctx, org, scope),
        Plan::Left { period, reason } => {
            return Ok(Step::of(Did::Left { period, reason }, 0, 0));
        }
        Plan::Reclose(months) => (months, None, None),
        Plan::Partial {
            months,
            until,
            left,
        } => (months, Some(until), Some(left)),
    };
    if months.is_empty() {
        return Ok(Step::of(Did::Nothing, 0, 0));
    }
    let closed: BTreeSet<Period> = super::recorded_closed_months(&ctx.read(), org)?
        .into_iter()
        .collect();
    let chain = Chain {
        months,
        reopened: 0,
        done: 0,
        until,
        left,
        class8,
        sales_deductions,
        norms: norms || !(class8 || sales_deductions),
        steps: Vec::new(),
    };
    start(ctx, org, scope, chain, &closed)
}

/// Neither the norms nor a corrected step started a chain, so this runs the trial re-closing of the
/// first stale closed month ([`super::trial`]). If its closing comes out the same, the month is
/// current again ([`Did::Kept`]). If it differs by the versions of the steps alone (or with
/// [`Scope::Any`]), a chain starting from it closes the months again. If the accountant's data
/// changed it, nothing happens: the month is the accountant's, and its named causes stay on it.
fn trial_step(ctx: &mut WriteCtx<'_>, org: &Id, scope: Scope) -> Result<Step> {
    let (period, causes, program) = match super::trial::step(ctx, org)? {
        // A waiting writer stops the trial: 1009 `GAVE_WAY` ends this call with nothing kept, and
        // the call is repeated when the database is free (`platform::trial`).
        super::trial::Outcome::Nothing => return Ok(Step::of(Did::Nothing, 0, 0)),
        super::trial::Outcome::Kept(p) => return Ok(Step::of(Did::Kept(p), 0, 0)),
        super::trial::Outcome::Differs {
            period,
            causes,
            program,
        } => (period, causes, program),
    };
    // The accountant's data changed it: the month is the accountant's, as before the trial. The
    // causes stay on the month (`closing.trial.step`, the impact report), and the chain reports
    // nothing (a month left by a chain is reported once).
    if !(program || scope == Scope::Any) {
        return Ok(Step::of(Did::Nothing, 0, 0));
    }
    let (months, until, left) = match plan_from(ctx, org, scope, period)? {
        Plan::Current => return Ok(Step::of(Did::Nothing, 0, 0)),
        Plan::Left { period, reason } => {
            return Ok(Step::of(Did::Left { period, reason }, 0, 0));
        }
        Plan::Reclose(months) => (months, None, None),
        Plan::Partial {
            months,
            until,
            left,
        } => (months, Some(until), Some(left)),
    };
    if months.is_empty() {
        return Ok(Step::of(Did::Nothing, 0, 0));
    }
    let steps = causes
        .all()
        .iter()
        .filter_map(|c| match c {
            super::fingerprint::RecloseCause::StepVersion { label, .. } => Some(label.clone()),
            super::fingerprint::RecloseCause::InputChanged { .. }
            | super::fingerprint::RecloseCause::NormChanged { .. }
            | super::fingerprint::RecloseCause::AnalyticsOnly => None,
        })
        .collect();
    let closed: BTreeSet<Period> = super::recorded_closed_months(&ctx.read(), org)?
        .into_iter()
        .collect();
    let chain = Chain {
        months,
        reopened: 0,
        done: 0,
        until,
        left,
        class8: false,
        sales_deductions: false,
        norms: false,
        steps,
    };
    start(ctx, org, scope, chain, &closed)
}

/// Begins `chain`: the months are reopened only if the closing of the whole chain passes
/// ([`rehearse`]); otherwise they stay closed with the reason. The seeding of a demo database
/// ([`Scope::Any`]) was asked for and runs in steps within its budget, so it is not rehearsed.
fn start(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    scope: Scope,
    chain: Chain,
    closed: &BTreeSet<Period>,
) -> Result<Step> {
    if scope == Scope::Builtin
        && let Some((period, why)) = rehearse(ctx, org, &chain)?
    {
        let left = LeftMonth {
            period,
            reason: format!(
                "Оновлення програми змінило розрахунок закриття, але закрити місяці ще раз зараз не вийде. {}: {why}. Програма нічого не відкривала: місяці лишилися закритими, проводки й суми ті самі. Виправте причину й перезакрийте місяці в «Закритті періоду»",
                period_title(period)
            ),
        };
        super::trial::keep_refusal(ctx, org, &left)?;
        return Ok(Step::of(
            Did::Left {
                period,
                reason: left.reason,
            },
            0,
            0,
        ));
    }
    reopen_next(ctx, org, chain, closed)
}

/// Reopens the months of `chain` and closes them again, all in a probe of this transaction that is
/// rolled back: the first month that does not close and why. It gives way to a waiting writer
/// (1009 `GAVE_WAY`, nothing kept), like the trial of one month ([`super::trial`]).
fn rehearse(ctx: &mut WriteCtx<'_>, org: &Id, chain: &Chain) -> Result<Option<(Period, String)>> {
    let Some(first) = chain.months.first().map(|m| m.period) else {
        return Ok(None);
    };
    let again = chain.months.iter().take(chain.until(Scope::Builtin));
    let conn = ctx.conn();
    crate::platform::trial::run(conn, Rank::Computation, || {
        ctx.probe(|c| {
            if let Err(e) = reopen_month(c, org, first) {
                return Ok(Some((first, refusal(e)?)));
            }
            for m in again {
                let why = match close_month(c, org, m.period, m.lock) {
                    Ok(report) if report.closed => continue,
                    Ok(report) => failure_cause(&report.steps),
                    Err(e) => refusal(e)?,
                };
                return Ok(Some((m.period, why.trim_end_matches('.').to_string())));
            }
            Ok(None)
        })
    })
}

/// The text of an error that refuses a month of the chain. A busy database and a lost transaction
/// are no verdict on the month: they end the call.
fn refusal(e: Error) -> Result<String> {
    if e.is_fatal() || matches!(e, Error::Busy { .. }) {
        return Err(e);
    }
    Ok(e.to_string())
}

/// Reopens the next month of the chain, going back from its last one (`closing.month.reopen` with
/// the reason of the chain): each step unposts one closing document, not the whole chain in one
/// transaction (reopening 19 months of a full database held its write connection for 30–80 s). A
/// month found already open (the accountant reopened it) counts as reopened.
fn reopen_next(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    mut chain: Chain,
    closed: &BTreeSet<Period>,
) -> Result<Step> {
    let months = chain.months.len();
    let Some(index) = months.checked_sub(chain.reopened.saturating_add(1)) else {
        return Err(Error::internal(
            "перезакриття після оновлення: усі місяці ланцюжка вже відкрито",
        ));
    };
    let Some(m) = chain.months.get(index).copied() else {
        return Err(Error::internal(
            "перезакриття після оновлення: місяця ланцюжка немає",
        ));
    };
    if closed.contains(&m.period) {
        let report: ReopenReport = serde_json::from_value(ctx.call_method(
            "closing.month.reopen",
            serde_json::to_value(ReopenParams {
                org: *org,
                period: m.period,
                reason: chain.reason(),
            })?,
        )?)?;
        if !report.reopened.contains(&m.period) {
            return Err(Error::internal(format!(
                "перезакриття після оновлення: {} не відкрито",
                m.period
            )));
        }
    }
    chain.reopened += 1;
    save(ctx, org, &chain)?;
    Ok(Step::of(Did::Reopened(m.period), months, 0))
}

/// The organizations of the database that have a closed month or a running chain, in order: those
/// whose months [`step`] may close again.
pub fn organizations(ctx: &ReadCtx<'_>) -> Result<Vec<Id>> {
    let mut stmt = ctx.conn().prepare_cached(
        "SELECT org_id FROM pri_core_closing_periods WHERE state = ?3
         UNION SELECT substr(key, ?1) FROM sys_core_base_meta WHERE key LIKE ?2
         ORDER BY 1",
    )?;
    let start = i64::try_from(KEY_PREFIX.chars().count())
        .map_err(Error::internal)?
        .saturating_add(1);
    let pattern = format!("{KEY_PREFIX}%");
    let rows = stmt.query_map(
        rusqlite::params![start, pattern, ClosingState::Closed.sql()],
        |r| r.get::<_, Id>(0),
    )?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
