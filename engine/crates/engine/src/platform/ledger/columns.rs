//! The columns of the books in one declaration: the stored columns of the GL entries, the register
//! movements and the records of the information registers, each with **one** class ([`DataClass`]):
//!
//! | class | what | read by |
//! |---|---|---|
//! | `closing_input` | what the month closing reads and bases decisions on: the accounts, the sums, the dates, the analytics, the cost objects, the kind of an entry, the function account of class 8 (`origin_*`, read by `closing/steps/class8.rs` through the turnovers by origin), the attributes of a movement (the marks of VAT) | both closing fingerprints (regulated and full), the writer's change marks, the period lock, the journal, the document digest ([`super::canonical`]) |
//! | `analytic` | what the closing only carries over and never derives a figure from: the keys of the sets of dimensions (`*_dims`) | the full fingerprint, the change marks, the period lock, the journal, the digest — a change leaves the regulated fingerprint and the approved statements as they were |
//! | `protected` | a fact of the books the closing does not read: the text of an entry | the period lock, the journal, the digest — a change of the text does not make a month «потребує перезакриття» |
//! | `technical` | the program's numbering and links: the row id, the line number, the subject an entry is explained by | none |
//!
//! Every column also has a **logical type** ([`Logical`]): the canonical line encodes a value by
//! that type, not by the storage class a driver returned ([`super::canonical`]).
//!
//! Every list of columns of the core is generated from these declarations by
//! `#[derive(BookColumns)]` (engine-macros): the `INSERT` of the write API, the `SELECT` of the
//! reads of whole rows (taken by the places of [`column_at`]), and the guarded columns, whose
//! canonical line the period lock compares, the journal and the digest seal, a rewrite compares
//! with the row it would write and the fingerprint of the closing hashes. A column without a class
//! or a logical type does not compile; the lint `book-column-lists` (xtask) reports a hand-written
//! list of these columns elsewhere. The test of the schema compares the declarations with
//! `PRAGMA table_info` and with the text of the triggers in a new database (the second line of
//! defence).
//!
//! The tables are those of the declarations ([`crate::platform::storage::tables`]: `GL_ENTRIES` —
//! `led_core_gl_entries`, `REG_MOVEMENTS` — `led_core_reg_movements`, `INFO_RECORDS` —
//! `pri_core_info_records`).

use chrono::NaiveDate;
use kernel::Id;

use crate::platform::ledger::source::MovementSource;
use crate::platform::storage::{Table, tables};

/// The class of a stored column of the books, or of a field of a classified card (the organization,
/// the contract, the item, and the fields their extensions add), says what reads it. Each column or
/// field has exactly one class, with no default: a column (`#[col(…)]`) or a field of a classified
/// card (`#[fields(classified)]`, `#[field(…, closing_input)]`) without one does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DataClass {
    /// Read by the closing of a month: a change makes the closed months it touches
    /// «потребує перезакриття» (a test recloses them first); guarded by the period
    /// lock and sealed by the journal.
    ClosingInput,
    /// Read by document postings and calculators, but not by month closing. Only a card field has
    /// this class: the kind and the stock account of an item, which a posting turns into its
    /// accounts. A change replays the calculators that read the card from the first open day
    /// (`platform::ledger::calc_reads`), as `ClosingInput` does, and leaves the fingerprints of the
    /// closed months unchanged, because the closing reads the entries those postings wrote, not the
    /// card. It is guarded and kept in the version history like `Protected`. No column of the books
    /// has this class (the books are what is posted).
    PostingInput,
    /// The closing reads it only to carry it over, and it never decides a figure. A change marks a
    /// closed month «потребує перезакриття (лише аналітика)» and leaves its regulated fingerprint
    /// and the approved statements unchanged. Only a column of the books has this class, never a
    /// field of a card (derived dimensions are a dated record).
    Analytic,
    /// A fact the closing does not read (the text of an entry; a card detail that forms and
    /// printouts use). A column of the books is guarded by the period lock and sealed by the
    /// journal; a card field is kept in the version history. A change to it changes no closed
    /// month.
    Protected,
    /// A link or a number of the program (a row id, a line number, a computed mirror): none of
    /// them.
    Technical,
}

