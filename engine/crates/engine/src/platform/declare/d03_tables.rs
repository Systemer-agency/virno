//! D03 for tables: a table exists only as a `table!{tier, owner, entity}` declaration of the module
//! that owns it, and a migration names only the tables of the module that registers it
//! ([`super::migrations`] records that module, as the claim of the migration's id; a repeat is
//! D02).
//!
//! * **The owner of a table is the second segment of its name** (`pri_vat_erpn_statuses` belongs to
//!   `vat`, `led_core_gl_entries` to the core): a module declares (`ModuleBuilder::tables`) only
//!   tables that carry its own code, the engine only those of `core`; a module whose code has `_`
//!   (`report_builder`) owns no table, because its name would not read back.
//! * **Every table the DDL of a migration names is declared by the module of the migration**:
//!   `CREATE`/`ALTER`/`DROP TABLE`, `ALTER TABLE … RENAME TO`, `CREATE INDEX … ON`,
//!   `CREATE TRIGGER … ON` ([`ddl_tables`]). A module names only its own tables there, never a
//!   table of the core or of another module, and a table no one declared is an error too.
//! * **An index is `<table>__ix_<what>`**, after the table it is on ([`ddl_objects`]). A module's
//!   DDL may not create a trigger at all: the core generates the guard triggers
//!   (`<table>__trg_<purpose>`) from the declarations.
//! * A migration registered outside a module (the root of the composition, a test) has no namespace
//!   to check.

use super::ENGINE as CORE_MODULE;
use super::{Check, Finding, Mode, finding};
use crate::app::AppBuilder;

/// A table outside the namespace of its migration's module is an error of `build`.
pub(crate) const MODE: Mode = Mode::Error;

/// What a DDL statement does to a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ddl {
    /// `CREATE TABLE`, the new name of `ALTER TABLE … RENAME TO`.
    Create,
    /// `ALTER TABLE`, `DROP TABLE`, the table of `CREATE INDEX … ON`, `CREATE TRIGGER … ON`.
    Touch,
}

