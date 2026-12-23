//! The demo people (`engine::demo::people`, `mod_demo::templates::people`): one person for each
//! role that the core seed creates and that does not manage users, with the password `demo`. The
//! creator of a demo database is still its first user and becomes «Адміністратор». A second seeding
//! into the same database (a reset keeps its people) skips the names it already has. A caller
//! without «Користувачі й ролі» adds nobody. Seeding a whole template is not tested here.

use engine::demo::{DEMO_PASSWORD, Demo, DemoPerson};
use engine::prelude::*;
use engine::testing::TestApp;
use engine::usecase::{Access, DryRun};
use mod_demo::templates::people::PEOPLE;
use serde_json::json;

/// The demo-people part of every template, exposed as a method that the test can call as any user.
struct People;

impl Command for People {
    const NAME: &'static str = "x.people";
    const DESCRIPTION: &'static str = "Демо-люди";
    /// The test calls it as a user without rights to check what `Demo::people` does then.
    const ACCESS: Access = Access::Public;
    /// It adds users (the effect the old trait derived for a method without a group of the
    /// journal).
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = NoInput;
    type Output = ();

    fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<()> {
        let mut demo = Demo::new(ctx, "demo_trade", 2025, 1..=1, Id::from_u128(1));
        demo.people(PEOPLE)?;
        Ok(())
    }

    fn respond(&self, _done: &(), _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(json!({}))
    }
}

/// A demo person in a role that manages the users.
struct AdminPerson;

impl Command for AdminPerson {
    const NAME: &'static str = "x.adminPerson";
    const DESCRIPTION: &'static str = "Демо-адміністратор";
    const ACCESS: Access = Access::Public;
    /// It adds users (the effect the old trait derived for a method without a group of the
    /// journal).
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = NoInput;
    type Output = ();

    fn execute(&self, _input: NoInput, ctx: &mut WriteCtx<'_>) -> Result<()> {
        let mut demo = Demo::new(ctx, "demo_trade", 2025, 1..=1, Id::from_u128(1));
        demo.people(&[DemoPerson::new(
            "Богдан Яковенко",
            "Адміністратор системи",
            engine::access::roles::SYSTEM_ADMINISTRATOR,
        )])?;
        Ok(())
    }

    fn respond(&self, _done: &(), _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(json!({}))
    }
}

struct X;

impl Module for X {
    fn manifest(&self) -> Manifest {
        Manifest::new("x", "Тест демо-людей")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .summary("Тест частини шаблону з демо-людьми")
            .without_guide("тест")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.usecase(People).usecase(AdminPerson);
    }
}

/// The application with the role set. The open program seeds only its open roles, so its demo
/// database has only the chief accountant ([`the_open_program_has_the_chief_accountant`]).
fn app() -> TestApp {
    TestApp::builder()
        .module(X)
        .module(engine::testing::RoleSetFixture)
        .build()
}

