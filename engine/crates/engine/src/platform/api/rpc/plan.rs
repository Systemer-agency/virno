//! The plan of a call: what a call does with the database, the journal and a repeat. A pure
//! function of the method's description and the dispatcher's params decides it once, before the
//! transaction, and a table of cases checks it without a database.
//!
//! The kind of call is the type of its plan: [`CallPlan<Commit>`] or [`CallPlan<Dry>`] (`dryRun`).
//! Later steps take the plan of their kind: a call's stored response, journal and feed are written
//! only under a [`Commit`] plan (`seal::finish`), a dry run response is made only under a [`Dry`]
//! plan (`run::dry`), and a dry run has no way to a commit.

use std::marker::PhantomData;

use rpc_kit::call::{Keep, RequestId};

use super::options::DispatchParams;
use crate::error::{Error, Result};
use crate::usecase::{AuditPolicy, Effect, MethodInfo, ReplayPolicy, Runs};

/// The lock of a call's transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    /// A deferred transaction: a snapshot a parallel write does not block (a read).
    Snapshot,
    /// `BEGIN IMMEDIATE`: takes the database write lock first, then does everything else.
    Write,
    /// `BEGIN IMMEDIATE` of a trial of a given rank (a [`crate::usecase::Trial`] by its class; a
    /// dry run is interactive). It takes the write lock like a write, but while it waits for it, it
    /// counts as a trial, not a writer: only a trial of a lower rank yields to it
    /// (`platform::writers::Rank`).
    Trial(crate::platform::writers::Rank),
}

impl Lock {
    /// Whether the call takes the database write lock (`BEGIN IMMEDIATE`).
    pub fn writes(self) -> bool {
        matches!(self, Lock::Write | Lock::Trial(_))
    }
}

/// A call that is kept: committed when it succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Commit;

/// A dry run (`dryRun: true`): every check runs, then everything is rolled back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dry;

mod sealed {
    /// The kinds of a call: [`super::Commit`] and [`super::Dry`] only.
    pub trait Kind {}
    impl Kind for super::Commit {}
    impl Kind for super::Dry {}
}

/// The kind of a call: [`Commit`] or [`Dry`], nothing else.
pub trait Kind: sealed::Kind {}
impl Kind for Commit {}
impl Kind for Dry {}

/// A repeat of a call by its `requestId`: the identifier and what the method keeps of its response
/// (for a response with a secret, the message that rejects a repeat).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replay {
    request: RequestId,
    keep: Keep<&'static str>,
}

impl Replay {
    /// The `requestId` of the call.
    pub fn request(&self) -> &RequestId {
        &self.request
    }

    /// What the method keeps of its answer.
    pub fn keep(&self) -> Keep<&'static str> {
        self.keep
    }
}

/// What a call of kind `K` does with the database, the journal and a repeat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallPlan<K: Kind> {
    lock: Lock,
    replay: Option<Replay>,
    operation: Option<Operation>,
    feed: bool,
    /// The method may change what it keeps (`x-effect` other than `NONE`, a handler that writes).
    changes: bool,
    kind: PhantomData<K>,
}

/// The change journal operation that a call is ([`CallPlan::operation`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Operation {
    /// The method's journal policy.
    pub audit: AuditPolicy,
    /// The `requestId` the call came with: it names the operation, also for a call that is not
    /// repeated by it (a dry run, a method that changes nothing).
    pub request: Option<RequestId>,
}

impl<K: Kind> CallPlan<K> {
    /// The lock of the call's transaction.
    pub fn lock(&self) -> Lock {
        self.lock
    }

    /// The repeat by `requestId`: a writing call that changes something, outside a dry run.
    pub fn replay(&self) -> Option<&Replay> {
        self.replay.as_ref()
    }

    /// The change journal operation: every call except a read has one.
    pub fn operation(&self) -> Option<&Operation> {
        self.operation.as_ref()
    }

    /// Whether the call writes the feed of the changes when it changed rows: a kept call that
    /// changes something, except the seeding of the demo data.
    pub fn feed(&self) -> bool {
        self.feed
    }

