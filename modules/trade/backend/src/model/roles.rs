//! The party roles of the module's documents (each with its glossary entry): the parties to a
//! replacement of a party of an obligation, besides the deal party of the header.

use engine::meta::PartyRole;

/// Новий контрагент: the other party to a replacement of a party of an obligation: the new debtor
/// or the new creditor, or the original debtor whose debt we take over (`trade.debt_transfer`,
/// `trade.claim_assignment`).
pub const NEW_PARTY: PartyRole = PartyRole::new(
    "NEW_PARTY",
    "Новий контрагент",
    "ЦКУ, ст. 512 (заміна кредитора), ст. 520 (заміна боржника)",
);

/// Правонаступник: the person the rights and duties of a reorganized counterparty pass to
/// (`trade.succession`).
pub const SUCCESSOR: PartyRole = PartyRole::new(
    "SUCCESSOR",
    "Правонаступник",
    "ЦКУ, ст. 104 ч. 1 (права та обов'язки переходять до правонаступників)",
);
