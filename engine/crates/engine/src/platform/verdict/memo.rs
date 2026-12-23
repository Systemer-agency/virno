//! Remembered reads, what «reads ready»: the panel «Потребує уваги», the deadlines, the section
//! signals, «Закриття», the dashboard and the form warnings use **one** mechanism of derived data,
//! the kind **Memo**, with no cache beside it.
//!
//! A read with an expensive part (the deadlines of a panel source, a light review of the panel, a
//! heavy signal of a section, the deadlines for registering tax invoices) provides that part as a
//! **unit** ([`Unit`]): the organization, the kind of computation ([`MemoKind`], registered by its
//! owner), the **slot** (what is computed: the code of the source, the period, the horizon from the
//! setting) and the **arguments** that decide whether a stored value of the slot still answers (the
//! business date: a deadline overdue today was due yesterday). The value is kept in
//! `drv_core_read_memos` with the same validity key as a verdict of a closed month or of a document
//! ([`super`]): the input classes the computation read, captured while it ran ([`super::capture`]),
//! the stamp counters and the build. The next read of the same unit costs one comparison of the
//! counters (and, if they moved, a look at the marks of the classes it read) and returns the stored
//! value.
//!
//! **What is kept and what is not.** A value is computed and kept on behalf of «Система»; what the
//! caller may see is filtered on reading (`sees_remark`, `sees_deadline`), never in the stored
//! value. A computation that asked about the caller ([`personal`], the right to one form in a
//! signal of «Звітність») is not kept: it runs at every read, which is correct, only more
//! expensive. A failed computation is not kept either. The results of declarations and reports are
//! never units (computation results are not cached).
//!
//! **Who writes**: only the verdict store ([`super::store`], `Remembered::Read`). A read remembers,
//! and the dispatcher flushes after it. The empty state is valid (a missing unit is computed when
//! read), and a clearing raises the counter floor.
//!
//! **The reference computation.** [`MemoKind::recompute`] computes a stored slot again:
//! `ledgerd bases derived check`, the rule `engine.verdicts_current` and the runner of the
//! accounting scenarios after every step compare every stored value that holds now with it
//! ([`differing`]). `OBLIK_VERDICT_VERIFY=1` (and every accounting scenario) also computes in full
//! every value taken from the store and fails on a difference.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::fmt::Debug;

use kernel::Id;
use rusqlite::OptionalExtension;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::store::{ReadMemo, Remembered};
use super::{Bound, Build, Input, Stamp, Validity};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::ledger::writer::Seq;
use crate::platform::storage::tables;

/// The function that computes a slot of a kind again ([`MemoKind::recompute`]): it returns the
/// arguments that a read of the slot would give now and the value it would compute, as JSON; `None`
/// if no read gives this slot any more (its source left the build).
pub type Recompute = fn(&ReadCtx<'_>, &Id, &Value) -> Result<Option<(Value, Value)>>;

/// A kind of remembered reads: its code (`review.deadlines`, `vat.deadline_lines`, in its owner's
/// namespace) and how a stored slot is computed again.
#[derive(Debug, Clone, Copy)]
pub struct MemoKind {
    pub code: &'static str,
    pub recompute: Recompute,
}

/// The kinds of an app with the modules that registered them (`m.memo`; the core's are `review.*`).
#[derive(Default)]
pub(crate) struct MemoKinds(pub Vec<(MemoKind, Option<crate::platform::manifest::ModuleId>)>);

impl MemoKinds {
    /// The kinds of `app`: the core's first.
    fn of(app: &crate::app::App) -> Vec<(MemoKind, Option<crate::platform::manifest::ModuleId>)> {
        let mut out: Vec<_> = crate::platform::review::memo_kinds()
            .into_iter()
            .map(|k| (k, None))
            .collect();
        if let Some(m) = app.slot::<MemoKinds>() {
            out.extend(m.0.iter().copied());
        }
        out
    }
}

/// One remembered unit of a read: the organization, the kind, the slot and the arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub org: Id,
    pub kind: &'static str,
    /// What is computed: one row of the store per organization, kind and slot.
    pub slot: Value,
    /// What decides whether the stored value of the slot still answers (the business date).
    pub args: Value,
}

