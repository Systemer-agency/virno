//! Only the platform's write API writes the core tables (invariants L0), and a module reads and
//! writes only its own tables: both are enforced by mechanisms, not conventions.
//!
//! [`install`] sets an SQLite authorizer on every connection of the application
//! (`App::prepare_connection`). It has two rules.
//!
//! **The core tables.** It rejects `INSERT`, `UPDATE` and `DELETE` on the [`CORE_TABLES`] in any
//! statement prepared while the platform is not writing. The platform's write functions
//! (`insert_gl_entry`, `insert_movement`, `set_info`, the storage of documents, catalog items and
//! versions, numbering, the period lock, the change log, users, parameters, migrations) run their
//! statements inside [`platform_write`], which raises a thread-local flag for exactly that
//! statement. Module code (a document type, a calculator, a closing step, a use case, a seeder)
//! that writes a core table with raw SQL
//! (`ctx.conn().execute("DELETE FROM pri_core_info_records …")`) fails with a clear error instead
//! of changing the books while bypassing the commit checks. Reading the core tables is not rejected
//! (the typed reads of the context; `cargo xtask check-deps`, `raw-sql`).
//!
//! **The module tables.** While the code of module A runs ([`crate::platform::acting`]: the
//! platform says whose object, method, seeder, hook or migration it executes), a statement that
//! reads or writes a table of module B is rejected, and so is a schema change
//! (`CREATE`/`ALTER`/`DROP` of a table, an index, a trigger, a view) of any table other than A's
//! own. The owner is defined as in D03 of `build`: the module that declares the table
//! (`table!{tier, owner, entity}`, the owner is the second segment of its name; the core's are
//! `*_core_*`). A's data reach B through A's port, a `Cap` or the core API, never through A's
//! tables. The xtask `foreign-sql` remains the second line of defence: it sees the literals at
//! build time, while the authorizer also catches a name a module composes
//! (`["yy", "data"].join("_")`). This rule does not apply to platform code (nothing on the stack:
//! the server, the core methods, the core migrations, the tests).
//!
//! **Why the flag is raised per statement.** SQLite calls the authorizer when a statement is
//! *prepared* (and when an expired statement is re-prepared during its step), never when a prepared
//! statement runs again. So:
//! * the flag covers only the preparation and execution of the platform's own statement: a platform
//!   function that calls back into module code (a catalog hook, `DocumentType::post`) does so
//!   outside the flag;
//! * a write statement that the platform left in the connection's cache (`prepare_cached`, keyed by
//!   the SQL text) would run for whoever prepares the same text, and the authorizer would not be
//!   asked. So every platform write is `Connection::execute` (prepared, run and dropped inside the
//!   flag), and the statements the platform caches are `SELECT`s, with one exception: the insert of
//!   a row of the books (`ledger::columns::insert_row`), which a posting repeats for every entry.
//!   The xtask `cached-writes` rejects any other such write in `engine` and `server`;
//! * so it is not the authorizer that keeps this insert from module code but the types: a module
//!   gets no connection (`ReadCtx::conn` is visible only inside the crate), `own_tables()` returns
//!   a statement only if it is read-only (one from the cache too), and `OwnConn` prepares each
//!   statement anew, so there the authorizer does judge it. Code that holds a connection (the core
//!   and the server) is trusted with it.
//!
//! The same holds for module tables: a statement of module A in the connection cache is handed to
//! module B if B prepares exactly the same text (B would have to spell out A's SQL, a literal that
//! `foreign-sql` sees). The module scope is a thread-local stack, and a statement is judged by the
//! module on top of it when it is prepared.
//!
//! The authorizer is set once per connection; setting it expires the prepared statements of the
//! connection (they are re-prepared on their next use). Toggling the flag costs nothing. A table's
//! owner is looked up once per name and connection (only while module code runs), and the last one
//! is compared first, because SQLite asks about every column of a table in turn.
//!
//! **What it costs.** SQLite calls the authorizer for every column, function and table of every
//! statement it prepares, so its cost depends on the number of preparations: the connections keep
//! the query planner stability guarantee (`store::open`), and a cached statement is not prepared
//! again for every new binding. Seeding `demo_trade` makes some 0.6 million calls; with them the
//! seeding takes 1–2 % more CPU than with no authorizer, mostly in the call itself (SQLite and
//! `rusqlite`), not in the rules. It guards the `main` database: the copies of `VACUUM INTO`
//! (backups) and the temporary schema are free, and it would not stop a module that attached the
//! database file a second time under another name, or opened it with `rusqlite::Connection::open`
//! without the application. The guard keeps honest code honest; it is not a sandbox. On PostgreSQL,
//! roles and `SECURITY DEFINER` functions give the same guarantee.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::Connection;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

use crate::platform::acting;
use crate::platform::manifest::ModuleId;
use crate::platform::storage::tables;

