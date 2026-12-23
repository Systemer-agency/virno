//! What a [`table!`](crate::table!) declares besides the name: the columns with their types,
//! `CHECK`s and references, the table constraints, indexes, mutability (the guard triggers), writer
//! and how long rows are kept. The DDL, the guard triggers and the `CHECK` of the closed lists are
//! generated from it ([`super::Table::ddl`], [`super::Table::guard_triggers`]); a database schema
//! has no hand-written `CREATE TABLE` / `CREATE INDEX` / `CREATE TRIGGER`.

/// Whether `code` is `UPPER_SNAKE_CASE`, the form of enumeration values. A stored value of a list
/// is one (an object code such as `trade.sales_invoice` is not a value of a list): once the format
/// is frozen, a value written in another case stays that way for good.
pub const fn is_value_code(code: &str) -> bool {
    let b = code.as_bytes();
    if b.is_empty() || !b[0].is_ascii_uppercase() {
        return false;
    }
    let mut i = 1;
    while i < b.len() {
        if !(b[i].is_ascii_uppercase() || b[i].is_ascii_digit() || b[i] == b'_') {
            return false;
        }
        i += 1;
    }
    true
}

/// Whether every code of a list is a value code ([`is_value_code`]).
pub const fn are_value_codes(codes: &[&str]) -> bool {
    let mut i = 0;
    while i < codes.len() {
        if !is_value_code(codes[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// The declared type of a column (its affinity in SQLite).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Type {
    /// `TEXT`: ids, codes, dates (ISO), JSON.
    Text,
    /// `INTEGER`: counters, flags, `INTEGER PRIMARY KEY` (the rowid).
    Integer,
    /// `BIGINT`: sums in kopecks and quantities in thousandths (integer affinity).
    BigInt,
    /// `REAL`.
    Real,
    /// `BLOB`: the bytes of a file.
    Blob,
}

impl Type {
    /// The type name used in DDL.
    pub const fn sql(self) -> &'static str {
        match self {
            Type::Text => "TEXT",
            Type::Integer => "INTEGER",
            Type::BigInt => "BIGINT",
            Type::Real => "REAL",
            Type::Blob => "BLOB",
        }
    }
}

/// The default of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DefaultValue {
    /// A Rust literal as `stringify!` gives it (`""`, `"{}"`, `0`, `-1`): a string literal
    /// becomes a quoted SQL string, a number stays a number.
    Lit(&'static str),
    /// An SQL expression, written in parentheses (`strftime('%Y-%m-%dT%H:%M:%fZ','now')`).
    Expr(&'static str),
}

/// The `CHECK` of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Check {
    /// The codes of a closed list ([`crate::codes::CodeEnum::CODES`]): `CHECK (col IN (…))`.
    Codes(&'static [&'static str]),
    /// Any other condition on the column value (`amount >= 0`, `sign IN (1, -1)`). The codes of a
    /// list are not written here (lint `literal-codes`): that is [`Check::Codes`].
    Expr(&'static str),
}

/// A reference from one or more columns to another table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reference {
    /// The name of the referenced table (checked against the declarations by the test of the
    /// schema; a name, not the [`super::Table`], so a table may reference itself).
    pub table: &'static str,
    /// Its columns.
    pub columns: &'static [&'static str],
}

/// Whether a column is the `PRIMARY KEY` of one column. `AUTOINCREMENT` exists only for a key, so
/// this is one choice and not two flags.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnKey {
    None,
    /// `PRIMARY KEY`.
    Pk,
    /// `PRIMARY KEY AUTOINCREMENT` (an `INTEGER` key whose values are never reused).
    PkAutoincrement,
}

/// A column: its name, type, nullability, key, default, `CHECK` and reference.
/// [`table!`](crate::table!) builds it from `name: Type [modifiers]`:
///
/// | modifier | meaning |
/// |---|---|
/// | `null` | may be `NULL` (a column is `NOT NULL` otherwise) |
/// | `pk` | `PRIMARY KEY` of one column |
/// | `autoincrement` | `INTEGER PRIMARY KEY AUTOINCREMENT` |
/// | `unique` | `UNIQUE` |
/// | `default(lit)` | `DEFAULT` of a literal (`default("")`, `default(0)`, `default(-1)`) |
/// | `default_expr("…")` | `DEFAULT (…)` |
/// | `check("…")` | `CHECK (…)` of any other condition |
/// | `codes(T)` | `CHECK (col IN (<T::CODES>))` — only of a closed [`crate::codes::CodeEnum`] |
/// | `open_codes(T)` | the values of an open [`crate::codes::CodeEnum`]: no `CHECK`, the code checks |
/// | `references(table(col, …))` | `REFERENCES table(col, …)` |
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Column {
    pub(crate) name: &'static str,
    pub(crate) ty: Type,
    pub(crate) null: bool,
    pub(crate) key: ColumnKey,
    pub(crate) unique: bool,
    pub(crate) default: Option<DefaultValue>,
    pub(crate) check: Option<Check>,
    pub(crate) references: Option<Reference>,
}

