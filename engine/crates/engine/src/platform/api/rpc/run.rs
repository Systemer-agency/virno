//! Runs the handler of a call: the single use of the proof of access, in the call's transaction,
//! then the calculators and the rules of the books, which [`Executed`] attests. The handler context
//! carries the mark of the checked call (`key::Within`), which lives only inside the proof's call,
//! so the step after the rules runs there too, chosen by the plan kind: `seal::finish` for a call
//! that is kept, [`dry`] for a dry run. A panic in any of them rolls the call back and returns 1006
//! (internal); the process keeps running.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use std::panic::{AssertUnwindSafe, catch_unwind};

use rpc_kit::call::Fingerprint;
use serde_json::{Value, json};

use super::dry_run::{DryRunAnswer, DryRunChange, DryRunPosting};
use super::plan::{CallPlan, Dry, Kind};
use super::tx::{Brand, CallTx};
use super::usecases::doc::DocMovementsGet;
use crate::app::App;
use crate::audit::OpScope;
use crate::ctx::{Change, ChangeMark, WriteCtx};
use crate::error::{Error, PointerForm, Result};
use crate::platform::access::AccessView;
use crate::platform::api::access::key;
use crate::usecase::{Granted, Query};

/// Proof that a call's handler ran in transaction `'id`, followed by the calculators and the rules
/// of the books for every recorder it changed. The last step of the call takes it (`seal::finish`,
/// [`dry`]). Made only by [`handler`]; neither `Clone`, `Copy` nor `Default`.
pub struct Executed<'c, 'id> {
    ctx: WriteCtx<'c>,
    answer: Value,
    method: &'c str,
    start: ChangeMark,
    changed_rows: u64,
    fingerprint: Option<Fingerprint>,
    brand: Brand<'id>,
}

/// What the last step of a call reads of [`Executed`].
pub(super) struct Done<'c, 'id> {
    pub(super) ctx: WriteCtx<'c>,
    pub(super) answer: Value,
    pub(super) method: &'c str,
    /// The connection's row counters at the start of the handler.
    pub(super) start: ChangeMark,
    /// The rows the call itself changed (before the journal and the stored answer).
    pub(super) changed_rows: u64,
    /// The fingerprint of the proof's params, for the stored response of a repeat.
    pub(super) fingerprint: Option<Fingerprint>,
    pub(super) brand: Brand<'id>,
}

impl<'c, 'id> Executed<'c, 'id> {
    pub(super) fn into_parts(self) -> Done<'c, 'id> {
        Done {
            ctx: self.ctx,
            answer: self.answer,
            method: self.method,
            start: self.start,
            changed_rows: self.changed_rows,
            fingerprint: self.fingerprint,
            brand: self.brand,
        }
    }
}

/// The answer of a dry run: no way from it to a commit, only `CallTx::rollback_with`.
pub struct DryOutcome {
    answer: Value,
}

impl DryOutcome {
    /// The answer.
    pub fn answer(self) -> Value {
        self.answer
    }
}

/// Runs the call of proof `granted` in transaction `tx` under plan `plan`: the handler with the
/// proof's params (as the module of its method), the calculators and the rules of the books, then
/// `last`, the step for the plan kind (`seal::finish`, [`dry`]). `view` holds the actor's
/// permissions that the handler reads. An error from any of these carries the pointers of the
/// params document.
pub(super) fn handler<'id, K: Kind, T>(
    app: &App,
    granted: Granted<'_>,
    tx: &CallTx<'id>,
    view: &AccessView,
    plan: &CallPlan<K>,
    last: impl for<'c> FnOnce(Executed<'c, 'id>, &CallPlan<K>) -> Result<T>,
) -> Result<T> {
    let method = granted.method();
    let name = method.name();
    let actor = *granted.actor();
    let pointers = PointerForm::of(name, granted.params());
    let scope = plan.operation().map(|op| OpScope {
        method: name.to_string(),
        kind: method.ext().kind(app, name),
        title: None,
        params: crate::audit::redact::redact(
            name,
            granted.params(),
            &method.ext().secret_params,
            &app.hooks.audit_files,
        )
        .to_string(),
        description: method
            .info()
            .description
            .split(';')
            .next()
            // saturate: a name without «;» is the name itself
            .unwrap_or(name)
            .trim()
            .to_string(),
        request_id: op.request.as_ref().map(|r| r.as_str().to_string()),
    });
    // The fingerprint for the stored response of a repeat is taken from the proof's params.
    let fingerprint = plan.replay().map(|_| Fingerprint::of(granted.params()));
    // The single use of the proof: the handler with the params that the access check saw. A context
    // inside it carries the mark of this checked call and its actor, so its code may call methods
    // (`call_method`) for that actor, and the mark ends with the call. `CallMemo` is the memory of
    // this call: the names it reads once.
    let memo = crate::platform::memo::CallMemo::new();
    let outcome = granted.run(|inside, call| {
        let within = key::within(inside, actor);
        let mut ctx = WriteCtx::with_actor(app, tx, actor)
            .with_view(view)
            .with_memo(&memo)
            .within(&within);
        if let Some(scope) = scope {
            ctx.begin_op(scope);
        }
        let start = ChangeMark::now(tx);
        caught(
            name,
            AssertUnwindSafe(|| {
                // What the handler writes directly is written by the module of the method
                // (`engine.info_written_by_owner`).
                let answer = {
                    let _perf = store::perf::span("call:handler");
                    ctx.as_module(&method.ext().module, |c| call.invoke(c))?
                };
                {
                    let _perf = store::perf::span("call:calculators");
                    ctx.run_calculators()?;
                }
                // The rules of the books for every recorder the call changed (1008 rolls the
                // whole call back).
                {
                    let _perf = store::perf::span("call:invariants");
                    ctx.check_invariants()?;
                }
                let changed_rows = start.kept_since(tx);
                last(
                    Executed {
                        ctx,
                        answer,
                        method: name,
                        start,
                        changed_rows,
                        fingerprint,
                        brand: tx.brand(),
                    },
                    plan,
                )
            }),
        )
    });
    outcome.map_err(|e| e.with_pointers(pointers))
}

