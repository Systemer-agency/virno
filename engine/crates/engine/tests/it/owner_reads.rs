//! The owner's reads for catalogs and the accounting policy: the owner hooks of a catalog type
//! (`CatalogType::fill` / `check` / `view`, `CatalogInvariants::check`) and the accounting policy
//! checks (`PolicyChecks`) read through interfaces that have no connection. A raw write from a
//! hook, `ctx.conn().execute(…)` into another module's table, does not compile (the `compile_fail`
//! examples of `CatalogType`, `CatalogInvariants`, `PolicyCheck`). The only way left to SQL,
//! `own_tables()`, rejects a statement that writes: a module `zz` whose hook tries to write into
//! the table of the module `yy` gets an internal error, and the table stays unchanged.

use engine::Migration;
use engine::catalog::Phase;
use engine::policy_checks::PolicyChecks;
use engine::prelude::*;
use engine::testing::{RpcError, TestApp};
use engine::typed::*;
use serde_json::json;

static YY_SCHEMA: &[Migration] = &[Migration::new(
    "yy_e9_001",
    "CREATE TABLE pri_yy_data (id INTEGER PRIMARY KEY, v TEXT NOT NULL)",
)];

/// The name of `yy`'s table, composed at run time (so `foreign-sql` sees no literal).
fn foreign_table() -> String {
    ["pri_yy", "data"].join("_")
}

/// What a hook of `zz` tries: a write into the table of `yy` through the only SQL it has.
fn try_write(r: &dyn engine::BoundedReads, from: &str) -> Result<()> {
    let sql = format!(
        "INSERT INTO {} (v) VALUES ('{from}') RETURNING id",
        foreign_table()
    );
    r.own_tables().prepare_cached(&sql)?.exists([])?;
    Ok(())
}

struct Yy;

impl Module for Yy {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("yy", "Модуль yy")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables({
            const TABLES: &[engine::storage::Table] =
                &[engine::table! { tier: Primary, owner: yy, entity: data }];
            TABLES
        });
        m.migrations(YY_SCHEMA);
    }
}

/// Which hook of `zz` writes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hook {
    Fill,
    CheckEdit,
    CheckCommit,
    CheckWithdraw,
    View,
    Invariants,
    Policy,
}

engine::catalog_kind!(ZzPlace = "zz.place");

#[derive(CatalogFields, Debug, Clone, PartialEq)]
struct ZzPlaceData {
    #[field(label = "Примітка")]
    note: Option<String>,
}

engine::typed_catalog!(ZzPlace => ZzPlaceData);

struct ZzCard(Hook);

impl ZzCard {
    fn writes(&self, hook: Hook, r: &dyn engine::BoundedReads) -> Result<()> {
        if self.0 == hook {
            try_write(r, "card")?;
        }
        Ok(())
    }
}

impl CatalogType for ZzCard {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(ZzPlace::CODE, "Картка", "Картки").data_of::<ZzPlaceData>()
    }
    fn fill(&self, r: &dyn PostingReads, _item: &mut CatalogItem) -> Result<()> {
        self.writes(Hook::Fill, r)
    }
    fn check(
        &self,
        r: &dyn engine::BoundedReads,
        _item: &CatalogItem,
        phase: Phase,
        _out: &mut CardChecks,
    ) -> Result<()> {
        let hook = match phase {
            Phase::Edit => Hook::CheckEdit,
            Phase::Commit => Hook::CheckCommit,
            Phase::Withdraw => Hook::CheckWithdraw,
        };
        self.writes(hook, r)
    }
    fn view(
        &self,
        r: &dyn engine::BoundedReads,
        _item: &CatalogItem,
        _out: &mut CardView,
    ) -> Result<()> {
        self.writes(Hook::View, r)
    }
}

impl CatalogInvariants for ZzPlace {
    type Reading = Card<ZzPlace>;
    fn check(
        card: &Self::Reading,
        r: &dyn PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if card.data.note.as_deref() == Some("invariants") {
            try_write(r, "invariants")?;
        }
        Ok(())
    }
}

