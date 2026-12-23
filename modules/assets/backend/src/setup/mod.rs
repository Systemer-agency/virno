//! What the module adds to a database and to the wizard: the step `assets.opening` of `org.create`
//! ([`wizard`]), the seeder of the minimum tax useful lives ([`seed`]) and the builder of the print
//! samples ([`samples`]).

pub mod demo;
pub mod samples;
pub mod wizard;

use engine::ModuleBuilder;
use engine::app::NormFamilies;

/// Registers the setup step, the builder of the print samples and the seeder.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.setup_step(wizard::AssetsOpeningStep);
    samples::register(m);
    m.norms(crate::model::groups::NORM_DEFS);
    m.norms(crate::model::norms::NORM_DEFS);
    m.contribute::<NormFamilies>(
        crate::model::groups::MIN_TERM.family(crate::model::groups::is_min_term_code),
    );
    // The built-in versions of the threshold and the minimum terms, compiled in.
    m.norm_data(engine::norm_data!("norms/assets.yaml"));
    demo::register(m);
}