/// Tables that only the platform's write API writes: documents and their versions, the ledger
/// (entries, register movements, information records, costing requests, accounts, parameters and
/// the norms a month used), catalog items and their versions, numbering and counters, the period
/// lock, the change log, users, the findings of the rules of the books and the rule sets of closed
/// periods, the movement journal and the monthly totals of the ledger, files attached to documents
/// and catalog items, the explanations of the calculations, the change feed, presence and database
/// metadata (generation, chart version: the triggers on `accounts` write it inside the platform's
/// own statement). The server owns the login sessions and failed logins (`sys_core_auth_sessions`,
/// `sys_core_auth_failures`) and writes them itself.
pub const CORE_TABLES: &[&str] = &[
    tables::DOCUMENTS.name(),
    tables::DOCUMENT_VERSIONS.name(),
    tables::GL_ENTRIES.name(),
    tables::REG_MOVEMENTS.name(),
    tables::INFO_RECORDS.name(),
    tables::COSTING_REQUESTS.name(),
    tables::CATALOG_ITEMS.name(),
    tables::CATALOG_VERSIONS.name(),
    tables::PERIOD_LOCKS.name(),
    tables::NUMBERING.name(),
    tables::COUNTERS.name(),
    tables::ACCOUNTS.name(),
    tables::NORM_VERSIONS.name(),
    tables::NORM_USAGE.name(),
    tables::AUDIT_ENTRIES.name(),
    tables::AUDIT_OPERATIONS.name(),
    tables::USERS.name(),
    tables::AGENT_TOKENS.name(),
    tables::API_REQUESTS.name(),
    tables::INTEGRITY_FINDINGS.name(),
    tables::INTEGRITY_RULE_SETS.name(),
    tables::JOURNAL.name(),
    tables::GL_TOTALS.name(),
    tables::GL_SUB1_TOTALS.name(),
    tables::GL_ANALYTICS_TOTALS.name(),
    tables::GL_BALANCES.name(),
    tables::GL_DETAIL_BALANCES.name(),
    tables::GL_CORR_TOTALS.name(),
    tables::ACCOUNTABLE_BALANCES.name(),
    tables::REG_TOTALS.name(),
    tables::ATTACHMENTS.name(),
    tables::ATTACHMENT_CONTENTS.name(),
    tables::EXPLANATION_BODIES.name(),
    tables::DOC_EXPLANATION_SETS.name(),
    tables::DOC_EXPLANATIONS.name(),
    tables::CHANGE_FEED.name(),
    tables::CHANGE_SEQ.name(),
    tables::CHANGE_MARKS.name(),
    tables::BASE_META.name(),
    tables::MODULES.name(),
    tables::SETTINGS.name(),
    tables::ACCESS_ROLES.name(),
    tables::ACCESS_ROLE_GRANTS.name(),
    tables::ACCESS_ROLE_INCLUDES.name(),
    tables::ACCESS_USER_ROLES.name(),
    tables::CLOSING_VERDICTS.name(),
    tables::DOCUMENT_VERDICTS.name(),
    tables::DOCUMENT_MARKS.name(),
    tables::CATALOG_OWNERS.name(),
    tables::DOCUMENT_REFS.name(),
    tables::DOCUMENT_KEYS.name(),
    tables::DOC_COUNTS.name(),
    tables::CARD_TEXTS.name(),
];

thread_local! {
    /// Depth of the [`platform_write`] scopes on this thread.
    static WRITING: Cell<u32> = const { Cell::new(0) };
    /// The last refusal on this thread, for the error message.
    static REFUSED: RefCell<Option<Refusal>> = const { RefCell::new(None) };
    /// Authorizer calls on this thread ([`authorizer_calls`]).
    static CALLS: Cell<u64> = const { Cell::new(0) };
    /// The dated tables a write of the core opened ([`dated_write`]).
    static DATED_OPEN: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
    /// Whether a statement over a module's own tables is being prepared
    /// ([`own_statement_reading`]).
    static OWN: Cell<u32> = const { Cell::new(0) };
    /// The tables of the modules the statements prepared inside [`own_statement_reading`] read
    /// ([`own_statement_reading`]).
    static OWN_READ: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn own_preparing() -> bool {
    OWN.with(|o| o.get() > 0)
}

/// Runs `f`, the preparation of a statement over a module's own tables (`ReadCtx::own_tables`, the
/// handle of `WriteCtx::write_own`), and judges it as such: it reads no table of the core (the
/// books, the derived data `drv_core_*` and the rest are read only through the core API) and, while
/// module code runs, no table of another module (the rule of the module tables). It also returns
/// the input tables of the modules (the tiers `pri` and `led`) that the statements prepared inside
/// read, as the authorizer saw them (what a calculator reads from the tables of a module,
/// `platform::ledger::calc_reads`: `OwnTables`, `OwnConn`). The result is empty when nothing was
/// prepared: a statement taken from the cache of the connection is not judged again.
pub(crate) fn own_statement_reading<R>(f: impl FnOnce() -> R) -> (R, Vec<String>) {
    /// Closes the scope also by a panic: the depth, and the tables noted inside.
    #[repr(transparent)]
    struct Close(usize);
    impl Drop for Close {
        fn drop(&mut self) {
            OWN.with(|o| o.set(o.get() - 1));
            OWN_READ.with(|r| r.borrow_mut().truncate(self.0));
        }
    }
    let start = OWN_READ.with(|r| r.borrow().len());
    OWN.with(|o| o.set(o.get() + 1));
    let close = Close(start);
    let out = f();
    let mut read = OWN_READ.with(|r| r.borrow_mut().split_off(start));
    drop(close);
    read.sort_unstable();
    read.dedup();
    (out, read)
}

/// Runs `f` with the dated table `table` open to writes on this thread. This is the only way to
/// write its rows ([`crate::WriteCtx::write_own`], after the core's period lock). The statements
/// `f` prepares are judged while it runs.
pub(crate) fn dated_write<R>(table: &'static str, f: impl FnOnce() -> R) -> R {
    struct Close;
    impl Drop for Close {
        fn drop(&mut self) {
            DATED_OPEN.with(|o| {
                o.borrow_mut().pop();
            });
        }
    }
    DATED_OPEN.with(|o| o.borrow_mut().push(table));
    let _close = Close;
    f()
}

fn dated_open(table: &str) -> bool {
    DATED_OPEN.with(|o| o.borrow().contains(&table))
}

/// How many times the authorizer has been called on this thread since it started: once for every
/// column, function and table of every statement prepared (or prepared again) on a connection of
/// the application. The count is the same on every run of the same code and data, regardless of the
/// load of the machine, so a budget for seeding the demo databases checks it
/// (`golden_tests::cpu_norm`): a statement prepared again for every run increases it immediately.
pub fn authorizer_calls() -> u64 {
    CALLS.with(Cell::get)
}

/// Lowers the flag when a [`platform_write`] scope ends, also by a panic.
struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        WRITING.with(|w| w.set(w.get().saturating_sub(1)));
    }
}