struct Zz(Hook);

impl Module for Zz {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("zz", "Модуль zz")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.catalog(ZzCard(self.0)).typed::<ZzPlace>().invariants();
        let writes = self.0 == Hook::Policy;
        m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(move |r, _req, _issues| {
            if writes {
                try_write(r, "policy")?;
            }
            Ok(())
        }));
    }
}

fn written(t: &TestApp) -> i64 {
    t.conn
        .query_row(
            &format!("SELECT count(*) FROM {}", foreign_table()),
            [],
            |r| r.get(0),
        )
        .unwrap()
}

/// Saves, reads and marks for deletion a `zz` card and sets the policy; returns the methods that
/// failed, with their codes. The save runs `fill`, `check(Commit)`, the invariants and, for the
/// response, `check(Edit)`, `view` and `check(Withdraw)` (the mark rule in `availableActions`,
/// whose failure only disables the command); `catalog.get` runs `view`, and the mark runs
/// `check(Withdraw)`.
fn exercise(t: &mut TestApp, hook: Hook) -> Vec<(&'static str, i64)> {
    let note = match hook {
        Hook::Invariants => "invariants",
        Hook::Fill
        | Hook::CheckEdit
        | Hook::CheckCommit
        | Hook::CheckWithdraw
        | Hook::View
        | Hook::Policy => "",
    };
    let mut failed = Vec::new();
    let mut note_of = |method: &'static str, r: &std::result::Result<Value, RpcError>| {
        if let Err(e) = r {
            failed.push((method, e.code));
        }
    };
    let saved = t.call(
        "catalog.save",
        json!({"type": ZzPlace::CODE, "item": {"name": "Картка", "data": {"note": note}}}),
    );
    note_of("catalog.save", &saved);
    if let Ok(item) = &saved {
        note_of(
            "catalog.get",
            &t.call(
                "catalog.get",
                json!({"type": ZzPlace::CODE, "id": item["id"]}),
            ),
        );
        note_of(
            "catalog.markDeleted",
            &t.call(
                "catalog.markDeleted",
                json!({"type": ZzPlace::CODE, "id": item["id"], "mark": true}),
            ),
        );
    }
    let org = t.org("ТОВ «Тест»");
    note_of(
        "policy.set",
        &t.call(
            "policy.set",
            json!({"org": org, "validFrom": "2026-01-01", "policy": {}}),
        ),
    );
    failed
}

#[test]
fn no_hook_of_a_catalog_owner_or_a_policy_check_writes_the_table_of_another_module() {
    let internal = engine::testing::RpcError::from(Error::internal("x")).code;
    let mut wrote = Vec::new();
    for (hook, method) in [
        (Hook::Fill, "catalog.save"),
        (Hook::CheckEdit, "catalog.save"),
        (Hook::CheckCommit, "catalog.save"),
        // The save's response already asks the withdrawal rule for «Позначити на вилучення» in
        // `availableActions`: its rejected write disables the command with the reason (and is
        // logged by the server) instead of failing the response; the mark fails.
        (Hook::CheckWithdraw, "catalog.markDeleted"),
        // The save's response already shows the field states.
        (Hook::View, "catalog.save"),
        (Hook::Invariants, "catalog.save"),
        (Hook::Policy, "policy.set"),
    ] {
        let mut t = TestApp::builder().module(Yy).module(Zz(hook)).build();
        let failed = exercise(&mut t, hook);
        let n = written(&t);
        if n != 0 {
            wrote.push(format!("{hook:?}: {n}"));
        }
        // The hook was reached and its write refused: only its method failed, internally.
        assert_eq!(failed, [(method, internal)], "{hook:?}");
    }
    assert!(
        wrote.is_empty(),
        "hooks that only read wrote rows into pri_yy_data: {wrote:?}"
    );
}
