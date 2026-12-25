//! The module's setup: the seeders for the catalog items its postings use ([`seed`]) and for the
//! limitation period of offsets ([`seed::seed_limitation_norms`]), and the builder of the server's
//! print samples ([`samples`]).

pub mod demo;
pub mod samples;
pub mod samples_additional_costs;
pub mod samples_customs;
pub mod samples_fg7;
pub mod samples_party_change;
pub mod samples_split;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the seeders and the print-sample builder.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("trade.return_items", seed::seed));
    m.seed(Seed::run(
        "trade.price_equivalent_items",
        seed::seed_equivalent_items,
    ));
    m.norms(crate::rules::offset_within_limitation::NORM_DEFS);
    m.norms(crate::model::norms::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/trade.yaml"));
    samples::register(m);
    demo::register(m);
}
