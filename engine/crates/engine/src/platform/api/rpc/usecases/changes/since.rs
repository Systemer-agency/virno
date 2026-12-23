//! `changes.since {generation?, cursor?, watch?}` returns what changed in the database after
//! `cursor`, the server build and who has the watched objects open. The client polls it every 3 s
//! in an active window, every 30 s in the background.
//!
//! * Without `cursor`: the current cursor and no changes.
//! * `reset: true` (with no changes and the current cursor): `generation` is not the database's (it
//!   was reset or restored), the cursor is older than the purge of the feed or ahead of the feed,
//!   or more than [`change_feed::MAX_CHANGES`] changes came after it. The client drops its caches,
//!   as after a change of `"*"`.
//! * `build`: the server build ([`crate::app::App::server_build`]); a value different from the
//!   first response means the server was restarted or updated.
//! * `metaHash`: the build of the artifacts and the caller's rights
//!   ([`crate::app::App::meta_hash_of`], `platform::artifacts`). The client keeps the metadata
//!   under it between sessions and requests it again only when it differs. It is absent while the
//!   server warms up (`App::meta_hash_ready`), so the poll never waits for it.
//! * `presence`: for every id of `watch` (at most [`MAX_WATCH`]), the live sessions that have it
//!   open ([`crate::platform::presence::of_objects`]).
//!
//! A read: it writes nothing and does not prolong the session (the server does not count it as
//! activity).
//!
//! **Permissions**: anyone who has logged in can call it, and the response holds only what the
//! caller may see. A change of a document (or of its attachments) of a type without `READ`, and of
//! a catalog item of a type without `CHOOSE`, is left out, as is presence on such an object (the
//! type is read by the id: documents and items are never deleted physically). A kind declared by a
//! module is checked by its id the same way. The other core kinds (`ACCESS`, `POLICY`, `NORMS`, …)
//! are visible to everybody, because the client drops its caches based on them.

use schemars::JsonSchema;
use serde::Serialize;

use crate::error::{Error, Result};
use crate::platform::access::{AccessView, CatAction, DocAction, PermCode};
use crate::platform::api::access::check::stored_object;
use crate::platform::audit::AuditEntity;
use crate::platform::change_feed::{self, FeedChange, Since};
use crate::platform::presence::ObjectPresence;
use crate::usecase::ObjectRef;
use crate::usecase::Query;

/// At most this many objects in `watch`.
pub const MAX_WATCH: usize = 20;

crate::input! {
    #[derive(Debug)]
    pub struct ChangesSinceInput {
        generation: ["trim", "string", {"max_length": 64}],
        cursor: ["integer", {"min_number": 0}],
        watch: {"list_of": ["required", "string", {"max_length": 80}]},
    }
}

// The changes after the cursor. See the module docs: `build` is as in `/health`, `reset` means
// start over, `changes` go oldest first, `presence` follows the order of `watch`. The fields have
// no doc comments: doc comments go into `rpc.discover` as descriptions, and that document is at its
// size budget.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangesSinceOutput {
    pub build: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta_hash: Option<String>,
    pub generation: String,
    pub cursor: i64,
    pub reset: bool,
    pub changes: Vec<FeedChange>,
    pub presence: Vec<ObjectPresence>,
}

pub struct ChangesSince;

/// Whether the caller may see the object with id `id` (a document needs `READ`, a catalog item
/// `CHOOSE`). An id that matches no stored object has nothing to hide.
fn sees(ctx: &dyn crate::InteractiveReads, access: &AccessView, id: &str) -> Result<bool> {
    Ok(match stored_object(ctx, id)? {
        Some(ObjectRef::Document(t)) => access.can_code(&PermCode::document(&t, DocAction::Read)),
        Some(ObjectRef::Catalog(t)) => access.can_code(&PermCode::catalog(&t, CatAction::Choose)),
        Some(ObjectRef::Report(c)) => access.can_code(&PermCode::report(&c)),
        // `stored_object` never returns `ObjectRef::Object`; if it did, the row would stay hidden
        Some(ObjectRef::Object(_)) => false,
        None => true,
    })
}