impl Column {
    /// A `NOT NULL` column without a key, default, `CHECK` or reference.
    pub const fn new(name: &'static str, ty: Type) -> Column {
        Column {
            name,
            ty,
            null: false,
            key: ColumnKey::None,
            unique: false,
            default: None,
            check: None,
            references: None,
        }
    }

    /// May be `NULL`.
    pub const fn null(mut self) -> Column {
        self.null = true;
        self
    }

    /// `PRIMARY KEY` of this one column.
    pub const fn pk(mut self) -> Column {
        self.key = ColumnKey::Pk;
        self
    }

    /// `PRIMARY KEY AUTOINCREMENT` (an `INTEGER` key whose values are never reused).
    pub const fn autoincrement(mut self) -> Column {
        self.key = ColumnKey::PkAutoincrement;
        self
    }

    /// `UNIQUE`.
    pub const fn unique(mut self) -> Column {
        self.unique = true;
        self
    }

    /// `DEFAULT` of a literal ([`DefaultValue::Lit`]).
    pub const fn default(mut self, value: DefaultValue) -> Column {
        self.default = Some(value);
        self
    }

    /// `DEFAULT (expr)`.
    pub const fn default_expr(mut self, expr: &'static str) -> Column {
        self.default = Some(DefaultValue::Expr(expr));
        self
    }

    /// `CHECK (expr)` of any condition but the codes of a list.
    pub const fn check(mut self, expr: &'static str) -> Column {
        assert!(
            self.check.is_none(),
            "table!: one CHECK per column — join the conditions"
        );
        self.check = Some(Check::Expr(expr));
        self
    }

    /// `CHECK (col IN (codes))` of a closed list. An open list has no `CHECK`
    /// ([`crate::codes`]): `codes(T)` of it does not compile.
    pub const fn codes(mut self, codes: &'static [&'static str], closed: bool) -> Column {
        assert!(
            closed,
            "table!: codes(T) only of a closed list (#[code_enum(closed)]); an open list has no CHECK"
        );
        assert!(
            are_value_codes(codes),
            "table!: the stored values of a list are UPPER_SNAKE_CASE"
        );
        assert!(
            self.check.is_none(),
            "table!: one CHECK per column — join the conditions"
        );
        self.check = Some(Check::Codes(codes));
        self
    }

    /// The values of an open list have no `CHECK` ([`crate::codes`]): the writer takes the `enum`,
    /// and the read rejects a code that is not on the list ([`crate::codes::read`]). At compile
    /// time the declaration enforces what the `CHECK` would have (the values are
    /// `UPPER_SNAKE_CASE`) and tells the `literal-codes` lint whose codes the column has.
    /// `open_codes(T)` of a closed list does not compile, because its column has the `CHECK`.
    pub const fn open_codes(self, codes: &'static [&'static str], closed: bool) -> Column {
        assert!(
            !closed,
            "table!: open_codes(T) only of an open list; a closed one (#[code_enum(closed)]) is codes(T)"
        );
        assert!(
            are_value_codes(codes),
            "table!: the stored values of a list are UPPER_SNAKE_CASE"
        );
        self
    }

    /// `REFERENCES table(columns)`.
    pub const fn references(mut self, to: (&'static str, &'static [&'static str])) -> Column {
        self.references = Some(Reference {
            table: to.0,
            columns: to.1,
        });
        self
    }

    /// The name.
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The declared type.
    pub const fn ty(&self) -> Type {
        self.ty
    }

    /// Whether it may be `NULL`.
    pub const fn is_null(&self) -> bool {
        self.null
    }

    /// Whether it is the `PRIMARY KEY` of one column.
    pub const fn is_pk(&self) -> bool {
        !matches!(self.key, ColumnKey::None)
    }

    /// Whether it is the rowid alias of its table (`Integer [pk]`): the table numbers its rows
    /// itself, and a `VACUUM` keeps the numbers.
    pub fn is_rowid_alias(&self) -> bool {
        self.is_pk() && self.ty == Type::Integer
    }

    /// The `CHECK` of the column.
    pub const fn check_of(&self) -> Option<Check> {
        self.check
    }

    /// The reference of the column.
    pub const fn reference(&self) -> Option<Reference> {
        self.references
    }
}

/// A table constraint other than the primary key ([`constraint`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Constraint {
    /// `CHECK (expr)` over several columns.
    Check(&'static str),
    /// `UNIQUE (columns)`.
    Unique(&'static [&'static str]),
    /// `FOREIGN KEY (columns) REFERENCES table(columns)`.
    ForeignKey {
        columns: &'static [&'static str],
        to: Reference,
    },
}

