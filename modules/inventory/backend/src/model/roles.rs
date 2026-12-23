//! Party roles in the module's documents. Their labels and norms come from the program's glossary.

use engine::meta::PartyRole;

/// Отримувач запасів: the party our goods are transferred to free of charge (a donee under ЦКУ
/// ст. 717, a charitable organization, a military unit, a state body or a community; п. 32-1
/// підрозд. 2 розд. XX ПКУ). It has no settlements and is an additional party of the document.
pub const DONEE: PartyRole = PartyRole::new(
    "DONEE",
    "Отримувач запасів",
    "ЦКУ, ст. 717 (договір дарування); ПКУ пп. 14.1.191 (дарування — постачання), п. 32-1 підрозд. 2 розд. XX (передача Силам оборони, державі, громаді)",
);

/// Дарувальник: the party that gives goods to the organization free of charge (a donor under ЦКУ
/// ст. 717, or a supplier that gives bonus goods). It has no settlements and is an additional party
/// of the document.
pub const DONOR: PartyRole = PartyRole::new(
    "STOCK_DONOR",
    "Дарувальник",
    "ЦКУ, ст. 717 (договір дарування); НП(С)БО 9, п. 12 (запаси, одержані безоплатно)",
);