    /// Whether the method declares that it may keep changes (`x-effect` other than `NONE`, a
    /// handler that writes): a call of one that does not and kept rows breaks its declaration
    /// (`seal::finish`).
    pub fn declares_changes(&self) -> bool {
        self.changes
    }
}

/// A call plan, by its kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Planned {
    /// A call that is kept when it succeeds.
    Commit(CallPlan<Commit>),
    /// A dry run.
    Dry(CallPlan<Dry>),
    /// The database is recreated (and the demo data seeded) as one unit ([`Runs::ResetBase`]): the
    /// core's registration assigns this to `system.reset`.
    Reset,
}

// All steps of the dispatcher stay at one level of abstraction.
#[deny(clippy::too_many_lines, clippy::cognitive_complexity)]
impl Planned {
    /// The plan of a call of method `info` with the dispatcher params `options`. `effect` is the
    /// method's effect (`x-effect`); `seeding` says whether it is a method of the module that seeds
    /// the demo data (a seeded database is the same every time, so no feed). A `dryRun` of a method
    /// that changes neither data nor the books is a 1001 error on the field.
    pub fn of(
        info: &MethodInfo,
        effect: Effect,
        options: &DispatchParams,
        seeding: bool,
    ) -> Result<Planned> {
        // A reset is never a dry run (its effect is `ADMIN` anyway): it recreates the database
        // outside a call transaction, so there is nothing to roll back.
        let resets = info.ext.runs == Runs::ResetBase;
        // A method of the new traits declares who may dry-run it (`Command::DRY_RUN`; never a
        // `Query`).
        if options.dry_run
            && info.ext.dry_run == Some(crate::usecase::DryRun::Never)
            && matches!(effect, Effect::Data | Effect::Ledger)
        {
            return Err(Error::field(
                "dryRun",
                format!(
                    "Пробний запуск (dryRun) методу «{}» не передбачено: метод його не дозволяє",
                    info.name
                ),
            ));
        }
        if options.dry_run && (resets || !matches!(effect, Effect::Data | Effect::Ledger)) {
            return Err(Error::field(
                "dryRun",
                format!(
                    "Пробний запуск (dryRun) є лише для методів, що змінюють дані чи облік (x-effect DATA, LEDGER); метод «{}» — {}",
                    info.name,
                    effect.code()
                ),
            ));
        }
        if resets {
            return Ok(Planned::Reset);
        }
        // What the handler is (it reads inside a dry run), set by the engine; not the published
        // `read_only`, which a module could change on a writing handler.
        let read_only = info.ext.reads;
        // A trial (`crate::usecase::Trial`: a preview, a check that rebuilds what it checks) runs
        // on the trial executor, that is, on the writer, so it takes the write lock like a writing
        // call. A deferred read that then writes would fail immediately with `SQLITE_BUSY_SNAPSHOT`
        // if another connection had committed since its snapshot.
        let lock = if let Some(class) = info.ext.trial {
            Lock::Trial(crate::platform::writers::Rank::of(class))
        } else if options.dry_run && !read_only {
            Lock::Trial(crate::platform::writers::Rank::Interactive)
        } else if !read_only {
            Lock::Write
        } else {
            Lock::Snapshot
        };
        let operation = (!read_only).then(|| Operation {
            audit: info.ext.audit,
            request: options.request_id.clone(),
        });
        let changes = !read_only && effect != Effect::None;
        if options.dry_run {
            return Ok(Planned::Dry(CallPlan {
                lock,
                replay: None,
                operation,
                feed: false,
                changes,
                kind: PhantomData,
            }));
        }
        // `requestId` of a writing call that changes something: a repeat returns the stored first
        // result
        let replay = options
            .request_id
            .clone()
            .filter(|_| changes)
            .map(|request| Replay {
                request,
                keep: match info.ext.replay {
                    ReplayPolicy::Store => Keep::Answer,
                    ReplayPolicy::Refuse(message) => Keep::Secret(message),
                },
            });
        // The change feed (`crate::platform::change_feed`) gets a committed call that keeps what it
        // changed, except the seeding of the demo data (a seeded database is the same every time);
        // a dry run, a failed call and a read write nothing.
        Ok(Planned::Commit(CallPlan {
            lock,
            replay,
            operation,
            feed: changes && !seeding,
            changes,
            kind: PhantomData,
        }))
    }

