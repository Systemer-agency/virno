//! What the module creates in a database: the seeder of its cost articles ([`seed`]) and the
//! builder of the print samples ([`samples`]).

pub mod demo;
pub mod samples;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the seeders and the builder of the print samples.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("production.expense_items", seed::seed));
    // Sample documents for `ledgerd print-samples`.
    m.contribute::<print::samples::Samples>(print::samples::sample(
        crate::documents::TYPES,
        samples::build_samples,
    ));
    demo::register(m);
}