impl DataClass {
    /// The code of the class, as in the attributes.
    pub const fn code(self) -> &'static str {
        match self {
            DataClass::ClosingInput => "closing_input",
            DataClass::PostingInput => "posting_input",
            DataClass::Analytic => "analytic",
            DataClass::Protected => "protected",
            DataClass::Technical => "technical",
        }
    }

    /// Whether the period lock compares it and the journal seals it.
    pub const fn guarded(self) -> bool {
        match self {
            DataClass::ClosingInput
            | DataClass::PostingInput
            | DataClass::Analytic
            | DataClass::Protected => true,
            DataClass::Technical => false,
        }
    }
}

/// The logical type of a stored column of the books: what the canonical line encodes a value of the
/// column as ([`super::canonical::CanonValue`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Logical {
    /// A declared `INTEGER PRIMARY KEY` that the database assigns (the rowid; never part of a
    /// line).
    RowId,
    Int,
    Money,
    Quantity,
    /// A resource of an accumulation register.
    Resource,
    Text,
    Code,
    /// An id in its canonical text (lowercase, with hyphens, 36 characters).
    Uuid,
    /// A hash in lowercase hex (the key of a set of dimensions).
    Hash,
    Date,
    Json,
}

impl Logical {
    /// The code of the type in `types.tsv`.
    pub const fn code(self) -> &'static str {
        match self {
            Logical::RowId => "key",
            Logical::Int => "int",
            Logical::Money => "money",
            Logical::Quantity => "quantity",
            Logical::Resource => "resource",
            Logical::Text => "text",
            Logical::Code => "code",
            Logical::Uuid => "uuid",
            Logical::Hash => "hash",
            Logical::Date => "date",
            Logical::Json => "json",
        }
    }

    /// Whether a column of the type is a sum the regulated fingerprint adds up within a recorder
    /// (an amount, a quantity, a resource).
    pub const fn summed(self) -> bool {
        matches!(self, Logical::Money | Logical::Quantity | Logical::Resource)
    }
}

/// A stored column of a table of the books with its class ([`BookColumns::COLUMNS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BookColumn {
    /// The column name.
    pub name: &'static str,
    /// Its class.
    pub class: DataClass,
    /// Its logical type.
    pub logical: Logical,
    /// The field is an `Option<_>`: the column may be `NULL` (a column added after epoch 9 must
    /// be, `engine/tests/it/book_columns.rs`).
    pub nullable: bool,
    /// The `INTEGER PRIMARY KEY` that the database assigns (technical; not in `INSERT`).
    pub rowid: bool,
}

/// The stored columns of a table of the books: `#[derive(BookColumns)]` (engine-macros) on a struct
/// of those columns. The SQL texts are generated from the declaration; the struct is the row that
/// the write API inserts ([`Self::INSERT`] with `insert_params`).
pub trait BookColumns {
    const DECLARATION: Table;
    /// The SQL name of the table ([`book_sql_name`] of [`Self::DECLARATION`]).
    const TABLE: &'static str;
    /// The tag of the canonical line (`gl`, `reg`, `info`).
    const TAG: &'static str;
    /// The `INTEGER PRIMARY KEY` that the database assigns, if the table has one.
    const ROWID: Option<&'static str>;
    /// Every column with its class: the rowid first, then the fields in declaration order.
    const COLUMNS: &'static [BookColumn];
    /// Every stored column, comma-separated, in the order of [`Self::COLUMNS`] (the rowid first).
    /// Use it to read a whole row (`SELECT <SELECT> FROM <table>`) and take the values by the
    /// positions from [`column_at`].
    const SELECT: &'static str;
    /// `INSERT INTO <table>(<every column but the rowid>) VALUES (?1, …)`.
    const INSERT: &'static str;
    /// The guarded columns (`closing_input`, `analytic`, `protected`), comma-separated, sorted by
    /// name in byte order (the order of the pairs in the canonical line). They are the raw values
    /// from which Rust builds the canonical line of a stored row ([`super::canonical`]); SQL never
    /// builds the line.
    const GUARDED_COLUMNS: &'static str;
    /// The guarded columns with their classes and logical types, in the order of
    /// [`Self::GUARDED_COLUMNS`].
    const GUARDED: &'static [BookColumn];

    /// The columns of one class, in declaration order.
    fn of_class(class: DataClass) -> impl Iterator<Item = &'static str> {
        Self::COLUMNS
            .iter()
            .filter(move |c| c.class == class)
            .map(|c| c.name)
    }

    /// The guarded columns, in the order of [`Self::GUARDED_COLUMNS`].
    fn guarded() -> impl Iterator<Item = &'static BookColumn> {
        Self::GUARDED.iter()
    }
}

