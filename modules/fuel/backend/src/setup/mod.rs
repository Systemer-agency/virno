//! Setting up a database: the seeders of the module ([`seed`]) and the builder of the print samples
//! ([`samples`]).

pub mod samples;
pub mod seed;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    samples::register(m);
    seed::register(m);
}
