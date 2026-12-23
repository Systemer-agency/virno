//! The declaration of a table of a database or of the catalog: **name =
//! `<tier>_<owner>_<entity>`**.
//!
//! * **tier** ([`Tier`]): what the rows are. `pri` is primary data (what a user or the outside
//!   world entered, and the immutable history of their actions); `led` is the books (the result of
//!   posting and closing, rebuilt only by reposting or reclosing); `drv` holds derived aggregates
//!   (written only by the core in the same transaction, cleared all at once and rebuilt from the
//!   books); `sys` holds service and ephemeral rows (sessions, queues, presence, database
//!   metadata);
//! * **owner**: `core` for the engine and `store`, the module code (`vat`, `closing`, `statements`
//!   …) for a module, `regforms` and `server` for their crates. It is one segment `[a-z0-9]+`, so
//!   the name parses back unambiguously ([`Table::parse`]);
//! * **entity**: a noun, plural if countable (`documents`, `gl_entries`), singular if uncountable
//!   (`presence`, `numbering`, `journal`, `meta`): `[a-z0-9]+(_[a-z0-9]+)*`.
//!
//! An index is named `<table>__ix_<what>` and a trigger `<table>__trg_<purpose>`
//! ([`object_table`]): they sort next to their table and name it.
//!
//! A table exists only as a [`table!`] declaration. The declaration builds the name, so a name that
//! breaks the rule cannot be built: the checks of [`Table::declare`] run in a `const` and fail the
//! compilation. The check of whose table it is (`build` D03: a module declares and creates only the
//! tables it owns), the schema test (every table of `sqlite_master` is declared) and
//! `cargo xtask table-names` (the SQL names only declared tables) all read the same declarations.

use std::fmt;

// Explicit paths: `xtask` also compiles this file (`#[path]`), and in both crates a path is
// relative to the directory of the file.
#[path = "table/ddl.rs"]
mod ddl;
#[path = "table/shape.rs"]
mod shape;

pub use ddl::{TextSearch, Trigger};
pub use shape::{
    Check, Column, Constraint, DefaultValue, Index, Mutability, Reference, Retention, Shape, Type,
    Writer, are_value_codes, constraint, index, is_value_code,
};

/// The tier of a table: the first segment of its name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tier {
    /// `pri` — primary: entered by a user or the outside world, and the immutable history of their
    /// actions (documents, versions, catalogs, records, policy, locks, the change journal).
    Primary,
    /// `led` — the books: the result of posting and closing; rebuilt only by
    /// reposting or reclosing.
    Ledger,
    /// `drv` — derived aggregates: written only by the core, in the same transaction as the rows
    /// they aggregate; `ledgerd bases derived clear` deletes them all, and opening the database
    /// rebuilds them.
    Derived,
    /// `sys` — service and ephemeral data: sessions, queues, presence, database metadata.
    System,
}

impl Tier {
    /// All tiers, in the order the naming rule lists them.
    pub const ALL: [Tier; 4] = [Tier::Primary, Tier::Ledger, Tier::Derived, Tier::System];

    /// The first segment of a name of this tier.
    pub const fn prefix(self) -> &'static str {
        match self {
            Tier::Primary => "pri",
            Tier::Ledger => "led",
            Tier::Derived => "drv",
            Tier::System => "sys",
        }
    }

    /// The tier named by the first segment of a name.
    pub fn from_prefix(prefix: &str) -> Option<Tier> {
        Tier::ALL.into_iter().find(|t| t.prefix() == prefix)
    }

    /// The Ukrainian word for the tier, used in documentation and messages.
    pub const fn title(self) -> &'static str {
        match self {
            Tier::Primary => "первинне",
            Tier::Ledger => "книга",
            Tier::Derived => "похідне",
            Tier::System => "службове",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.prefix())
    }
}

/// A declared table: its tier, owner, entity, the name built from them, and its [`Shape`] (the
/// columns, constraints, indexes, mutability, writer and retention that the DDL and the guard
/// triggers are generated from). Only [`table!`] creates one. Two declarations are the same table
/// if they have the same name.
#[derive(Debug, Clone, Copy)]
pub struct Table {
    name: &'static str,
    tier: Tier,
    owner: &'static str,
    entity: &'static str,
    /// The guard for older versions ([`Table::guard_of_older_versions`]), not a table of the
    /// convention.
    guard: bool,
    shape: &'static Shape,
}