impl Unit {
    /// A unit of `kind` for `org`: `slot` and `args` as JSON objects.
    pub fn new(org: Id, kind: &'static str, slot: Value, args: Value) -> Unit {
        Unit {
            org,
            kind,
            slot,
            args,
        }
    }

    /// [`Unit::new`] of a typed slot and typed arguments (a module names no key by a string).
    pub fn of<S: Serialize, A: Serialize>(
        org: Id,
        kind: &'static str,
        slot: &S,
        args: &A,
    ) -> Result<Unit> {
        Ok(Unit::new(org, kind, json_of(slot)?, json_of(args)?))
    }
}

/// The arguments of a unit of the business date: the day its value is of (the first read of a day
/// computes it again).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct OfDay {
    pub today: chrono::NaiveDate,
}

/// The typed slot of a stored unit (`None` for a slot of another shape, which is not from this
/// build).
pub fn slot_of<T: DeserializeOwned>(slot: &Value) -> Option<T> {
    // saturate(own_value): the slot of a memo that the program wrote itself; a slot of another
    // shape (another build) is not a slot of this check, so it is recomputed, not read as a default
    serde_json::from_value(slot.clone()).ok()
}

/// What a read does when the stored value of a unit does not hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Miss {
    /// The unit is a computation over the books: in the first phase of a `FAST_OR_COMPUTES` read
    /// the call escalates ([`super::escalation::computing`]), and the server runs it again under a
    /// computation permit.
    Escalate,
    /// The unit reads by key only (a light signal in the refresh after a write): it is computed at
    /// once, in any phase, and remembered.
    Compute,
}

thread_local! {
    /// Whether the unit computation running on this thread asked about the caller ([`personal`]).
    static PERSONAL: Cell<bool> = const { Cell::new(false) };
}