/// The tokens of `sql`, lower case: identifiers (quoted ones unquoted) and the punctuation `.`,
/// `;`, `(`; comments and string literals dropped.
fn tokens(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut chars = sql.chars().peekable();
    let flush = |word: &mut String, out: &mut Vec<String>| {
        if !word.is_empty() {
            out.push(std::mem::take(word));
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '-' if chars.peek() == Some(&'-') => {
                flush(&mut word, &mut out);
                for n in chars.by_ref() {
                    if n == '\n' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'*') => {
                flush(&mut word, &mut out);
                chars.next();
                let mut star = false;
                for n in chars.by_ref() {
                    if star && n == '/' {
                        break;
                    }
                    star = n == '*';
                }
            }
            '\'' => {
                flush(&mut word, &mut out);
                for n in chars.by_ref() {
                    if n == '\'' {
                        break;
                    }
                }
            }
            '"' | '`' | '[' => {
                flush(&mut word, &mut out);
                let close = match c {
                    '[' => ']',
                    other => other,
                };
                for n in chars.by_ref() {
                    if n == close {
                        break;
                    }
                    word.extend(n.to_lowercase());
                }
                flush(&mut word, &mut out);
            }
            c if c.is_alphanumeric() || c == '_' || c == '$' => word.extend(c.to_lowercase()),
            '.' | ';' | '(' => {
                flush(&mut word, &mut out);
                out.push(c.to_string());
            }
            _ => flush(&mut word, &mut out),
        }
    }
    flush(&mut word, &mut out);
    out
}

/// The tables the DDL statements of `sql` create or touch, in the order of the text.
pub(crate) fn ddl_tables(sql: &str) -> Vec<(Ddl, String)> {
    let t = tokens(sql);
    // Past the end: the empty token, which no keyword matches.
    let at = |i: usize| match t.get(i) {
        Some(token) => token.as_str(),
        None => "",
    };
    // `if not exists` / `if exists`
    let skip_if = |i: usize| match (at(i), at(i + 1)) {
        ("if", "not") => i + 3,
        ("if", _) => i + 2,
        _ => i,
    };
    // A name, maybe `schema.name`: (the name, the index after it).
    let name = |i: usize| match at(i + 1) {
        "." => (at(i + 2).to_string(), i + 3),
        _ => (at(i).to_string(), i + 1),
    };
    let mut out = Vec::new();
    let mut start = true;
    let mut i = 0;
    while i < t.len() {
        if !start {
            start = at(i) == ";";
            i += 1;
            continue;
        }
        start = at(i) == ";";
        match at(i) {
            "create" => {
                let mut j = i + 1;
                while matches!(at(j), "temp" | "temporary" | "unique") {
                    j += 1;
                }
                match at(j) {
                    "table" => {
                        let (table, _) = name(skip_if(j + 1));
                        out.push((Ddl::Create, table));
                    }
                    "index" => {
                        let (_, k) = name(skip_if(j + 1));
                        if at(k) == "on" {
                            out.push((Ddl::Touch, name(k + 1).0));
                        }
                    }
                    "trigger" => {
                        let (_, mut k) = name(skip_if(j + 1));
                        while !matches!(at(k), "on" | "begin" | ";" | "") {
                            k += 1;
                        }
                        if at(k) == "on" {
                            out.push((Ddl::Touch, name(k + 1).0));
                        }
                    }
                    _ => {}
                }
            }
            "alter" if at(i + 1) == "table" => {
                let (table, k) = name(i + 2);
                out.push((Ddl::Touch, table));
                if at(k) == "rename" && at(k + 1) == "to" {
                    out.push((Ddl::Create, name(k + 2).0));
                }
            }
            "drop" if at(i + 1) == "table" => {
                out.push((Ddl::Touch, name(skip_if(i + 2)).0));
            }
            _ => {}
        }
        i += 1;
    }
    out.retain(|(_, table)| !table.is_empty());
    out
}

/// An index or a trigger a DDL statement creates: its kind, name and the table it is on.
pub(crate) fn ddl_objects(sql: &str) -> Vec<(store::table::Object, String, String)> {
    let t = tokens(sql);
    let at = |i: usize| match t.get(i) {
        Some(token) => token.as_str(),
        None => "",
    };
    let skip_if = |i: usize| match (at(i), at(i + 1)) {
        ("if", "not") => i + 3,
        ("if", _) => i + 2,
        _ => i,
    };
    let name = |i: usize| match at(i + 1) {
        "." => (at(i + 2).to_string(), i + 3),
        _ => (at(i).to_string(), i + 1),
    };
    let mut out = Vec::new();
    let mut start = true;
    for i in 0..t.len() {
        let was_start = start;
        start = at(i) == ";";
        if !was_start || at(i) != "create" {
            continue;
        }
        let mut j = i + 1;
        while matches!(at(j), "temp" | "temporary" | "unique") {
            j += 1;
        }
        let kind = match at(j) {
            "index" => store::table::Object::Index,
            "trigger" => store::table::Object::Trigger,
            _ => continue,
        };
        let (object, mut k) = name(skip_if(j + 1));
        while !matches!(at(k), "on" | "begin" | ";" | "") {
            k += 1;
        }
        if at(k) == "on" {
            out.push((kind, object, name(k + 1).0));
        }
    }
    out
}

/// The derived tables (`drv_…`) that a DDL statement gives a `UNIQUE` key: `CREATE TABLE drv_…`
/// with `UNIQUE` in its body, or `CREATE UNIQUE INDEX … ON drv_…`. By design, a uniqueness that
/// rejects a write lives in the primary tables, never in the derived ones. `table!` keeps the same
/// rule for a declaration with its columns; this one covers hand-written DDL.
pub(crate) fn derived_unique(sql: &str) -> Vec<String> {
    let t = tokens(sql);
    let mut out = Vec::new();
    for stmt in t.split(|token| token == ";") {
        let at = |i: usize| match stmt.get(i) {
            Some(token) => token.as_str(),
            None => "",
        };
        let name = |i: usize| match at(i + 1) {
            "." => at(i + 2),
            _ => at(i),
        };
        let skip_if = |i: usize| match (at(i), at(i + 1)) {
            ("if", "not") => i + 3,
            ("if", _) => i + 2,
            _ => i,
        };
        if at(0) != "create" || !stmt.iter().any(|token| token == "unique") {
            continue;
        }
        let mut j = 1;
        while matches!(at(j), "temp" | "temporary" | "unique") {
            j += 1;
        }
        let table = match at(j) {
            "table" => name(skip_if(j + 1)),
            "index" => match stmt.iter().position(|token| token == "on") {
                Some(on) => name(on + 1),
                None => continue,
            },
            _ => continue,
        };
        if table.starts_with("drv_") && !out.iter().any(|t: &String| t == table) {
            out.push(table.to_string());
        }
    }
    out
}

/// The module that registered the migration `id`; empty if it was registered outside a module.
fn owner<'a>(b: &'a AppBuilder, id: &str) -> Option<&'a str> {
    super::d02_unique::claimant(b, "migration_id", id)
}