impl PartialEq for Table {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}

impl Eq for Table {}

impl std::hash::Hash for Table {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.name.hash(state);
    }
}

impl PartialOrd for Table {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Table {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.tier, self.owner, self.entity, self.name).cmp(&(
            other.tier,
            other.owner,
            other.entity,
            other.name,
        ))
    }
}

/// The table name of the guard against older versions: the migration ledger of the programs that
/// predate the naming convention (epoch 8 and earlier), which they read as their own.
pub const GUARD_NAME: &str = "_migrations";

/// The owner of the engine and `store` tables.
pub const CORE: &str = "core";

/// Whether `s` is `[a-z0-9]+`.
const fn is_segment(s: &[u8], from: usize, to: usize) -> bool {
    if from >= to {
        return false;
    }
    let mut i = from;
    while i < to {
        if !matches!(s[i], b'a'..=b'z' | b'0'..=b'9') {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `s` is `[a-z0-9]+(_[a-z0-9]+)*`: snake case, no empty segment (so no `__`, which
/// separates an index or a trigger from its table).
const fn is_snake(s: &[u8]) -> bool {
    let mut from = 0;
    let mut i = 0;
    while i <= s.len() {
        if i == s.len() || s[i] == b'_' {
            if !is_segment(s, from, i) {
                return false;
            }
            from = i + 1;
        }
        i += 1;
    }
    true
}

/// Whether `a` and `b` are the same string (in a `const`).
pub(crate) const fn same_str(a: &str, b: &str) -> bool {
    same(a.as_bytes(), b.as_bytes())
}

/// Whether `columns` declares `name`.
const fn declares(columns: &[Column], name: &str) -> bool {
    let mut i = 0;
    while i < columns.len() {
        if same_str(columns[i].name, name) {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether every name in `names` is a column in `columns`.
const fn all_declared(columns: &[Column], names: &[&str]) -> bool {
    let mut i = 0;
    while i < names.len() {
        if !declares(columns, names[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether the shape declares a `UNIQUE` key besides its primary key: a `unique` column, a
/// `unique(...)` constraint or an `.unique()` index.
const fn has_unique_key(shape: &Shape) -> bool {
    let mut i = 0;
    while i < shape.columns.len() {
        if shape.columns[i].unique {
            return true;
        }
        i += 1;
    }
    let mut i = 0;
    while i < shape.constraints.len() {
        if matches!(shape.constraints[i], Constraint::Unique(_)) {
            return true;
        }
        i += 1;
    }
    let mut i = 0;
    while i < shape.indexes.len() {
        if shape.indexes[i].unique {
            return true;
        }
        i += 1;
    }
    false
}

/// The checks of a [`Shape`], run in a `const`: a broken one fails the compilation.
const fn check_shape(shape: &Shape) {
    let cols = shape.columns;
    let mut pks = 0;
    let mut i = 0;
    while i < cols.len() {
        let c = &cols[i];
        assert!(
            is_snake(c.name.as_bytes()),
            "table!: a column is snake case [a-z0-9]+(_[a-z0-9]+)*"
        );
        let mut j = i + 1;
        while j < cols.len() {
            assert!(
                !same_str(c.name, cols[j].name),
                "table!: a column is declared twice"
            );
            j += 1;
        }
        if c.is_pk() {
            pks += 1;
            assert!(!c.null, "table!: a primary key is not null");
        }
        assert!(
            !matches!(c.key, shape::ColumnKey::PkAutoincrement) || matches!(c.ty, Type::Integer),
            "table!: autoincrement only of an INTEGER key"
        );
        i += 1;
    }
    let keyed = if shape.primary_key.is_empty() { 0 } else { 1 };
    // Every table of a database has exactly one primary key: an SQLite session records only tables
    // that have one, and a session carries the trial writes of a computation done in parts
    // (`engine::platform::carry`), so a table without one would silently be left out.
    assert!(
        cols.is_empty() || pks + keyed == 1,
        "table!: exactly one primary key — a column `pk` or `primary_key: [...]` (a session of \
         SQLite records only the tables with one: engine::platform::carry)"
    );
    assert!(
        all_declared(cols, shape.primary_key),
        "table!: a column of primary_key is not declared"
    );
    assert!(
        !shape.without_rowid || pks + shape.primary_key.len() > 0,
        "table!: WITHOUT ROWID needs a primary key"
    );
    // The indexes of a text search name the rows by their rowid alias (`TextSearch`), and their
    // columns are columns of the table.
    if !shape.text_search.is_empty() {
        let mut alias = false;
        let mut i = 0;
        while i < cols.len() {
            alias |= cols[i].is_pk() && matches!(cols[i].ty, Type::Integer);
            i += 1;
        }
        assert!(
            alias && !shape.without_rowid,
            "table!: a text search needs a rowid alias (`Integer [pk]`)"
        );
        assert!(
            all_declared(cols, shape.text_search),
            "table!: a column of text_search is not declared"
        );
    }
    let mut i = 0;
    while i < shape.constraints.len() {
        match shape.constraints[i] {
            Constraint::Unique(c) => {
                assert!(
                    all_declared(cols, c),
                    "table!: a column of unique(...) is not declared"
                )
            }
            Constraint::ForeignKey { columns, .. } => assert!(
                all_declared(cols, columns),
                "table!: a column of foreign_key(...) is not declared"
            ),
            Constraint::Check(_) => {}
        }
        i += 1;
    }
    let mut i = 0;
    while i < shape.indexes.len() {
        let ix = &shape.indexes[i];
        assert!(
            is_snake(ix.what.as_bytes()),
            "table!: the name of an index is snake case"
        );
        assert!(!ix.columns.is_empty(), "table!: an index of no columns");
        let mut j = i + 1;
        while j < shape.indexes.len() {
            assert!(
                !same_str(ix.what, shape.indexes[j].what),
                "table!: an index is declared twice"
            );
            j += 1;
        }
        i += 1;
    }
    let m = shape.mutability;
    let guarded = {
        let mut any = false;
        let mut i = 0;
        while i < m.len() {
            if !matches!(m[i], Mutability::Free) {
                any = true;
            }
            i += 1;
        }
        any
    };
    assert!(
        !guarded || !shape.refusal.is_empty(),
        "table!: a mutability needs its `refusal` text"
    );
    assert!(
        guarded || shape.refusal.is_empty(),
        "table!: a `refusal` without a mutability"
    );
    let (mut append, mut no_delete, mut when, mut mutable, mut set_once) = (0, 0, 0, 0, 0);
    let mut i = 0;
    while i < m.len() {
        match m[i] {
            Mutability::Free => {}
            Mutability::AppendOnly => append += 1,
            Mutability::NoDelete => no_delete += 1,
            Mutability::NoDeleteWhen { column, .. } => {
                when += 1;
                assert!(
                    declares(cols, column),
                    "table!: the column of NoDeleteWhen is not declared"
                );
            }
            Mutability::Mutable(c) => {
                mutable += 1;
                assert!(
                    all_declared(cols, c),
                    "table!: a column of Mutable is not declared"
                );
            }
            Mutability::SetOnce(c) => {
                set_once += 1;
                assert!(
                    declares(cols, c),
                    "table!: the column of SetOnce is not declared"
                );
            }
        }
        i += 1;
    }
    assert!(
        append == 0 || m.len() == 1,
        "table!: AppendOnly is the whole mutability"
    );
    assert!(
        no_delete + when <= 1 && mutable <= 1 && set_once <= 1,
        "table!: a kind of mutability twice, or NoDelete with NoDeleteWhen"
    );
    if let Retention::Days { column, .. } = shape.retention {
        assert!(
            declares(cols, column),
            "table!: the column of the retention is not declared"
        );
    }
    // A guard names only declared columns: no declaration, no guard.
    assert!(
        !cols.is_empty() || !guarded,
        "table!: a mutability of a table without columns"
    );
}

/// Whether `a` and `b` are the same bytes.
const fn same(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether `name` is `<tier>_<owner>_<entity>` of the parts.
const fn is_name_of(name: &[u8], tier: &[u8], owner: &[u8], entity: &[u8]) -> bool {
    if name.len() != tier.len() + 1 + owner.len() + 1 + entity.len() {
        return false;
    }
    let mut i = 0;
    let parts = [tier, owner, entity];
    let mut p = 0;
    while p < 3 {
        let part = parts[p];
        let mut j = 0;
        while j < part.len() {
            if name[i] != part[j] {
                return false;
            }
            i += 1;
            j += 1;
        }
        if p < 2 {
            if name[i] != b'_' {
                return false;
            }
            i += 1;
        }
        p += 1;
    }
    true
}

impl Table {
    /// The declaration that [`table!`] expands to. It is evaluated in a `const`, so a broken rule
    /// fails the compilation. Do not call it by hand.
    #[doc(hidden)]
    pub const fn declare(
        tier: Tier,
        owner: &'static str,
        entity: &'static str,
        name: &'static str,
        shape: &'static Shape,
    ) -> Table {
        assert!(
            is_segment(owner.as_bytes(), 0, owner.len()),
            "table!: the owner is one segment [a-z0-9]+ (core, a module code, regforms, server)"
        );
        assert!(
            is_snake(entity.as_bytes()),
            "table!: the entity is snake case [a-z0-9]+(_[a-z0-9]+)*"
        );
        assert!(
            !same(entity.as_bytes(), tier.prefix().as_bytes())
                && !same(entity.as_bytes(), owner.as_bytes()),
            "table!: the entity does not repeat the tier or the owner"
        );
        assert!(
            is_name_of(
                name.as_bytes(),
                tier.prefix().as_bytes(),
                owner.as_bytes(),
                entity.as_bytes()
            ),
            "table!: the name is <tier>_<owner>_<entity>"
        );
        check_shape(shape);
        let module = !same(owner.as_bytes(), CORE.as_bytes());
        assert!(
            if module {
                matches!(
                    shape.writer,
                    Writer::Owner | Writer::Derived | Writer::Service
                )
            } else {
                !matches!(shape.writer, Writer::Owner)
            },
            "table!: a table of a module is written by its owner (its derived and service rows by \
             the derived data and the service writes of the platform), a table of the core names \
             the group of its writer (writer: Ledger, Documents, …)"
        );
        assert!(
            !matches!(tier, Tier::Derived) || shape.mutability.is_empty(),
            "table!: derived rows carry no guarantee of mutability (they are cleared at once)"
        );
        // A uniqueness that can reject a write belongs in the primary tables (a generated `UNIQUE`
        // index of a key of form A), never in the derived ones: a derived row never decides a write
        // (its only key is its primary key).
        assert!(
            !matches!(tier, Tier::Derived) || !has_unique_key(shape),
            "table!: a derived table has no UNIQUE key (unique, unique(...), ix(...).unique()): a \
             uniqueness that refuses a write is a key of a primary table"
        );
        Table {
            name,
            tier,
            owner,
            entity,
            guard: false,
            shape,
        }
    }

    /// The guard against older versions that [`table!`]`{ guard_of_older_versions, owner: … }`
    /// expands to. A database of this program keeps the table [`GUARD_NAME`] with a row of a
    /// migration that no older program knows. An older program that opens the database then rejects
    /// it with its own newer-schema check before writing anything (otherwise a catalog opened by an
    /// older program would keep that program's empty tables alongside, and this program could not
    /// open it again). It is the only declaration whose name may break the rule. Do not call it by
    /// hand.
    #[doc(hidden)]
    pub const fn guard_of_older_versions(owner: &'static str) -> Table {
        assert!(
            is_segment(owner.as_bytes(), 0, owner.len()),
            "table!: the owner is one segment [a-z0-9]+ (core, a module code, regforms, server)"
        );
        Table {
            name: GUARD_NAME,
            tier: Tier::System,
            owner,
            entity: "migrations",
            guard: true,
            shape: &Shape::NAME_ONLY,
        }
    }

    /// Whether this is the guard for older versions ([`Table::guard_of_older_versions`]).
    pub const fn is_guard(&self) -> bool {
        self.guard
    }

    /// The name of the table in SQL: `<tier>_<owner>_<entity>`.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The tier: the first segment of the name.
    pub const fn tier(&self) -> Tier {
        self.tier
    }

    /// The owner: `core`, a module code, `regforms`, `server`.
    pub const fn owner(&self) -> &'static str {
        self.owner
    }

    /// The entity: the rest of the name.
    pub const fn entity(&self) -> &'static str {
        self.entity
    }

    /// Everything the declaration says besides the name.
    pub const fn shape(&self) -> &'static Shape {
        self.shape
    }

    /// Whether the declaration has columns. A name-only declaration (test tables and the guard
    /// against older versions) has no DDL.
    pub const fn has_columns(&self) -> bool {
        !self.shape.columns.is_empty()
    }

    /// The declared columns, in order.
    pub const fn columns(&self) -> &'static [Column] {
        self.shape.columns
    }

    /// The declared column `name`.
    pub fn column(&self, name: &str) -> Option<&'static Column> {
        self.shape.columns.iter().find(|c| c.name == name)
    }

    /// The declared indexes.
    pub const fn indexes(&self) -> &'static [Index] {
        self.shape.indexes
    }

    /// The mutability (empty: a free table).
    pub const fn mutability(&self) -> &'static [Mutability] {
        self.shape.mutability
    }

    /// Who writes the rows.
    pub const fn writer(&self) -> Writer {
        self.shape.writer
    }

    /// How long the rows are kept.
    pub const fn retention(&self) -> Retention {
        self.shape.retention
    }

    /// The parts of a name that follows the rule: `(tier, owner, entity)`; `None` for a name off
    /// the rule. The inverse of [`table!`].
    pub fn parse(name: &str) -> Option<(Tier, &str, &str)> {
        let (prefix, rest) = name.split_once('_')?;
        let tier = Tier::from_prefix(prefix)?;
        let (owner, entity) = rest.split_once('_')?;
        let ok = is_segment(owner.as_bytes(), 0, owner.len())
            && is_snake(entity.as_bytes())
            && entity != prefix
            && entity != owner;
        ok.then_some((tier, owner, entity))
    }

    /// The name of an index of this table: `<table>__ix_<what>`.
    pub fn index(&self, what: &str) -> String {
        format!("{}__ix_{what}", self.name)
    }

    /// The name of a trigger of this table: `<table>__trg_<purpose>`.
    pub fn trigger(&self, purpose: &str) -> String {
        format!("{}__trg_{purpose}", self.name)
    }
}

impl fmt::Display for Table {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

/// The kind of a schema object other than a table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Object {
    /// `<table>__ix_<what>`.
    Index,
    /// `<table>__trg_<purpose>`.
    Trigger,
}

/// The table an index or a trigger names (`<table>__ix_<what>`, `<table>__trg_<purpose>`) and
/// the rest; `None` for a name off the rule.
pub fn object_table(name: &str, kind: Object) -> Option<(&str, &str)> {
    let marker = match kind {
        Object::Index => "__ix_",
        Object::Trigger => "__trg_",
    };
    let (table, rest) = name.split_once(marker)?;
    (Table::parse(table).is_some() && is_snake(rest.as_bytes())).then_some((table, rest))
}

/// Declares a table: its name `<tier>_<owner>_<entity>` and the shape that its schema is generated
/// from. Tiers: `Primary` (`pri`), `Ledger` (`led`), `Derived` (`drv`), `System` (`sys`). Used in a
/// `const`; breaking a rule fails the compilation.
///
/// ```
/// use store::table::{Table, Tier, Writer};
/// const ROLES: Table = store::table! {
///     tier: Primary, owner: core, entity: access_roles,
///     columns: {
///         id: Text [pk],
///         name: Text,
///         system: Integer [default(0) check("system IN (0, 1)")],
///         parent_id: Text [null references(pri_core_access_roles(id))],
///         created_at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
///     },
///     indexes: [ix("parent", &["parent_id"]).partial("parent_id IS NOT NULL")],
///     mutability: [NoDelete],
///     refusal: "Роль не видаляють: її позначають на вилучення",
///     writer: Access,
/// };
/// assert_eq!(ROLES.name(), "pri_core_access_roles");
/// assert_eq!(ROLES.writer(), Writer::Access);
/// assert_eq!(ROLES.guard_triggers()[0].name, "pri_core_access_roles__trg_no_delete");
/// ```
///
/// * `columns: { name: Type [modifiers], … }` — the columns in order ([`Column`]: `null`, `pk`,
///   `autoincrement`, `unique`, `default(lit)`, `default_expr("…")`, `check("…")`, `codes(T)` of a
///   closed [`crate::codes::CodeEnum`], `references(table(col))`); a column is `NOT NULL` unless
///   `null`.
/// * `primary_key: [a, b]` — a key of several columns;
///   `constraints: [check("…"), unique(&[…]), foreign_key(&[…], "table", &[…])]`;
///   `without_rowid: true`.
/// * `indexes: [ix("what", &["col", …]).unique().partial("…")]` — `<table>__ix_<what>`.
/// * `text_search: [col, …]` — the indexes of the text search over the columns ([`TextSearch`]);
///   the table needs a rowid alias (`Integer [pk]`).
/// * `mutability: [AppendOnly | NoDelete | Mutable(&[…]) | SetOnce("col") | NoDeleteWhen { column,
///   equals }]` with `refusal: "…"` — the guard triggers ([`Mutability`]).
/// * `writer: <Writer>` — who writes the rows ([`Writer`]); `retention: Days { column, days }`
///   ([`Retention`], `Keep` by default).
///
/// The short form `table!{ tier, owner, entity }` declares only the name (for test tables): such a
/// table has no DDL.
///
/// ```
/// use store::table::{Table, Tier};
/// const SUPPLY: Table = store::table! { tier: Derived, owner: vat, entity: supply_volumes };
/// assert_eq!(SUPPLY.name(), "drv_vat_supply_volumes");
/// assert_eq!(SUPPLY.tier(), Tier::Derived);
/// ```
///
/// A name that breaks the rule does not compile:
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! { tier: Primary, owner: core, entity: Documents, writer: Documents };
/// ```
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! { tier: Primary, owner: report_builder, entity: variants };
/// ```
///
/// Every table with columns has exactly one primary key — an SQLite session records only the tables
/// that have one (it carries the trial writes of a computation done in parts,
/// `engine::platform::carry`):
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! {
///     tier: Primary, owner: core, entity: x, columns: { a: Text, b: Text }, writer: Service,
/// };
/// ```
///
/// ```
/// const KEYED: store::table::Table = store::table! {
///     tier: Primary, owner: core, entity: x, columns: { id: Integer [pk], a: Text }, writer: Service,
/// };
/// ```
///
/// A derived table has no `UNIQUE` key, because a uniqueness that can reject a write must be a key
/// of a primary table; its primary key is allowed:
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! {
///     tier: Derived, owner: vat, entity: keys, columns: { id: Text [pk], value: Text },
///     indexes: [ix("value", &["value"]).unique()],
/// };
/// ```
///
/// ```
/// const KEYED: store::table::Table = store::table! {
///     tier: Derived, owner: vat, entity: keys, columns: { id: Text [pk], value: Text },
///     indexes: [ix("value", &["value"])],
/// };
/// ```
///
/// A table of the core names its writer, a table of a module does not:
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! { tier: Primary, owner: core, entity: documents };
/// ```
///
/// ```compile_fail
/// const BAD: store::table::Table =
///     store::table! { tier: Primary, owner: vat, entity: settings, writer: Documents };
/// ```
///
/// A guard on an undeclared column does not compile either, nor does a mutability without its
/// refusal:
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! {
///     tier: Primary, owner: core, entity: x, columns: { id: Text [pk] },
///     mutability: [SetOnce("hash")], refusal: "…", writer: Service,
/// };
/// ```
///
/// ```compile_fail
/// const BAD: store::table::Table = store::table! {
///     tier: Primary, owner: core, entity: x, columns: { id: Text [pk] },
///     mutability: [NoDelete], writer: Service,
/// };
/// ```
#[macro_export]
macro_rules! table {
    (tier: Primary, owner: $owner:ident, entity: $entity:ident $($rest:tt)*) => {
        $crate::table!(@ Primary, "pri", $owner, $entity $($rest)*)
    };
    (tier: Ledger, owner: $owner:ident, entity: $entity:ident $($rest:tt)*) => {
        $crate::table!(@ Ledger, "led", $owner, $entity $($rest)*)
    };
    (tier: Derived, owner: $owner:ident, entity: $entity:ident $($rest:tt)*) => {
        $crate::table!(@ Derived, "drv", $owner, $entity $($rest)*)
    };
    (tier: System, owner: $owner:ident, entity: $entity:ident $($rest:tt)*) => {
        $crate::table!(@ System, "sys", $owner, $entity $($rest)*)
    };
    (guard_of_older_versions, owner: $owner:ident $(,)?) => {
        $crate::table::Table::guard_of_older_versions(stringify!($owner))
    };
    (@ $tier:ident, $prefix:literal, $owner:ident, $entity:ident $(, writer: $writer:ident)? $(,)?) => {{
        const SHAPE: $crate::table::Shape = $crate::table::Shape {
            writer: $crate::__table_or!($($crate::table::Writer::$writer)?; $crate::table::Writer::Owner),
            ..$crate::table::Shape::NAME_ONLY
        };
        $crate::table::Table::declare(
            $crate::table::Tier::$tier,
            stringify!($owner),
            stringify!($entity),
            concat!($prefix, "_", stringify!($owner), "_", stringify!($entity)),
            &SHAPE,
        )
    }};
    (@ $tier:ident, $prefix:literal, $owner:ident, $entity:ident,
        columns: { $( $col:ident : $ty:ident $([ $($m:tt)* ])? ),+ $(,)? }
        $(, primary_key: [ $($pk:ident),+ $(,)? ])?
        $(, constraints: [ $($con:expr),* $(,)? ])?
        $(, without_rowid: $wr:literal)?
        $(, indexes: [ $($ix:expr),* $(,)? ])?
        $(, text_search: [ $($ts:ident),+ $(,)? ])?
        $(, mutability: [ $($mu:expr),* $(,)? ], refusal: $refusal:expr)?
        $(, writer: $writer:ident)?
        $(, retention: $ret:expr)?
        $(,)?
    ) => {{
        use $crate::table::constraint::*;
        use $crate::table::index::*;
        use $crate::table::Mutability::*;
        use $crate::table::Retention::*;
        // Use every glob import, whatever the declaration names, so that no `#[allow]` is needed
        // for the workspace lints.
        const _: () = {
            let _ = (check, ix, AppendOnly, Keep);
        };
        const COLUMNS: &[$crate::table::Column] = &[$(
            $crate::__table_column!(
                $crate::table::Column::new(stringify!($col), $crate::table::Type::$ty);
                $($($m)*)?
            )
        ),+];
        const SHAPE: $crate::table::Shape = $crate::table::Shape {
            columns: COLUMNS,
            primary_key: &[$($(stringify!($pk)),+)?],
            constraints: &[$($($con),*)?],
            without_rowid: $crate::__table_or!($($wr)?; false),
            indexes: &[$($($ix),*)?],
            text_search: &[$($(stringify!($ts)),+)?],
            mutability: &[$($($mu),*)?],
            refusal: $crate::__table_or!($($refusal)?; ""),
            writer: $crate::__table_or!($($crate::table::Writer::$writer)?; $crate::table::Writer::Owner),
            retention: $crate::__table_or!($($ret)?; $crate::table::Retention::Keep),
        };
        $crate::table::Table::declare(
            $crate::table::Tier::$tier,
            stringify!($owner),
            stringify!($entity),
            concat!($prefix, "_", stringify!($owner), "_", stringify!($entity)),
            &SHAPE,
        )
    }};
}

/// The modifiers of a column of [`table!`]: each a call of a builder of [`Column`].
#[doc(hidden)]
#[macro_export]
macro_rules! __table_column {
    ($c:expr;) => { $c };
    ($c:expr; codes($t:ty) $($rest:tt)*) => {
        $crate::__table_column!(
            $c.codes(
                <$t as $crate::codes::CodeEnum>::CODES,
                <$t as $crate::codes::CodeEnum>::CLOSED,
            );
            $($rest)*
        )
    };
    ($c:expr; open_codes($t:ty) $($rest:tt)*) => {
        $crate::__table_column!(
            $c.open_codes(
                <$t as $crate::codes::CodeEnum>::CODES,
                <$t as $crate::codes::CodeEnum>::CLOSED,
            );
            $($rest)*
        )
    };
    ($c:expr; references($t:ident($($to:ident),+ $(,)?)) $($rest:tt)*) => {
        $crate::__table_column!(
            $c.references((stringify!($t), &[$(stringify!($to)),+]));
            $($rest)*
        )
    };
    ($c:expr; default(- $l:literal) $($rest:tt)*) => {
        $crate::__table_column!(
            $c.default($crate::table::DefaultValue::Lit(concat!("-", stringify!($l))));
            $($rest)*
        )
    };
    ($c:expr; default($l:literal) $($rest:tt)*) => {
        $crate::__table_column!(
            $c.default($crate::table::DefaultValue::Lit(stringify!($l)));
            $($rest)*
        )
    };
    ($c:expr; $m:ident($($a:tt)*) $($rest:tt)*) => {
        $crate::__table_column!($c.$m($($a)*); $($rest)*)
    };
    ($c:expr; $m:ident $($rest:tt)*) => {
        $crate::__table_column!($c.$m(); $($rest)*)
    };
}

/// The value given, or the default.
#[doc(hidden)]
#[macro_export]
macro_rules! __table_or {
    ($v:expr; $default:expr) => {
        $v
    };
    (; $default:expr) => {
        $default
    };
}

/// The tables `store` itself keeps in a database: the migration and seeder ledgers.
pub mod tables {
    use super::Table;

    /// The migrations applied to a database ([`crate::migrate`]).
    pub const MIGRATIONS: Table = crate::table! {
        tier: System, owner: core, entity: migrations,
        columns: {
            id: Text [pk],
            applied_at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
        },
        writer: Service,
    };
    /// The seeders that have run in a database (the engine's `App::init`).
    pub const SEEDERS: Table = crate::table! {
        tier: System, owner: core, entity: seeders,
        columns: {
            name: Text [pk],
            applied_at: Text [default_expr("strftime('%Y-%m-%dT%H:%M:%fZ','now')")],
        },
        writer: Service,
    };

    /// Every table of `store`.
    pub const ALL: &[Table] = &[MIGRATIONS, SEEDERS];
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCS: Table =
        crate::table! { tier: Primary, owner: core, entity: documents, writer: Documents };
    const GL: Table =
        crate::table! { tier: Ledger, owner: core, entity: gl_entries, writer: Ledger };

    #[test]
    fn the_declaration_builds_the_name_of_its_parts() {
        assert_eq!(DOCS.name(), "pri_core_documents");
        assert_eq!(GL.name(), "led_core_gl_entries");
        assert_eq!(GL.tier(), Tier::Ledger);
        assert_eq!(GL.owner(), CORE);
        assert_eq!(GL.entity(), "gl_entries");
        assert_eq!(tables::MIGRATIONS.name(), "sys_core_migrations");
    }

    #[test]
    fn a_name_reads_back_into_its_parts() {
        assert_eq!(
            Table::parse("drv_vat_supply_volumes"),
            Some((Tier::Derived, "vat", "supply_volumes"))
        );
        for bad in [
            "documents",
            "pri_documents",
            "xyz_core_documents",
            "pri_core_",
            "pri_core__x",
            "pri_core_Documents",
            "pri_core_core",
            "pri_core_pri",
            "pri__core_x",
        ] {
            assert_eq!(Table::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn an_index_and_a_trigger_name_their_table() {
        assert_eq!(GL.index("recorder"), "led_core_gl_entries__ix_recorder");
        assert_eq!(
            GL.trigger("no_update"),
            "led_core_gl_entries__trg_no_update"
        );
        assert_eq!(
            object_table("led_core_gl_entries__ix_dr_sub", Object::Index),
            Some(("led_core_gl_entries", "dr_sub"))
        );
        assert_eq!(object_table("gl_entries_dr", Object::Index), None);
        assert_eq!(
            object_table("led_core_gl_entries__ix_x", Object::Trigger),
            None
        );
    }
}
