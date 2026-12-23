//! A user's permissions view: the effective permissions from the rows of the roles assigned to the
//! user (assignments → roles → the roles they include → bricks → permissions → the closure). It is
//! a pure function of the rows and the catalog: the role store reads the rows from the database and
//! caches the view, and the dispatcher checks calls against it.
//!
//! A code that the built application's catalog lacks (a renamed type, a module removed from the
//! build) gives nothing and breaks nothing, and so does an include of an unknown brick or role. The
//! includes in the rows may form a cycle (the role editor forbids it, but a database may still have
//! one), so each role is unfolded once.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use super::catalog::AccessCatalog;
use super::closure::Bits;
use super::perm::{Perm, PermCode};

/// The brick every user has, regardless of their roles («Базовий доступ (є в кожного)»: a user
/// without roles sees only it): the dashboard, the journal of operations, the interface settings,
/// the help, choosing the organization. The core declares it (`engine::access::bricks::BASE`); the
/// platform knows only its code, as with the section bricks. In a build without it (an application
/// without the core) it adds nothing.
pub const EVERYONE: &str = "base";

/// A role row as stored in the database (`pri_core_access_roles` with its
/// `pri_core_access_role_includes` and `pri_core_access_role_grants`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleRow {
    /// What the includes of other roles name it by (its `id`, or its code).
    pub key: String,
    pub code: String,
    pub label: String,
    /// The codes of the bricks and the keys of the roles it includes.
    pub includes: Vec<String>,
    /// Codes of its explicit permissions; `*` means every permission in the catalog.
    pub grants: Vec<String>,
}

/// A role of a user, for a refusal and `api.overview`: its code and label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoleRef {
    pub code: String,
    pub label: String,
}

/// The effective permissions of a user. Cheap to clone: one shared value.
#[derive(Debug, Clone)]
pub struct AccessView(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    catalog: Arc<AccessCatalog>,
    bits: Bits,
    all: bool,
    roles: Vec<RoleRef>,
    hash: String,
    /// Every database role the view was computed from, used to find the roles that give a
    /// permission the user lacks (`grantedBy` of a rejection).
    rows: Arc<[RoleRow]>,
}

impl AccessView {
    /// The system view (`Actor::system()`, the seeders, derived code): every permission.
    pub fn system(catalog: Arc<AccessCatalog>) -> AccessView {
        let bits = Bits::full(catalog.len());
        AccessView::of(catalog, bits, true, Vec::new(), Arc::from(Vec::new()))
    }

    /// The view of a user with the roles `assigned` (keys of `rows`): the union of the permissions
    /// of these roles and of the roles they include, closed under the dependencies of the catalog.
    /// A role with `*` gives every permission, including future ones.
    pub fn of_rows(
        catalog: Arc<AccessCatalog>,
        rows: &[RoleRow],
        assigned: &[String],
    ) -> AccessView {
        let by_key: HashMap<&str, &RoleRow> = rows.iter().map(|r| (r.key.as_str(), r)).collect();
        // The user's roles: the assigned ones present in the rows, once each.
        let mut roles: Vec<RoleRef> = Vec::new();
        for key in assigned {
            if let Some(row) = by_key.get(key.as_str())
                && !roles.iter().any(|r| r.code == row.code)
            {
                roles.push(RoleRef {
                    code: row.code.clone(),
                    label: row.label.clone(),
                });
            }
        }
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut queue: std::collections::VecDeque<&str> =
            assigned.iter().map(String::as_str).collect();
        let mut bits = Bits::with_len(catalog.len());
        if let Some(b) = catalog.brick(EVERYONE) {
            for &i in catalog.brick_indices(b) {
                bits.insert(i);
            }
        }
        let mut all = false;
        while let Some(key) = queue.pop_front() {
            if !seen.insert(key) {
                continue;
            }
            let Some(row) = by_key.get(key) else {
                continue;
            };
            for g in &row.grants {
                if g == "*" {
                    all = true;
                } else if let Ok(code) = PermCode::parse(g)
                    && let Some(i) = catalog.index(&code)
                {
                    // A code the catalog lacks gives nothing.
                    bits.insert(i);
                }
            }
            for inc in &row.includes {
                match catalog.brick(inc) {
                    Some(b) => {
                        for &i in catalog.brick_indices(b) {
                            bits.insert(i);
                        }
                    }
                    None => queue.push_back(inc.as_str()),
                }
            }
        }
        if all {
            bits = Bits::full(catalog.len());
        } else {
            catalog.close(&mut bits);
        }
        AccessView::of(catalog, bits, all, roles, Arc::from(rows.to_vec()))
    }

    fn of(
        catalog: Arc<AccessCatalog>,
        bits: Bits,
        all: bool,
        roles: Vec<RoleRef>,
        rows: Arc<[RoleRow]>,
    ) -> AccessView {
        let hash = hash_of(&bits, all);
        AccessView(Arc::new(Inner {
            catalog,
            bits,
            all,
            roles,
            hash,
            rows,
        }))
    }

    /// Whether the user has the permission `p`.
    pub fn can(&self, p: Perm) -> bool {
        self.can_code(&p.code())
    }

    /// Whether the user has the permission `p` (a code computed at run time). Only the system and
    /// `*` have a code that is outside the catalog.
    pub fn can_code(&self, p: &PermCode) -> bool {
        if self.0.all {
            return true;
        }
        self.0
            .catalog
            .index(p)
            .is_some_and(|i| self.0.bits.contains(i))
    }