/// The position of the column `name` in `columns` ([`BookColumns::COLUMNS`]), that is, its index in
/// a row read with [`BookColumns::SELECT`]. A constant made from it is computed at compile time, so
/// a name that is not in the declaration does not compile.
#[expect(
    clippy::panic,
    reason = "evaluated in constants: a column the declaration lacks is a compile error"
)]
pub const fn column_at(columns: &[BookColumn], name: &str) -> usize {
    let mut i = 0;
    while i < columns.len() {
        let have = columns[i].name.as_bytes();
        let want = name.as_bytes();
        if have.len() == want.len() {
            let mut j = 0;
            while j < have.len() && have[j] == want[j] {
                j += 1;
            }
            if j == have.len() {
                return i;
            }
        }
        i += 1;
    }
    panic!("no such column in the declaration of the table of the books")
}

/// The SQL name of a table of the books or of the fingerprint marks: the name in its declaration
/// (`table!`). The generated SQL of [`BookColumns`] reads the name only here.
pub const fn book_sql_name(t: Table) -> &'static str {
    t.name()
}

/// Inserts a row into the books, with `values` as its `insert_params`: **the only platform write
/// that stays in the connection's cache** (`cached-writes` counts any other). A posting inserts a
/// row per entry and per movement, and preparing the statement again for each would recompile the
/// table's triggers.
///
/// The authorizer checked the statement when it was prepared, so whoever takes it from the cache
/// under the same text runs it outside [`platform_write`]. That requires a connection, and module
/// code gets none: `own_tables()` rejects a statement that is not read-only, including one from the
/// cache, and the writer of a module's tables (`OwnConn`) prepares each statement anew
/// (`tests/it/write_guard.rs`).
///
/// [`platform_write`]: crate::platform::write_guard::platform_write
pub(crate) fn insert_row<R: BookColumns>(
    conn: &rusqlite::Connection,
    values: &[&dyn rusqlite::ToSql],
) -> rusqlite::Result<usize> {
    crate::platform::write_guard::platform_write(|| conn.prepare_cached(R::INSERT)?.execute(values))
}

/// A GL entry as stored (`led_core_gl_entries`): the row [`crate::WriteCtx`] inserts.
#[derive(crate::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(
    table = tables::GL_ENTRIES,
    tag = "gl",
    rowid = "id"
)]
pub struct GlEntryRow<'a> {
    #[col(closing_input, uuid)]
    pub recorder_id: Id,
    /// The line number of the entry within its source: a rewrite renumbers the rows but does not
    /// change the books.
    #[col(technical, int)]
    pub line_no: i64,
    #[col(closing_input, code)]
    pub source: &'a MovementSource,
    #[col(closing_input, uuid)]
    pub org_id: Id,
    #[col(closing_input, date)]
    pub date: NaiveDate,
    #[col(closing_input, int)]
    pub seq: i64,
    #[col(closing_input, code)]
    pub dr_account: Option<&'a str>,
    #[col(closing_input, code)]
    pub cr_account: Option<&'a str>,
    #[col(closing_input, money)]
    pub amount: i64,
    #[col(closing_input, code)]
    pub dr_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    pub dr_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    pub dr_sub3: Option<&'a str>,
    #[col(closing_input, code)]
    pub cr_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    pub cr_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    pub cr_sub3: Option<&'a str>,
    #[col(closing_input, quantity)]
    pub dr_qty: Option<i64>,
    #[col(closing_input, quantity)]
    pub cr_qty: Option<i64>,
    #[col(closing_input, code)]
    pub dr_currency: Option<kernel::Currency>,
    #[col(closing_input, money)]
    pub dr_cur_amount: Option<i64>,
    #[col(closing_input, code)]
    pub cr_currency: Option<kernel::Currency>,
    #[col(closing_input, money)]
    pub cr_cur_amount: Option<i64>,
    /// The text of the entry: a fact of the books the closing does not read (a changed
    /// text does not make a month «потребує перезакриття»).
    #[col(protected, text)]
    pub content: &'a str,
    /// The function account of an expense by element (class 8, `GlEntry::origin`): the closing
    /// reads it (`closing/steps/class8.rs`, the turnovers by origin).
    #[col(closing_input, code)]
    pub origin_account: Option<&'a str>,
    #[col(closing_input, code)]
    pub origin_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    pub origin_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    pub origin_sub3: Option<&'a str>,
    /// The subject an entry is explained by (`platform::explain`): a link of the program.
    #[col(technical, code)]
    pub explain_subject: Option<&'a str>,
    /// 🎯 The cost object of the debit: an item of `analytic_object`, allowed only on the accounts
    /// of the ceiling Р (23, 24, 701–704, 901–903; `engine.analytics_ceiling`,
    /// `accounting::analytics::ceiling`). The closing uses it to decide between WIP and 903
    /// (НП(С)БО 16 п. 7, НП(С)БО 9 п. 6).
    #[col(closing_input, uuid)]
    pub dr_carrier: Option<Id>,
    /// The cost object of the credit.
    #[col(closing_input, uuid)]
    pub cr_carrier: Option<Id>,
    /// The cost object of the function account of class 8 (`origin_account` ∈ Р; the core writes
    /// an expense by element on 80–84 instead, [`super::transform`]): it survives 80x → 23.
    #[col(closing_input, uuid)]
    pub origin_carrier: Option<Id>,
    /// 🏷️ The key of the debit's dimension set ([`crate::platform::analytics::dim_set`]). The
    /// closing carries it over; it never decides a figure.
    #[col(analytic, hash)]
    pub dr_dims: Option<crate::platform::analytics::DimSetKey>,
    /// The key of the credit's dimension set.
    #[col(analytic, hash)]
    pub cr_dims: Option<crate::platform::analytics::DimSetKey>,
    /// The key of the dimension set of the function account (class 8).
    #[col(analytic, hash)]
    pub origin_dims: Option<crate::platform::analytics::DimSetKey>,
    /// The entry kind ([`super::gl::EntryKind`]; `None` for an ordinary entry). The internal
    /// turnover of an allocation is left out of the trial balance turnovers and of the allocation
    /// base.
    #[col(closing_input, code)]
    pub entry_kind: Option<super::gl::EntryKind>,
    /// The version of the module that wrote the row (`sys_core_module_versions`,
    /// [`super::writer::Author`]). The books writer sets it, never a module. It is a link of the
    /// program, so no canonical line, journal or fingerprint reads it.
    #[col(technical, int)]
    pub author: super::writer::Author,
}

