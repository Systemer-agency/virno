//! The DPS forms of the HR records: J3001005 «Повідомлення про прийняття працівника на роботу».

pub mod j3001005;

use engine::ModuleBuilder;

/// Registers the form J3001005 (its values: `regforms.values.get {form: "J3001005"}`).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        crate::model::filed_by_employers(j3001005::j3001005_package()),
        j3001005::fill_j3001005,
    ));
}
