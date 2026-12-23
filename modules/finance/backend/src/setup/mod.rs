//! What the module creates in a database: the seeder of the items it posts with ([`seed`]), the
//! print sample builder ([`samples`]) and the dividends of the demo template `demo_it_diia`
//! ([`demo`]).

mod demo;
pub mod samples;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the builder of the print samples and the seeder.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(samples::TYPES, samples::build));
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("finance.items", seed::seed));
    m.norms(seed::DIVIDEND_RATE_DEFS);
    m.norms(crate::model::norms::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/finance.yaml"));
    demo::register(m);
}