/// The database's people: name → (position, role codes, has a password).
fn people(t: &mut TestApp) -> Vec<(String, String, Vec<String>, bool)> {
    let users = t.ok("user.list", json!({}));
    let mut out = Vec::new();
    for u in users.as_array().unwrap() {
        let id = u["id"].as_str().unwrap();
        let e = t.ok("access.effective.get", json!({"user": id}));
        let roles = e["roles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["code"].as_str().unwrap().to_string())
            .collect();
        out.push((
            u["name"].as_str().unwrap().to_string(),
            u["position"].as_str().unwrap_or("").to_string(),
            roles,
            u["hasPassword"] == true,
        ));
    }
    out
}

fn of(p: &DemoPerson) -> (String, String, Vec<String>, bool) {
    (
        p.name.to_string(),
        p.position.to_string(),
        vec![p.role.to_string()],
        true,
    )
}

#[test]
fn every_role_of_the_seed_that_keeps_the_books_has_a_demo_person() {
    let t = app();
    let catalog = t.app.access_catalog();
    let mut seeded: Vec<&str> = catalog
        .seeds()
        // Roles that manage users have no demo person, and neither do the open roles that every
        // build has («Бухгалтер», «Лише перегляд»: the demo people show the area roles).
        .filter(|s| s.grants != ["*"] && !s.includes.iter().any(|b| b == "admin_users") && !s.open)
        .map(|s| s.code.as_str())
        .collect();
    let mut demo: Vec<&str> = PEOPLE.iter().map(|p| p.role).collect();
    demo.sort_unstable();
    seeded.sort_unstable();
    assert_eq!(demo, seeded);
}

#[test]
fn the_demo_people_get_their_roles_and_the_password_demo() {
    let mut t = app();
    // «Система» seeds, as when the server creates a demo database (`ledgerd seed-demo`).
    t.ok("x.people", json!({}));
    let have = people(&mut t);
    let mut want: Vec<_> = PEOPLE.iter().map(of).collect();
    want.sort_by_key(|p| engine::users::name_key(&p.0));
    let mut have = have;
    have.sort_by_key(|p| engine::users::name_key(&p.0));
    assert_eq!(have, want);
    // The password is `demo`, shorter than the minimum length for a password a user sets.
    for p in PEOPLE {
        let id = t.read(|r| {
            Ok(r.users(engine::users::UserFilter::ENABLED)?
                .into_iter()
                .find(|u| u.name == p.name)
                .unwrap()
                .id)
        });
        let hash = t.read(|r| r.user_password_hash(&id)).unwrap();
        assert!(
            engine::users::verify_password(DEMO_PASSWORD, &hash),
            "{}",
            p.name
        );
    }
    // The journal records each person, their role and their password.
    let mut stmt = t
        .conn
        .prepare("SELECT action FROM pri_core_audit_entries WHERE entity = 'USER' ORDER BY id")
        .unwrap();
    let set: Vec<String> = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let created = set.iter().filter(|a| *a == "USER_CREATE").count();
    let passwords = set.iter().filter(|a| *a == "PASSWORD_SET").count();
    assert_eq!(
        (created, passwords),
        (PEOPLE.len(), PEOPLE.len()),
        "{set:?}"
    );
}

#[test]
fn the_creator_of_a_demo_base_is_its_first_user_and_its_administrator() {
    let mut t = app();
    t.ok("x.people", json!({}));
    // None of the demo people administers the database, so the login screen asks for the first
    // user.
    assert!(t.read(|r| r.needs_first_user()));
    let anna = t.ok(
        "user.create",
        json!({"name": "Анна Творець", "password": "секрет-1"}),
    );
    let e = t.ok("access.effective.get", json!({"user": anna["id"]}));
    assert_eq!(e["roles"][0]["code"], "administrator", "{e}");
    assert!(!t.read(|r| r.needs_first_user()));
}

#[test]
fn a_second_seeding_skips_the_people_the_base_has() {
    let mut t = app();
    t.ok("x.people", json!({}));
    t.ok("x.people", json!({}));
    assert_eq!(people(&mut t).len(), PEOPLE.len());
}

#[test]
fn a_caller_without_the_users_and_roles_adds_nobody() {
    let mut t = app();
    let anna = t.user("Анна Адміністратор");
    let ivan = t.user("Іван Касир");
    t.ok(
        "access.userRoles.set",
        json!({"user": ivan.user_id, "roles": ["treasurer"]}),
    );
    t.call_as(&ivan, "x.people", json!({})).unwrap();
    assert_eq!(people(&mut t).len(), 2);
    // the administrator does
    t.call_as(&anna, "x.people", json!({})).unwrap();
    assert_eq!(people(&mut t).len(), 2 + PEOPLE.len());
}

#[test]
fn no_demo_person_manages_the_users() {
    let mut t = app();
    let e = t.err("x.adminPerson", json!({}));
    assert!(
        e.message
            .contains("роль «system_administrator» керує користувачами бази"),
        "{}",
        e.message
    );
    assert!(people(&mut t).is_empty());
}

/// The open program: without the role set, the build seeds only its open roles, so a demo database
/// has only the chief accountant, in the role «Бухгалтер», with the password `demo`.
#[test]
fn the_open_program_has_the_chief_accountant() {
    let mut t = TestApp::builder().module(X).build();
    t.ok("x.people", json!({}));
    assert_eq!(
        people(&mut t),
        [(
            "Ганна Литвиненко".to_string(),
            "Головний бухгалтер".to_string(),
            vec!["accountant".to_string()],
            true,
        )]
    );
}
