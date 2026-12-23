//! The storage of a database: the declarations of its tables, that is the registry of tiers that
//! the derived data and the column classes of the books are built on.
//!
//! * **A table** is a declaration [`table!`]`{ tier, owner, entity }`: a [`Table`] named
//!   `<tier>_<owner>_<entity>` (`pri` primary, `led` the books, `drv` derived, `sys` service); a
//!   name that breaks the rule does not compile.
//! * **The registry**: a module declares its tables with `ModuleBuilder::tables`; the core declares
//!   [`tables::ALL`]. [`App::tables`](crate::App::tables) lists every declared table with the
//!   module that declared it, and [`App::tables_of`](crate::App::tables_of) lists those of one tier
//!   (`ledgerd bases derived clear` deletes exactly `App::tables_of(Tier::Derived)`).
//! * `build` (D03) checks that a module declares only tables whose owner is that module (`core` for
//!   the core) and that every table the DDL of its migrations creates is declared by it. The schema
//!   test checks that `sqlite_master` holds exactly the declared tables, and that every index and
//!   trigger is named after its table (`<table>__ix_…` / `<table>__trg_…`).

pub mod guards;
pub mod key_indexes;
pub mod marks;
pub mod projection;
pub mod tables;
pub mod tiers;

pub use store::table;
pub use store::table::{CORE, Mutability, Object, Table, Tier, Writer, object_table};
pub use tiers::{
    Checkpoint, DRV_META, DeclaredDerived, Derived, DerivedKind, Fold, MarkRule, Marks, Projection,
};

/// The number of days the rows of `t` are kept ([`store::table::Retention::Days`]). Asking for it
/// on a table kept forever (in a `const`) is a compile error.
#[expect(
    clippy::panic,
    reason = "evaluated in constants: asking the days of a table kept forever is a compile error"
)]
pub const fn retention_days(t: Table) -> i64 {
    match t.retention() {
        store::table::Retention::Days { days, .. } => days,
        store::table::Retention::Keep => panic!("the table is kept forever: no days of retention"),
    }
}

/// A module table whose rows are inputs of a period closing: the loss of previous years, the income
/// of the previous year, the opening ΣНакл and the date of VAT payer registration. Declared with
/// `ModuleBuilder::dated_tables` next to `ModuleBuilder::tables`. Its rows are written only inside
/// [`WriteCtx::write_own`](crate::WriteCtx::write_own), which applies the period lock of the core
/// to the days whose closing reads the row. The table guard (`write_guard`) rejects any other
/// `INSERT`, `UPDATE` or `DELETE` of it (raw SQL of the module, a forgotten check): the period lock
/// of a closing input is enforced by the core, not by convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatedTable(Table);

impl DatedTable {
    /// The table `table` as dated (it is declared with `ModuleBuilder::tables` as well).
    pub const fn new(table: Table) -> Self {
        DatedTable(table)
    }

    pub const fn table(self) -> Table {
        self.0
    }

    pub const fn name(self) -> &'static str {
        self.0.name()
    }
}

/// A table in the registry of an app: the declaration and the module that declared it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeclaredTable {
    /// The declaration.
    pub table: Table,
    /// The code of the module that declared it (`engine` for the core).
    pub module: String,
}