/// Runs `f`; its panic becomes an internal error of the call (the process keeps running).
fn caught<T>(method: &str, f: AssertUnwindSafe<impl FnOnce() -> Result<T>>) -> Result<T> {
    match catch_unwind(f) {
        Ok(r) => r,
        Err(panic) => {
            let text = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
                // saturate: a panic without its own text is reported as an unknown error
                .unwrap_or_else(|| "невідома помилка".to_string());
            // The panic text is a developer message (often English): it goes to the server log,
            // the user gets a Ukrainian explanation.
            tracing::error!(method, "handler panicked: {text}");
            Err(Error::internal(format!(
                "збій обробника методу «{method}». Зміни скасовано, подробиці — у журналі сервера"
            )))
        }
    }
}

/// The last step of a dry run: builds its response ([`dry_run_result`]); nothing it writes is kept.
pub(super) fn dry(executed: Executed<'_, '_>, _plan: &CallPlan<Dry>) -> Result<DryOutcome> {
    let mut done = executed.into_parts();
    let (answer, _) = dry_run_result(&mut done.ctx, done.answer)?;
    Ok(DryOutcome { answer })
}

/// A dry run response: the method's result, the objects it would change, and the GL entries and
/// register movements of every document it would save or post (`doc.movements.get` inside the
/// transaction that is rolled back afterwards).
///
/// For a read-only agent token the response names only the document the call tries. The movements
/// are read by a nested `doc.movements.get`, whose key checks no permission, so a posting that
/// changed another document would show that document to the token without a check of its `READ`. No
/// posting on the closed list does this today; the guard keeps it that way if one ever does.
fn dry_run_result(ctx: &mut WriteCtx<'_>, result: Value) -> Result<(Value, Vec<Change>)> {
    let mut changes: Vec<Change> = ctx.changes().to_vec();
    if reads_only(ctx) {
        changes = of_the_tried(changes, result["id"].as_str());
    }
    let mut documents: Vec<String> = Vec::new();
    for c in &changes {
        if c.entity == "DOCUMENT" && !documents.contains(&c.id) {
            documents.push(c.id.clone());
        }
    }
    let mut postings = Vec::new();
    for id in documents {
        let Ok(doc_id) = kernel::Id::parse(&id) else {
            continue;
        };
        let Some(doc) = ctx.document_opt(&doc_id)? else {
            continue;
        };
        let label = ctx.document_label(&doc);
        let movements = match ctx.app().rpc_method(DocMovementsGet::NAME) {
            Some(_) => ctx.call_handler(DocMovementsGet::NAME, json!({"id": id}))?,
            None => Value::Null,
        };
        postings.push(DryRunPosting {
            document: id,
            label,
            status: doc.status,
            gl: rows(&movements, "gl"),
            registers: rows(&movements, "registers"),
        });
    }
    let answer = DryRunAnswer {
        dry_run: true,
        result,
        changes: changes
            .into_iter()
            .map(|c| DryRunChange {
                entity: c.entity,
                id: c.id,
                action: c.action,
            })
            .collect(),
        postings,
    };
    Ok((serde_json::to_value(answer)?, Vec::new()))
}

/// The rows `key` of an answer of `doc.movements.get`; a build without the method shows none.
fn rows(movements: &Value, key: &str) -> Value {
    let rows = &movements[key];
    if rows.is_null() {
        json!([])
    } else {
        rows.clone()
    }
}

/// The call is made with an agent token of reading (`READ`): a dry run open to it by the closed
/// list (`EngineExt::read_token_dry_run`).
fn reads_only(ctx: &WriteCtx<'_>) -> bool {
    ctx.actor()
        .agent
        .as_ref()
        .is_some_and(|g| g.access == crate::users::TokenAccess::Read)
}

/// Keeps the changes of document `tried` (the one the call tries) and of non-documents; a change of
/// any other document is dropped, and so are all document changes if the response names no
/// document.
fn of_the_tried(changes: Vec<Change>, tried: Option<&str>) -> Vec<Change> {
    changes
        .into_iter()
        .filter(|c| c.entity != "DOCUMENT" || Some(c.id.as_str()) == tried)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(entity: &str, id: &str) -> Change {
        Change::new(entity, id, "SAVED")
    }

    /// A read token's dry run response names only the tried document: another document that a
    /// posting changed is not shown, while things that are not documents are.
    #[test]
    fn a_dry_run_of_reading_shows_only_the_tried_document() {
        let changes = vec![
            change("DOCUMENT", "d-1"),
            change("DOCUMENT", "d-2"),
            change("catalog_item", "c-1"),
            change("DOCUMENT", "d-1"),
        ];
        let kept: Vec<String> = of_the_tried(changes.clone(), Some("d-1"))
            .iter()
            .map(|c| format!("{}:{}", c.entity, c.id))
            .collect();
        assert_eq!(kept, ["DOCUMENT:d-1", "catalog_item:c-1", "DOCUMENT:d-1"]);
        let none: Vec<String> = of_the_tried(changes, None)
            .iter()
            .map(|c| format!("{}:{}", c.entity, c.id))
            .collect();
        assert_eq!(none, ["catalog_item:c-1"]);
    }
}