/// Runs `f` (one statement of the platform's write API, prepared and executed inside) with the core
/// tables writable.
pub(crate) fn platform_write<R>(f: impl FnOnce() -> R) -> R {
    WRITING.with(|w| w.set(w.get() + 1));
    let _scope = Scope;
    f()
}

/// Whether the platform is writing on this thread.
pub(crate) fn writing() -> bool {
    WRITING.with(|w| w.get() > 0)
}

/// Whether `table` is a core table (of the main schema).
pub fn is_core_table(table: &str) -> bool {
    // The text search index of a guarded table (`store::table::TextSearch`, FTS5) is guarded with
    // it: its triggers write it within the write. Its shadow tables (`…_data`, `…_idx`) are not:
    // FTS5 keeps the new terms in memory and writes them there at the commit, after the write.
    CORE_TABLES.contains(&table)
        || ["__fts_substr", "__fts_words"].iter().any(|ix| {
            table
                .strip_suffix(ix)
                .is_some_and(|t| CORE_TABLES.contains(&t))
        })
}

/// Who owns a table (D03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    /// The core: a table the engine declares (`storage::tables`, owner `core`).
    Core,
    /// The module that declares the table (the owner is its code).
    Module(ModuleId),
    /// No module of the build: the tables of SQLite (`sqlite_*`), a table nobody declared, a
    /// table of a module not in this build.
    Nobody,
}

/// The table owners of an application, computed by `build` from the table declarations
/// (`declare::d03_tables::table_owners`); the authorizer of its connections consults it.
#[derive(Debug, Default)]
pub(crate) struct TableOwners {
    /// The declared tables and their owners (the owner is the second segment of the
    /// name, the module that declares it).
    tables: HashMap<String, Owner>,
    /// The module of each migration a module registered (not the core's, not those of a crate
    /// of the platform): `App::init` runs it as that module.
    migrations: HashMap<&'static str, ModuleId>,
    /// The dated tables of the modules (`storage::DatedTable`): `WriteCtx::write_own`
    /// applies the period lock to them.
    dated: std::collections::HashSet<&'static str>,
    /// The module tables whose rows are written only inside [`dated_write`] for that very table: of
    /// the tiers `pri`, `led` and `sys` by `WriteCtx::write_own`, of the tier `drv` by
    /// `DerivedTx::write_own_derived` (the calculator of its module), so opening one table allows
    /// writes to no other.
    own: std::collections::HashSet<&'static str>,
    /// The key columns `(table, column)` of the core that module tables reference (`REFERENCES`).
    /// SQLite authorizes the lookup of a foreign key's parent row as a read of these columns, so a
    /// statement over a module's own tables that writes a row with a reference reads them, and
    /// nothing else of the core.
    referenced: std::collections::HashSet<(&'static str, &'static str)>,
}

impl TableOwners {
    pub(crate) fn new(tables: HashMap<String, Owner>) -> Self {
        TableOwners {
            tables,
            migrations: HashMap::new(),
            dated: std::collections::HashSet::new(),
            own: std::collections::HashSet::new(),
            referenced: std::collections::HashSet::new(),
        }
    }

    /// The key columns of the core the tables of the modules reference (see
    /// [`TableOwners::referenced`]).
    pub(crate) fn with_referenced(
        mut self,
        referenced: std::collections::HashSet<(&'static str, &'static str)>,
    ) -> Self {
        self.referenced = referenced;
        self
    }

    /// Whether the rows of `table` are dated inputs of a period closing (`storage::DatedTable`):
    /// `WriteCtx::write_own` applies the period lock to them.
    pub(crate) fn is_dated(&self, table: &str) -> bool {
        self.dated.contains(table)
    }

    /// The dated tables (see [`TableOwners::dated`]).
    pub(crate) fn with_dated(mut self, dated: std::collections::HashSet<&'static str>) -> Self {
        self.dated = dated;
        self
    }

    /// Sets the tables written only inside `WriteCtx::write_own` (see [`TableOwners::own`]); the
    /// dated tables are among them.
    pub(crate) fn with_own(mut self, own: std::collections::HashSet<&'static str>) -> Self {
        self.own = own;
        self
    }

    /// Sets the module of each migration `id` (see [`TableOwners::migrations`]).
    pub(crate) fn with_migrations(mut self, migrations: HashMap<&'static str, ModuleId>) -> Self {
        self.migrations = migrations;
        self
    }

    /// The module that registered migration `id`; `None` for the core, a platform crate or the
    /// composition root.
    pub(crate) fn migration_module(&self, id: &str) -> Option<ModuleId> {
        self.migrations.get(id).copied()
    }

    /// The owner of `table`: the core if its guard covers the table, otherwise the owner from the
    /// declaration (the same as D03 of `build`).
    pub(crate) fn owner(&self, table: &str) -> Owner {
        if is_core_table(table) {
            return Owner::Core;
        }
        // A table no one declared is no module's: module code is refused it (D03 forbids creating
        // it, the guard any row and any schema of it).
        match self.tables.get(table) {
            Some(owner) => *owner,
            None => Owner::Nobody,
        }
    }
}

