//! Service writes: journal operations that are not method calls (a database event, a user event, a
//! password set by the server, an export of personal data after the read that returned the file),
//! each in a separate transaction, [`ServiceTx`]. It is not a call transaction: with no handler,
//! movements or entries, there is nothing for the calculators and the rules of the books to check.
//! It commits only with its own [`ServiceWrite`], which only the writes of this module give. A call
//! transaction takes no `ServiceWrite` (`CallTx::commit` takes `Sealed`), so a service write never
//! commits anything of a call, least of all of a dry run.

// All steps of the dispatcher stay at one level of abstraction.
#![deny(clippy::too_many_lines, clippy::cognitive_complexity)]

use std::marker::PhantomData;

use rusqlite::Connection;
use serde_json::Value;

use super::plan::Lock;
use super::tx::Inner;
use crate::app::App;
use crate::audit::export::{self, Export};
use crate::audit::{AuditEntry, OpScope};
use crate::ctx::{Actor, WriteCtx};
use crate::error::Result;

/// The receipt of a read that returned a file of personal data (`Receipt::File`): what
/// [`App::record_export`] writes to the journal before the file is handed over. Made only by the
/// dispatcher, on the reader of the read.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportReceipt {
    method: String,
    record: export::ExportRecord,
    request_id: Option<String>,
}

/// The brand of one service transaction: an invariant lifetime, as of a call (`tx::Brand`).
type Brand<'id> = PhantomData<fn(&'id ()) -> &'id ()>;

/// The transaction of one service write, branded `'id` like the transaction of a call
/// ([`ServiceTx::scope`]): under the write lock at the top level, a savepoint inside an open
/// transaction.
pub struct ServiceTx<'id> {
    inner: Inner<'id>,
    brand: Brand<'id>,
}

/// Proof that a service write was made in transaction `'id`; the only value [`ServiceTx::commit`]
/// takes. Made only by the writes of this module.
pub struct ServiceWrite<'id>(Brand<'id>);

/// How the body of [`ServiceTx::scope`] ends its transaction: made only by [`ServiceTx::commit`].
pub struct ServiceEnd<'id, R> {
    value: R,
    _brand: Brand<'id>,
}

impl ServiceTx<'_> {
    /// Opens the transaction of a service write and runs `body` in it: the body commits it with
    /// [`ServiceTx::commit`]; an error of the body rolls it back.
    pub fn scope<R>(
        conn: &mut Connection,
        body: impl for<'id> FnOnce(&ServiceTx<'id>) -> Result<ServiceEnd<'id, R>>,
    ) -> Result<R> {
        let tx = ServiceTx {
            inner: Inner::begin(conn, Lock::Write)?,
            brand: PhantomData,
        };
        // An error drops the transaction, which rolls it back.
        let ServiceEnd { value, .. } = body(&tx)?;
        tx.inner.commit()?;
        Ok(value)
    }
}

impl<'id> ServiceTx<'id> {
    /// Commits the service write `write` of this transaction, answering `value`.
    pub fn commit<R>(&self, write: ServiceWrite<'id>, value: R) -> ServiceEnd<'id, R> {
        let ServiceWrite(brand) = write;
        ServiceEnd {
            value,
            _brand: brand,
        }
    }

    /// A write context of `actor` on this transaction, for a service write.
    fn ctx<'a>(&'a self, app: &'a App, actor: &'a Actor) -> WriteCtx<'a> {
        WriteCtx::with_actor(app, self.inner.conn(), actor)
    }

    /// The proof of a service write made in this transaction.
    fn written(&self) -> ServiceWrite<'id> {
        ServiceWrite(self.brand)
    }
}

impl App {
    /// Writes one operation of group `base` with one record of entity `base` (the server's reset,
    /// restore, rename…, or the first operation of a rebuilt journal), in its own transaction under
    /// the write lock (a savepoint inside an open transaction). `details` gets `previousHead` if
    /// the caller puts it there.
    pub fn write_base_event(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        method: &str,
        action: &str,
        details: Value,
    ) -> Result<()> {
        ServiceTx::scope(conn, |tx| {
            let mut ctx = tx.ctx(self, actor);
            ctx.begin_op(OpScope {
                method: method.to_string(),
                kind: crate::audit::AuditKind::Base,
                title: Some(crate::audit::kinds::action_label(
                    crate::audit::AuditEntity::Base.code(),
                    action,
                )),
                params: crate::audit::redact::redact(
                    method,
                    &details,
                    &self
                        .rpc_method(method)
                        .map(|m| m.ext().secret_params.clone())
                        // saturate: an action of the server that is no method of the engine
                        // declares no secret params
                        .unwrap_or_default(),
                    &self.hooks.audit_files,
                )
                .to_string(),
                description: crate::audit::kinds::action_label(
                    crate::audit::AuditEntity::Base.code(),
                    action,
                ),
                request_id: None,
            });
            ctx.audit_entry(AuditEntry {
                action,
                entity: crate::audit::AuditEntity::Base.into(),
                entity_id: String::new(),
                object_type: String::new(),
                label: "База".into(),
                org: None,
                version: None,
                details,
            })?;
            ctx.finish_audit()?;
            Ok(tx.commit(tx.written(), ()))
        })
    }

