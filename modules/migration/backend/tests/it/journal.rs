//! The change journal of the module's methods (the audit constants of the use cases).

use base64::Engine as _;
use engine::testing::TestApp;
use serde_json::json;
use sha2::{Digest, Sha256};

use mod_migration::MigrationModule;

/// The change journal of `migration.import`: one operation of the group `import` with the title of
/// the use case. Of the params it keeps only `org`, `date`, `options` and the names, sizes and
/// hashes of the files, never their contents.
#[test]
fn the_journal_keeps_the_names_sizes_and_hashes_of_the_files() {
    let mut t = TestApp::builder().module(MigrationModule).build();
    let org = t.org("ТОВ «Журнал»");
    let csv = "Найменування;Код за ЄДРПОУ;ІПН;Платник ПДВ\n\
               ТОВ «Альфа-Сервіс»;45200114;452001140026;Так\n";
    let content = base64::engine::general_purpose::STANDARD.encode(csv);
    t.ok(
        "migration.import",
        json!({
            "org": org,
            "files": [{"name": "counterparties.csv", "content": content}],
            "options": {"update": "NEVER"},
            "expectedHash": "",
        }),
    );
    let ops = t.ok("audit.operation.list", json!({}));
    let ops: Vec<&serde_json::Value> = ops["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["method"] == "migration.import")
        .collect();
    assert_eq!(ops.len(), 1, "{ops:#?}");
    assert_eq!(ops[0]["kind"], "IMPORT");
    assert_eq!(ops[0]["title"], "Перенесення з BAS: 1 файл, довідники");
    let op = t.ok("audit.operation.get", json!({"id": ops[0]["id"]}));
    let sha = hex::encode(Sha256::digest(csv.as_bytes()));
    assert_eq!(
        op["params"],
        json!({
            "org": org,
            "options": {"update": "NEVER"},
            "files": [{"name": "counterparties.csv", "size": csv.len(), "sha256": sha}],
        }),
        "{op:#}"
    );
}

/// The journal group of every method of the module (`None`: not journaled), checked together with
/// the test above.
#[test]
fn the_journal_groups_of_the_methods() {
    let t = TestApp::builder().module(MigrationModule).build();
    for (method, kind) in [
        ("migration.import", Some(engine::audit::AuditKind::Import)),
        ("migration.preview", None),
        ("migration.analyze", None),
        ("migration.batch.list", None),
        ("migration.template.get", None),
    ] {
        let info = engine::usecase::info(&t.app, method).unwrap();
        let journaled = !info.ext.read_only && info.ext.audit != engine::usecase::AuditPolicy::Skip;
        assert_eq!(
            journaled.then(|| info.ext.kind(&t.app, method)),
            kind,
            "{method}"
        );
    }
}

/// A link to an imported object that cannot be read (a damaged database) stops the next import: if
/// it were left out, its object would be entered a second time.
#[test]
fn a_link_that_does_not_read_stops_the_import() {
    let mut t = TestApp::builder().module(MigrationModule).build();
    let org = t.org("ТОВ «Зв'язок»");
    let csv = "Найменування;Код за ЄДРПОУ;ІПН;Платник ПДВ\n\
               ТОВ «Альфа-Сервіс»;45200114;452001140026;Так\n";
    let content = base64::engine::general_purpose::STANDARD.encode(csv);
    let params = json!({
        "org": org,
        "files": [{"name": "counterparties.csv", "content": content}],
        "options": {"update": "NEVER"},
        "expectedHash": "",
    });
    t.ok("migration.import", params.clone());
    let changed = engine::testing::unguarded(|| {
        t.conn
            .execute("UPDATE pri_migration_links SET object_id = 'x'", [])
    })
    .unwrap();
    assert!(changed > 0);
    let err = t
        .call("migration.import", params)
        .expect_err("a link that does not read");
    assert!(err.message.contains("«x»"), "{err:?}");
}
