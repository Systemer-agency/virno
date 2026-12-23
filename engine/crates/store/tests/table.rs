//! Schema generation from a [`store::table!`] declaration: the DDL of the columns, constraints and
//! indexes, and the guard triggers of the mutability. The tests check their text, that SQLite runs
//! them, and that the guards reject what their kind forbids.

use store::codes::CodeEnum;
use store::table::{Retention, Table};

#[derive(Debug, Clone, Copy)]
enum Status {
    Draft,
    Posted,
}

impl CodeEnum for Status {
    const CODES: &'static [&'static str] = &["DRAFT", "POSTED"];
    const CLOSED: bool = true;
    fn code(self) -> &'static str {
        match self {
            Status::Draft => "DRAFT",
            Status::Posted => "POSTED",
        }
    }
    fn parse(code: &str) -> Option<Self> {
        [Status::Draft, Status::Posted]
            .into_iter()
            .find(|s| s.code() == code)
    }
}

const DOCS: Table = store::table! {
    tier: Primary, owner: core, entity: documents,
    columns: {
        id: Text [pk],
        status: Text [default("DRAFT") codes(Status)],
        body: Text [default("{}")],
        parent_id: Text [null references(pri_core_documents(id))],
        amount: BigInt [default(0) check("amount >= 0")],
        sign: Integer [default(-1)],
        at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
        hash: Text [null],
    },
    indexes: [
        ix("status", &["status", "id"]),
        ix("parent", &["parent_id"]).unique().partial("parent_id IS NOT NULL"),
    ],
    mutability: [
        NoDeleteWhen { column: "status", equals: "POSTED" },
        SetOnce("hash"),
        Mutable(&["status", "body", "parent_id"]),
    ],
    refusal: "Проведений документ не можна видалити",
    writer: Documents,
};

const PAIRS: Table = store::table! {
    tier: Ledger, owner: core, entity: pairs,
    columns: { a: Text, b: Integer [null] },
    primary_key: [a, b],
    constraints: [check("b > 0"), foreign_key(&["a"], "pri_core_documents", &["id"])],
    without_rowid: true,
    mutability: [AppendOnly],
    refusal: "Пари не змінюються",
    writer: Ledger,
    retention: Days { column: "a", days: 90 },
};

#[test]
fn the_ddl_is_generated_from_the_columns() {
    assert_eq!(
        DOCS.create_table(false),
        "CREATE TABLE pri_core_documents (\n    \
         id TEXT NOT NULL PRIMARY KEY,\n    \
         status TEXT NOT NULL DEFAULT 'DRAFT' CHECK (status IN ('DRAFT', 'POSTED')),\n    \
         body TEXT NOT NULL DEFAULT '{}',\n    \
         parent_id TEXT REFERENCES pri_core_documents(id),\n    \
         amount BIGINT NOT NULL DEFAULT 0 CHECK (amount >= 0),\n    \
         sign INTEGER NOT NULL DEFAULT -1,\n    \
         at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),\n    \
         hash TEXT\n)"
    );
    assert_eq!(
        DOCS.ddl()[2],
        "CREATE UNIQUE INDEX pri_core_documents__ix_parent ON pri_core_documents(parent_id) \
         WHERE parent_id IS NOT NULL"
    );
    assert_eq!(
        PAIRS.create_table(true),
        "CREATE TABLE IF NOT EXISTS led_core_pairs (\n    a TEXT NOT NULL,\n    b INTEGER,\n    \
         PRIMARY KEY (a, b),\n    CHECK (b > 0),\n    \
         FOREIGN KEY (a) REFERENCES pri_core_documents(id)\n) WITHOUT ROWID"
    );
    assert_eq!(
        PAIRS.retention(),
        Retention::Days {
            column: "a",
            days: 90
        }
    );
}

#[test]
fn the_guards_are_generated_from_the_mutability() {
    let t: Vec<(String, String)> = DOCS
        .guard_triggers()
        .into_iter()
        .map(|t| (t.name, t.sql))
        .collect();
    let refuse = "BEGIN SELECT RAISE(ABORT, 'Проведений документ не можна видалити'); END";
    assert_eq!(
        t,
        vec![
            (
                "pri_core_documents__trg_fixed".into(),
                format!(
                    "CREATE TRIGGER pri_core_documents__trg_fixed BEFORE UPDATE OF id, amount, \
                     sign, at ON pri_core_documents {refuse}"
                )
            ),
            (
                "pri_core_documents__trg_no_delete_when".into(),
                format!(
                    "CREATE TRIGGER pri_core_documents__trg_no_delete_when BEFORE DELETE ON \
                     pri_core_documents WHEN OLD.status = 'POSTED' {refuse}"
                )
            ),
            (
                "pri_core_documents__trg_set_once".into(),
                format!(
                    "CREATE TRIGGER pri_core_documents__trg_set_once BEFORE UPDATE ON \
                     pri_core_documents WHEN OLD.hash IS NOT NULL {refuse}"
                )
            ),
        ]
    );
    let names: Vec<String> = PAIRS.guard_triggers().into_iter().map(|t| t.name).collect();
    assert_eq!(
        names,
        [
            "led_core_pairs__trg_no_delete",
            "led_core_pairs__trg_no_update"
        ]
    );
}

#[test]
fn the_generated_schema_runs_and_its_guards_refuse() {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch("PRAGMA recursive_triggers = ON")
        .unwrap();
    for t in [DOCS, PAIRS] {
        for sql in t.ddl() {
            conn.execute_batch(&sql).unwrap();
        }
        for g in t.guard_triggers() {
            conn.execute_batch(&g.sql).unwrap();
        }
    }
    conn.execute_batch(
        "INSERT INTO pri_core_documents(id, status) VALUES ('d1', 'POSTED'), ('d2', 'DRAFT')",
    )
    .unwrap();
    let refused = |sql: &str| {
        let e = conn.execute_batch(sql).unwrap_err().to_string();
        assert!(
            e.contains("не можна") || e.contains("не змінюються"),
            "{sql}: {e}"
        );
    };
    refused("DELETE FROM pri_core_documents WHERE id = 'd1'");
    refused("UPDATE pri_core_documents SET amount = 5 WHERE id = 'd2'");
    refused("INSERT OR REPLACE INTO pri_core_documents(id, status) VALUES ('d1', 'DRAFT')");
    conn.execute_batch("UPDATE pri_core_documents SET body = '[]', hash = 'h' WHERE id = 'd2'")
        .unwrap();
    refused("UPDATE pri_core_documents SET hash = 'g' WHERE id = 'd2'");
    refused("UPDATE pri_core_documents SET body = '{}' WHERE id = 'd2'");
    conn.execute_batch("DELETE FROM pri_core_documents WHERE status = 'DRAFT'")
        .unwrap();
    let bad = conn.execute_batch("INSERT INTO pri_core_documents(id, status) VALUES ('d3', 'X')");
    assert!(bad.unwrap_err().to_string().contains("CHECK"));
    conn.execute_batch("INSERT INTO led_core_pairs(a, b) VALUES ('d1', 1)")
        .unwrap();
    refused("UPDATE led_core_pairs SET b = 2");
    refused("DELETE FROM led_core_pairs");
    conn.execute_batch("INSERT INTO led_core_pairs(a, b) VALUES ('d1', 1) ON CONFLICT DO NOTHING")
        .unwrap();
}
