//! The party roles in the module's documents: the deal party of every document is its
//! `counterparty` field, and the role is data. The labels and norms come from the glossary of the
//! program.

use engine::meta::{PartyRole, PartySide};

/// Комісіонер: the party that sells our goods in its own name on our behalf for a fee (ЦКУ
/// ст. 1011); it owes us the proceeds and we owe it the fee, so the role has no single side of
/// the settlements.
pub const COMMISSION_AGENT: PartyRole = PartyRole::new(
    "COMMISSION_AGENT",
    "Комісіонер",
    "ЦКУ, ст. 1011 (договір комісії)",
);

/// Переробник: the contractor that makes products of our materials (давальницька сировина) and
/// is paid for its services (ЦКУ ст. 837, 840; пп. 14.1.41 ПКУ).
pub const PROCESSOR: PartyRole = PartyRole::new(
    "PROCESSOR",
    "Переробник",
    "ЦКУ, ст. 837 (договір підряду), ст. 840 (робота з матеріалу замовника); пп. 14.1.41 ПКУ (давальницька сировина)",
)
.on(PartySide::Supplier);

/// Комісіонер (переробник): the party that holds our inventories when they are written off, a
/// commission agent or a processor depending on the kind of the contract. The brackets read «or»: a
/// processor is a contractor under a contract of work (ЦКУ ст. 837 ч. 2), not a commission agent.
/// It is liable for their loss or shortage: a commission agent by ЦКУ ст. 1021 ч. 1, a processor by
/// ст. 840 ч. 1 (the wrong use of the customer's material, its unused rest not returned) and
/// ст. 841 (loss or damage), except when the material is accidentally destroyed before the term of
/// handing over the work, which is the risk of the customer (ст. 842).
pub const AGENT_OR_PROCESSOR: PartyRole = PartyRole::new(
    "AGENT_OR_PROCESSOR",
    "Комісіонер (переробник)",
    "ЦКУ, ст. 1021 ч. 1 (комісіонер відповідає за втрату, нестачу або пошкодження майна комітента); ст. 840 ч. 1, ст. 841 (переробник — підрядник: неправильне використання матеріалу замовника, втрата чи пошкодження майна); ст. 842 (ризик випадкового знищення матеріалу до строку здачі роботи — на замовникові)",
);