#[cfg(any(test, feature = "test-stubs"))]
thread_local! {
    /// The units computed on this thread that read the rows of another organization
    /// ([`take_unkept`]).
    static UNKEPT: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// The units computed on this thread since the last call that were not kept because they read
/// another organization's rows or made a read nobody classified: `kind slot inputs` (the tests of
/// remembered reads name them).
#[cfg(any(test, feature = "test-stubs"))]
pub fn take_unkept() -> Vec<String> {
    UNKEPT.with(|u| std::mem::take(&mut *u.borrow_mut()))
}

/// The running computation asked about the caller (`SignalScope::caller_can`): its value is the
/// caller's, not «Система»'s, and is not kept.
pub(crate) fn personal() {
    PERSONAL.with(|p| p.set(true));
}

/// The stored row of a unit.
struct Stored {
    args: String,
    stamp: Stamp,
    inputs: String,
    result: String,
}

fn stored(conn: &rusqlite::Connection, unit: &Unit, slot: &str) -> Result<Option<Stored>> {
    if !store::table_exists(conn, tables::READ_MEMOS)? {
        return Ok(None);
    }
    Ok(conn
        .prepare_cached(
            "SELECT args, seq_org, seq_global, build, inputs, result FROM drv_core_read_memos
              WHERE org_id = ?1 AND kind = ?2 AND slot = ?3",
        )?
        .query_row(rusqlite::params![unit.org, unit.kind, slot], |r| {
            Ok(Stored {
                args: r.get(0)?,
                stamp: Stamp {
                    org: Seq::from_stored(r.get(1)?),
                    global: Seq::from_stored(r.get(2)?),
                    build: Build::from_stored(r.get(3)?),
                },
                inputs: r.get(4)?,
                result: r.get(5)?,
            })
        })
        .optional()?)
}

/// The value of `unit`: the stored one while it holds, otherwise computed now by `compute` and
/// remembered by a snapshot read (module docs). `miss` says what a read does when it must compute.
/// An error from `compute` is the error of the call, and nothing is kept.
pub fn remembered<T>(
    ctx: &ReadCtx<'_>,
    unit: &Unit,
    miss: Miss,
    compute: impl Fn(&ReadCtx<'_>) -> Result<T>,
) -> Result<T>
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    if !MemoKinds::of(ctx.app())
        .iter()
        .any(|(k, _)| k.code == unit.kind)
    {
        return Err(Error::internal(format!(
            "запам'ятоване читання «{}» не оголошено: його вид реєструє власник (m.memo)",
            unit.kind
        )));
    }
    let conn = ctx.capture_key();
    let slot = unit.slot.to_string();
    let args = unit.args.to_string();
    if let Some(s) = stored(conn, unit, &slot)?
        && s.args == args
    {
        let inputs = super::inputs_of(&s.inputs)?;
        let kept = match super::check(ctx.app(), conn, &unit.org, s.stamp, &inputs, Bound::Any)? {
            Validity::Current => Some(None),
            Validity::Restamp(now) => Some(Some(now)),
            Validity::Changed(_) => None,
        };
        if let Some(restamp) = kept {
            let value: T = serde_json::from_str(&s.result)?;
            // Taken inside a judgement: it read what this value read.
            super::capture::note_inputs(conn, &inputs);
            super::count(|st| st.memo_hits += 1);
            if super::verify() {
                let (full, _, _) = super::verifying(|| computed(ctx, &unit.org, &compute))?;
                if full != value {
                    return Err(Error::internal(format!(
                        "the remembered read {} {slot} {args} of the organization {} differs from \
                         the computation now: a class of its input changed without a mark (kept \
                         {value:?}, now {full:?})",
                        unit.kind, unit.org
                    )));
                }
            }
            if let Some(now) = restamp {
                super::remember(
                    conn,
                    Remembered::Read(ReadMemo {
                        org: unit.org,
                        kind: unit.kind.to_string(),
                        slot,
                        args,
                        stamp: now,
                        inputs: s.inputs,
                        result: s.result,
                    }),
                );
            }
            return Ok(value);
        }
    }
    if miss == Miss::Escalate {
        // Computing now makes the call a computation (the second phase of an escalating read).
        super::escalation::computing()?;
    }
    let stamp = Stamp::now(ctx.app(), conn, &unit.org)?;
    let (value, inputs, personal) = computed(ctx, &unit.org, &compute)?;
    super::count(|st| st.memo_computes += 1);
    // A value that read another organization's rows (or made a read nobody classified) is never
    // taken (`super::check`), so it is not kept. This is a defect in the classification of a read,
    // which the tests of remembered reads look for (`Stats::memo_unkept`).
    let unkeepable = inputs.iter().any(|i| i.what == super::What::OtherOrgs);
    if unkeepable {
        super::count(|st| st.memo_unkept += 1);
        #[cfg(any(test, feature = "test-stubs"))]
        UNKEPT.with(|u| {
            u.borrow_mut().push(format!(
                "{} {} {}",
                unit.kind,
                unit.slot,
                super::inputs_json(&inputs)
            ));
        });
        tracing::debug!(kind = unit.kind, slot = %unit.slot, "запам'ятоване читання прочитало рядки інших організацій: не зберігається");
    }
    if !personal && !unkeepable {
        super::remember(
            conn,
            Remembered::Read(ReadMemo {
                org: unit.org,
                kind: unit.kind.to_string(),
                slot,
                args,
                stamp,
                inputs: super::inputs_json(&inputs),
                result: serde_json::to_string(&value)?,
            }),
        );
    }
    Ok(value)
}

/// One computation of a unit of `org`, with the input classes it read and whether it asked about
/// the caller. The call's pass memo is set aside while it runs
/// ([`crate::platform::document::posting::memo::CallMemo::isolated`]): if this unit took from it a
/// value that another unit computed, the classes behind that value would be missing from what this
/// unit read.
fn computed<T>(
    ctx: &ReadCtx<'_>,
    org: &Id,
    compute: &impl Fn(&ReadCtx<'_>) -> Result<T>,
) -> Result<(T, BTreeSet<Input>, bool)> {
    let conn = ctx.capture_key();
    let before = PERSONAL.with(|p| p.replace(false));
    let (value, inputs) = super::capture::capturing(conn, org, || {
        crate::platform::document::posting::memo::CallMemo::isolated(ctx, || compute(ctx))
    });
    let personal = PERSONAL.with(|p| p.replace(before));
    Ok((value?, inputs, personal))
}

/// The JSON of a value, for [`MemoKind::recompute`].
pub fn json_of<T: Serialize>(value: &T) -> Result<Value> {
    Ok(serde_json::to_value(value)?)
}

/// Describes every stored value of the database that holds now and differs from its computation now
/// (`ledgerd bases derived check`, the rule `engine.verdicts_current`, the runner of the accounting
/// scenarios after every step). A value holds now if it is from this build, has the arguments a
/// read gives now, and no class of its input changed after its stamp.
pub fn differing(ctx: &ReadCtx<'_>) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for (org, kind, slot) in current(ctx, None)? {
        out.push(format!(
            "запам'ятоване читання «{kind}» {slot} організації {org} чинне, а обчислення зараз дає інше"
        ));
    }
    Ok(out)
}

/// The stored units of `org` (of every organization if `None`) that hold now and differ from their
/// computation now: `(org, kind, slot)`.
pub(crate) fn current(ctx: &ReadCtx<'_>, org: Option<&Id>) -> Result<Vec<(Id, String, String)>> {
    let conn = ctx.capture_key();
    if !store::table_exists(conn, tables::READ_MEMOS)? {
        return Ok(Vec::new());
    }
    type Row = (Id, String, String, String, i64, i64, i64, String, String);
    let rows: Vec<Row> = conn
        .prepare_cached(
            "SELECT org_id, kind, slot, args, seq_org, seq_global, build, inputs, result
               FROM drv_core_read_memos WHERE (?1 IS NULL OR org_id = ?1)
              ORDER BY org_id, kind, slot",
        )?
        .query_map([org], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    let kinds = MemoKinds::of(ctx.app());
    let mut out = Vec::new();
    for (org, kind, slot, args, seq_org, seq_global, build, inputs, result) in rows {
        let stamp = Stamp {
            org: Seq::from_stored(seq_org),
            global: Seq::from_stored(seq_global),
            build: Build::from_stored(build),
        };
        let set = super::inputs_of(&inputs)?;
        if matches!(
            super::check(ctx.app(), conn, &org, stamp, &set, Bound::Any)?,
            Validity::Changed(_)
        ) {
            continue;
        }
        // A kind this build does not know: no read takes it, so there is nothing to compare.
        let Some((k, module)) = kinds.iter().find(|(k, _)| k.code == kind) else {
            continue;
        };
        let slot_json: Value = serde_json::from_str(&slot)?;
        let now = super::verifying(|| {
            let run =
                || crate::platform::acting::as_system(|| (k.recompute)(ctx, &org, &slot_json));
            match module {
                Some(m) => crate::platform::acting::as_module(*m, run),
                None => run(),
            }
        })?;
        let Some((args_now, value_now)) = now else {
            continue;
        };
        // A value for another business date is never given now.
        if serde_json::from_str::<Value>(&args)? != args_now {
            continue;
        }
        let kept: Value = serde_json::from_str(&result)?;
        if kept != value_now {
            out.push((org, kind, slot));
        }
    }
    Ok(out)
}
