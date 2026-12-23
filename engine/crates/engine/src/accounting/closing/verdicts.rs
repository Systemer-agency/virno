//! The remembered inputs of the closed months: the verdict of a closed month («вердикт перевірки
//! закритого місяця зберігається; клік по інтерфейсу має бути дешевим»).
//!
//! The status of a closed month compares what its closing kept (`pri_core_closing_periods`: the
//! fingerprints of its inputs, the stamp of its norms, the versions of its steps) with its current
//! inputs ([`super::fingerprint::stalenesses`]). The norms and the versions are a few rows; the
//! inputs are the ledger up to the end of the month. So the current inputs are remembered in
//! `drv_core_closing_verdicts`, with the classes they read and the counters of the changes they saw
//! ([`crate::platform::verdict`]):
//!
//! 1. the counters have not moved → the stored fingerprints (one query per organization);
//! 2. they have moved, but none of the month's input classes changed up to its end → the stored
//!    ones, stamped again;
//! 3. only classes other than the ledger rows changed (a rate, a card, a table of a module) → the
//!    rest of the inputs is computed again and composed with the stored digests of the ledger
//!    sections, without reading the ledger;
//! 4. the ledger rows changed (or nothing is stored) → computed in full, every such month of the
//!    organization in one read of the ledger.
//!
//! The closing of a month keeps the inputs it computed after the seal of its transaction (the first
//! click after the closing computes nothing; a re-closing changes none of the inputs and keeps the
//! verdict); every other month is computed when read and remembered by the read. The full
//! computation remains the reference: `OBLIK_VERDICT_VERIFY=1`, the rule `engine.verdicts_current`
//! ([`check_current`]).

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Id, Period};

use super::fingerprint::{CardRef, Fingerprints, Inputs, LedgerDigests, full_inputs};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::storage::tables;
use crate::platform::verdict::store::{ClosingVerdict, Remembered};
use crate::platform::verdict::{self, Bound, Input, Stamp, Validity};

/// A stored verdict of a month.
struct Stored {
    stamp: Stamp,
    inputs: BTreeSet<Input>,
    fingerprints: Fingerprints,
    ledger: LedgerDigests,
    card_refs: Vec<CardRef>,
}

/// The section digests of the inputs of every kept or remembered verdict, by organization and
/// month, only in the verification mode (`OBLIK_VERDICT_VERIFY=1`): a verdict that differs from the
/// full computation names the sections that changed without a mark of their class.
static SECTIONS: std::sync::Mutex<BTreeMap<(Id, Period), BTreeMap<String, String>>> =
    std::sync::Mutex::new(BTreeMap::new());

