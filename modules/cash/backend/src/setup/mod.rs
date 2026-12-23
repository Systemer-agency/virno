//! What the module creates in a database: the catalog items its documents use by default and the
//! payee details of the base taxes ([`seed`]), and the norms of the legislation ([`norms`]).

pub mod demo;
pub mod norms;
pub mod samples;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the seeders.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.predefined(
        <engine::kinds::ExpenseItem as engine::typed::Kind>::CODE,
        seed::EXPENSE_ITEMS,
    );
    m.seed(Seed::run("cash.items", seed::seed));
    // Runs once per revision, so that a database seeded earlier gets the military levy accounts.
    m.seed(
        Seed::revised(
            "cash.tax_payees",
            |_| seed::TAX_PAYEES_REVISION.to_string(),
            seed::seed_tax_payees,
        )
        // Runs once more when a database made without the reference data pack gets the accounts.
        .reading(&[engine::accounting::cash::treasury::TREASURY_SET.code]),
    );
    m.norms(norms::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/cash.yaml"));
    demo::register(m);
}