/// What the authorizer refused (the text of the error, [`refusal`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Refusal {
    /// A write to a core table outside the write API.
    Core { action: &'static str, table: String },
    /// Lifting the read-only mode of the connection.
    ReadOnly,
    /// A write to a module table outside `WriteCtx::write_own`.
    Dated { action: &'static str, table: String },
    /// A read of a core table by a statement over a module's own tables.
    OwnCore { table: String },
    /// A read or a write of a table of another module.
    Foreign {
        action: &'static str,
        table: String,
        owner: ModuleId,
        module: ModuleId,
    },
    /// From module code: a temporary object outside the module's own space, a temporary trigger or
    /// an attached database.
    Temp {
        action: &'static str,
        table: String,
        module: ModuleId,
    },
    /// A schema change to a table the module does not own.
    Schema {
        action: &'static str,
        table: String,
        owner: Owner,
        module: ModuleId,
    },
}

/// The authorizer of a connection: the owners of the tables and the owners already looked up.
struct Guard {
    owners: Arc<TableOwners>,
    seen: HashMap<Arc<str>, Owner>,
    /// The last table looked up: SQLite asks about every column of a table in turn, so most lookups
    /// compare one name and hash nothing.
    last: Option<(Arc<str>, Owner)>,
}

impl Guard {
    fn owner(&mut self, table: &str) -> Owner {
        if let Some((name, o)) = &self.last
            && **name == *table
        {
            return *o;
        }
        let (name, o) = match self.seen.get_key_value(table) {
            Some((name, o)) => (Arc::clone(name), *o),
            None => {
                let o = self.owners.owner(table);
                let name: Arc<str> = Arc::from(table);
                self.seen.insert(Arc::clone(&name), o);
                (name, o)
            }
        };
        self.last = Some((name, o));
        o
    }

    fn authorize(&mut self, ctx: AuthContext<'_>) -> Authorization {
        CALLS.with(|c| c.set(c.get().wrapping_add(1)));
        // The ownership rule goes first: both rules only deny, so the order changes no verdict,
        // only the reason reported. «The table belongs to another module» tells the author of a
        // module what is wrong better than «only through `write_own`», which a write to a table of
        // another module would not pass either.
        if let Some(module) = acting::current()
            && let Some(refusal) = self.module_rule(module, &ctx)
        {
            REFUSED.with(|r| *r.borrow_mut() = Some(refusal));
            return Authorization::Deny;
        }
        if let Some(refusal) = self.own_rule(&ctx) {
            REFUSED.with(|r| *r.borrow_mut() = Some(refusal));
            return Authorization::Deny;
        }
        authorize(ctx)
    }

    /// The rule for module tables: a row of one is written only inside [`dated_write`]
    /// (`WriteCtx::write_own`, which applies the core's period lock to a dated table and notes the
    /// change), whoever writes it (module code, a test), or by the platform's own write
    /// (`platform_write`: a database reset drops every table). A statement over a module's own
    /// tables ([`own_statement_reading`]) reads no core table: core data (the derived `drv_core_*`
    /// included) reaches a module only through the core API.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "rusqlite's `AuthAction` is `#[non_exhaustive]`; only the reads and writes of rows are judged"
    )]
    fn own_rule(&mut self, ctx: &AuthContext<'_>) -> Option<Refusal> {
        if ctx.database_name != Some("main") && ctx.database_name.is_some() {
            return None;
        }
        let (action, table) = match ctx.action {
            AuthAction::Insert { table_name } => ("INSERT", table_name),
            AuthAction::Update { table_name, .. } => ("UPDATE", table_name),
            AuthAction::Delete { table_name } => ("DELETE", table_name),
            AuthAction::Read {
                table_name,
                column_name,
            } => {
                // The parent row lookup for a foreign key of a module's table.
                if !own_preparing() {
                    return None;
                }
                match self.owner(table_name) {
                    Owner::Core if !self.owners.referenced.contains(&(table_name, column_name)) => {
                        return Some(Refusal::OwnCore {
                            table: table_name.to_string(),
                        });
                    }
                    // An input table (`pri`, `led`): what a write of another use case changes; a
                    // module's derived or service table is its own state, not an input.
                    Owner::Module(_)
                        if matches!(
                            table_name
                                .split('_')
                                .next()
                                .and_then(store::table::Tier::from_prefix),
                            Some(store::table::Tier::Primary | store::table::Tier::Ledger)
                        ) =>
                    {
                        OWN_READ.with(|r| r.borrow_mut().push(table_name.to_string()));
                    }
                    Owner::Module(_) => {}
                    Owner::Core | Owner::Nobody => {}
                }
                return None;
            }
            _ => return None,
        };
        // The platform's own writes (`platform_write`: a database reset dropping every table) are
        // not module code that got past the check.
        if !self.owners.own.contains(table) || dated_open(table) || writing() {
            return None;
        }
        Some(Refusal::Dated {
            action,
            table: table.to_string(),
        })
    }

    /// The module table rule while the code of `module` runs.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "rusqlite's `AuthAction` is `#[non_exhaustive]` with some thirty actions; only \
                  the reads and writes of rows and the changes of the schema of a table are \
                  judged, every other action (pragmas, functions, transactions) is allowed"
    )]
    fn module_rule(&mut self, module: ModuleId, ctx: &AuthContext<'_>) -> Option<Refusal> {
        // The temporary schema and the other databases of the connection. A temporary trigger fires
        // inside others' statements (another module's, or the platform's own writes with the
        // `platform_write` flag up) and runs its body there (a `TEMP TRIGGER … ON main.documents`
        // could write `pri_core_catalog_items` and another module's table). A temporary table, view
        // or index outside the module's own space shadows a database table for every unqualified
        // statement of the connection (`CREATE TEMP TABLE catalog_items`). An attached second copy
        // of the database is a schema the guard does not watch. Module code may do none of this:
        // its scratch tables are its own (`<tier>_<module>_…`).
        let temp = match ctx.action {
            AuthAction::CreateTempTrigger { table_name, .. } => {
                Some(("CREATE TEMP TRIGGER", table_name, true))
            }
            AuthAction::CreateTempTable { table_name } => {
                Some(("CREATE TEMP TABLE", table_name, false))
            }
            AuthAction::CreateTempView { view_name } => {
                Some(("CREATE TEMP VIEW", view_name, false))
            }
            AuthAction::CreateTempIndex { table_name, .. } => {
                Some(("CREATE TEMP INDEX", table_name, false))
            }
            AuthAction::Attach { filename } => Some(("ATTACH", filename, true)),
            _ => None,
        };
        if let Some((action, table, always)) = temp {
            let owner = self.owner(table);
            // A scratch object no one declared is the module's by its name
            // (`<tier>_<module>_<entity>`); a declared table keeps its declared owner.
            let own_by_name = owner == Owner::Nobody
                && store::table::Table::parse(table).is_some_and(|(_, o, _)| o == module.as_str());
            if always || (owner != Owner::Module(module) && !own_by_name) {
                return Some(Refusal::Temp {
                    action,
                    table: table.to_string(),
                    module,
                });
            }
            return None;
        }
        let (action, table, schema, database) = match ctx.action {
            // A read of a table without any column (`SELECT COUNT(*) FROM t`) arrives with column
            // `""` and the schema as the query spells it, none if unqualified (`sqlite3.c`,
            // «colUsed==0»): it is taken as the database itself, since for a temporary table of
            // that name the module would be reading its copy.
            AuthAction::Read {
                table_name,
                column_name: "",
            } => (
                "SELECT",
                table_name,
                false,
                ctx.database_name.or(Some("main")),
            ),
            AuthAction::Read { table_name, .. } => ("SELECT", table_name, false, ctx.database_name),
            AuthAction::Insert { table_name } => ("INSERT", table_name, false, ctx.database_name),
            AuthAction::Update { table_name, .. } => {
                ("UPDATE", table_name, false, ctx.database_name)
            }
            AuthAction::Delete { table_name } => ("DELETE", table_name, false, ctx.database_name),
            AuthAction::CreateTable { table_name } => {
                ("CREATE TABLE", table_name, true, ctx.database_name)
            }
            AuthAction::CreateIndex { table_name, .. } => {
                ("CREATE INDEX", table_name, true, ctx.database_name)
            }
            AuthAction::CreateTrigger { table_name, .. } => {
                ("CREATE TRIGGER", table_name, true, ctx.database_name)
            }
            AuthAction::CreateView { view_name } => {
                ("CREATE VIEW", view_name, true, ctx.database_name)
            }
            AuthAction::DropTable { table_name } => {
                ("DROP TABLE", table_name, true, ctx.database_name)
            }
            AuthAction::DropIndex { table_name, .. } => {
                ("DROP INDEX", table_name, true, ctx.database_name)
            }
            AuthAction::DropTrigger { table_name, .. } => {
                ("DROP TRIGGER", table_name, true, ctx.database_name)
            }
            AuthAction::DropView { view_name } => ("DROP VIEW", view_name, true, ctx.database_name),
            AuthAction::AlterTable {
                database_name,
                table_name,
            } => ("ALTER TABLE", table_name, true, Some(database_name)),
            _ => return None,
        };
        // Only the database itself: the temporary schema belongs to the connection, and `vacuum_db`
        // is a backup.
        if database != Some("main") {
            return None;
        }
        let owner = self.owner(table);
        // A row of a core table that is not in `CORE_TABLES` (the closed months with their
        // fingerprints `pri_core_closing_periods`, the report variants `rb_*`, the wizard drafts):
        // module code may not change it any more than a listed core table; only the platform's
        // write API does, inside `platform_write`.
        if owner == Owner::Core
            && !schema
            && action != "SELECT"
            && !is_core_table(table)
            && !writing()
        {
            return Some(Refusal::Core {
                action,
                table: table.to_string(),
            });
        }
        let foreign = match owner {
            Owner::Module(o) => o != module,
            // A module may not change the schema of a core table or of a table no module owns; the
            // core table rule judges the rows of such a table.
            Owner::Core | Owner::Nobody => schema,
        };
        if !foreign {
            return None;
        }
        let table = table.to_string();
        Some(match owner {
            Owner::Module(o) if !schema => Refusal::Foreign {
                action,
                table,
                owner: o,
                module,
            },
            Owner::Module(_) | Owner::Core | Owner::Nobody => Refusal::Schema {
                action,
                table,
                owner,
                module,
            },
        })
    }
}