/// The owner segment in the table names of `module`: `core` for the engine, otherwise the module's
/// code.
pub(crate) fn owner_segment(module: &str) -> &str {
    if module == CORE_MODULE {
        store::table::CORE
    } else {
        module
    }
}

/// The module that declared each table.
fn declared(b: &AppBuilder) -> std::collections::HashMap<&'static str, &str> {
    b.tables
        .iter()
        .map(|t| (t.table.name(), t.module.as_str()))
        .collect()
}

/// Table owners for the run-time guard of the tables (`write_guard.rs`), taken from the
/// declarations, the same rule as this check.
pub(crate) fn table_owners(b: &AppBuilder) -> crate::platform::write_guard::TableOwners {
    let ids: std::collections::HashMap<&str, crate::platform::manifest::ModuleId> =
        b.manifests.iter().map(|m| (m.code, m.id())).collect();
    let mut tables = std::collections::HashMap::new();
    for t in &b.tables {
        let owner = if t.module == CORE_MODULE {
            crate::platform::write_guard::Owner::Core
        } else {
            match ids.get(t.module.as_str()) {
                Some(id) => crate::platform::write_guard::Owner::Module(*id),
                None => continue,
            }
        };
        tables.insert(t.table.name().to_string(), owner);
    }
    let mut migrations = std::collections::HashMap::new();
    for m in &b.migrations {
        let Some(code) = owner(b, m.id) else { continue };
        if super::CORE_MODULES.contains(&code) {
            continue;
        }
        if let Some(id) = ids.get(code) {
            migrations.insert(m.id, *id);
        }
    }
    crate::platform::write_guard::TableOwners::new(tables)
        .with_migrations(migrations)
        .with_dated(b.dated_tables.iter().map(|(t, _)| t.name()).collect())
        .with_own(
            b.tables
                .iter()
                .map(|d| d.table)
                .filter(|t| {
                    t.owner() != store::table::CORE
                        && matches!(
                            t.tier(),
                            crate::platform::storage::Tier::Primary
                                | crate::platform::storage::Tier::Ledger
                                | crate::platform::storage::Tier::System
                                | crate::platform::storage::Tier::Derived
                        )
                })
                .map(|t| t.name())
                .collect(),
        )
        .with_referenced(
            b.tables
                .iter()
                .map(|d| d.table)
                .filter(|t| t.owner() != store::table::CORE)
                .flat_map(|t| {
                    let by_columns = t.columns().iter().filter_map(|c| c.reference());
                    let by_constraints = t.shape().constraints.iter().filter_map(|c| match c {
                        store::table::Constraint::ForeignKey { to, .. } => Some(*to),
                        store::table::Constraint::Check(_)
                        | store::table::Constraint::Unique(_) => None,
                    });
                    by_columns.chain(by_constraints)
                })
                .flat_map(|r| r.columns.iter().map(move |c| (r.table, *c)))
                .collect(),
        )
}

