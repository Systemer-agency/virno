//! Seeders of the module (the taxes, expense items and pollutants; the built-in versions of its
//! norms are the data file `norms/localtax.yaml`) and the builder of the print samples of its
//! documents.

pub mod samples;
pub mod seed;

use engine::ModuleBuilder;
use engine::app::Seed;

use crate::documents;

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<print::samples::Samples>(print::samples::sample(
        documents::TYPES,
        samples::build,
    ));
    m.norms(crate::model::norms::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/localtax.yaml"));
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("localtax.catalogs", seed::seed));
}