/// A movement of an accumulation register as stored (`led_core_reg_movements`).
#[derive(crate::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(
    table = tables::REG_MOVEMENTS,
    tag = "reg",
    rowid = "id"
)]
pub struct RegMovementRow<'a> {
    #[col(closing_input, code)]
    pub register: &'a str,
    #[col(closing_input, uuid)]
    pub recorder_id: Id,
    #[col(technical, int)]
    pub line_no: i64,
    #[col(closing_input, code)]
    pub source: &'a MovementSource,
    #[col(closing_input, uuid)]
    pub org_id: Id,
    #[col(closing_input, date)]
    pub date: NaiveDate,
    #[col(closing_input, int)]
    pub seq: i64,
    #[col(closing_input, int)]
    pub sign: i64,
    #[col(closing_input, code)]
    pub d1: Option<&'a str>,
    #[col(closing_input, code)]
    pub d2: Option<&'a str>,
    #[col(closing_input, code)]
    pub d3: Option<&'a str>,
    #[col(closing_input, code)]
    pub d4: Option<&'a str>,
    #[col(closing_input, code)]
    pub d5: Option<&'a str>,
    #[col(closing_input, code)]
    pub d6: Option<&'a str>,
    #[col(closing_input, resource)]
    pub r1: i64,
    #[col(closing_input, resource)]
    pub r2: i64,
    #[col(closing_input, resource)]
    pub r3: i64,
    #[col(closing_input, resource)]
    pub r4: i64,
    /// Movement attributes outside its resources (the VAT marks). The closing reads them (a change
    /// in a closed period is rejected and sealed).
    #[col(closing_input, json)]
    pub attrs: Option<&'a str>,
    /// The value of the attribute by which the register keys queries on its movements
    /// ([`super::registers::RegisterDef::keyed_attr`]), so that a condition reads a column instead
    /// of the `attrs` JSON. It mirrors `attrs`: the movement writer sets it in the statement that
    /// writes the row ([`super::registers`] `movement_row`). Technical: the closing reads `attrs`.
    #[col(technical, code)]
    pub attr_key: Option<&'a str>,
    /// The version of the module that wrote the row (`sys_core_module_versions`,
    /// [`super::writer::Author`]). The books writer sets it, never a module. It is a link of the
    /// program, so no canonical line, journal or fingerprint reads it.
    #[col(technical, int)]
    pub author: super::writer::Author,
}

