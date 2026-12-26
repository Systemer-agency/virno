//! The trial re-closing of a closed month that «потребує перезакриття»: does closing it again
//! change anything?
//!
//! A closed month is stale when an input it read has changed, a norm it read has changed its value,
//! or a release has changed the version of a closing step it was closed by ([`super::Staleness`]).
//! Most such changes change nothing in the closing: a document that does not touch the accounts the
//! steps read, or a step correction that concerns other cases. Without the trial, each of them
//! would leave the month to the accountant, and every correction of a step would need its own
//! detector for the existing databases (such as `after_update::months_with_class8_regross`).
//!
//! The trial is one write call ([`step`]) in **one transaction of the real database**, with the dry
//! run inside it rolled back whole («без копії бази, з поступкою»; «на копії бази не рахуємо»,
//! because a database grows to gigabytes):
//!
//! 1. the **first** stale closed month of an organization (the later ones depend on it) is closed
//!    again in a probe of the call's transaction ([`WriteCtx::probe`]), and its rows are compared
//!    row for row with those of its closing document (the digest of the document's books by source,
//!    [`crate::platform::ledger::digest`]); the probe is rolled back. Nothing from the run is
//!    committed, whatever happens inside it: a commit on the connection during a probe is turned
//!    into a rollback (`store::profile::forbid_commits`);
//! 2. **the trial gives way to a writer**: the run goes on the trial executor
//!    ([`crate::platform::trial`]), which checks whether a writer is waiting for the database (the
//!    server's queue of the write permit, or a `BEGIN IMMEDIATE` from another connection) every few
//!    thousand SQLite instructions and at every boundary of a closing step. Then the run stops and
//!    the call ends with 1009 `GAVE_WAY`, having written nothing: try again when the database is
//!    free. A writer waits for one such check at most (`platform::writers::most_looks_waited`);
//! 3. the verdict, in the same transaction after the rollback of the run: if the rows are the same,
//!    the month keeps what it reads now ([`super::orchestrator::rekey_closed_month`]: a new mark,
//!    no longer «потребує перезакриття»; the figures it was closed with stay), and the change journal records «зміни не впливають на
//!    закриття» (`TRIAL_KEPT`, also where the causes of a later change are read from). If the rows
//!    differ (or the closing fails), the month stays «потребує перезакриття», the attempt is kept
//!    with the state of the inputs at which it was made ([`state_of`]) and the named causes
//!    ([`super::causes`]), and [`Outcome::Differs`] says whether only the program changed it (the
//!    step versions: the chain of [`super::after_update`] closes the months again) or the
//!    accountant's data did (left to the accountant with the causes). Trying the same state again
//!    returns the kept answer without a run.
//!
//! The trial is started when the database is free (the background loop of the server); a writer
//! that arrives meanwhile waits for one check of the trial, not for the month.

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use kernel::{Id, Period};

use super::after_update::LeftMonth;
use super::fingerprint::{RecloseCause, RecloseCauses, Staleness, inputs_fingerprints};
use super::orchestrator::{
    ClosingState, PeriodRow, closed_with_lock, ensure_org, load_rows, rekey_closed_month,
    run_month, staleness_of, stalenesses_of,
};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::ledger::digest::recorder_digests;
use crate::platform::writers::Rank;

/// What a trial of a month found, kept in `pri_core_closing_periods.trial`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tried {
    /// The state of the inputs at which it was tried ([`state_of`]).
    state: String,
    causes: RecloseCauses,
    /// The closing of the chain of months from this one did not pass after an update of the
    /// program, so none of them was opened ([`super::after_update`]): the month that failed and
    /// the text for the accountant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refused: Option<LeftMonth>,
}

/// What one [`step`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// No closed month is stale (or a chain is closing them again): there is nothing to try.
    Nothing,
    /// The month closing came out the same: the month is current again.
    Kept(Period),
    /// The month closing differs (or fails): the month stays «потребує перезакриття». A month
    /// already tried at its current state returns the kept answer without a dry run.
    Differs {
        period: Period,
        causes: RecloseCauses,
        /// Only the program changed it (the versions of its steps): the program may close it
        /// again itself.
        program: bool,
    },
}

