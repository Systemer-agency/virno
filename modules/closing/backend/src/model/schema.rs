//! The closing module's own tables, the base schema of epoch 9 (`closing_e9_001`, generated from
//! the declarations). The table of the closed months (`pri_core_closing_periods`) belongs to the
//! closing of the core (the base schema of the core, `engine::platform::schema`).

use engine::Migration;

pub const MIGRATIONS: &[Migration] = &[Migration::base(
    "closing_e9_001",
    engine::platform::schema::SNAPSHOT,
    TABLES,
    "",
)];

/// The module's tables: every table that its migrations create.
pub const TABLES: &[engine::storage::Table] = &[PRIOR_INCOMES, TAX_LOSSES];
/// A table of the module `closing`: the income of a year (line 2280, kopecks) that the accountant
/// enters when the ledger of that year is not in the program. It decides the profit tax regime of
/// the next year (ПКУ пп. 134.1.1, п. 137.5).
pub const PRIOR_INCOMES: engine::storage::Table = engine::table! {
    tier: Primary, owner: closing, entity: prior_incomes,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        year: Integer,
        amount: BigInt [check("amount >= 0")],
        updated_at: Text,
    },
    primary_key: [org_id, year],
};
/// A table of the module `closing`.
/// years on 1 January (`amount` in kopecks, positive).
pub const TAX_LOSSES: engine::storage::Table = engine::table! {
    tier: Primary, owner: closing, entity: tax_losses,
    columns: {
        org_id: Text [references(pri_core_catalog_items(id))],
        year: Integer,
        amount: BigInt [check("amount >= 0")],
        updated_at: Text,
    },
    primary_key: [org_id, year],
};

/// The tables whose rows are inputs of the closing of a year: the loss of previous years and the
/// income of the previous year. They are written only through `WriteCtx::write_own`, which applies
/// the period lock of the core to 1 January of the year they are inputs of.
pub const DATED: &[engine::storage::DatedTable] = &[DATED_PRIOR_INCOMES, DATED_TAX_LOSSES];
/// [`PRIOR_INCOMES`]: the income of a year, an input of the next one.
pub const DATED_PRIOR_INCOMES: engine::storage::DatedTable =
    engine::storage::DatedTable::new(PRIOR_INCOMES);
/// [`TAX_LOSSES`]: the opening loss of a year.
pub const DATED_TAX_LOSSES: engine::storage::DatedTable =
    engine::storage::DatedTable::new(TAX_LOSSES);