/// Constructors of the constraints listed in [`table!`](crate::table!) `constraints: [...]`.
pub mod constraint {
    use super::{Constraint, Reference};

    /// `CHECK (expr)` over several columns.
    pub const fn check(expr: &'static str) -> Constraint {
        Constraint::Check(expr)
    }

    /// `UNIQUE (columns)`.
    pub const fn unique(columns: &'static [&'static str]) -> Constraint {
        Constraint::Unique(columns)
    }

    /// `FOREIGN KEY (columns) REFERENCES table(to)`.
    pub const fn foreign_key(
        columns: &'static [&'static str],
        table: &'static str,
        to: &'static [&'static str],
    ) -> Constraint {
        Constraint::ForeignKey {
            columns,
            to: Reference { table, columns: to },
        }
    }
}

/// An index of the table: `<table>__ix_<what>` ([`index::ix`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Index {
    pub(crate) what: &'static str,
    /// The columns or expressions, in order (`coalesce(org_id, '')` for an expression).
    pub(crate) columns: &'static [&'static str],
    pub(crate) unique: bool,
    /// `WHERE …` of a partial index.
    pub(crate) partial: Option<&'static str>,
}

impl Index {
    /// `UNIQUE`.
    pub const fn unique(mut self) -> Index {
        self.unique = true;
        self
    }

    /// A partial index: `WHERE cond`.
    pub const fn partial(mut self, cond: &'static str) -> Index {
        self.partial = Some(cond);
        self
    }

    /// The part of the name after `__ix_`.
    pub const fn what(&self) -> &'static str {
        self.what
    }

    /// The columns or expressions.
    pub const fn columns(&self) -> &'static [&'static str] {
        self.columns
    }

    /// Whether it is `UNIQUE`.
    pub const fn is_unique(&self) -> bool {
        self.unique
    }
}

/// The constructor of the indexes listed in [`table!`](crate::table!) `indexes: [...]`.
pub mod index {
    use super::Index;

    /// The index `<table>__ix_<what>` on `columns`.
    pub const fn ix(what: &'static str, columns: &'static [&'static str]) -> Index {
        Index {
            what,
            columns,
            unique: false,
            partial: None,
        }
    }
}

/// A guarantee about a table's rows that the database itself enforces. Each kind has one template
/// of a generated trigger that only `RAISE`s with the table's `refusal` (no behaviour), so a write
/// by any route (the program, a migration, `sqlite3` by hand) is rejected. The columns of
/// [`Mutability::Mutable`] and [`Mutability::SetOnce`] are an allow list: a new column cannot
/// change unless it is listed. The set of kinds is closed; the triggers are generated from it
/// ([`super::Table::guard_triggers`]), never written by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mutability {
    /// No guarantee: the rows change and go freely (the default; no trigger).
    Free,
    /// Rows are only added: `BEFORE UPDATE` and `BEFORE DELETE` refuse (journals, histories,
    /// explanations, sets of dimensions, the contents of files).
    AppendOnly,
    /// A row is never deleted: `BEFORE DELETE` refuses (the people, the agent tokens, the roles).
    NoDelete,
    /// Only these columns may change: `BEFORE UPDATE OF <every other column>` rejects the write.
    Mutable(&'static [&'static str]),
    /// The column seals the row: it is set once (from `NULL`, together with the `Mutable` columns
    /// in the same `UPDATE`), and a sealed row never changes again.
    /// `BEFORE UPDATE WHEN OLD.<col> IS NOT NULL` rejects such a write, and so does
    /// `BEFORE UPDATE OF <every column but col and those of Mutable>` (used for the hash of a
    /// journal operation).
    SetOnce(&'static str),
    /// A row whose `column` holds the code `equals` cannot be deleted
    /// (`BEFORE DELETE WHEN OLD.<column> = '<equals>'`; a code of a [`crate::codes::CodeEnum`], a
    /// posted document).
    NoDeleteWhen {
        column: &'static str,
        equals: &'static str,
    },
}