/// Remembers the current section digests of `period` (the verification mode only).
fn note_sections(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<()> {
    if !verdict::verify() {
        return Ok(());
    }
    let sections = verdict::verifying(|| super::fingerprint::section_digests(ctx, org, period))?;
    SECTIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert((*org, period), sections);
    Ok(())
}

/// The sections of `period` whose digests differ from those remembered with its verdict
/// ([`note_sections`]), for the message of the verification mode.
fn changed_sections(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> String {
    let before = SECTIONS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(*org, period))
        .cloned();
    let Some(before) = before else {
        return "unknown (the verdict was kept before the verification mode saw it)".into();
    };
    let now = match verdict::verifying(|| super::fingerprint::section_digests(ctx, org, period)) {
        Ok(now) => now,
        Err(e) => return format!("not computed: {e}"),
    };
    let names: BTreeSet<&String> = before.keys().chain(now.keys()).collect();
    let changed: Vec<&str> = names
        .into_iter()
        .filter(|n| before.get(*n) != now.get(*n))
        .map(String::as_str)
        .collect();
    format!("{changed:?}")
}

/// How a month's current inputs are obtained.
enum Way {
    Stored(Fingerprints),
    Rest(LedgerDigests, Vec<CardRef>),
    Full,
}

/// The input fingerprints (without the norms) of each period of `periods` of `org`, in the same
/// order: steps 1–4 of the module doc. Gives the same texts as [`full_inputs`].
pub(crate) fn inputs_fingerprints(
    ctx: &ReadCtx<'_>,
    org: &Id,
    periods: &[Period],
) -> Result<Vec<Fingerprints>> {
    if periods.is_empty() {
        return Ok(Vec::new());
    }
    // The counters and the kept verdicts are the mechanism, not an input: a judgement that reads a
    // month through its verdict reads its inputs (`note_inputs` below).
    let conn = ctx.capture_key();
    let stamp = Stamp::now(ctx.app(), conn, org)?;
    let mut stored = stored_of(ctx, org, periods)?;
    let mut ways = Vec::with_capacity(periods.len());
    for period in periods {
        let period_text = period.to_string();
        ways.push(match stored.remove(period) {
            None => Way::Full,
            Some(s) => {
                // A judgement that reads the month through its kept verdict read its inputs
                // (`capture::note_inputs`; computed again, they are captured as they are read).
                verdict::capture::note_inputs(conn, &s.inputs);
                match verdict::check_at(
                    conn,
                    org,
                    s.stamp,
                    &s.inputs,
                    Bound::UpTo(&period_text),
                    stamp,
                )? {
                    Validity::Current => Way::Stored(s.fingerprints),
                    Validity::Restamp(now) => {
                        remember(ctx, org, *period, now, &s)?;
                        Way::Stored(s.fingerprints)
                    }
                    Validity::Changed(changed) if changed.iter().any(Input::is_ledger) => Way::Full,
                    Validity::Changed(_) => Way::Rest(s.ledger, s.card_refs),
                }
            }
        });
    }
    // If any month is computed again, the call is a computation (the second phase of an escalating
    // read, `verdict::escalation`).
    if ways.iter().any(|w| !matches!(w, Way::Stored(_))) {
        verdict::escalation::computing()?;
    }
    // Step 3: the rest of the inputs again, in one reading of the rest.
    let mut rest_periods = Vec::new();
    let (mut ledgers, mut refs) = (Vec::new(), Vec::new());
    for (period, way) in periods.iter().zip(&mut ways) {
        if let Way::Rest(l, r) = way {
            rest_periods.push(*period);
            ledgers.push(std::mem::take(l));
            refs.push(std::mem::take(r));
        }
    }
    let mut rest =
        super::fingerprint::rest_only_inputs(ctx, org, &rest_periods, ledgers, refs)?.into_iter();
    // Step 4: in full, in one reading of the ledger.
    let full_periods: Vec<Period> = periods
        .iter()
        .zip(&ways)
        .filter(|(_, w)| matches!(w, Way::Full))
        .map(|(p, _)| *p)
        .collect();
    if !full_periods.is_empty() {
        verdict::count(|s| s.closing_ledger_reads += 1);
    }
    let mut full = full_inputs(ctx, org, &full_periods)?.into_iter();
    let mut out = Vec::with_capacity(periods.len());
    for (period, way) in periods.iter().zip(ways) {
        out.push(match way {
            Way::Stored(f) => {
                verdict::count(|s| s.verdict_hits += 1);
                if verdict::verify() {
                    verify_against_full(ctx, org, *period, &f)?;
                }
                f
            }
            Way::Rest(..) => {
                verdict::count(|s| s.closing_section_recomputes += 1);
                let inputs = rest
                    .next()
                    .ok_or_else(|| Error::internal("a month without its rest of the inputs"))?;
                if verdict::verify() {
                    verify_against_full(ctx, org, *period, &inputs.fingerprints())?;
                }
                remember_inputs(ctx, org, *period, stamp, &inputs)?;
                inputs.fingerprints()
            }
            Way::Full => {
                let inputs = full
                    .next()
                    .ok_or_else(|| Error::internal("a month without its inputs"))?;
                remember_inputs(ctx, org, *period, stamp, &inputs)?;
                inputs.fingerprints()
            }
        });
    }
    Ok(out)
}

/// Fails if the full computation of the inputs of `period` differs from `taken`.
fn verify_against_full(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    taken: &Fingerprints,
) -> Result<()> {
    let full = verdict::verifying(|| full_inputs(ctx, org, &[period]))?;
    let full = full
        .first()
        .ok_or_else(|| Error::internal("a month without its inputs"))?
        .fingerprints();
    if &full != taken {
        // The classes the kept verdict read: either a write failed to mark one of them, or the read
        // missed its class.
        let read = match stored_of(ctx, org, &[period])?.remove(&period) {
            Some(s) => verdict::inputs_json(&s.inputs),
            None => "nothing (no verdict kept)".to_string(),
        };
        let changed = changed_sections(ctx, org, period);
        return Err(Error::internal(format!(
            "the remembered inputs of {period} of {org} differ from the full computation: a class \
             of the input is not marked or not read (OBLIK_VERDICT_VERIFY); read {read}; the \
             sections changed since the verdict: {changed}"
        )));
    }
    Ok(())
}

/// The stored verdicts of `periods` of `org`.
fn stored_of(ctx: &ReadCtx<'_>, org: &Id, periods: &[Period]) -> Result<BTreeMap<Period, Stored>> {
    // The derived table of the verdicts: not an input of a judgement (`inputs_fingerprints`).
    let conn = ctx.capture_key();
    if !store::table_exists(conn, tables::CLOSING_VERDICTS)? {
        return Ok(BTreeMap::new());
    }
    let wanted: BTreeSet<Period> = periods.iter().copied().collect();
    let (Some(first), Some(last)) = (wanted.first(), wanted.last()) else {
        return Ok(BTreeMap::new());
    };
    // Queries only the requested months by the key (org_id, period), not every closed month of the
    // organization: `closing.month.list` reads only its year, however long the history.
    let mut stmt = conn.prepare_cached(
        "SELECT period, seq_org, seq_global, inputs, regulated, full, ledger, card_refs, norms,
                build
           FROM drv_core_closing_verdicts WHERE org_id = ?1 AND period BETWEEN ?2 AND ?3",
    )?;
    let rows = stmt.query_map(rusqlite::params![org, first, last], |r| {
        Ok((
            (
                r.get::<_, Period>(0)?,
                Stamp {
                    org: crate::platform::ledger::writer::Seq::from_stored(r.get(1)?),
                    global: crate::platform::ledger::writer::Seq::from_stored(r.get(2)?),
                    build: verdict::Build::from_stored(r.get(9)?),
                },
            ),
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, String>(8)?,
        ))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let ((period, stamp), inputs, regulated, full, ledger, card_refs, norms) = row?;
        if !wanted.contains(&period) {
            continue;
        }
        out.insert(
            period,
            Stored {
                stamp,
                inputs: verdict::inputs_of(&inputs)?,
                fingerprints: Fingerprints {
                    regulated,
                    full,
                    norms: serde_json::from_str(&norms)?,
                },
                ledger: serde_json::from_str(&ledger)?,
                card_refs: serde_json::from_str(&card_refs)?,
            },
        );
    }
    Ok(out)
}

fn row_of(org: &Id, period: Period, stamp: Stamp, inputs: &Inputs) -> Result<ClosingVerdict> {
    Ok(ClosingVerdict {
        org: *org,
        period: period.to_string(),
        stamp,
        inputs: verdict::inputs_json(&inputs.read),
        regulated: inputs.inputs.clone(),
        full: inputs.analytics.clone(),
        ledger: serde_json::to_string(&inputs.ledger)?,
        card_refs: serde_json::to_string(&inputs.card_refs)?,
        norms: serde_json::to_string(&inputs.norms)?,
    })
}

/// Remembers the inputs of `period` computed by a read at `stamp`.
fn remember_inputs(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    stamp: Stamp,
    inputs: &Inputs,
) -> Result<()> {
    verdict::remember(
        ctx.capture_key(),
        Remembered::Closing(row_of(org, period, stamp, inputs)?),
    );
    note_sections(ctx, org, period)
}

/// Remembers a stored verdict stamped again.
fn remember(ctx: &ReadCtx<'_>, org: &Id, period: Period, now: Stamp, s: &Stored) -> Result<()> {
    let row = ClosingVerdict {
        org: *org,
        period: period.to_string(),
        stamp: now,
        inputs: verdict::inputs_json(&s.inputs),
        regulated: s.fingerprints.regulated.clone(),
        full: s.fingerprints.full.clone(),
        ledger: serde_json::to_string(&s.ledger)?,
        card_refs: serde_json::to_string(&s.card_refs)?,
        norms: serde_json::to_string(&s.fingerprints.norms)?,
    };
    verdict::remember(ctx.capture_key(), Remembered::Closing(row));
    Ok(())
}

/// Keeps the inputs a closing computed for its months, after the seal of its transaction: the data
/// are final there, and the stamp is that of the seal («вердикт із транзакції запису ставиться
/// після печатки»). A dry run never reaches its commit, so it keeps nothing.
pub(crate) fn keep_after_seal(ctx: &mut WriteCtx<'_>, org: &Id, kept: &[(Period, &Inputs)]) {
    let org = *org;
    let kept: Vec<(Period, Inputs)> = kept.iter().map(|(p, i)| (*p, (*i).clone())).collect();
    // The inputs reflect the data as they are now: if the transaction notes a change of their
    // classes after this point, up to its seal, the verdict is not kept (a later write of the same
    // transaction, such as the next steps of a seeding that reopen and close the month again).
    let point = ctx.changes_point();
    ctx.after_seal(move |sealed_ctx, sealed| {
        for (period, inputs) in &kept {
            if verdict::touched_by(
                &inputs.read,
                &org,
                &period.to_string(),
                sealed.changes_after(point),
            ) {
                continue;
            }
            // The inputs were computed before the seal, so the data at the seal must be the same:
            // the stamp would miss a write of an input made after them.
            if verdict::verify() {
                let read = sealed_ctx.read();
                let full = verdict::verifying(|| full_inputs(&read, &org, &[*period]))?;
                let full = full
                    .first()
                    .ok_or_else(|| Error::internal("a month without its inputs"))?;
                if full.fingerprints() != inputs.fingerprints() {
                    let ledger: Vec<&String> = full
                        .ledger
                        .full
                        .keys()
                        .chain(inputs.ledger.full.keys())
                        .filter(|k| full.ledger.full.get(*k) != inputs.ledger.full.get(*k))
                        .collect();
                    return Err(Error::internal(format!(
                        "the inputs of {period} of {org} kept by a closing differ from the data at \
                         its seal (OBLIK_VERDICT_VERIFY): written after they were computed — the \
                         changed sections of the ledger {ledger:?}, the rest changed: {}",
                        full.rest != inputs.rest
                    )));
                }
                note_sections(&read, &org, *period)?;
            }
            let stamp = sealed_ctx.stamp(&org)?;
            sealed_ctx.verdict(Remembered::Closing(row_of(&org, *period, stamp, inputs)?))?;
        }
        Ok(())
    });
}

/// The months of `org` whose stored verdict is valid now but differs from the full computation of
/// their inputs: a writer missed a mark, a class was not read, or the tables were edited by hand
/// (the rule `engine.verdicts_current`).
pub(crate) fn check_current(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Period>> {
    let conn = ctx.conn();
    if !store::table_exists(conn, tables::CLOSING_VERDICTS)? {
        return Ok(Vec::new());
    }
    let periods: Vec<Period> = conn
        .prepare_cached(
            "SELECT period FROM drv_core_closing_verdicts WHERE org_id = ?1 ORDER BY period",
        )?
        .query_map([org], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let stored = stored_of(ctx, org, &periods)?;
    let mut valid = Vec::new();
    for (period, s) in &stored {
        let text = period.to_string();
        if matches!(
            verdict::check(ctx.app(), conn, org, s.stamp, &s.inputs, Bound::UpTo(&text))?,
            Validity::Current | Validity::Restamp(_)
        ) {
            valid.push(*period);
        }
    }
    let full = verdict::verifying(|| full_inputs(ctx, org, &valid))?;
    Ok(valid
        .into_iter()
        .zip(full)
        .filter(|(p, f)| {
            stored
                .get(p)
                .is_some_and(|s| s.fingerprints != f.fingerprints())
        })
        .map(|(p, _)| p)
        .collect())
}

/// Checks that every kept verdict and remembered read in the database that is valid now equals the
/// full computation, and describes what differs (the closed months of an organization, the
/// documents, the remembered reads of `platform::verdict::memo`). The runner of the accounting
/// scenarios checks it after every step, so a missed mark is caught even when the case never read
/// the verdict. It is the same comparison as the rule `engine.verdicts_current` and
/// `ledgerd bases derived check` make, without the rest of `integrity.start`.
#[cfg(any(test, feature = "test-stubs"))]
pub fn verdicts_differing(ctx: &crate::ctx::ReadCtx<'_>) -> Result<Vec<String>> {
    let mut out = differing_verdicts(ctx)?;
    out.extend(crate::platform::verdict::memo::differing(ctx)?);
    Ok(out)
}

/// The remembered verdicts of the closed months and of the documents (`platform::verdict`, NT2
/// §В6–§В7): an empty state is valid. The books declare it (`accounting::register_engine`), and its
/// replay check is [`differing_verdicts`] of the closing.
pub static DERIVED: crate::platform::storage::tiers::Derived =
    crate::platform::storage::tiers::Derived {
        tables: &[tables::CLOSING_VERDICTS, tables::DOCUMENT_VERDICTS],
        // 2: the norms of a closed month (`closing_verdicts.norms`), the judgement of a document
        // as notices of a catalogue
        version: 2,
        title: "Збережені вердикти закритих місяців і документів",
        kind: crate::platform::storage::tiers::DerivedKind::Memo(
            crate::platform::storage::tiers::Memo {
                check: differing_verdicts,
            },
        ),
    };

/// Describes the verdicts of closed months and documents that are valid now but differ from the
/// full computation: the check behind the verdicts declaration (`ledgerd bases derived check`,
/// [`DERIVED`]).
pub(crate) fn differing_verdicts(ctx: &crate::ctx::ReadCtx<'_>) -> Result<Vec<String>> {
    use crate::platform::storage::tables;
    let conn = ctx.conn();
    if !::store::table_exists(conn, tables::CLOSING_VERDICTS)?
        || !::store::table_exists(conn, tables::DOCUMENT_VERDICTS)?
    {
        return Ok(Vec::new());
    }
    let orgs: Vec<kernel::Id> = conn
        .prepare(
            "SELECT org_id FROM drv_core_closing_verdicts
             UNION SELECT org_id FROM drv_core_document_verdicts ORDER BY 1",
        )?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for org in orgs {
        for p in check_current(ctx, &org)? {
            out.push(format!(
                "вердикт закритого місяця {p} організації {org} чинний, а повний перерахунок дає інше"
            ));
        }
        for (doc, date) in crate::platform::verdict::document::check_current(ctx, &org)? {
            out.push(format!(
                "вердикт документа {doc} від {date} чинний, а повне судження дає інше"
            ));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde_json::{Value, json};

    use super::*;
    use crate::platform::ledger::writer::{ChangeFrom, InputClass, Scope};
    use crate::platform::verdict::{reset_stats, stats};
    use crate::platform::write_guard::platform_write;
    use crate::testing::TestApp;

    fn app() -> TestApp {
        TestApp::builder()
            .today(kernel::parse_date("2026-07-20").unwrap())
            .build()
    }

    /// The months the tests compare: the month before the data, January–May 2026.
    fn months() -> Vec<Period> {
        [
            "2025-12", "2026-01", "2026-02", "2026-03", "2026-04", "2026-05",
        ]
        .iter()
        .map(|p| p.parse().unwrap())
        .collect()
    }

    /// Asserts that the inputs of every month equal those computed in full.
    #[track_caller]
    fn assert_remembered_is_full(t: &TestApp, org: &Id, what: &str) {
        let periods = months();
        let (taken, full) = t.read(|ctx| {
            Ok((
                inputs_fingerprints(ctx, org, &periods)?,
                full_inputs(ctx, org, &periods)?,
            ))
        });
        let full: Vec<Fingerprints> = full.into_iter().map(|i| i.fingerprints()).collect();
        assert_eq!(taken, full, "{what}");
    }

    fn close(t: &mut TestApp, org: Id, period: &str, lock: bool) -> bool {
        t.call(
            "closing.month.close",
            json!({"org": org, "period": period, "lock": lock}),
        )
        .is_ok_and(|r| r["closed"] == true)
    }

    /// The statuses of January–March of a read of «Закриття» and the counters of its judgements.
    fn statuses(t: &mut TestApp, org: Id) -> (Vec<String>, crate::platform::verdict::Stats) {
        reset_stats();
        let months = t.ok("closing.month.list", json!({"org": org, "year": 2026}))["months"]
            .as_array()
            .unwrap()
            .iter()
            .take(3)
            .map(|m| m["status"].as_str().unwrap().to_string())
            .collect();
        (months, stats())
    }

    /// A closing keeps the verdict of its month: neither the first nor the second read of
    /// «Закриття» after it reads the ledger; a document of a later month changes nothing; a
    /// document backdated into a closed month is read once, then not again; a change of a card only
    /// recomputes the rest of the inputs; a re-closing is current on the first read (cases 1, 2,
    /// 4).
    #[test]
    fn a_closing_keeps_its_verdict_and_a_change_back_in_time_is_read_once() {
        let mut t = app();
        let org = t.org("ТОВ «Вердикт»");
        t.manual(org, "2026-01-15", &[("92", "631", "100")]);
        t.manual(org, "2026-02-10", &[("92", "631", "200")]);
        assert!(close(&mut t, org, "2026-01", false));
        assert!(close(&mut t, org, "2026-02", false));
        let (s, first) = statuses(&mut t, org);
        assert_eq!(s, ["CLOSED", "CLOSED", "OPEN"]);
        assert_eq!(
            first.closing_ledger_reads, 0,
            "the first read after the closing"
        );
        let (_, again) = statuses(&mut t, org);
        assert_eq!(again.closing_ledger_reads, 0);
        // A March document changes nothing in January or February: their verdicts are stamped
        // again.
        t.manual(org, "2026-03-03", &[("92", "631", "300")]);
        let (s, later) = statuses(&mut t, org);
        assert_eq!(s, ["CLOSED", "CLOSED", "OPEN"]);
        assert_eq!(later.closing_ledger_reads, 0, "{later:?}");
        assert_remembered_is_full(&t, &org, "March");
        // A document back in February: February is read once, January not.
        t.manual(org, "2026-02-20", &[("92", "631", "50")]);
        let (s, back) = statuses(&mut t, org);
        assert_eq!(s, ["CLOSED", "NEEDS_RECLOSE", "OPEN"]);
        assert_eq!(back.closing_ledger_reads, 1, "{back:?}");
        let (_, again) = statuses(&mut t, org);
        assert_eq!(again.closing_ledger_reads, 0, "{again:?}");
        assert_remembered_is_full(&t, &org, "back in February");
        // A change of the organization card recomputes the rest of the inputs, without the ledger.
        t.write(|ctx| {
            ctx.tx_changes_mut().note(
                Scope::Org(org),
                InputClass::Card("organization".into()),
                ChangeFrom::Start,
            );
            ctx.check_invariants()
        });
        let (s, card) = statuses(&mut t, org);
        assert_eq!(s, ["CLOSED", "NEEDS_RECLOSE", "OPEN"]);
        assert_eq!(card.closing_ledger_reads, 0, "{card:?}");
        assert_eq!(card.closing_section_recomputes, 2, "{card:?}");
        // The re-closing of February is current on the first read.
        assert!(
            t.call(
                "closing.month.reopen",
                json!({"org": org, "period": "2026-02"})
            )
            .is_ok()
        );
        assert!(close(&mut t, org, "2026-02", false));
        let (s, reclosed) = statuses(&mut t, org);
        assert_eq!(s, ["CLOSED", "CLOSED", "OPEN"]);
        assert_eq!(reclosed.closing_ledger_reads, 0, "{reclosed:?}");
        assert_remembered_is_full(&t, &org, "re-closed");
    }

    /// After the seal of a nested call inside an outer transaction with a change not yet sealed
    /// (the demo seed closes its months by nested calls on one connection), the kept verdict is not
    /// taken until the outer seal: the counters still show the state before the outer change, and
    /// the inner seal moved no counter of the organization.
    #[test]
    fn the_seal_of_a_nested_call_does_not_make_a_kept_verdict_taken() {
        let mut t = app();
        let org = t.org("ТОВ «Зовнішній»");
        let other = t.org("ТОВ «Вкладений»");
        t.manual(org, "2026-01-15", &[("92", "631", "100")]);
        assert!(close(&mut t, org, "2026-01", false));
        let periods: Vec<Period> = vec!["2026-01".parse().unwrap()];
        t.write(|outer| {
            outer.tx_changes_mut().note(
                Scope::Org(org),
                InputClass::Card("organization".into()),
                ChangeFrom::Start,
            );
            let (app, conn) = (outer.app(), outer.conn());
            let mut inner = crate::accounting::testing::write_ctx(app, conn);
            inner.tx_changes_mut().note(
                Scope::Org(other),
                InputClass::Card("organization".into()),
                ChangeFrom::Start,
            );
            inner.check_invariants()?;
            reset_stats();
            inputs_fingerprints(&outer.read(), &org, &periods)?;
            // Not taken: judged in full (before the outer seal its change is not in the counters).
            let s = stats();
            assert_eq!(s.closing_ledger_reads, 1, "{s:?}");
            outer.check_invariants()
        });
        let (_, after) = statuses(&mut t, org);
        assert_eq!(after.closing_ledger_reads, 0, "{after:?}");
        assert_remembered_is_full(&t, &org, "after the outer seal");
    }

    /// A closing inside a transaction that writes an input of the closed month afterwards (the demo
    /// seeding closes the months by nested calls and may reopen and close them again before its
    /// single seal): the inputs computed by the closing are older than the stamp after the seal, so
    /// the verdict is not kept and the month is judged in full when read.
    #[test]
    fn a_change_after_the_closing_in_its_transaction_keeps_no_verdict() {
        let mut t = app();
        let org = t.org("ТОВ «Одна транзакція»");
        t.manual(org, "2026-01-15", &[("92", "631", "100")]);
        t.write(|ctx| {
            let closed = ctx.call_method(
                "closing.month.close",
                json!({"org": org, "period": "2026-01", "lock": false}),
            )?;
            assert_eq!(closed["closed"], true, "{closed}");
            // Notes a later change of the January entries in the same transaction.
            ctx.tx_changes_mut().note(
                Scope::Org(org),
                InputClass::Entries,
                ChangeFrom::Date(kernel::parse_date("2026-01-20").unwrap()),
            );
            ctx.check_invariants()
        });
        let (s, first) = statuses(&mut t, org);
        assert_eq!(s[0], "CLOSED");
        assert_eq!(first.closing_ledger_reads, 1, "not kept: {first:?}");
        let (_, again) = statuses(&mut t, org);
        assert_eq!(again.closing_ledger_reads, 0, "{again:?}");
        assert_remembered_is_full(&t, &org, "after the transaction");
    }

    /// A dry run computes the inputs of a closing and keeps no verdict.
    #[test]
    fn dry_run_keeps_no_verdict() {
        let mut t = app();
        let org = t.org("ТОВ «Пробний»");
        t.manual(org, "2026-01-15", &[("92", "631", "100")]);
        let verdicts = |t: &TestApp| -> i64 {
            t.conn
                .query_row("SELECT count(*) FROM drv_core_closing_verdicts", [], |r| {
                    r.get(0)
                })
                .unwrap()
        };
        let preview = t.call(
            "closing.month.close",
            json!({"org": org, "period": "2026-01", "lock": false, "dryRun": true}),
        );
        assert!(preview.is_ok(), "{preview:?}");
        assert_eq!(verdicts(&t), 0);
        t.write(|ctx| {
            ctx.probe(|c| {
                let inputs = full_inputs(&c.read(), &org, &["2026-01".parse().unwrap()])?;
                keep_after_seal(c, &org, &[("2026-01".parse().unwrap(), &inputs[0])]);
                c.check_invariants()
            })
        });
        assert_eq!(verdicts(&t), 0);
    }

    /// The violation case of `engine.verdicts_current`: an entry of a closed month is changed
    /// bypassing the writer of the books (raw SQL, a write outside the program, which notes no
    /// change). The verdict is valid by the counters, the inputs computed in full differ, and
    /// `integrity.start` reports the month.
    #[test]
    fn a_write_past_the_writer_is_reported() {
        let mut t = app();
        let org = t.org("ТОВ «Обхід»");
        t.manual(org, "2026-01-15", &[("92", "631", "100")]);
        assert!(close(&mut t, org, "2026-01", false));
        let findings = |t: &mut TestApp| -> Vec<Value> {
            t.ok("integrity.start", json!({"org": org}))["violations"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|f| f["code"] == "engine.verdicts_current")
                .cloned()
                .collect()
        };
        assert_eq!(findings(&mut t), Vec::<Value>::new());
        platform_write(|| {
            t.conn.execute(
                "UPDATE led_core_gl_entries SET amount = amount + 1 WHERE date = '2026-01-15'",
                [],
            )
        })
        .unwrap();
        let found = findings(&mut t);
        assert_eq!(found.len(), 1, "{found:#?}");
        assert!(
            found[0]["message"]
                .as_str()
                .unwrap()
                .starts_with("Січень 2026: збережений вердикт закриття не збігається"),
            "{found:#?}"
        );
    }

    /// One write of the property test.
    #[derive(Debug, Clone)]
    enum Op {
        /// A manual operation of an organization (0: A, 1: B) on a day of a month (0: January).
        Post(usize, u32, u32, i64),
        /// Unposts the n-th document posted so far.
        Unpost(usize),
        /// Closes the next month of A (with the lock date or not).
        Close(bool),
        /// Reopens a month of A.
        Reopen(u32),
        /// A read of «Закриття» of A or B, which remembers the inputs it computed.
        Read(bool),
        /// A change of a class other than the books, of A or global, dated in a month or from
        /// the start: a card, an information register, a table of a module.
        Mark(bool, u8, Option<u32>),
    }

    fn op() -> impl Strategy<Value = Op> {
        prop_oneof![
            4 => (0..2usize, 0..5u32, 1..28u32, 1..500i64).prop_map(|(o, m, d, a)| Op::Post(o, m, d, a)),
            1 => (0..20usize).prop_map(Op::Unpost),
            3 => any::<bool>().prop_map(Op::Close),
            1 => (0..5u32).prop_map(Op::Reopen),
            3 => any::<bool>().prop_map(Op::Read),
            2 => (any::<bool>(), 0..3u8, prop::option::of(0..5u32)).prop_map(|(a, k, m)| Op::Mark(a, k, m)),
        ]
    }

    fn date(month: u32, day: u32) -> String {
        format!("2026-{:02}-{day:02}", month + 1)
    }

    proptest! {
        #![proptest_config(ProptestConfig {
            // `PROPTEST_CASES` for a longer run
            cases: std::env::var("PROPTEST_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(24),
            failure_persistence: None,
            ..ProptestConfig::default()
        })]

        /// Checks «the remembered inputs = the inputs in full» on random writes through the writers
        /// (posting, unposting and closing back in time, reopening, reads that remember at random
        /// moments, changes of other classes of either scope) for two organizations. After every
        /// write the inputs of every month of A and B equal those computed in full, and
        /// `engine.verdicts_current` finds nothing.
        #[test]
        fn the_remembered_inputs_are_the_inputs_in_full(ops in prop::collection::vec(op(), 1..14)) {
            let mut t = app();
            let a = t.org("ТОВ «Альфа»");
            let b = t.org("ТОВ «Бета»");
            let mut docs: Vec<Id> = Vec::new();
            let mut next = 0u32;
            for op in &ops {
                match op {
                    Op::Post(o, m, d, amount) => {
                        let org = if *o == 0 { a } else { b };
                        let day = date(*m, *d);
                        let locked: bool = t
                            .conn
                            .query_row(
                                "SELECT EXISTS(SELECT 1 FROM pri_core_period_locks WHERE org_id = ?1 AND lock_date >= ?2)",
                                rusqlite::params![org, day],
                                |r| r.get(0),
                            )
                            .unwrap();
                        if !locked {
                            docs.push(t.manual(org, &day, &[("92", "631", &amount.to_string())]));
                        }
                    }
                    Op::Unpost(n) => {
                        if let Some(id) = docs.get(*n) {
                            let _ = t.call("doc.unpost", json!({"id": id}));
                        }
                    }
                    Op::Close(lock) => {
                        if next < 5 && close(&mut t, a, &format!("2026-{:02}", next + 1), *lock) {
                            next += 1;
                        }
                    }
                    Op::Reopen(m) => {
                        if *m < next
                            && t.call("closing.month.reopen", json!({"org": a, "period": format!("2026-{:02}", m + 1)})).is_ok()
                        {
                            next = *m;
                        }
                    }
                    Op::Read(own) => {
                        let org = if *own { a } else { b };
                        t.ok("closing.month.list", json!({"org": org, "year": 2026}));
                    }
                    Op::Mark(own, kind, month) => {
                        let scope = if *own { Scope::Org(a) } else { Scope::Global };
                        let class = match kind {
                            0 => InputClass::Card("organization".into()),
                            1 => InputClass::Info("exchange_rates".into()),
                            _ => InputClass::Module("test".into()),
                        };
                        let from = month.map_or(ChangeFrom::Start, |m| {
                            ChangeFrom::Date(kernel::parse_date(&date(m, 1)).unwrap())
                        });
                        t.write(|ctx| {
                            ctx.tx_changes_mut().note(scope, class, from);
                            ctx.check_invariants()
                        });
                    }
                }
                for org in [a, b] {
                    assert_remembered_is_full(&t, &org, &format!("{op:?} of {ops:?}"));
                    let wrong = t.read(|ctx| check_current(ctx, &org));
                    prop_assert!(wrong.is_empty(), "{:?} after {:?} of {:?}", wrong, op, ops);
                }
            }
        }
    }
}
