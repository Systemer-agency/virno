//! The module's calculators, one per file: the tax credit of an incoming tax invoice on the date of
//! the first event ([`vat.input_credit`]; for the schedule see
//! [`crate::invoices::queries::input_credit`]), the entry of the accountant's statement of line 15
//! ([`vat.line15`]) and the advance of the buyer's own supply on a return past 1095 days
//! ([`vat.buyer_supply`]).

pub mod vat_buyer_supply;
pub mod vat_input_credit;
pub mod vat_line15;

use engine::ModuleBuilder;

/// Registers the calculators in the order they run.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.calculator(vat_input_credit::InputCreditCalculator);
    m.calculator(vat_line15::Line15Calculator);
    m.calculator(vat_buyer_supply::BuyerSupplyCalculator);
}
