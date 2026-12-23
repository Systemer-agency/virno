//! The demo people of a demo database: fictional people in the roles of the seed with the known
//! password [`DEMO_PASSWORD`], so a tester can log in as the treasurer, the payroll accountant or
//! the HR officer and see what each of them sees. The creator of the database is not one of them:
//! they enter their own name and password and become «Адміністратор» (`needs_first_user` stays true
//! while the database holds only demo people). An empty database has no demo people.
//!
//! A module adds the people of its roles with its own demo part, as it writes the rest of a
//! template:
//!
//! ```ignore
//! const PEOPLE: &[DemoPerson] = &[
//!     DemoPerson::new("Оксана Демченко", "Казначей", engine::access::roles::TREASURER),
//!     DemoPerson::own("Тарас Пекарчук", "Бухгалтер виробництва", &PRODUCTION_ACCOUNTANT),
//! ];
//! fn people(demo: &mut Demo<'_, '_>) -> Result<()> { demo.people(PEOPLE) }
//! m.demo(DemoPart::setup("demo_production", 990, "Демо-люди виробництва", people));
//! ```
//!
//! A person whose name the database already has (after a reset, which keeps the people, or with a
//! second template in the same database) is left as they are. Only a caller who may manage the
//! users of the database adds people with roles (`admin_users`, or «Система», that is, the server
//! creating a database, or `ledgerd seed-demo`). A reset by a person with «Ця база» alone seeds the
//! demo data without them, so the seeding does not hand out roles beyond the right that grants
//! them.
//!
//! **A person in a role the build does not seed gets their role of the open program, or is not
//! added.** The open version, a build without the set of the roles (`access::RoleSets`), seeds only
//! «Адміністратор», «Бухгалтер» and «Лише перегляд». A person with [`DemoPerson::or_open`] gets
//! that role (the chief accountant of the demo databases is «Бухгалтер» in Community); the others
//! are not added. A demo database of Community has its creator and the chief accountant.
//!
//! **No demo person manages the users.** A role with `admin_users` («Адміністратор», «Адміністратор
//! системи») is rejected with a seeding error: with the known password such a person could hand out
//! every right in the database, and the database would have an administrator before its creator,
//! who then could not become its first user.

use std::sync::OnceLock;

use crate::error::{Error, Result};
use crate::platform::access::{ADMIN_USERS, AccessView, CoreRole, Perm, RoleSeed, store};
use crate::users::name_key;

use super::Demo;

/// The password of every demo person; the login screen of a demo database shows it.
pub const DEMO_PASSWORD: &str = "demo";

/// A demo person: a fictional name (the login), a position and one seed role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoPerson {
    /// The name, unique in the database ignoring case (`users.name_key`).
    pub name: &'static str,
    /// The position the login screen shows next to the name.
    pub position: &'static str,
    /// The code of the seed role.
    pub role: &'static str,
    /// The open role the person gets in a build that does not seed [`DemoPerson::role`]
    /// ([`DemoPerson::or_open`]).
    pub open_role: Option<&'static str>,
}

impl DemoPerson {
    /// A person with a seed role of the core (`engine::access::roles`).
    pub const fn new(name: &'static str, position: &'static str, role: CoreRole) -> DemoPerson {
        DemoPerson {
            name,
            position,
            role: role.code(),
            open_role: None,
        }
    }

    /// Gives the person the open role `r` (`engine::access::roles`: «Бухгалтер», «Лише перегляд»)
    /// in a build that does not seed their role, that is, in the open program.
    pub const fn or_open(self, r: CoreRole) -> DemoPerson {
        DemoPerson {
            open_role: Some(r.code()),
            ..self
        }
    }

    /// The person's role in the build whose seeded roles `seeded` tells: their role, otherwise
    /// their open role; if neither is seeded, the person is not added.
    pub fn role_in(&self, seeded: impl Fn(&str) -> bool) -> Option<&'static str> {
        if seeded(self.role) {
            return Some(self.role);
        }
        self.open_role.filter(|r| seeded(r))
    }

    /// A person with the module's own seed role (its contribution to `access::RoleSeeds`).
    pub const fn own(name: &'static str, position: &'static str, role: &RoleSeed) -> DemoPerson {
        DemoPerson {
            name,
            position,
            role: role.code(),
            open_role: None,
        }
    }
}

/// The hash of [`DEMO_PASSWORD`], computed once per process: argon2id takes noticeable time, and
/// the password of a demo person is no secret that needs a separate salt.
fn demo_hash() -> Result<String> {
    static HASH: OnceLock<String> = OnceLock::new();
    if let Some(h) = HASH.get() {
        return Ok(h.clone());
    }
    let h = crate::users::hash_password(DEMO_PASSWORD)?;
    Ok(HASH.get_or_init(|| h).clone())
}

impl Demo<'_, '_> {
    /// Adds `people` to the database with their roles and [`DEMO_PASSWORD`] (see the module
    /// documentation). A name the database already has is skipped; a person in a role the build
    /// does not seed gets their open role ([`DemoPerson::or_open`]) or is skipped too. Nothing is
    /// added for a caller without `admin_users`. The journal records each person, their roles and
    /// their password.
    pub fn people(&mut self, people: &[DemoPerson]) -> Result<()> {
        if !self.ctx.access().can(Perm::special(&ADMIN_USERS)) {
            return Ok(());
        }
        let catalog = self.ctx.app().access_catalog();
        let people: Vec<DemoPerson> = people
            .iter()
            .filter_map(|p| {
                p.role_in(|r| catalog.seeds().any(|s| s.code == r))
                    .map(|role| DemoPerson { role, ..*p })
            })
            .collect();
        let taken: Vec<String> = self
            .ctx
            .read()
            .users(crate::platform::users::UserFilter::ALL)?
            .into_iter()
            .map(|u| name_key(&u.name))
            .collect();
        let roles = store::roles(self.ctx.conn())?;
        let rows = store::rows(&roles);
        for p in &people {
            let manages = roles.iter().find(|r| r.code == p.role).is_some_and(|r| {
                AccessView::of_rows(std::sync::Arc::clone(&catalog), &rows, &[r.id.to_string()])
                    .can(Perm::special(&ADMIN_USERS))
            });
            if manages {
                return Err(Error::internal(format!(
                    "демо-користувач «{}»: роль «{}» керує користувачами бази — демо-людей у таких ролях немає",
                    p.name, p.role
                )));
            }
        }
        let hash = demo_hash()?;
        for p in people {
            if taken.contains(&name_key(p.name)) {
                continue;
            }
            self.ctx
                .create_demo_person(p.name, p.position, p.role, &hash)?;
        }
        Ok(())
    }
}
