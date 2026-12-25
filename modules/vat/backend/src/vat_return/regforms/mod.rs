//! Electronic forms of the return through `regforms`. [`j0200126`] covers J0200126, the VAT return
//! with the annexes Д1 (J0200526), Д2 (J0215226), Д3 (J0299826) and Д4 (J0299326). [`j0217026`]
//! covers J0217026, the clarifying calculation (one file per `vat.correction`). The same forms
//! exist for an individual (F…). The helpers shared with the forms of tax invoices (the parties,
//! the kind of the payer) are in [`crate::invoices::regforms`].

mod d1_nomenclature;
mod d4_purchases;
mod d5_share;
mod d6_complaints;
mod declared;
pub mod j0200126;
pub mod j0217026;
mod period;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    j0200126::register(m);
    j0217026::register(m);
}