    /// The system or a role with `*`.
    pub fn is_all(&self) -> bool {
        self.0.all
    }

    /// The roles assigned to the user (not those they include), in the order of the assignment.
    pub fn roles(&self) -> &[RoleRef] {
        &self.0.roles
    }

    /// A hash of the effective permissions: part of `accessHash`, and the rights fingerprint `r`
    /// that a delegated agent token is issued with. A rights change that alters this hash stops the
    /// token.
    ///
    /// **Roles by organization**: today a role assignment has `org_id = ''`. Once there are roles
    /// by organization, the view and this hash must cover the organization; otherwise widening the
    /// rights in one organization does not stop a delegated token.
    pub fn hash(&self) -> &str {
        &self.0.hash
    }

    /// The effective permissions, in the order of the catalog.
    pub fn perms(&self) -> impl Iterator<Item = &PermCode> {
        self.0
            .bits
            .ones()
            .filter_map(|i| self.0.catalog.perm(i).map(|p| &p.code))
    }

    /// The number of effective permissions.
    pub fn count(&self) -> usize {
        self.0.bits.count()
    }

    /// The catalog the view selects from.
    pub fn catalog(&self) -> &AccessCatalog {
        &self.0.catalog
    }

    /// The database roles that give `p` (`grantedBy` of a rejection), in row order. For `None`,
    /// those with every permission (`*`). Computed on demand: a rejection is rare, and a check is a
    /// single lookup.
    pub fn granted_by(&self, p: Option<&PermCode>) -> Vec<RoleRef> {
        let mut out: Vec<RoleRef> = Vec::new();
        for row in self.0.rows.iter() {
            if out.iter().any(|r| r.code == row.code) {
                continue;
            }
            let one = AccessView::of_rows(
                Arc::clone(&self.0.catalog),
                &self.0.rows,
                std::slice::from_ref(&row.key),
            );
            let gives = match p {
                Some(p) => one.can_code(p),
                None => one.is_all(),
            };
            if gives {
                out.push(RoleRef {
                    code: row.code.clone(),
                    label: row.label.clone(),
                });
            }
        }
        out
    }

    /// The database roles whose own view `gives` accepts, in row order. These are the roles that
    /// show a menu section (`ui.target.resolve` runs the menu rule for each role on its own).
    /// Computed on demand, like [`AccessView::granted_by`].
    pub fn roles_whose(&self, gives: impl Fn(&AccessView) -> bool) -> Vec<RoleRef> {
        let mut out: Vec<RoleRef> = Vec::new();
        for row in self.0.rows.iter() {
            if out.iter().any(|r| r.code == row.code) {
                continue;
            }
            let one = AccessView::of_rows(
                Arc::clone(&self.0.catalog),
                &self.0.rows,
                std::slice::from_ref(&row.key),
            );
            if gives(&one) {
                out.push(RoleRef {
                    code: row.code.clone(),
                    label: row.label.clone(),
                });
            }
        }
        out
    }

    /// The database roles that give at least one catalog permission that `wanted` accepts, in row
    /// order (`grantedBy` of a permission with a placeholder, `document:{id}:POST`, in the API
    /// description for its caller).
    pub fn granted_by_any(
        &self,
        wanted: impl Fn(&super::catalog::PermInfo) -> bool,
    ) -> Vec<RoleRef> {
        let indices: Vec<usize> = self
            .0
            .catalog
            .perms()
            .enumerate()
            .filter(|(_, p)| wanted(p))
            .map(|(i, _)| i)
            .collect();
        let mut out: Vec<RoleRef> = Vec::new();
        for row in self.0.rows.iter() {
            if out.iter().any(|r| r.code == row.code) {
                continue;
            }
            let one = AccessView::of_rows(
                Arc::clone(&self.0.catalog),
                &self.0.rows,
                std::slice::from_ref(&row.key),
            );
            if one.is_all() || indices.iter().any(|&i| one.0.bits.contains(i)) {
                out.push(RoleRef {
                    code: row.code.clone(),
                    label: row.label.clone(),
                });
            }
        }
        out
    }

    /// `Ok` when the user has `p`; the refusal 1007 `NO_PERMISSION` with its data and text
    /// otherwise: what a use case checks that only the data show
    /// (`special:norm_closed_period` after a trial write).
    pub fn require(&self, p: Perm) -> crate::error::Result<()> {
        self.require_code(&p.code(), None)
    }

    /// [`AccessView::require`] for a code computed at run time; `method` is the method of the call,
    /// for the rejection data.
    pub fn require_code(&self, p: &PermCode, method: Option<&str>) -> crate::error::Result<()> {
        if self.can_code(p) {
            return Ok(());
        }
        Err(crate::platform::api::access::refusal::no_permission(
            self,
            method,
            Some(p),
        ))
    }
}

/// The hash of a set of permissions.
fn hash_of(bits: &Bits, all: bool) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update([u8::from(all)]);
    // Trailing empty words do not change the set.
    let words = bits.words();
    let end = match words.iter().rposition(|w| *w != 0) {
        Some(last) => last + 1,
        None => 0,
    };
    for w in &words[..end] {
        h.update(w.to_le_bytes());
    }
    hex::encode(&h.finalize()[..8])
}
