//! The module's pure rules without `ctx`, with unit tests beside them: the customs payments of a
//! row of an import declaration ([`customs`]), the price difference of a return to a supplier
//! ([`return_diff`]), the limit term of settlements for an export or an import of goods
//! ([`fx_term`]) and the aging of a contract's debt ([`aging`]). The minimum VAT base of a supply
//! (п. 188.1 ПКУ) is the core service `engine::vat::min_base`.

pub mod aging;
pub mod customs;
pub mod fx_term;
pub mod return_diff;
