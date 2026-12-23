//! The «Податкові накладні» area: the tax invoices and adjustments issued and received
//! ([`documents`], each with its print forms), the first event of contracts ([`first_event`]) and
//! the generator of tax invoices from it ([`generator`]), the documents «на підставі»
//! ([`based_on`]), sequential numbering ([`numbering`]), registration in ЄРПН with its simulator
//! and the payer's data table ([`erpn`]), compensating liabilities ([`compensating`]), the tax
//! credit of an incoming tax invoice on the date of the first event ([`input_credit`]), supplies
//! that are not an object of VAT ([`not_object`]), the person who draws up the documents
//! ([`composer`]), the XML for ЄРПН ([`regforms`]), the registers of tax invoices ([`reports`]) and
//! the import of suppliers' tax invoices and adjustments from the XML of the DPS ([`import`]).

pub mod documents;
pub mod import;
pub mod print;
pub mod queries;
pub mod regforms;
pub mod registers;
pub mod reports;

use engine::ModuleBuilder;

/// Registers the documents (with their print forms), reports and DPS forms of the area.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    documents::register(m);
    reports::register(m);
    regforms::register(m);
}