/// The id of a module's migration names its owner: `<module>_e<epoch>_<NNN>`. A database keeps only
/// the ids of its migrations, so the owner of a migration unknown to a build is read from the id
/// (`store::migration_owner`). Test modules are exempt.
fn migration_ids(b: &AppBuilder, out: &mut Vec<Finding>) {
    let of_tests = |module: &str| b.manifests.iter().any(|m| m.code == module && m.of_tests);
    for m in &b.migrations {
        let Some(module) = owner(b, m.id).filter(|o| !o.is_empty()) else {
            continue;
        };
        if !of_tests(module) && store::migration_owner(m.id) != Some(module) {
            out.push(finding(
                Check::D03,
                MODE,
                module,
                format!("migration:{}", m.id),
                format!(
                    "міграцію «{}» модуля «{module}» названо не за правилом \
                     <власник>_e<епоха>_<NNN> (напр. «{module}_e9_001»): за назвою база знає \
                     власника міграції, якої немає в збірці",
                    m.id
                ),
            ));
        }
    }
}

pub(crate) fn check(b: &AppBuilder, out: &mut Vec<Finding>) {
    migration_ids(b, out);
    let declared = declared(b);
    let mut push = |module: &str, table: &str, body: String| {
        out.push(finding(
            Check::D03,
            MODE,
            module,
            format!("table:{table}"),
            body,
        ));
    };
    // The declarations: the owner of a table is the module that declares it.
    for t in &b.tables {
        let module = t.module.as_str();
        let want = owner_segment(module);
        // One segment: `pri_report_builder_x` parses too (owner `report`), so the code itself.
        let one_segment = !want.is_empty()
            && want
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
        if !one_segment {
            push(
                module,
                t.table.name(),
                format!(
                    "таблиця «{}»: модуль «{module}» не може мати таблиць — його код не є одним \
                     сегментом [a-z0-9]+ назви <шар>_<власник>_<сутність>",
                    t.table.name()
                ),
            );
        } else if t.table.owner() != want {
            push(
                module,
                t.table.name(),
                format!(
                    "таблиця «{}» з власником «{}» оголошена модулем «{module}»: таблиці модуля \
                     мають власника «{want}»",
                    t.table.name(),
                    t.table.owner()
                ),
            );
        }
    }
    // Checks migration DDL: it may use only the module's own declared tables, with objects named
    // after them.
    for m in &b.migrations {
        let Some(module) = owner(b, m.id).filter(|o| !o.is_empty()) else {
            continue;
        };
        let mut seen: Vec<String> = Vec::new();
        let sql = m.sql_text();
        for (_, table) in ddl_tables(&sql) {
            if seen.contains(&table) {
                continue;
            }
            seen.push(table.clone());
            let why = match declared.get(table.as_str()) {
                Some(d) if *d == module => None,
                Some(d) if *d == CORE_MODULE => Some(format!(
                    "таблиця «{table}» поза простором модуля ({}): це таблиця ядра (міграція «{}»)",
                    owner_segment(module),
                    m.id
                )),
                Some(d) => Some(format!(
                    "таблиця «{table}» поза простором модуля ({}): її оголосив модуль «{d}» \
                     (міграція «{}»)",
                    owner_segment(module),
                    m.id
                )),
                None => Some(format!(
                    "таблиця «{table}» не оголошена: кожна таблиця — оголошення table!{{tier, \
                     owner, entity}} модуля, що її створює (ModuleBuilder::tables; міграція «{}»)",
                    m.id
                )),
            };
            if let Some(body) = why {
                push(module, &table, body);
            }
        }
        for table in derived_unique(&sql) {
            push(
                module,
                &table,
                format!(
                    "похідна таблиця «{table}» з ключем UNIQUE (міграція «{}»): унікальність, що \
                     відмовляє в записі, — ключ первинної таблиці; похідний рядок запису не вирішує",
                    m.id
                ),
            );
        }
        for (kind, object, table) in ddl_objects(&sql) {
            // The guard triggers are generated from the mutability of the declarations and set by
            // the frame of the opening: no module writes a trigger.
            if kind == store::table::Object::Trigger {
                push(
                    module,
                    &table,
                    format!(
                        "тригер «{object}» таблиці «{table}» у DDL модуля: тригери будує рамка з \
                         оголошення table!{{mutability}} (міграція «{}»)",
                        m.id
                    ),
                );
                continue;
            }
            let named = store::table::object_table(&object, kind).map(|(t, _)| t);
            if named != Some(table.as_str()) {
                let (what, rule) = match kind {
                    store::table::Object::Index => ("індекс", "__ix_"),
                    store::table::Object::Trigger => ("тригер", "__trg_"),
                };
                push(
                    module,
                    &table,
                    format!(
                        "{what} «{object}» таблиці «{table}» названо не за правилом \
                         <таблиця>{rule}<що> (міграція «{}»)",
                        m.id
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{AppBuilder, Module};
    use crate::platform::manifest::Manifest;
    use crate::platform::storage::Table;
    use store::Migration;

    /// A test module: `code`, its tables and its migrations.
    struct M(&'static str, &'static [Table], &'static [Migration]);

    impl Module for M {
        fn manifest(&self) -> Manifest {
            Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            m.tables(self.1);
            let mut app = m.app().core();
            app.migrations(self.2);
        }
    }

    fn error_of(b: AppBuilder) -> String {
        match b.build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("the build must fail"),
        }
    }

    const SHOP_ORDERS: Table = store::table! { tier: Primary, owner: shop, entity: orders };
    const BANK_CARDS: Table = store::table! { tier: Primary, owner: bank, entity: cards };
    const SHOP: &[Migration] = &[Migration::new(
        "shop_e9_001",
        "CREATE TABLE pri_shop_orders (id TEXT PRIMARY KEY);
         CREATE TABLE pri_bank_cards (id TEXT PRIMARY KEY);
         CREATE TABLE pri_shop_drafts (id TEXT PRIMARY KEY);
         CREATE INDEX pri_core_documents__ix_shop_docs ON pri_core_documents(type);
         CREATE TRIGGER pri_core_catalog_items__trg_shop_guard BEFORE DELETE ON pri_core_catalog_items
         BEGIN SELECT RAISE(ABORT, 'no ON pri_shop_orders'); END;",
    )];

    /// A module created a table of another module, one nobody declared, and an
    /// index and a trigger on tables of the core, and `build` let it through.
    #[test]
    fn a_table_outside_the_declarations_of_its_module_is_an_error() {
        let err = error_of(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(M("bank", &[BANK_CARDS], &[]))
                .module(M("shop", &[SHOP_ORDERS], SHOP)),
        );
        for text in [
            "D03 [shop] таблиця «pri_bank_cards» поза простором модуля (shop): її оголосив модуль «bank»",
            "D03 [shop] таблиця «pri_shop_drafts» не оголошена",
            "D03 [shop] таблиця «pri_core_documents» поза простором модуля (shop): це таблиця ядра",
            "D03 [shop] таблиця «pri_core_catalog_items» поза простором модуля (shop): це таблиця ядра",
        ] {
            assert!(err.contains(text), "{text}\n{err}");
        }
        assert!(!err.contains("«pri_shop_orders»"), "{err}");
    }

    const FOREIGN_OWNER: Table = store::table! { tier: Primary, owner: bank, entity: orders };
    const OF_REPORTS: Table = store::table! { tier: Primary, owner: report, entity: variants };

    /// A table's owner is the module that declares it: another owner in its name, or a module whose
    /// code is not a single segment, fails `build`.
    #[test]
    fn a_module_declares_only_tables_of_its_own_owner() {
        let err = error_of(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(M("bank", &[], &[]))
                .module(M("shop", &[FOREIGN_OWNER], &[]))
                .module(M("report_builder", &[OF_REPORTS], &[])),
        );
        for text in [
            "D03 [shop] таблиця «pri_bank_orders» з власником «bank» оголошена модулем «shop»: \
             таблиці модуля мають власника «shop»",
            "D03 [report_builder] таблиця «pri_report_variants»: модуль «report_builder» не може \
             мати таблиць",
        ] {
            assert!(err.contains(text), "{text}\n{err}");
        }
    }

    const SHOP_BAD_NAMES: &[Migration] = &[Migration::new(
        "shop_e9_002",
        "CREATE TABLE pri_shop_orders (id TEXT PRIMARY KEY, at TEXT);
         CREATE INDEX shop_orders_at ON pri_shop_orders(at);
         CREATE INDEX pri_shop_orders__ix_at ON pri_shop_orders(at);
         CREATE TRIGGER pri_core_documents__trg_x BEFORE DELETE ON pri_shop_orders
         BEGIN SELECT 1; END;
         CREATE TRIGGER pri_shop_orders__trg_guard BEFORE DELETE ON pri_shop_orders
         BEGIN SELECT RAISE(ABORT, 'x'); END;",
    )];

    /// An index is named after its table. A trigger in a module's DDL is an error whatever its
    /// name: the frame generates the guard triggers from the declarations.
    #[test]
    fn an_index_and_a_trigger_are_named_after_their_table() {
        let err = error_of(AppBuilder::new().platform(crate::EngineModule).module(M(
            "shop",
            &[SHOP_ORDERS],
            SHOP_BAD_NAMES,
        )));
        for text in [
            "індекс «shop_orders_at» таблиці «pri_shop_orders» названо не за правилом",
            "тригер «pri_core_documents__trg_x» таблиці «pri_shop_orders» у DDL модуля",
            "тригер «pri_shop_orders__trg_guard» таблиці «pri_shop_orders» у DDL модуля: тригери \
             будує рамка",
        ] {
            assert!(err.contains(text), "{text}\n{err}");
        }
        assert!(!err.contains("pri_shop_orders__ix_at"), "{err}");
    }

    const SHOP_CACHE: Table = store::table! { tier: Derived, owner: shop, entity: cache };
    const SHOP_CACHE_UNIQUE: &[Migration] = &[Migration::new(
        "shop_e9_004",
        "CREATE TABLE IF NOT EXISTS main.drv_shop_cache (k TEXT NOT NULL UNIQUE, v TEXT);
         CREATE UNIQUE INDEX drv_shop_cache__ix_v ON drv_shop_cache(v);",
    )];

    /// A derived table of a module, declared by its name, with a hand-written DDL: a `UNIQUE` key
    /// (in the body or through an index) fails `build`, as a declaration with its columns fails to
    /// compile (the module built).
    #[test]
    fn a_derived_table_has_no_unique_key_in_a_hand_written_ddl() {
        let err = error_of(AppBuilder::new().platform(crate::EngineModule).module(M(
            "shop",
            &[SHOP_CACHE],
            SHOP_CACHE_UNIQUE,
        )));
        assert!(
            err.contains("D03 [shop] похідна таблиця «drv_shop_cache» з ключем UNIQUE"),
            "{err}"
        );
        assert_eq!(
            super::derived_unique(
                "CREATE TABLE drv_x (a TEXT REFERENCES pri_y(id) ON DELETE CASCADE);
                 CREATE UNIQUE INDEX pri_y__ix_a ON pri_y(a);
                 CREATE INDEX drv_x__ix_a ON drv_x(a);"
            ),
            Vec::<String>::new()
        );
    }

    const SHOP_GOOD: &[Migration] = &[Migration::new(
        "shop_e9_003",
        "CREATE TABLE pri_shop_orders (id TEXT PRIMARY KEY, at TEXT);
         CREATE INDEX pri_shop_orders__ix_at ON pri_shop_orders(at);",
    )];

    /// Declared, created and named by the rule: no report about the tables.
    #[test]
    fn the_own_declared_tables_pass() {
        let app = AppBuilder::new()
            .platform(crate::EngineModule)
            .module(M("shop", &[SHOP_ORDERS], SHOP_GOOD))
            .build()
            .expect("own tables");
        let tables: Vec<_> = app
            .declaration_findings()
            .iter()
            .filter(|f| f.subject.starts_with("table:"))
            .collect();
        assert!(tables.is_empty(), "{tables:?}");
        assert!(
            app.tables()
                .iter()
                .any(|t| t.table == SHOP_ORDERS && t.module == "shop")
        );
    }

    const CLOSING: &[Migration] = &[Migration::new("closing_e9_002", "SELECT 1;")];
    const AGAIN: &[Migration] = &[Migration::new("closing_e9_002", "SELECT 1;")];

    /// The registering module claims a migration's id, so a repeated id fails `build` before
    /// `store::migrate` rejects the database.
    #[test]
    fn a_migration_id_registered_twice_is_an_error() {
        let err = error_of(
            AppBuilder::new()
                .module(M("closing", &[], CLOSING))
                .module(M("tax", &[], AGAIN)),
        );
        assert!(
            err.contains(
                "D02 [tax] ідентифікатор міграції «closing_e9_002» оголошено двічі: модулями \
                 «closing» і «tax»"
            ),
            "{err}"
        );
    }

    const UNNAMED: &[Migration] = &[Migration::new("closing_002", "SELECT 1;")];

    /// The id of a migration of a module names its owner: `<module>_e<N>_<NNN>`.
    #[test]
    fn a_migration_id_names_its_module() {
        let err = error_of(AppBuilder::new().module(M("closing", &[], UNNAMED)));
        assert!(
            err.contains(
                "D03 [closing] міграцію «closing_002» модуля «closing» названо не за правилом"
            ),
            "{err}"
        );
        let err = error_of(AppBuilder::new().module(M("tax", &[], CLOSING)));
        assert!(
            err.contains("міграцію «closing_e9_002» модуля «tax»"),
            "{err}"
        );
    }

    #[test]
    fn the_ddl_names_its_tables() {
        use super::Ddl::{Create, Touch};
        let sql = "create temp table if not exists \"Quoted\" (x);
            CREATE UNIQUE INDEX IF NOT EXISTS i ON main.t1(a);
            CREATE TRIGGER IF NOT EXISTS g AFTER UPDATE OF a ON [t2] BEGIN
              INSERT INTO t3 VALUES ('; create table t4 (x)');
            END;
            /* drop table t5; */ ALTER TABLE t6 RENAME TO t7;
            ALTER TABLE t8 RENAME COLUMN a TO b;
            DROP TABLE IF EXISTS t9; DROP INDEX i; DROP TRIGGER g;
            INSERT INTO t10 SELECT * FROM t11;";
        let want: Vec<(super::Ddl, String)> = [
            (Create, "quoted"),
            (Touch, "t1"),
            (Touch, "t2"),
            (Touch, "t6"),
            (Create, "t7"),
            (Touch, "t8"),
            (Touch, "t9"),
        ]
        .into_iter()
        .map(|(d, t)| (d, t.to_string()))
        .collect();
        assert_eq!(super::ddl_tables(sql), want);
        use store::table::Object::{Index, Trigger};
        let objects = super::ddl_objects(sql);
        assert_eq!(
            objects,
            vec![
                (Index, "i".to_string(), "t1".to_string()),
                (Trigger, "g".to_string(), "t2".to_string()),
            ]
        );
    }
}