/// A stored record of an information register (`pri_core_info_records`): a periodic fact (a rate,
/// the accounting policy, employee data), written by a document (`recorder_id`) or by hand.
#[derive(crate::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(
    table = tables::INFO_RECORDS,
    tag = "info",
    rowid = "id"
)]
pub struct InfoRecordRow<'a> {
    #[col(closing_input, code)]
    pub register: &'a str,
    #[col(closing_input, uuid)]
    pub org_id: Option<&'a str>,
    #[col(closing_input, date)]
    pub period: NaiveDate,
    #[col(closing_input, code)]
    pub d1: Option<&'a str>,
    #[col(closing_input, code)]
    pub d2: Option<&'a str>,
    #[col(closing_input, code)]
    pub d3: Option<&'a str>,
    #[col(closing_input, json)]
    pub value: &'a str,
    #[col(closing_input, uuid)]
    pub recorder_id: Option<Id>,
    /// The version of the module that wrote the row (`sys_core_module_versions`,
    /// [`super::writer::Author`]). The books writer sets it, never a module. It is a link of the
    /// program, so no canonical line, journal or fingerprint reads it.
    #[col(technical, int)]
    pub author: super::writer::Author,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_are_generated_from_the_classes() {
        type G = GlEntryRow<'static>;
        assert_eq!(G::DECLARATION, tables::GL_ENTRIES);
        assert!(
            G::INSERT.starts_with("INSERT INTO led_core_gl_entries(recorder_id, line_no, source")
        );
        assert!(G::INSERT.contains("origin_account, origin_sub1"));
        // The guarded columns are closing_input, analytic and protected, not the line number or the
        // link.
        let guarded: Vec<&str> = G::GUARDED_COLUMNS.split(", ").collect();
        assert!(guarded.contains(&"content") && guarded.contains(&"origin_sub3"));
        assert!(guarded.contains(&"dr_dims") && guarded.contains(&"entry_kind"));
        assert!(!guarded.contains(&"line_no") && !guarded.contains(&"explain_subject"));
        assert_eq!(guarded.len(), G::guarded().count());
        assert!(RegMovementRow::<'static>::GUARDED_COLUMNS.starts_with("attrs, d1"));
        assert_eq!(InfoRecordRow::<'static>::ROWID, Some("id"));
        // The logical types of the declaration.
        let logical = |name: &str| G::COLUMNS[column_at(G::COLUMNS, name)].logical;
        assert_eq!(logical("amount"), Logical::Money);
        assert_eq!(logical("dr_carrier"), Logical::Uuid);
        assert_eq!(logical("dr_dims"), Logical::Hash);
        assert_eq!(logical("id"), Logical::RowId);
    }

    /// `SELECT` lists every column of `COLUMNS` in order, the rowid first; a column's position is
    /// its index there.
    fn select_follows_the_columns<C: BookColumns>() {
        let names: Vec<&str> = C::COLUMNS.iter().map(|c| c.name).collect();
        assert_eq!(C::SELECT.split(", ").collect::<Vec<_>>(), names);
        for (i, name) in names.iter().enumerate() {
            assert_eq!(column_at(C::COLUMNS, name), i);
        }
    }

    #[test]
    fn the_select_and_the_places_are_generated_from_the_columns() {
        type G = GlEntryRow<'static>;
        type R = RegMovementRow<'static>;
        type I = InfoRecordRow<'static>;
        select_follows_the_columns::<G>();
        select_follows_the_columns::<R>();
        select_follows_the_columns::<I>();
        assert!(G::SELECT.starts_with("id, recorder_id, line_no, source, org_id"));
        assert!(G::SELECT.ends_with("origin_dims, entry_kind, author"));
        assert!(R::SELECT.starts_with("id, register, recorder_id"));
        // The list ends with the technical columns: the mirror of the keyed attribute and the link
        // to the author.
        assert!(R::SELECT.ends_with("r4, attrs, attr_key, author"));
        assert!(I::SELECT.starts_with("id, register, org_id, period"));
        const AMOUNT: usize = column_at(G::COLUMNS, "amount");
        assert_eq!(AMOUNT, 9);
        assert_eq!(column_at(R::COLUMNS, "id"), 0);
        assert_eq!(column_at(I::COLUMNS, "recorder_id"), 8);
    }
}