/// The causes kept by the last trial of a closed month (`pri_core_closing_periods.trial`) and
/// whether only the program changed it; `None` if no trial is kept. `closing.trial.step` reads this
/// for its response after the commit.
pub(crate) fn kept_trial(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<Option<(RecloseCauses, bool)>> {
    let row = load_rows(ctx, org)?
        .into_iter()
        .find(|r| r.period == period);
    match row.and_then(|r| r.trial) {
        Some(text) => {
            let tried = serde_json::from_str::<Tried>(&text)?;
            let program = only_program(&tried.causes);
            Ok(Some((tried.causes, program)))
        }
        None => Ok(None),
    }
}

/// Whether only the program changed the month: every cause is a step version.
fn only_program(causes: &RecloseCauses) -> bool {
    causes
        .all()
        .iter()
        .all(|c| matches!(c, RecloseCause::StepVersion { .. }))
}

/// The state at which a month is tried: its inputs, the step versions and the norms it read, as
/// they are now. A change to any of them calls for a new trial.
fn state_of(ctx: &ReadCtx<'_>, org: &Id, row: &PeriodRow, stale: &Staleness) -> Result<String> {
    let inputs = inputs_fingerprints(ctx, org, &[row.period])?
        .pop()
        .ok_or_else(|| Error::internal("a closed month without the fingerprint of its inputs"))?;
    let versions = serde_json::to_string(&super::fingerprint::step_versions(ctx.app()))?;
    let norms = serde_json::to_string(
        &stale
            .norms
            .iter()
            .map(|n| (&n.code, n.from, &n.after))
            .collect::<Vec<_>>(),
    )?;
    Ok(format!(
        "{}|{}|{versions}|{norms}",
        inputs.regulated, inputs.full
    ))
}

/// The first stale closed month of an organization with what judges it.
struct Candidate {
    row: PeriodRow,
    stale: Staleness,
    /// The current [`state_of`].
    state: String,
    /// The kept attempt of the same state, if any.
    tried: Option<Tried>,
}

/// The first stale closed month of `org`, unless a chain closes the months again.
fn candidate(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<Candidate>> {
    ensure_org(ctx, org)?;
    // A chain closes the months again: it is not to be judged meanwhile.
    if super::after_update::running(ctx, org)? {
        return Ok(None);
    }
    let rows: Vec<PeriodRow> = load_rows(ctx, org)?
        .into_iter()
        .filter(|r| r.state == ClosingState::Closed)
        .collect();
    let stale = stalenesses_of(ctx, org, &rows.iter().collect::<Vec<_>>())?;
    let Some((row, stale)) = rows.into_iter().zip(stale).find(|(_, s)| !s.is_current()) else {
        return Ok(None);
    };
    let state = state_of(ctx, org, &row, &stale)?;
    let tried = match &row.trial {
        Some(text) => Some(serde_json::from_str::<Tried>(text)?).filter(|t| t.state == state),
        None => None,
    };
    Ok(Some(Candidate {
        row,
        stale,
        state,
        tried,
    }))
}

/// The months the program did not close again after its update ([`Tried::refused`]): the first of
/// them and why. A closing of the month, or a trial that keeps it, removes the record.
pub(super) fn refused(rows: &[PeriodRow]) -> Result<Option<(Period, LeftMonth)>> {
    for row in rows.iter().filter(|r| r.state == ClosingState::Closed) {
        let Some(text) = &row.trial else { continue };
        if let Some(left) = serde_json::from_str::<Tried>(text)?.refused {
            return Ok(Some((row.period, left)));
        }
    }
    Ok(None)
}

/// Keeps on the first stale closed month why its chain was not begun ([`refused`]). A chain begun
/// by the closing of an older release has no stale month: the server journal alone says it.
pub(super) fn keep_refusal(ctx: &mut WriteCtx<'_>, org: &Id, left: &LeftMonth) -> Result<()> {
    let Some(mut c) = candidate(&ctx.read(), org)? else {
        return Ok(());
    };
    let causes = match c.tried.take() {
        Some(tried) => tried.causes,
        None => named(&ctx.read(), org, &c)?,
    };
    let tried = Tried {
        state: c.state,
        causes,
        refused: Some(left.clone()),
    };
    keep(ctx, org, c.row.period, &tried)
}

/// Writes the attempt of the closed month `period`.
fn keep(ctx: &mut WriteCtx<'_>, org: &Id, period: Period, tried: &Tried) -> Result<()> {
    let tried = serde_json::to_string(tried)?;
    crate::platform::write_guard::platform_write(|| {
        ctx.conn().execute(
            "UPDATE pri_core_closing_periods SET trial = ?3 WHERE org_id = ?1 AND period = ?2",
            rusqlite::params![org, period, tried],
        )
    })?;
    // The closing record changed (its trial, read as `ClosingRecord`).
    super::orchestrator::note_closing_record(ctx, org, period);
    Ok(())
}

/// The causes of the candidate month, at least one.
fn named(ctx: &ReadCtx<'_>, org: &Id, c: &Candidate) -> Result<RecloseCauses> {
    let period = c.row.period;
    RecloseCauses::of(super::causes::causes(
        ctx,
        org,
        period,
        &c.row.ran_at,
        &c.stale,
        c.row.sections.as_deref(),
    )?)
    .ok_or_else(|| {
        Error::internal(format!(
            "пробне перезакриття: {period} не актуальний, а причини не названо"
        ))
    })
}

/// Tries the first stale closed month of `org` (see the module doc): probes its closing in the
/// call's transaction on the trial executor, rolls it back and then gives the verdict. 1009
/// `GAVE_WAY` means a writer was waiting, and nothing is written.
pub fn step(ctx: &mut WriteCtx<'_>, org: &Id) -> Result<Outcome> {
    let Some(c) = candidate(&ctx.read(), org)? else {
        return Ok(Outcome::Nothing);
    };
    let period = c.row.period;
    if let Some(tried) = c.tried {
        // Already tried at its current state: returns the same answer without running the closing
        // again.
        let program = only_program(&tried.causes);
        return Ok(Outcome::Differs {
            period,
            causes: tried.causes,
            program,
        });
    }
    let doc = c
        .row
        .doc_id
        .ok_or_else(|| Error::internal(format!("закритий {period} без документа закриття")))?;
    let lock = closed_with_lock(ctx, org, period)?;
    let before = recorder_digests(ctx.conn(), &doc)?;
    // The run gives way to a waiting writer: 1009 `GAVE_WAY` ends the call and nothing is kept.
    let conn = ctx.conn();
    // A check of a closed month is a computation (a background one in the server loop).
    let after = crate::platform::trial::run(conn, Rank::Computation, || {
        ctx.probe(|c| {
            let run = run_month(c, org, period, lock)?;
            if run.failed {
                return Ok(None);
            }
            Ok(Some(recorder_digests(c.conn(), &run.doc_id)?))
        })
    })?;
    open_transaction(ctx.conn())?;
    if after.as_ref() == Some(&before) {
        rekey_closed_month(ctx, org, period)?;
        // The new mark must make the month current; otherwise a caller that continues while months
        // are kept would try it again and again.
        let row = load_rows(ctx, org)?
            .into_iter()
            .find(|r| r.period == period)
            .ok_or_else(|| Error::internal("пробне перезакриття: місяць зник"))?;
        if !staleness_of(ctx, org, &row)?.is_current() {
            return Err(Error::internal(format!(
                "пробне перезакриття: {period} після нової позначки не актуальний"
            )));
        }
        super::usecases::period_entry(
            ctx,
            "TRIAL_KEPT",
            org,
            period,
            Some(crate::typed::Ref::new(doc)),
            &[],
        )?;
        ctx.notify(
            crate::audit::AuditEntity::Closing,
            org,
            ClosingState::Closed.code(),
        );
        return Ok(Outcome::Kept(period));
    }
    let causes = named(&ctx.read(), org, &c)?;
    let program = only_program(&causes);
    let tried = Tried {
        state: c.state,
        causes: causes.clone(),
        refused: None,
    };
    keep(ctx, org, period, &tried)?;
    Ok(Outcome::Differs {
        period,
        causes,
        program,
    })
}

/// Fails if the call's transaction is not open: the run and the verdict are written into it, never
/// into the database statement by statement.
fn open_transaction(conn: &Connection) -> Result<()> {
    if conn.is_autocommit() {
        return Err(Error::internal(
            "пробне перезакриття: транзакцію виклику втрачено",
        ));
    }
    Ok(())
}
