//! The module's seeder ([`seed`]). The builders of the print samples are in [`samples`].

pub(crate) mod contributions;
pub mod demo;
mod demo_policy;
pub mod samples;
mod samples_capital_tax;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("closing.catalog_items", seed::seed_catalog_items));
    m.norms(crate::model::norms::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/closing.yaml"));
    samples::register(m);
    demo::register(m);
}
