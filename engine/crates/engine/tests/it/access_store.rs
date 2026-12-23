//! The store of the roles: the system roles of the seed, «Адміністратор» for the users of a
//! database made before the permissions and for the creator of a new one, the methods `access.*` of
//! the open program, the version of the permissions, the cache of the views, the guard of the
//! tables and the portability of the SQL, and the open roles that the open program seeds. The
//! writes of the roles of a database, their journal, the update by a release and the reset are
//! tested by the module of the roles of Enterprise (the Enterprise module `roles`).

use engine::platform::access::store;
use engine::platform::base_meta;
use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

/// The number of permissions in the brick every user has (`base`): what a user without roles keeps.
fn everyone(t: &TestApp) -> u64 {
    let c = t.app.access_catalog();
    let b = c
        .brick(engine::platform::access::view::EVERYONE)
        .expect("the core declares the brick base");
    u64::try_from(c.brick_perms(b).count()).expect("a small count")
}

fn codes(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| r["code"].as_str().unwrap().to_string())
        .collect()
}

/// A user created explicitly without roles (`user.create {roles: []}`).
fn bare(t: &mut TestApp, name: &str) -> Actor {
    let u = t.ok(
        "user.create",
        json!({"name": name, "password": "пароль-тесту", "roles": []}),
    );
    Actor::user(Id::parse(u["id"].as_str().unwrap()).unwrap(), name)
}

fn roles_of(t: &mut TestApp, user: &Actor) -> Vec<String> {
    codes(&t.ok("access.effective.get", json!({"user": user.user_id}))["roles"])
}

fn journal(t: &TestApp, entity: &str, action: &str) -> Vec<Value> {
    let mut stmt = t
        .conn
        .prepare("SELECT details FROM pri_core_audit_entries WHERE entity = ?1 AND action = ?2 ORDER BY id")
        .unwrap();
    stmt.query_map([entity, action], |r| r.get::<_, String>(0))
        .unwrap()
        .map(|d| serde_json::from_str(&d.unwrap()).unwrap())
        .collect()
}

/// The application with the seed's role set (`access::RoleSets`): every role that the core and the
/// modules declare is seeded, as in an Enterprise build. The writes of the roles (`access.role.*`)
/// are that module's, and their tests are in the Enterprise module `roles`.
fn with_roles() -> TestApp {
    TestApp::builder()
        .module(engine::testing::RoleSetFixture)
        .build()
}

fn version(t: &TestApp) -> i64 {
    base_meta::access_version(&t.conn).unwrap()
}