/// The rule for core tables and read-only mode.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "rusqlite's `AuthAction` is `#[non_exhaustive]` with some thirty actions; only the \
              writes of rows are guarded, every other action (reads, schema, pragmas) is allowed"
)]
fn authorize(ctx: AuthContext<'_>) -> Authorization {
    let (action, table) = match ctx.action {
        AuthAction::Insert { table_name } => ("INSERT", table_name),
        AuthAction::Update { table_name, .. } => ("UPDATE", table_name),
        AuthAction::Delete { table_name } => ("DELETE", table_name),
        AuthAction::Pragma {
            pragma_name,
            pragma_value: Some(value),
        } if pragma_name.eq_ignore_ascii_case(QUERY_ONLY) && !writing() && !truthy(value) => {
            REFUSED.with(|r| *r.borrow_mut() = Some(Refusal::ReadOnly));
            return Authorization::Deny;
        }
        _ => return Authorization::Allow,
    };
    // Only the database itself (`main`) is guarded: the `VACUUM INTO` of the backups copies every
    // table into the attached `vacuum_db`, and the temporary schema is private to the connection.
    if ctx.database_name != Some("main") || !is_core_table(table) || writing() {
        return Authorization::Allow;
    }
    REFUSED.with(|r| {
        *r.borrow_mut() = Some(Refusal::Core {
            action,
            table: table.to_string(),
        })
    });
    Authorization::Deny
}

