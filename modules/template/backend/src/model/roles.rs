//! The party roles of the module's documents. The deal party of every document is its
//! `counterparty` field, and the role is data, declared on the field with `party(role = …)`. The
//! core provides the shared roles (`PartyRole::BUYER`, `SUPPLIER`, …); a module declares the roles
//! specific to its own subject here. A module of `ledgerd` also adds each role to the program's
//! glossary with the same label and norm.

use engine::meta::PartyRole;

/// Поклажодавець: the owner who hands a thing to the custodian for safekeeping (ЦКУ ст. 936).
/// Off-balance safekeeping involves no settlements, so the role has no settlement side.
pub const BAILOR: PartyRole = PartyRole::new(
    "BAILOR",
    "Поклажодавець",
    "ЦКУ, ст. 936 (договір зберігання)",
);