    /// The plan of a step of a computation done in parts (`job.step` of a task of a
    /// [`crate::usecase::Computation`], `App::computes`): a trial with the rank of a computation,
    /// which writes no feed (its task's cursor is the state of the queue). It waits for the write
    /// lock as a computation, so a preview a user is waiting for never waits behind it.
    pub fn of_computation(self) -> Planned {
        match self {
            Planned::Commit(plan) => Planned::Commit(CallPlan {
                lock: Lock::Trial(crate::platform::writers::Rank::Computation),
                feed: false,
                ..plan
            }),
            other @ (Planned::Dry(_) | Planned::Reset) => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::usecase::raw_info;

    /// An engine method as the table needs it.
    #[derive(Clone, Copy)]
    struct M {
        read_only: bool,
        trial: bool,
        audit: AuditPolicy,
        replay: ReplayPolicy,
        runs: Runs,
    }

    const WRITE: M = M {
        read_only: false,
        trial: false,
        audit: AuditPolicy::Auto,
        replay: ReplayPolicy::Store,
        runs: Runs::Handler,
    };
    const READ: M = M {
        read_only: true,
        trial: false,
        audit: AuditPolicy::Skip,
        ..WRITE
    };
    const SECRET: M = M {
        replay: ReplayPolicy::Refuse("Відповідь містить секрет"),
        ..WRITE
    };
    const WRITING_READ: M = M {
        trial: true,
        ..READ
    };
    const RESET: M = M {
        runs: Runs::ResetBase,
        ..WRITE
    };
    const UNJOURNALED: M = M {
        audit: AuditPolicy::Skip,
        ..WRITE
    };

    fn info(m: M) -> MethodInfo {
        let mut info = raw_info("test.call", "Виклик", crate::usecase::Access::Public);
        info.ext.read_only = m.read_only;
        info.ext.reads = m.read_only;
        info.ext.trial = m.trial.then_some(crate::usecase::TrialClass::Interactive);
        info.ext.audit = m.audit;
        info.ext.replay = m.replay;
        info.ext.runs = m.runs;
        info
    }

    fn options(request: Option<&str>, dry_run: bool) -> DispatchParams {
        let mut params = json!({});
        if let Some(r) = request {
            params["requestId"] = json!(r);
        }
        if dry_run {
            params["dryRun"] = json!(true);
        }
        DispatchParams::take(params).unwrap().1
    }

    /// A plan in short: the kind, the lock, the repeat (its `requestId` and what is kept), the
    /// journal operation (its policy and the `requestId` that names it) and the feed.
    fn said(p: &Planned) -> String {
        fn fields<K: Kind>(kind: &str, p: &CallPlan<K>) -> String {
            let replay = p.replay().map_or("-".to_string(), |r| match r.keep() {
                Keep::Answer => format!("{}:answer", r.request()),
                Keep::Secret(_) => format!("{}:secret", r.request()),
            });
            let op = p.operation().map_or("-".to_string(), |o| {
                format!(
                    "{:?}:{}",
                    o.audit,
                    o.request.as_ref().map_or("-", RequestId::as_str)
                )
            });
            format!(
                "{kind} {:?} replay={replay} op={op} feed={}",
                p.lock(),
                p.feed()
            )
        }
        match p {
            Planned::Commit(p) => fields("commit", p),
            Planned::Dry(p) => fields("dry", p),
            Planned::Reset => "reset".to_string(),
        }
    }

    /// The table of plans: every decision about a call, made from its method's description and the
    /// dispatcher's params, without a database.
    #[test]
    fn the_plan_of_a_call_is_decided_by_its_method_and_its_params() {
        /// (method, effect, requestId, dryRun, seeding, the plan)
        type Case = (M, Effect, Option<&'static str>, bool, bool, &'static str);
        let cases: &[Case] = &[
            (
                WRITE,
                Effect::Data,
                None,
                false,
                false,
                "commit Write replay=- op=Auto:- feed=true",
            ),
            (
                WRITE,
                Effect::Data,
                Some("r-1"),
                false,
                false,
                "commit Write replay=r-1:answer op=Auto:r-1 feed=true",
            ),
            (
                WRITE,
                Effect::Ledger,
                Some("r-1"),
                false,
                false,
                "commit Write replay=r-1:answer op=Auto:r-1 feed=true",
            ),
            // An answer with a secret: the repeat keeps only the call.
            (
                SECRET,
                Effect::Admin,
                Some("r-1"),
                false,
                false,
                "commit Write replay=r-1:secret op=Auto:r-1 feed=true",
            ),
            (
                UNJOURNALED,
                Effect::Preferences,
                None,
                false,
                false,
                "commit Write replay=- op=Skip:- feed=true",
            ),
            // Demo data seeding writes no feed.
            (
                WRITE,
                Effect::Data,
                Some("r-1"),
                false,
                true,
                "commit Write replay=r-1:answer op=Auto:r-1 feed=false",
            ),
            // A writing method that changes nothing (`x-effect: NONE`): the write lock, no repeat,
            // no feed; the `requestId` names its operation.
            (
                WRITE,
                Effect::None,
                Some("r-1"),
                false,
                false,
                "commit Write replay=- op=Auto:r-1 feed=false",
            ),
            // A read: a snapshot, no repeat, no operation, no feed.
            (
                READ,
                Effect::None,
                Some("r-1"),
                false,
                false,
                "commit Snapshot replay=- op=- feed=false",
            ),
            // A trial takes the write lock, waiting for it as a trial.
            (
                WRITING_READ,
                Effect::None,
                None,
                false,
                false,
                "commit Trial(Interactive) replay=- op=- feed=false",
            ),
            // `dryRun` is always a dry run: no repeat, no feed
            (
                WRITE,
                Effect::Data,
                None,
                true,
                false,
                "dry Trial(Interactive) replay=- op=Auto:- feed=false",
            ),
            (
                WRITE,
                Effect::Ledger,
                Some("r-1"),
                true,
                false,
                "dry Trial(Interactive) replay=- op=Auto:r-1 feed=false",
            ),
            (
                SECRET,
                Effect::Data,
                Some("r-1"),
                true,
                true,
                "dry Trial(Interactive) replay=- op=Auto:r-1 feed=false",
            ),
            (
                READ,
                Effect::Data,
                None,
                true,
                false,
                "dry Snapshot replay=- op=- feed=false",
            ),
            // `system.reset`: the plan that the core's registration gives it
            (RESET, Effect::Admin, None, false, false, "reset"),
            (RESET, Effect::Admin, Some("r-1"), false, false, "reset"),
        ];
        for (m, effect, request, dry_run, seeding, want) in cases {
            let plan =
                Planned::of(&info(*m), *effect, &options(*request, *dry_run), *seeding).unwrap();
            assert_eq!(
                said(&plan),
                *want,
                "{effect:?} {request:?} dryRun={dry_run}"
            );
        }
    }

    /// `dryRun` is a plan of a dry run or a refusal, never a call that is kept.
    #[test]
    fn a_dry_run_is_always_dry() {
        let effects = [
            Effect::None,
            Effect::Preferences,
            Effect::Data,
            Effect::Ledger,
            Effect::Reporting,
            Effect::Admin,
            Effect::External,
        ];
        for m in [WRITE, READ, SECRET, WRITING_READ, UNJOURNALED, RESET] {
            for effect in effects {
                for request in [None, Some("r-1")] {
                    for seeding in [false, true] {
                        let plan = Planned::of(&info(m), effect, &options(request, true), seeding);
                        match (effect, plan, m.runs) {
                            (Effect::Data | Effect::Ledger, Ok(Planned::Dry(p)), Runs::Handler) => {
                                assert!(p.replay().is_none() && !p.feed());
                            }
                            // A reset is rejected regardless of its effect.
                            (_, Err(Error::Validation { messages }), _) => {
                                assert_eq!(messages[0].field, "dryRun");
                                assert_eq!(
                                    messages[0].message,
                                    format!(
                                        "Пробний запуск (dryRun) є лише для методів, що змінюють дані чи облік (x-effect DATA, LEDGER); метод «test.call» — {}",
                                        effect.code()
                                    )
                                );
                            }
                            (effect, plan, _) => panic!("{effect:?}: {plan:?}"),
                        }
                    }
                }
            }
        }
    }
}