/// The pragma that makes a connection read-only. The platform sets it around code that only reads
/// (`DocumentType::post`, `ClosingStep::run`) and lifts it itself ([`platform_write`]); a module
/// that lifted it through `ReadCtx::conn` would write beyond its context. Turning it on is
/// unrestricted (the server makes its read connections read-only).
const QUERY_ONLY: &str = "query_only";

/// A value of a boolean pragma that turns it on (`1`, `ON`, `TRUE`, `YES`, any case).
fn truthy(value: &str) -> bool {
    let v = value.trim().trim_matches(|c| c == '\'' || c == '"');
    ["1", "on", "true", "yes"]
        .iter()
        .any(|t| v.eq_ignore_ascii_case(t))
}

/// Installs the authorizer on a connection (`App::prepare_connection`) with the application's table
/// owners.
pub(crate) fn install(conn: &mut Connection, owners: Arc<TableOwners>) -> rusqlite::Result<()> {
    let mut guard = Guard {
        owners,
        seen: HashMap::new(),
        last: None,
    };
    store::profile::install_authorizer(conn, move |ctx: AuthContext<'_>| guard.authorize(ctx))
}

/// Takes the last rejection of the guard on this thread (`None` if `e` is not a rejection of the
/// guard).
fn take_refusal(e: &rusqlite::Error) -> Option<Refusal> {
    if e.sqlite_error_code() != Some(rusqlite::ErrorCode::AuthorizationForStatementDenied) {
        return None;
    }
    REFUSED.with(|r| r.borrow_mut().take())
}

/// A rejected statement: its text and whether it was a write (a read of another module's table is
/// not a write, so read-only code that counts rejected writes does not count it).
pub(crate) struct Refused {
    pub text: String,
    pub write: bool,
    /// A rejection by the module table rule (not by the core table rule or the read-only mode).
    pub modules: bool,
}

/// The message of a rejected statement (`None` if the last error was not a rejection of the guard).
pub(crate) fn refusal(e: &rusqlite::Error) -> Option<Refused> {
    let r = take_refusal(e)?;
    let write = !matches!(
        r,
        Refusal::Foreign {
            action: "SELECT",
            ..
        } | Refusal::OwnCore { .. }
    );
    let modules = matches!(
        r,
        Refusal::Foreign { .. }
            | Refusal::Schema { .. }
            | Refusal::Temp { .. }
            | Refusal::OwnCore { .. }
    );
    let text = match r {
        Refusal::ReadOnly => format!(
            // dialect: the rejection text of the connection's authorizer names the pragma it guards
            // (the authorizer is SQLite's own, not part of a dialect layer)
            "зняти режим «лише читання» з'єднання (PRAGMA {QUERY_ONLY}) поза платформою \
             заборонено: код, що лише читає (проведення документа, крок закриття), пише тільки \
             через свій результат і делегати контексту"
        ),
        Refusal::Dated { action, table } => format!(
            "запис у таблицю модуля «{table}» ({action}) лише через запис таблиць модуля ядром: \
             заборону змін закритого періоду й позначку зміни ставить ядро"
        ),
        Refusal::OwnCore { table } => format!(
            "запит таблиць модуля читає таблицю ядра «{table}»: дані ядра модуль читає лише \
             через API ядра"
        ),
        Refusal::Core { action, table } => format!(
            "запис у таблицю ядра «{table}» ({action}) поза API запису платформи заборонено: \
             модуль змінює облікові дані лише методами ReadCtx/WriteCtx"
        ),
        Refusal::Foreign {
            action: "SELECT",
            table,
            owner,
            module,
        } => format!(
            "читання таблиці «{table}» модуля «{owner}» з коду модуля «{module}» заборонено: \
             модуль читає лише свої таблиці, дані іншого модуля дає його порт, Cap або API \
             запитів ядра"
        ),
        Refusal::Foreign {
            action,
            table,
            owner,
            module,
        } => format!(
            "запис у таблицю «{table}» модуля «{owner}» ({action}) з коду модуля «{module}» \
             заборонено: модуль пише лише свої таблиці, дані іншого модуля змінює його порт \
             або API ядра"
        ),
        Refusal::Temp {
            action,
            table,
            module,
        } => format!(
            "{action} «{table}» з коду модуля «{module}» заборонено: тимчасовий тригер \
             виконується в чужих інструкціях, тимчасова таблиця чи подання поза простором модуля \
             підміняє таблицю бази, приєднана база — схема, якої охорона не бачить; модуль \
             створює лише свої тимчасові таблиці («<префікс модуля>_…»)"
        ),
        Refusal::Schema {
            action,
            table,
            owner,
            module,
        } => {
            let whose = match owner {
                Owner::Core => "це таблиця ядра".to_string(),
                Owner::Module(o) => format!("це таблиця модуля «{o}»"),
                Owner::Nobody => "таблиця поза простором модуля".to_string(),
            };
            format!(
                "зміна схеми таблиці «{table}» ({action}) з коду модуля «{module}» заборонена: \
                 {whose}, а модуль створює й змінює лише свої таблиці (D03)"
            )
        }
    };
    Some(Refused {
        text,
        write,
        modules,
    })
}

/// Runs `f` with the core tables writable by any statement it prepares, for tests that damage a
/// database on purpose (a broken audit chain, an entry without a document) and fixtures that set up
/// a state the API does not produce. It is internal and exists only with the test features: tests
/// reach it as `engine::testing::unguarded` (`test-stubs`, in their `[dev-dependencies]`), and
/// module code cannot lift the guard (I6; `engine/crates/engine-seal`). Module tables are
/// unrestricted in it too, since it runs as the platform.
#[cfg(any(test, feature = "test-stubs"))]
pub(crate) fn unguarded<R>(f: impl FnOnce() -> R) -> R {
    acting::enter(acting::Acting::Platform, || platform_write(f))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE pri_core_info_records (register TEXT, value TEXT);
             CREATE TABLE payroll_x (v TEXT);
             CREATE TEMP TABLE pri_core_info_records (register TEXT, value TEXT);",
        )
        .unwrap();
        install(&mut c, Arc::new(owners())).unwrap();
        c
    }

    /// The declared tables of the tests: those of `payroll`, of `closing`, of `statements` and
    /// `pri_core_closing_periods` of the core.
    fn owners() -> TableOwners {
        let (payroll, closing, statements) = (
            Owner::Module(ModuleId::of("payroll")),
            Owner::Module(ModuleId::of("closing")),
            Owner::Module(ModuleId::of("statements")),
        );
        TableOwners::new(
            [
                ("payroll_x", payroll),
                ("payroll_y", payroll),
                ("payroll_runs", payroll),
                ("hr_staff", payroll),
                ("pri_closing_tax_losses", closing),
                ("closing_x", closing),
                ("closing_stmt_runs", statements),
                ("closing_stmt", statements),
                ("pri_core_closing_periods", Owner::Core),
            ]
            .into_iter()
            .map(|(t, o)| (t.to_string(), o))
            .collect(),
        )
    }

    #[test]
    fn core_tables_are_written_only_inside_the_platform_scope() {
        let c = conn();
        // A module's own table and reads are free.
        c.execute("INSERT INTO payroll_x VALUES ('a')", []).unwrap();
        let n: i64 = c
            .prepare_cached("SELECT COUNT(*) FROM main.pri_core_info_records")
            .unwrap()
            .query_row([], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
        let e = c
            .execute(
                "INSERT INTO main.pri_core_info_records VALUES ('r', '{}')",
                [],
            )
            .unwrap_err();
        assert_eq!(
            e.sqlite_error_code(),
            Some(rusqlite::ErrorCode::AuthorizationForStatementDenied)
        );
        let text = refusal(&e).unwrap().text;
        assert!(text.contains("«pri_core_info_records» (INSERT)"), "{text}");
        platform_write(|| {
            c.execute(
                "INSERT INTO main.pri_core_info_records VALUES ('r', '{}')",
                [],
            )
        })
        .unwrap();
        assert!(!writing());
        // A statement prepared outside the scope is still rejected inside it.
        assert!(c.prepare("DELETE FROM main.pri_core_info_records").is_err());
        let e = c
            .execute("UPDATE main.pri_core_info_records SET value = '[]'", [])
            .unwrap_err();
        assert!(refusal(&e).unwrap().text.contains("(UPDATE)"));
        let e = c
            .execute("DELETE FROM main.pri_core_info_records", [])
            .unwrap_err();
        assert!(refusal(&e).unwrap().text.contains("(DELETE)"));
        unguarded(|| c.execute("DELETE FROM main.pri_core_info_records", [])).unwrap();
        // The temporary schema of the connection is not guarded.
        c.execute(
            "INSERT INTO temp.pri_core_info_records VALUES ('t', '{}')",
            [],
        )
        .unwrap();
    }

    /// The read-only mode is lifted only by the platform: a module that turned it
    /// off through `ReadCtx::conn` would write past the context of a closing step.
    #[test]
    fn only_the_platform_lifts_the_read_only_mode() {
        let c = conn();
        let read_only = |c: &Connection| -> bool {
            c.pragma_query_value(None, QUERY_ONLY, |r| r.get(0))
                .unwrap()
        };
        // Turning it on and reading it are free.
        c.pragma_update(None, QUERY_ONLY, true).unwrap();
        c.execute_batch("PRAGMA query_only = ON; PRAGMA main.query_only = 'yes'")
            .unwrap();
        assert!(read_only(&c));
        for sql in [
            "PRAGMA query_only = 0",
            "PRAGMA query_only = OFF",
            "pragma main.QUERY_ONLY = false",
            "PRAGMA query_only = 'no'",
        ] {
            let e = c.execute_batch(sql).unwrap_err();
            assert!(
                refusal(&e).unwrap().text.contains("PRAGMA query_only"),
                "{sql}"
            );
            assert!(read_only(&c), "{sql}");
        }
        assert!(c.pragma_update(None, QUERY_ONLY, false).is_err());
        platform_write(|| c.pragma_update(None, QUERY_ONLY, false)).unwrap();
        assert!(!read_only(&c));
    }

    #[test]
    fn the_flag_is_lowered_after_a_panic() {
        let r = std::panic::catch_unwind(|| platform_write(|| panic!("boom")));
        assert!(r.is_err());
        assert!(!writing());
    }

    /// A table's owner comes from its declaration; a name prefix gives a table no owner.
    #[test]
    fn the_owner_of_a_table_is_its_declaration() {
        let o = owners();
        assert_eq!(
            o.owner("payroll_runs"),
            Owner::Module(ModuleId::of("payroll"))
        );
        assert_eq!(
            o.owner("pri_closing_tax_losses"),
            Owner::Module(ModuleId::of("closing"))
        );
        assert_eq!(
            o.owner("closing_stmt_runs"),
            Owner::Module(ModuleId::of("statements"))
        );
        assert_eq!(o.owner("pri_core_closing_periods"), Owner::Core);
        // The core guard goes by its list.
        assert_eq!(o.owner("pri_core_info_records"), Owner::Core);
        // Not declared: nobody's, regardless of its prefix.
        assert_eq!(o.owner("payroll_z"), Owner::Nobody);
        assert_eq!(o.owner("pri_payroll_z"), Owner::Nobody);
        assert_eq!(o.owner("sqlite_master"), Owner::Nobody);
    }

    /// A connection's guard remembers the owners it looked up and the last table: a table asked
    /// about again, immediately or after others, gets the same owner as the first time.
    #[test]
    fn the_guard_remembers_the_owners_it_looked_up() {
        let mut g = Guard {
            owners: Arc::new(owners()),
            seen: HashMap::new(),
            last: None,
        };
        let (payroll, statements) = (ModuleId::of("payroll"), ModuleId::of("statements"));
        for _ in 0..2 {
            for (table, owner) in [
                ("payroll_runs", Owner::Module(payroll)),
                ("payroll_runs", Owner::Module(payroll)),
                ("closing_stmt_runs", Owner::Module(statements)),
                ("closing_stmt", Owner::Module(statements)),
                ("payroll_runs", Owner::Module(payroll)),
                ("pri_core_closing_periods", Owner::Core),
                ("payrolls", Owner::Nobody),
                ("pri_core_info_records", Owner::Core),
            ] {
                assert_eq!(g.owner(table), owner, "{table}");
            }
        }
        assert_eq!(g.seen.len(), 6);
    }

    /// A module's code reads and writes its own tables, the core tables by their rule, and no other
    /// module's table; it changes the schema of its own tables only. The platform is unrestricted.
    #[test]
    fn module_code_touches_only_its_own_tables() {
        let c = conn();
        c.execute_batch(
            "CREATE TABLE closing_stmt_runs (v TEXT); CREATE TABLE pri_core_closing_periods (v TEXT);",
        )
        .unwrap();
        let payroll = ModuleId::of("payroll");
        acting::as_module(payroll, || {
            c.execute("INSERT INTO payroll_x VALUES ('a')", []).unwrap();
            let n: i64 = c
                .query_row("SELECT COUNT(*) FROM payroll_x", [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 1);
            c.query_row("SELECT COUNT(*) FROM pri_core_closing_periods", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
            let e = c
                .execute("INSERT INTO closing_stmt_runs VALUES ('x')", [])
                .unwrap_err();
            let r = refusal(&e).unwrap();
            assert!(r.write);
            assert!(
                r.text.contains(
                    "запис у таблицю «closing_stmt_runs» модуля «statements» (INSERT) з коду \
                     модуля «payroll» заборонено"
                ),
                "{}",
                r.text
            );
            let e = c
                .query_row("SELECT COUNT(*) FROM closing_stmt_runs", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap_err();
            let r = refusal(&e).unwrap();
            assert!(!r.write);
            assert!(
                r.text
                    .contains("читання таблиці «closing_stmt_runs» модуля «statements»")
            );
            for (sql, text) in [
                (
                    "CREATE TABLE closing_x (v TEXT)",
                    "це таблиця модуля «closing»",
                ),
                (
                    "ALTER TABLE pri_core_closing_periods ADD COLUMN y TEXT",
                    "це таблиця ядра",
                ),
                (
                    "CREATE TABLE notes (v TEXT)",
                    "таблиця поза простором модуля",
                ),
                (
                    "DROP TABLE closing_stmt_runs",
                    "це таблиця модуля «statements»",
                ),
            ] {
                let e = c.execute_batch(sql).unwrap_err();
                let t = refusal(&e).unwrap().text;
                assert!(t.contains(text), "{sql}: {t}");
            }
            // Its own schema and its own temporary tables are free.
            c.execute_batch(
                "CREATE TABLE payroll_y (v TEXT); CREATE INDEX payroll_y_v ON payroll_y(v);
                 CREATE TEMP TABLE pri_payroll_scratch (v TEXT);
                 CREATE INDEX temp.pri_payroll_scratch__ix_v ON pri_payroll_scratch(v);
                 INSERT INTO pri_payroll_scratch SELECT v FROM payroll_y;",
            )
            .unwrap();
            // A temporary object outside its space, a temporary trigger, an attached database; a
            // row of a core table outside `CORE_TABLES`.
            for (sql, text) in [
                (
                    "CREATE TEMP TABLE scratch (v TEXT)",
                    "CREATE TEMP TABLE «scratch»",
                ),
                (
                    "CREATE TEMP TABLE pri_core_documents (v TEXT)",
                    "CREATE TEMP TABLE «pri_core_documents»",
                ),
                (
                    "CREATE TEMP TABLE pri_closing_scratch (v TEXT)",
                    "CREATE TEMP TABLE «pri_closing_scratch»",
                ),
                (
                    "CREATE TEMP VIEW closing_stmt_runs AS SELECT 1",
                    "CREATE TEMP VIEW «closing_stmt_runs»",
                ),
                (
                    "CREATE TEMP TRIGGER t AFTER INSERT ON main.payroll_x BEGIN SELECT 1; END",
                    "CREATE TEMP TRIGGER «payroll_x»",
                ),
                ("ATTACH DATABASE ':memory:' AS twin", "ATTACH"),
                (
                    "UPDATE pri_core_closing_periods SET v = 'x'",
                    "запис у таблицю ядра «pri_core_closing_periods» (UPDATE)",
                ),
            ] {
                let e = c.execute_batch(sql).unwrap_err();
                let t = refusal(&e).unwrap().text;
                assert!(t.contains(text), "{sql}: {t}");
            }
            // the platform writes it
            platform_write(|| c.execute("DELETE FROM pri_core_closing_periods", [])).unwrap();
            // A core method called from the module runs as the platform.
            acting::enter(acting::Acting::Platform, || {
                c.query_row("SELECT COUNT(*) FROM closing_stmt_runs", [], |r| {
                    r.get::<_, i64>(0)
                })
                .unwrap();
            });
        });
        // the platform itself
        c.execute("INSERT INTO closing_stmt_runs VALUES ('x')", [])
            .unwrap();
    }
}
