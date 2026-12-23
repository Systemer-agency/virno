//! DPS forms of the module, one file per form.

pub mod j0100130;
pub mod j0100130_dia;
mod j0100130_periods;
pub mod j0110630;
pub mod j0111630;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The tab «Податок на прибуток», shared with the financial statements filed with the return.
    m.contribute::<regforms::FormAreas>(regforms::FormArea::new(
        engine::closing::FORMS_AREA,
        engine::closing::FORMS_AREA_LABEL,
    ));
    j0100130::register(m);
}