/// The only writer of a table's rows: a group of the core, whose module alone writes them, or the
/// module that owns the table. The list is closed: the `writer-sql` check of
/// `cargo xtask check-deps` maps each group to the files of its writer
/// (`engine/xtask/src/checks/writer_sql.rs`, `GROUPS`; a group with no files there is a finding)
/// and rejects SQL that writes the table anywhere else, with no list of exceptions. The compiler
/// also guards the books (`LedgerWriter` and its tokens, lint `ledger-writes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Writer {
    /// A table of a module or of the catalog (any owner but `core`): only its owner writes it,
    /// through `WriteCtx::write_own` for the `pri` and `led` tiers of a module. This is the writer
    /// of a declaration that names none.
    Owner,
    /// The books (`led_core_*`: entries, movements, costing requests, the journal, the use of
    /// norms): `platform/ledger/`, through `LedgerWriter` and its tokens.
    Ledger,
    /// Analytics sets: `platform/analytics/`.
    Analytics,
    /// Calculation explanations: `platform/explain/`.
    Explain,
    /// The findings of the integrity rules and the sets of the rules: `platform/integrity/`.
    Integrity,
    /// The documents, their versions and numbering: `platform/document/`.
    Documents,
    /// The cards of the catalogs and their versions: `platform/catalog.rs`.
    Catalog,
    /// The records of the information registers: `platform/ledger/info.rs`.
    Info,
    /// Versions of the legal norms: `platform/ledger/norms.rs`.
    Norms,
    /// Reference data sets applied to a database: `platform/reference/`.
    Reference,
    /// The chart of accounts: `platform/ledger/accounts.rs` (it raises the version of the chart).
    Chart,
    /// The people, the agent tokens, the roles: `platform/access/`, `platform/users.rs`.
    Access,
    /// The change journal: `platform/audit/`.
    Audit,
    /// The attachments and their contents: `platform/attachments.rs`.
    Attachments,
    /// The closing of periods and the lock dates: `accounting/closing/`, `platform/integrity/`.
    Closing,
    /// Report variants: `platform/report/`.
    Reports,
    /// The settings, the drafts of the setup and the preferences of the people.
    Settings,
    /// The derived data (`drv_*`): the seal of the writer and the declarations of the derived data
    /// (`platform/storage/tiers.rs`, `platform/ledger/writer/`).
    Derived,
    /// Service rows (`sys_*`): database metadata, migrations, seeders, requests, the feed,
    /// sessions.
    Service,
}

/// How long the rows of a table are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Retention {
    /// Forever (the default): primary data, the books, the journals.
    Keep,
    /// Rows whose `column` (an ISO timestamp) is older than `days` are removed by the table's
    /// service task: sessions, replies kept in case a request is repeated.
    Days { column: &'static str, days: i64 },
}

/// Everything a [`table!`](crate::table!) declares besides the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Shape {
    pub columns: &'static [Column],
    /// The primary key of several columns (`PRIMARY KEY (a, b)`); empty when a column is `pk`.
    pub primary_key: &'static [&'static str],
    pub constraints: &'static [Constraint],
    pub without_rowid: bool,
    pub indexes: &'static [Index],
    /// The columns of the table's text search ([`TextSearch`](crate::table::TextSearch)): two FTS5
    /// indexes over them, one for substrings and one for words; empty means none.
    pub text_search: &'static [&'static str],
    pub mutability: &'static [Mutability],
    /// The text of `RAISE` of the guard triggers: what the accountant reads when the guard
    /// refuses («Журнал змін не можна змінювати або видаляти»). Required with a mutability.
    pub refusal: &'static str,
    pub writer: Writer,
    pub retention: Retention,
}

impl Shape {
    /// The shape of a name-only declaration: no columns (the tables of tests and the guard of
    /// older versions); its writer is set by the declaration.
    pub const NAME_ONLY: Shape = Shape {
        columns: &[],
        primary_key: &[],
        constraints: &[],
        without_rowid: false,
        indexes: &[],
        text_search: &[],
        mutability: &[],
        refusal: "",
        writer: Writer::Owner,
        retention: Retention::Keep,
    };
}
