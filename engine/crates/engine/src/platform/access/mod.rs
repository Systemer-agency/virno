//! Permissions: the «object × action» permission catalog derived from the registrations of the
//! modules, the dependencies between permissions (the closure), the bricks that roles are made of
//! and the seed roles, all computed by `build`, a pure function of the application; and a user's
//! permission view ([`AccessView`]), a pure function of the role rows.
//!
//! * [`perm`]: the actions of the kinds, [`Perm`] (a permission named in code), [`PermCode`] (a
//!   code computed at run time), [`Special`] (a cross-cutting permission).
//! * [`kind`]: a kind of object that a platform crate adds ([`ObjectKind`], `regform`).
//! * [`points`]: the four extension points a module declares through: [`Specials`], [`Bricks`],
//!   [`RoleSeeds`], [`Grants`], and their items.
//! * [`catalog`]: [`AccessCatalog`], the step of `build` and the text of its snapshot; its parts
//!   are `closure` (the bit set and the closure), `bricks` (the section bricks and the declared
//!   ones) and `seeds` (the seed roles and the seed version).
//! * [`view`]: [`AccessView`], the effective permissions of the role rows of a user.
//! * [`store`]: the rows of the `access_*` tables of a database, the version of its permissions and
//!   the cache of the views ([`crate::App::user_access_view`]); [`roles`]: what the `access.*`
//!   methods do (the roles of the database, the roles of a user, the effective permissions with
//!   their reasons, lock-out protection); [`seed`]: the seeders of the system roles and of
//!   «Адміністратор» for the users of a database created before permissions.
//!
//! What a module writes for this is mostly nothing: a document type, a catalog, a report, a
//! processor and a placement in a section give their permissions and their section bricks by
//! themselves. A module declares only what the registrations do not show: a restricted object
//! (`.restricted()` on the handle of its verb, `ProcessorMeta::restricted`), a placement without a
//! permission (`Placement::without_grant`) and the contributions to the extension points.
//!
//! The dispatcher checks the permissions on every call. Every user of a database created before
//! permissions is «Адміністратор» (the seed), and so is the first user of a new database.

mod bricks;
pub mod catalog;
mod closure;
pub mod kind;
pub mod perm;
pub mod points;
pub mod roles;
pub mod seed;
mod seeds;
mod specials;
pub mod store;
pub mod view;

pub use catalog::{AccessCatalog, BrickInfo, PermInfo, SeedInfo};
pub use specials::{
    ADMIN_BASES, NORM_CLOSED_PERIOD, PERIOD_LOCK, REPORT_VARIANTS, SETTINGS, SETUP,
};

pub use kind::{KindAction, KindObject, ObjectKind};
pub use perm::{CatAction, DocAction, Level, ObjectCode, Perm, PermCode, ProcAction, Special};
pub use points::{
    Brick, Bricks, CoreBrick, CoreRole, Grant, GrantTarget, Grants, Part, RoleSeed, RoleSeeds,
    RoleSet, RoleSets, Specials,
};
pub use roles::ADMIN_USERS;

/// The change journal of the whole database and the integrity of the books. The platform's generic
/// method `doc.repost` (the repost of a range) names it, so the constant belongs to the platform;
/// the core declares it and puts it into its brick «Журнал змін і цілісність»
/// (`engine::access::AUDIT`).
pub const AUDIT: Special = Special::new("audit", "Журнал змін і цілісність");
pub(crate) use store::base_place;
pub use store::{FEED_ENTITY, ViewCache};
pub use view::{AccessView, RoleRef, RoleRow};
