//! The module's closing steps, one file each; the core orchestrates the closing.
//!
//! * [`template.closed_places`]: the values still left at a place that is closed by the end of the
//!   month.

pub mod template_closed_places;

pub use template_closed_places::{ClosedPlaces, ClosedPlacesStep};

use engine::ModuleBuilder;

/// Registers the steps.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(ClosedPlaces);
}
