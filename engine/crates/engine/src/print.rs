//! `engine::print`: the platform's registry of print forms and the accounting core's party details.

pub use crate::accounting::print_party::{
    Party, PartyCode, PartyKind, PartyPerson, VatPayer, bank_by_mfo, iban_mfo, org_tax_status,
};
pub use crate::platform::print::*;
