//! Area «Декларація з ПДВ»: the VAT return of a month and its annexes ([`declaration`]), the
//! clarifying calculation ([`documents`]), the filed revisions read back from the journal of
//! submissions ([`filed`]), the pure arithmetic of the lines, of the layers of Д2 and of the tables
//! of the forms ([`domain`]), the settings of the return of a period ([`settings`]), the annual
//! recalculation of the share of ст. 199 ПКУ ([`share_recalc`]), the application with a complaint
//! of п. 201.10 ПКУ (Д6, [`complaint`]), the XML for the DPS ([`regforms`]), the breakdown of the
//! return ([`reports`]) and the rule «the return = the turnovers of 641» (`rules`). The figures of
//! the return in the snapshot of a closed month are in `closing`.

pub mod closing;
pub mod documents;
pub mod domain;
pub mod queries;
pub mod regforms;
pub mod registers;
pub mod reports;
pub mod rules;

pub use documents::{complaint, share_recalc};

use engine::ModuleBuilder;

/// Registers the document (with its print form), the report and the forms of the DPS of the
/// area.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    documents::register(m);
    reports::register(m);
    regforms::register(m);
    rules::register(m);
    closing::register(m);
}
