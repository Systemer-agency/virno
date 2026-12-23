//! The norms of Ukrainian legislation: the known norms and the production calendar. Their built-in
//! versions with legal references are in the data file `engine/crates/engine/norms/engine.yaml`;
//! storage and reading by date are in [`crate::platform::ledger::norms`].

pub mod calendar;
pub mod cover;
mod defs;
pub mod keys;
mod on;

pub use defs::{NORM_DEFS, NUMBER, norm_def};
pub use keys::{
    Multiple, Norm, NormChoice, NormFamilyKey, NormList, NormRow, NormSeries, NormSwitch,
    NormVariants, NotInForce, Unset,
};
pub use on::{About, Absence, Gather, Halt, NormGap, NormOn, NormSource, gather};
/// Declares the norms of Ukrainian legislation to the application (`norms.list`, the checks of
/// `norms.versions.set`).
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.norms(NORM_DEFS)
        .norm_data(crate::norm_data!("norms/engine.yaml"));
}