#[test]
fn a_new_base_has_the_system_roles_of_the_seed() {
    let mut t = with_roles();
    let catalog = t.app.access_catalog();
    let list = t.ok("access.role.list", json!({}));
    let mut seeds: Vec<String> = catalog.seeds().map(|s| s.code.clone()).collect();
    let mut listed = codes(&list);
    listed.sort();
    seeds.sort();
    assert_eq!(listed, seeds);
    assert!(list.as_array().unwrap().iter().all(|r| r["system"] == true));
    // Sorted by name in Ukrainian order, not by the service code: «Адміністратор», «Адміністратор
    // системи», «Бухгалтер …»; «Бухгалтер з ОЗ» (`assets_accountant`) is not second.
    let names: Vec<&str> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    let mut sorted = names.clone();
    sorted.sort_by_key(|n| engine::catalog::uk_sort_key(n));
    assert_eq!(names, sorted);
    assert_eq!(names[..2], ["Адміністратор", "Адміністратор системи"]);
    // Every seed role says what it gives.
    assert!(
        list.as_array()
            .unwrap()
            .iter()
            .all(|r| !r["description"].as_str().unwrap_or("").is_empty()),
        "{list:#}"
    );
    assert_eq!(
        base_meta::access_seed_version(&t.conn).unwrap().as_deref(),
        Some(catalog.seed_version())
    );
    // The system roles are written as the seed has them: bricks and explicit permissions.
    let admin = t.ok("access.role.get", json!({"code": "administrator"}));
    assert_eq!(admin["grants"][0]["code"], "*");
    assert_eq!(admin["permissions"], json!(catalog.len()));
    let treasurer = t.ok("access.role.get", json!({"code": "treasurer"}));
    assert!(
        treasurer["includes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["code"] == "cash_work" && p["kind"] == "BRICK")
    );
    // A new database journals no update of the seed.
    assert!(journal(&t, "ROLE", "ROLE_SEED").is_empty());
    assert!(journal(&t, "ROLE", "ROLE_SEED_ADD").is_empty());
}

#[test]
fn the_first_person_is_administrator_the_next_has_the_roles_asked() {
    let mut t = with_roles();
    let anna = t.user("Анна Коваль");
    // A user after the first one without `roles` gets a field error and is not created: no role is
    // ever assigned that nobody chose, least of all «Адміністратор».
    let err = t.err(
        "user.create",
        json!({"name": "Ірина Бондар", "password": "пароль-тесту"}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    let data = &err.data;
    assert_eq!(data["messages"][0]["field"], "roles", "{data}");
    assert_eq!(
        data["messages"][0]["message"],
        "Вкажіть ролі нового користувача; порожній перелік створить людину без прав"
    );
    // Returned together with the other field errors, all at once.
    let err = t.err("user.create", json!({"name": "Анна Коваль"}));
    let data = &err.data;
    let fields: Vec<&str> = data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["name", "password", "roles"], "{data}");
    let oleg = bare(&mut t, "Олег Петренко");
    let ivan = t.ok(
        "user.create",
        json!({"name": "Іван Мельник", "password": "пароль-тесту", "roles": ["treasurer", "hr_officer"]}),
    );
    assert_eq!(roles_of(&mut t, &anna), ["administrator"]);
    assert!(roles_of(&mut t, &oleg).is_empty());
    let ivan = Actor::user(
        Id::parse(ivan["id"].as_str().unwrap()).unwrap(),
        "Іван Мельник",
    );
    assert_eq!(roles_of(&mut t, &ivan), ["treasurer", "hr_officer"]);
    let set = journal(&t, "USER", "ROLES_SET");
    assert_eq!(set.len(), 2, "{set:?}");
    assert_eq!(set[0]["after"], json!(["administrator"]));
    assert_eq!(
        set[0]["reason"],
        "Перший користувач бази отримує роль «Адміністратор»"
    );
    assert_eq!(set[1]["after"], json!(["treasurer", "hr_officer"]));
    // An unknown role: 1001 on the field, no user.
    let err = t.err(
        "user.create",
        json!({"name": "Ще Хтось", "password": "пароль-тесту", "roles": ["cashier"]}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    // A user without roles keeps only the brick every user has (`base`).
    let e = t.ok("access.effective.get", json!({"user": oleg.user_id}));
    assert_eq!(e["count"], everyone(&t));
    assert_eq!(e["all"], false);
}

#[test]
fn the_tree_of_the_catalog_has_every_permission() {
    let mut t = with_roles();
    let tree = t.ok("access.permissionTree.get", json!({}));
    let n: usize = tree["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|k| k["objects"].as_array().unwrap())
        .map(|o| o["actions"].as_array().unwrap().len())
        .sum();
    assert_eq!(n, t.app.access_catalog().len());
    assert_eq!(tree["count"], json!(n));
    assert!(
        tree["bricks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b.get("permissions").is_none())
    );
    let one = t.ok("access.permissionTree.get", json!({"brick": "cash_work"}));
    let b = one["bricks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["code"] == "cash_work")
        .unwrap();
    assert_eq!(
        b["permissions"].as_array().unwrap().len(),
        b["count"].as_u64().unwrap() as usize
    );
    assert_eq!(
        t.err("access.permissionTree.get", json!({"brick": "nonsense"}))
            .code,
        1001
    );
}

#[test]
fn the_tree_says_the_sections_of_each_object_as_the_menu_places_it() {
    // The form of a role groups the catalog «розділ → вид → об'єкт».
    let mut t = with_roles();
    let tree = t.ok("access.permissionTree.get", json!({}));
    let menu = t.ok("meta.sections", json!({"all": true}));
    let sections = codes(&tree["sections"]);
    assert!(!sections.is_empty());
    // The sections of the tree are in the order of the menu.
    let menu_order: Vec<String> = codes(&menu)
        .into_iter()
        .filter(|c| sections.contains(c))
        .collect();
    assert_eq!(sections, menu_order);
    let objects: Vec<(String, &Value)> = tree["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|k| {
            let kind = k["kind"].as_str().unwrap().to_string();
            k["objects"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |o| (kind.clone(), o))
        })
        .collect();
    let sections_of = |kind: &str, code: &str| -> Option<Vec<String>> {
        objects
            .iter()
            .find(|(k, o)| k == kind && o["object"] == code)
            .map(|(_, o)| {
                o["sections"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap().to_string())
                    .collect()
            })
    };
    // The object of every menu item is in that section.
    let mut checked = 0;
    for s in menu.as_array().unwrap() {
        let section = s["code"].as_str().unwrap();
        for g in s["groups"].as_array().unwrap() {
            for i in g["items"].as_array().unwrap() {
                if i.get("variant").is_some() {
                    continue; // a saved variant of a report is not an object of the catalog
                }
                let kind = i["kind"].as_str().unwrap().to_lowercase();
                let code = i["code"].as_str().unwrap();
                let Some(of) = sections_of(&kind, code) else {
                    panic!("{kind}:{code} of «{section}» is not in the tree");
                };
                assert!(of.iter().any(|x| x == section), "{kind}:{code}: {of:?}");
                checked += 1;
            }
        }
    }
    assert!(checked > 20, "{checked}");
    // Every section an object names is a section of the tree; a catalog has «Довідники» last; a
    // special permission is in no section.
    for (kind, o) in &objects {
        let of = sections_of(kind, o["object"].as_str().unwrap()).unwrap();
        assert!(of.iter().all(|s| sections.contains(s)), "{o}");
        match kind.as_str() {
            "catalog" => assert_eq!(of.last().map(String::as_str), Some("catalogs"), "{o}"),
            "special" => assert!(of.is_empty(), "{o}"),
            _ => {}
        }
    }
}

#[test]
fn the_tree_says_what_each_permission_implies() {
    // The role form shows what a checkbox «тягне» without computing the closure.
    let mut t = with_roles();
    let catalog = t.app.access_catalog();
    let tree = t.ok("access.permissionTree.get", json!({}));
    let mut with = 0;
    for k in tree["kinds"].as_array().unwrap() {
        for o in k["objects"].as_array().unwrap() {
            for a in o["actions"].as_array().unwrap() {
                let code = a["code"].as_str().unwrap();
                let p = catalog.perms().find(|p| p.code.as_str() == code).unwrap();
                let want: Vec<&str> = catalog
                    .implied(&p.code)
                    .iter()
                    .map(|q| q.as_str())
                    .collect();
                let got: Vec<&str> = match a.get("implies") {
                    Some(v) => v
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|c| c.as_str().unwrap())
                        .collect(),
                    None => Vec::new(),
                };
                assert_eq!(got, want, "{code}");
                if !got.is_empty() {
                    with += 1;
                }
            }
        }
    }
    assert!(with > 0);
}

#[test]
fn brief_effective_gives_the_roles_and_the_count_without_the_list() {
    let mut t = with_roles();
    let ivan = t.user("Іван Мельник");
    t.ok(
        "access.userRoles.set",
        json!({"user": ivan.user_id, "roles": ["treasurer"]}),
    );
    let full = t.ok("access.effective.get", json!({"user": ivan.user_id}));
    let brief = t.ok(
        "access.effective.get",
        json!({"user": ivan.user_id, "brief": true}),
    );
    assert_eq!(brief["roles"], full["roles"]);
    assert_eq!(brief["count"], full["count"]);
    assert_eq!(brief["all"], false);
    assert_eq!(brief["permissions"], json!([]));
    // A user without roles has no roles (the client shows a banner) and only the brick `base` that
    // every user has.
    let oleg = bare(&mut t, "Олег Петренко");
    let none = t.ok(
        "access.effective.get",
        json!({"user": oleg.user_id, "brief": true}),
    );
    let none_full = t.ok("access.effective.get", json!({"user": oleg.user_id}));
    assert_eq!(none["roles"], json!([]));
    assert_eq!(none["count"], none_full["count"]);
    assert!(none["count"].as_u64().is_some_and(|n| n > 0), "{none}");
    assert_eq!(none["all"], false);
}

#[test]
fn the_view_is_cached_by_the_version_and_a_writer_sees_its_own_change() {
    let mut t = with_roles();
    let anna = t.user("Анна Коваль");
    let oleg = bare(&mut t, "Олег Петренко");
    let app = t.app.clone();
    let v1 = app.user_access_view(&t.conn, &oleg.user_id).unwrap();
    // A user without roles has only `base`, which every user has.
    assert_eq!(u64::try_from(v1.count()).unwrap(), everyone(&t));
    let cached = app.access_view_cache().unwrap().len();
    let again = app.user_access_view(&t.conn, &oleg.user_id).unwrap();
    assert_eq!(again.hash(), v1.hash());
    assert_eq!(
        app.access_view_cache().unwrap().len(),
        cached,
        "the same key"
    );
    assert!(
        app.user_access_view(&t.conn, &anna.user_id)
            .unwrap()
            .is_all()
    );
    // A change of the roles gives a new version and a new view.
    t.ok(
        "access.userRoles.set",
        json!({"user": oleg.user_id, "roles": ["treasurer"]}),
    );
    let v2 = app.user_access_view(&t.conn, &oleg.user_id).unwrap();
    assert!(v2.count() > 0);
    assert_ne!(v2.hash(), v1.hash());
    // A rolled back change: the writer saw it, the cache keeps the committed state.
    let before = version(&t);
    let base = everyone(&t);
    let seen = t.try_write(|ctx| {
        ctx.set_access_user_roles(&oleg.user_id, &[])?;
        let mine = ctx.access_view_of(&oleg.user_id)?;
        assert!(ctx.wrote_access());
        // With no roles, only `base` remains, which every user has.
        assert_eq!(u64::try_from(mine.count()).unwrap(), base);
        Err::<(), _>(Error::business("відкат"))
    });
    assert!(seen.is_err());
    assert_eq!(version(&t), before);
    assert_eq!(
        app.user_access_view(&t.conn, &oleg.user_id).unwrap().hash(),
        v2.hash()
    );
    // «Система» has every permission.
    assert!(
        app.user_access_view(&t.conn, &engine::users::SYSTEM_USER)
            .unwrap()
            .is_all()
    );
}

#[test]
fn every_write_of_a_user_raises_the_version() {
    let mut t = with_roles();
    let anna = t.user("Анна Коваль");
    let v = version(&t);
    let current = t.ok("user.list", json!({}))[0]["version"].clone();
    let u = t.ok(
        "user.update",
        json!({"id": anna.user_id, "version": current, "position": "Бухгалтер"}),
    );
    assert_eq!(u["position"], "Бухгалтер");
    assert_eq!(version(&t), v + 1);
    t.ok(
        "user.setPassword",
        json!({"id": anna.user_id, "password": "секрет-1"}),
    );
    assert_eq!(version(&t), v + 2);
}

#[test]
fn a_module_does_not_write_the_tables_of_the_roles() {
    let t = with_roles();
    for sql in [
        "INSERT INTO pri_core_access_role_grants(role_id, permission) VALUES ('x', '*')",
        "DELETE FROM pri_core_access_user_roles",
        "UPDATE pri_core_access_role_includes SET included = 'x'",
    ] {
        let err = t.conn.execute(sql, []).unwrap_err().to_string();
        assert!(!err.is_empty(), "{sql}");
    }
}

/// The SQL of the permissions and of the server's catalog is portable to PostgreSQL: it uses no
/// SQLite-only constructs. The places that must use the dialect (triggers, the write lock, the copy
/// of a file) are named here with the reason, and the list only shrinks.
#[test]
fn the_sql_of_the_permissions_is_portable() {
    const FORBIDDEN: &[&str] = &[
        "json_",
        "ifnull",
        "insert or",
        "autoincrement",
        "rowid",
        "pragma",
        "ukey(",
        "ulower(",
        "replace into",
    ];
    // The constructs of the dialect, searched for anywhere in the files.
    const DIALECT_KINDS: &[&str] = &["create trigger", "with_immediate", "vacuum into"];
    // (file, construct, why it stays in the dialect)
    const DIALECT: &[(&str, &str, &str)] = &[
        (
            "server/src/catalog/schema.rs",
            "with_immediate",
            "the guards of the catalog read and set under one write lock, two processes opening a new catalog at once (batch 11): the DDL of another base runs in its own migration lock",
        ),
        (
            "server/src/catalog/mod.rs",
            "with_immediate",
            "the transaction of the catalog takes the write lock at once: SELECT … FOR UPDATE / an advisory lock",
        ),
        (
            "server/src/catalog/adopt.rs",
            "vacuum into",
            "a base adopted from a file is copied: the dialect of the copy of a base",
        ),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for dir in ["engine/src/platform/access", "server/src/catalog"] {
        let mut stack = vec![root.join(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    files.push(p);
                }
            }
        }
    }
    files.sort();
    let mut found: Vec<String> = Vec::new();
    let mut dialect_seen: Vec<(String, &str)> = Vec::new();
    let mut scan = |rel: &str, code: &str, found: &mut Vec<String>| {
        for line in code.lines() {
            let lower = line.to_lowercase();
            for c in DIALECT_KINDS {
                if lower.contains(c) {
                    dialect_seen.push((rel.to_string(), c));
                }
            }
            let l = line.trim_start();
            if l.starts_with("//") {
                continue;
            }
            for c in FORBIDDEN {
                if lower.contains(c) {
                    found.push(format!("{rel}: «{c}» — {}", l.trim()));
                }
            }
        }
    };
    for f in &files {
        let rel = f
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let text = std::fs::read_to_string(f).unwrap();
        // The production code: before the tests of the file.
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        scan(&rel, code, &mut found);
    }
    // The tables of the roles are in the base schema of the core; their DDL is generated from the
    // declarations.
    use engine::storage::tables::{
        ACCESS_ROLE_GRANTS, ACCESS_ROLE_INCLUDES, ACCESS_ROLES, ACCESS_USER_ROLES,
    };
    let sql = [
        ACCESS_ROLES,
        ACCESS_ROLE_GRANTS,
        ACCESS_ROLE_INCLUDES,
        ACCESS_USER_ROLES,
    ]
    .iter()
    .flat_map(engine::storage::Table::ddl)
    .collect::<Vec<_>>()
    .join(";\n");
    let sql = sql.as_str();
    scan("engine/src/platform/schema.rs", sql, &mut found);
    assert!(
        found.is_empty(),
        "SQLite outside the dialect:\n{}",
        found.join("\n")
    );
    for (file, c) in &dialect_seen {
        assert!(
            DIALECT.iter().any(|(df, dc, _)| df == file && dc == c),
            "{file}: «{c}» — a new place of the dialect: name it in DIALECT with the reason"
        );
    }
    // A dialect entry that no longer matches must leave the list.
    for (df, dc, why) in DIALECT {
        assert!(
            dialect_seen.iter().any(|(f, c)| f == df && c == dc),
            "{df}: «{dc}» ({why}) is gone — drop it from the list"
        );
    }
}

/// In the open program, without the set of the roles, a new database has the three open roles
/// («Адміністратор», «Бухгалтер», «Лише перегляд»). The roles of the areas are declared but not
/// seeded, and a user gets only an open role: a seed role that the build does not write is not in
/// the database, so it cannot be assigned either.
#[test]
fn the_open_program_seeds_and_gives_only_the_three_open_roles() {
    let mut t = TestApp::new();
    let catalog = t.app.access_catalog();
    assert_eq!(catalog.role_set(), None);
    let seeded: Vec<&str> = catalog.seeds().map(|s| s.code.as_str()).collect();
    assert_eq!(seeded, ["accountant", "administrator", "viewer"]);
    assert!(catalog.declared_seeds().any(|s| s.code == "treasurer"));
    let roles: Vec<String> = store::roles(&t.conn)
        .unwrap()
        .into_iter()
        .map(|r| r.code)
        .collect();
    assert_eq!(roles, ["accountant", "administrator", "viewer"]);
    for r in store::roles(&t.conn).unwrap() {
        assert!(r.system, "{}", r.code);
        assert_eq!(r.seed_owner.as_deref(), Some("engine"), "{}", r.code);
    }
    let oleg = bare(&mut t, "Олег Петренко");
    let refused = t
        .call(
            "access.userRoles.set",
            json!({"user": oleg.user_id, "roles": ["treasurer"]}),
        )
        .unwrap_err();
    let text = format!("{refused:?}");
    assert!(text.contains("Ролі «treasurer» у базі немає"), "{text}");
    t.ok(
        "access.userRoles.set",
        json!({"user": oleg.user_id, "roles": ["accountant", "viewer"]}),
    );
    assert_eq!(roles_of(&mut t, &oleg), ["accountant", "viewer"]);
    // The writes of the roles are not methods of the open program.
    for m in [
        "access.role.save",
        "access.role.copy",
        "access.role.markDeleted",
    ] {
        assert!(t.app.rpc_method(m).is_none(), "{m}");
    }
}
