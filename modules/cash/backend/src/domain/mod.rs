//! The module's pure rules, without `ctx`, with unit tests next to them: the daily cash settlement
//! limit of Положення НБУ № 148 ([`limits`]; its reads are in [`crate::queries::limits`]) and the
//! files of payment instructions for a client-bank ([`client_bank`]).

pub mod client_bank;
pub mod limits;