    /// What read `method` with `params` exported (`export`), decided on the connection of the read
    /// (a reader): the export receipt if the export carries personal data
    /// ([`crate::audit::export`]), otherwise `None`, and then the writer is never touched
    /// (`Receipt::File`).
    pub(crate) fn export_receipt(
        &self,
        conn: &Connection,
        method: &str,
        export: &Export,
        params: &Value,
        request_id: Option<&str>,
    ) -> Result<Option<ExportReceipt>> {
        Ok(
            export::resolve(self, conn, export, params)?.map(|record| ExportReceipt {
                method: method.to_string(),
                record,
                request_id: request_id.map(str::to_string),
            }),
        )
    }

    /// Records the export of a read by `actor` (its [`ExportReceipt`]): one operation of group
    /// `personal_export` with one record of the document, the report or the catalog item, in its
    /// own short transaction under the write lock, before the file is handed over. If the record
    /// fails, the call fails with that error.
    pub fn record_export(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        receipt: &ExportReceipt,
    ) -> Result<()> {
        let ExportReceipt {
            method,
            record,
            request_id,
        } = receipt;
        ServiceTx::scope(conn, |tx| {
            let mut ctx = tx.ctx(self, actor);
            ctx.begin_op(OpScope {
                method: method.clone(),
                kind: export::KIND,
                title: Some(record.title.clone()),
                params: record.details.to_string(),
                description: export::KIND.label().to_string(),
                request_id: request_id.clone(),
            });
            ctx.audit_entry(AuditEntry {
                action: export::ACTION,
                entity: record.entity,
                entity_id: record.entity_id.clone(),
                object_type: record.object_type.clone(),
                label: record.label.clone(),
                org: record.org,
                version: None,
                details: record.details.clone(),
            })?;
            ctx.finish_audit()?;
            Ok(tx.commit(tx.written(), ()))
        })
    }

    /// Calls [`WriteCtx::set_password_with_reason`] as `actor`, in a separate operation titled
    /// `reason` (the server: `auth.password.set`, `ledgerd user set-password`) and in its own
    /// transaction under the write lock (a savepoint inside an open transaction).
    #[expect(
        clippy::too_many_arguments,
        reason = "the connection, who and by which method, whose password, the password, why and whether only a first one"
    )]
    pub fn set_user_password_as(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        method: &str,
        user_id: &kernel::Id,
        password: &str,
        reason: &str,
        only_unset: bool,
    ) -> Result<crate::users::User> {
        ServiceTx::scope(conn, |tx| {
            let mut ctx = tx.ctx(self, actor);
            ctx.begin_op(OpScope {
                method: method.to_string(),
                kind: crate::audit::AuditKind::Users,
                title: Some(reason.to_string()),
                params: "{}".into(),
                description: crate::audit::kinds::action_label(
                    crate::audit::AuditEntity::User.code(),
                    "PASSWORD_SET",
                ),
                request_id: None,
            });
            let user = ctx.set_password_with_reason(user_id, password, reason, only_unset)?;
            ctx.finish_audit()?;
            Ok(tx.commit(tx.written(), user))
        })
    }

    /// Writes a server user's operation (login, logout, an ended session) into the database journal
    /// on behalf of `actor`, in its own transaction under the write lock (a savepoint inside an
    /// open transaction).
    pub fn write_user_event(
        &self,
        conn: &mut Connection,
        actor: &Actor,
        method: &str,
        user_id: &kernel::Id,
        action: &str,
        details: Value,
    ) -> Result<()> {
        ServiceTx::scope(conn, |tx| {
            let mut ctx = tx.ctx(self, actor);
            ctx.begin_op(OpScope {
                method: method.to_string(),
                kind: crate::audit::AuditKind::Users,
                title: None,
                params: "{}".into(),
                description: crate::audit::kinds::action_label(
                    crate::audit::AuditEntity::User.code(),
                    action,
                ),
                request_id: None,
            });
            ctx.record_session_event(user_id, action, details)?;
            ctx.finish_audit()?;
            Ok(tx.commit(tx.written(), ()))
        })
    }
}