/// The changes the caller may see (the module doc, «Permissions»).
fn visible(ctx: &dyn crate::InteractiveReads, changes: Vec<FeedChange>) -> Result<Vec<FeedChange>> {
    let access = ctx.access();
    if access.is_all() {
        return Ok(changes);
    }
    let mut out = Vec::with_capacity(changes.len());
    for c in changes {
        // No `_` arm: a new kind of the core decides here who sees its changes.
        let shown = match AuditEntity::parse(&c.entity) {
            Some(AuditEntity::Document | AuditEntity::Catalog | AuditEntity::Attachment) => {
                sees(ctx, access, &c.id)?
            }
            // The client drops its caches by them; the row names no document and no card.
            Some(
                AuditEntity::Organization
                | AuditEntity::Norm
                | AuditEntity::Norms
                | AuditEntity::Setting
                | AuditEntity::Settings
                | AuditEntity::Rates
                | AuditEntity::Period
                | AuditEntity::Closing
                | AuditEntity::User
                | AuditEntity::Role
                | AuditEntity::Access
                | AuditEntity::Base
                | AuditEntity::System
                | AuditEntity::ReportVariant
                | AuditEntity::Account
                | AuditEntity::Policy
                | AuditEntity::DiiaCityStatus
                | AuditEntity::Engine
                | AuditEntity::Report
                | AuditEntity::Reference
                | AuditEntity::UiPrefs,
            ) => true,
            // A kind of a module, of the server (`SESSION`) or `*`: the id may name an object.
            None => sees(ctx, access, &c.id)?,
        };
        if shown {
            out.push(c);
        }
    }
    Ok(out)
}

/// The watched objects the caller may see: `document:<id>` or the id alone (`presence.set`).
fn watchable(ctx: &dyn crate::InteractiveReads, watch: Vec<String>) -> Result<Vec<String>> {
    let access = ctx.access();
    if access.is_all() {
        return Ok(watch);
    }
    let mut out = Vec::with_capacity(watch.len());
    for w in watch {
        // `document:<id>` names the object by its id; an id alone is the id
        let id = match w.rsplit_once(':') {
            Some((_, id)) => id,
            None => w.as_str(),
        };
        if sees(ctx, access, id)? {
            out.push(w);
        }
    }
    Ok(out)
}

impl Query for ChangesSince {
    const NAME: &'static str = "changes.since";
    /// Anyone who has logged in; the content is filtered (the module doc, «Permissions»).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Зміни бази після курсора, збірка, присутність";
    const DETAILS: &'static str = "reset: true — почати спочатку (інша база, чистка, понад 500 змін); build — збірка сервера; metaHash — відбиток метаданих (інший — перечитати їх з ifNoneMatch); watch — до 20 об'єктів.";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("generation", "Покоління бази"),
        ("cursor", "Курсор змін"),
        ("watch", "Об'єкти для присутності"),
    ];
    type Speed = crate::usecase::Fast;
    type Input = ChangesSinceInput;
    type Output = ChangesSinceOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ChangesSinceInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<ChangesSinceOutput> {
        // saturate: an optional parameter: by default no watched objects
        let watch = input.watch.unwrap_or_default();
        if watch.len() > MAX_WATCH {
            return Err(Error::field(
                "watch",
                format!(
                    "Присутність повертається щонайбільше для {MAX_WATCH} об'єктів, а передано {}",
                    watch.len()
                ),
            ));
        }
        let generation = ctx.base_generation()?;
        let other_base = input
            .generation
            .as_deref()
            .is_some_and(|g| !g.is_empty() && g != generation);
        let (cursor, reset, changes) = match input.cursor {
            Some(_) if other_base => (ctx.feed_head()?, true, Vec::new()),
            None => (ctx.feed_head()?, other_base, Vec::new()),
            Some(c) => match ctx.feed_since(c, change_feed::MAX_CHANGES)? {
                Since::Changes { changes, cursor } => (cursor, false, changes),
                Since::Reset { cursor } => (cursor, true, Vec::new()),
            },
        };
        let watch = watchable(ctx, watch)?;
        Ok(ChangesSinceOutput {
            build: ctx.app().server_build().to_string(),
            meta_hash: ctx.app().meta_hash_of(ctx)?,
            generation,
            cursor,
            reset,
            changes: visible(ctx, changes)?,
            presence: ctx.presence_of(&watch, crate::Stamp::now().moment())?,
        })
    }
}
