//! Reads shared by several areas of the module: the customs VAT of the customs declarations, the
//! regulatory rules in force on a date, and a return to the supplier past the term of an adjustment
//! as the buyer's own supply ([`buyer_supply`]).

pub mod buyer_supply;
pub mod customs;
pub mod rules;
