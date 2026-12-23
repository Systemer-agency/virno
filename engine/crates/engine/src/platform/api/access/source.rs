//! Where an actor's permission view comes from: a [`RoleSource`] reads the database role rows and
//! the user's roles, and the catalog's pure function (`AccessView::of_rows`) turns them into an
//! [`AccessView`].
//!
//! * «Система» (`Actor::system()`: console commands, seeders, accounting scenarios without `user:`)
//!   has every permission ([`App::system_view`]).
//! * A human user and a user's agent token get the view of the user's roles; `access::authorize`
//!   checks the token level on top of it.
//! * **Without a role store** (no [`RoleSource`]: an application without the accounting core, a
//!   test), or with a source that returns `None`, every user is «Адміністратор».
//!
//! The core registers the role store (`platform::access::store::StoreSource`, with the `access.*`
//! methods) as the source: a user has the roles from `pri_core_access_user_roles` of the database,
//! and a user without roles has none of the permissions. The store caches views by «database
//! location + generation + `access.version` + user» ([`RoleSource::view`]); the dispatcher asks
//! [`App::access_view`] once per call.

use std::sync::Arc;

use rusqlite::Connection;

use crate::app::{App, AppBuilder, CoreBuilder};
use crate::ctx::Actor;
use crate::error::Result;
use crate::platform::access::{AccessView, RoleRow};

/// The role rows of a database and the roles of one of its users.
pub trait RoleSource: Send + Sync {
    /// All roles of the database and the keys of the roles assigned to `user`. `None` means the
    /// database keeps no roles, so every user is «Адміністратор».
    fn roles(&self, conn: &Connection, user: &kernel::Id) -> Result<Option<UserRoles>>;

    /// The permission view of `user` ([`App::access_view`]): by default, the catalog's pure
    /// function over [`RoleSource::roles`]; a source with a cache (the role store,
    /// `App::user_access_view`: «database location + generation + `access.version` + user») answers
    /// from it.
    fn view(&self, app: &App, conn: &Connection, user: &kernel::Id) -> Result<Option<AccessView>> {
        Ok(self
            .roles(conn, user)?
            .map(|r| AccessView::of_rows(app.access_catalog(), &r.rows, &r.assigned)))
    }
}

/// What a [`RoleSource`] answers for a user.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserRoles {
    /// All roles of the database (a rejection names those that grant a missing permission).
    pub rows: Vec<RoleRow>,
    /// The keys of the roles assigned to the user.
    pub assigned: Vec<String>,
}

/// The role source of the build (a slot of the builder and of the application).
struct Source(Arc<dyn RoleSource>);

/// The views shared by every call of «Система» and of a database without roles (a slot).
pub(crate) struct Views {
    system: AccessView,
    administrator: AccessView,
}

/// The code and label of the role that has every permission.
const ADMINISTRATOR: (&str, &str) = ("administrator", "Адміністратор");

impl CoreBuilder<'_> {
    /// Sets the source of database roles (the role store, or a test with its own roles). Without
    /// one every user is «Адміністратор».
    #[doc(hidden)]
    pub fn role_source(&mut self, source: Arc<dyn RoleSource>) -> &mut Self {
        let app = self.app();
        app.extensions
            .insert(std::any::TypeId::of::<Source>(), Box::new(Source(source)));
        self
    }
}

/// The step of `build` after the catalog: the shared views.
pub(crate) fn build(b: &mut AppBuilder) {
    let catalog = match b.slot_ref::<crate::platform::access::catalog::Built>() {
        Some(c) => Arc::clone(&c.0),
        None => Arc::new(Default::default()),
    };
    let admin = RoleRow {
        key: ADMINISTRATOR.0.into(),
        code: ADMINISTRATOR.0.into(),
        label: ADMINISTRATOR.1.into(),
        includes: Vec::new(),
        grants: vec!["*".into()],
    };
    let views = Views {
        system: AccessView::system(Arc::clone(&catalog)),
        administrator: AccessView::of_rows(catalog, &[admin], &[ADMINISTRATOR.0.into()]),
    };
    b.extensions
        .insert(std::any::TypeId::of::<Views>(), Box::new(views));
}

impl App {
    /// The view of «Система», with every permission.
    pub fn system_view(&self) -> &AccessView {
        match self.slot::<Views>() {
            Some(v) => &v.system,
            None => fallback(),
        }
    }

    /// Whether the databases of the build keep roles (a [`RoleSource`] is given). Without one every
    /// user is «Адміністратор», and a check by the composition root that would open a database only
    /// to find this out (`ServerAccess::InBase`) is skipped.
    pub fn has_role_source(&self) -> bool {
        self.slot::<Source>().is_some()
    }

    /// The permission view of `actor` in the database of `conn` (see the module docs).
    pub fn access_view(&self, conn: &Connection, actor: &Actor) -> Result<AccessView> {
        if actor.is_system() {
            return Ok(self.system_view().clone());
        }
        let administrator = || match self.slot::<Views>() {
            Some(v) => v.administrator.clone(),
            None => fallback().clone(),
        };
        let Some(source) = self.slot::<Source>() else {
            return Ok(administrator());
        };
        Ok(source
            .0
            .view(self, conn, &actor.user_id)?
            .unwrap_or_else(administrator))
    }
}

/// A view with every permission over an empty catalog (for an application built without the step).
fn fallback() -> &'static AccessView {
    static EMPTY: std::sync::LazyLock<AccessView> =
        std::sync::LazyLock::new(|| AccessView::system(Arc::new(Default::default())));
    &EMPTY
}
