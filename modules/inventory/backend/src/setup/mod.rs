//! What the module creates in a database: the seeders of the expense and income items for
//! write-offs and for the write-down to net realisable value ([`seed`]) and the builder of the
//! print samples ([`samples`]).

pub mod demo;
pub mod samples;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the seeders, after the module's menu.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("inventory.expense_items", seed::seed));
    m.seed(Seed::run(
        "inventory.rule_start.earlier_year_cover",
        |ctx| {
            engine::rule_start::adopt(
                ctx,
                &crate::calculators::costing::EARLIER_YEAR_COVER,
                |_, _| Ok(None),
            )
        },
    ));
    samples::register(m);
    demo::register(m);
}
