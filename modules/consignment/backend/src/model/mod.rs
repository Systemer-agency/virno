//! The module's model: its code, the contract kinds that it adds to the open registry of the core,
//! the subconto «Договори» on 283 and 206 (a patch of the standard chart), the fields of the
//! contract card ([`contract`]), the two places our inventories are kept at ([`AgentKind`]), the
//! party roles of its documents ([`roles`]) and its predefined expense item ([`COMMISSION_FEE`]).

pub mod roles;

/// Re-exports the module's contract card fields (`crate::extensions::contract`) here as well.
pub use crate::extensions::contract;

use engine::EnumValue;
use engine::acc;
use engine::acc::ChartAccount;
use engine::accounts::ChartPatch;
use engine::core_catalogs::Predefined;
use engine::kinds::{Contract, Counterparty, ExpenseItem, Item};
use engine::prelude::*;
use engine::settlements::{ContractKindDecl, ContractKinds, Side};
use engine::typed::{FieldEnum, Kind};

/// Code of the module.
pub const MODULE: &str = "consignment";
/// The section of the menu (the core's «Склад»).
pub const SECTION: &str = "inventory";

/// `contract.kind` «З комісіонером»: the agent owes us the proceeds (361 / 681) and we owe it
/// the fee (631 / 371).
pub const COMMISSION_AGENT: &str = "COMMISSION_AGENT";
/// `contract.kind` «З переробником»: we owe the processor for its services (631 / 371).
pub const PROCESSOR: &str = "PROCESSOR";

/// The accounts of inventories held by an agent: 283 «Товари на комісії» and 206 «Матеріали,
/// передані в переробку» (Інструкція № 291, субрах. 283, 206). Both have the same analytics (item,
/// counterparty, and the subconto «Договори» that the module adds by its patch of the chart).
pub type AgentAccount = ChartAccount<(Option<Item>, Option<Counterparty>)>;

/// The inventory accounts at agents: 283, 206.
pub const AGENT_ACCOUNTS: &[&str] = &[
    AgentKind::Commission.account().code(),
    AgentKind::Processing.account().code(),
];

/// The module's contract kinds: «З комісіонером», «З переробником».
pub const CONTRACT_KINDS: &[&str] = &[
    AgentKind::Commission.contract_kind(),
    AgentKind::Processing.contract_kind(),
];

/// Expense item «Комісійна винагорода» (рах. 93: «комісійні продавцям, торговим агентам»,
/// Інструкція № 291), seeded by the module.
pub const COMMISSION_FEE: Predefined<ExpenseItem> = Predefined::new("commission_fee");

/// Where our inventories are: at a commission agent or at a processor (the dimension `kind` of
/// `consignment.stock_at_agents`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgentKind {
    #[value(code = "COMMISSION", label = "На комісії")]
    Commission,
    #[value(code = "PROCESSING", label = "У переробці")]
    Processing,
}

impl AgentKind {
    /// The account that keeps the inventories of the kind.
    pub const fn account(self) -> AgentAccount {
        match self {
            AgentKind::Commission => acc::GOODS_ON_COMMISSION,
            AgentKind::Processing => acc::MATERIALS_IN_PROCESSING,
        }
    }

    /// The contract kind for this agent kind.
    pub const fn contract_kind(self) -> &'static str {
        match self {
            AgentKind::Commission => COMMISSION_AGENT,
            AgentKind::Processing => PROCESSOR,
        }
    }

    /// Returns the agent kind for a contract kind (`None` if the contract is not one of the
    /// module's). A contract kind is a code of the core's open registry (any module adds its own),
    /// so every other code means «not of the module».
    pub fn of_contract_kind(kind: &str) -> Option<AgentKind> {
        match kind {
            COMMISSION_AGENT => Some(AgentKind::Commission),
            PROCESSOR => Some(AgentKind::Processing),
            _ => None,
        }
    }

    /// Returns the kind of inventories on a mirrored account: a processor for 206 and its
    /// sub-accounts, otherwise a commission agent.
    pub fn of_account(account: &str) -> AgentKind {
        if account.starts_with(acc::MATERIALS_IN_PROCESSING.code()) {
            AgentKind::Processing
        } else {
            AgentKind::Commission
        }
    }

    /// «З комісіонером» / «З переробником» in quotes: the contract kind that a message asks for.
    pub fn contract_kind_quoted(self) -> &'static str {
        match self {
            AgentKind::Commission => "«З комісіонером»",
            AgentKind::Processing => "«З переробником»",
        }
    }
}

/// The organizations that are offered the module's contract kinds: those the module applies to,
/// that is, with «Є комісія або давальницька сировина» on their card (the condition of the
/// manifest). A ФОП of the 1st group or a services company does not see «З комісіонером» and «З
/// переробником» on a contract card.
pub fn offered_to() -> Visibility {
    Visibility::flag(engine::ProfileFlag::HasConsignment)
}

/// Why the kinds are not offered (the reason of the save error).
const HIDDEN_HINT: &str = "у картці організації не позначено «Є комісія або давальницька сировина»";

/// Registers the kinds of contracts, the subconto «Договори» on 283 and 206 and
/// the fields of the contract card.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ContractKinds>(ContractKindDecl {
        value: EnumValue::new(COMMISSION_AGENT, "З комісіонером")
            .hint("Договір комісії: комісіонер продає товари організації від свого імені за плату (ЦКУ ст. 1011). Передані товари — на субрахунку 283 «Товари на комісії», виручка комісіонера — 361, його винагорода — 631")
            .visible(offered_to(), HIDDEN_HINT),
        sides: vec![Side::Customer, Side::Supplier],
    });
    m.contribute::<ContractKinds>(ContractKindDecl {
        value: EnumValue::new(PROCESSOR, "З переробником")
            .hint("Переробка давальницької сировини (підряд, ЦКУ ст. 837; пп. 14.1.41 ПКУ): сировина, передана переробнику, — на субрахунку 206 «Матеріали, передані в переробку», послуги переробника — 631")
            .visible(offered_to(), HIDDEN_HINT),
        sides: vec![Side::Supplier],
    });
    for kind in AgentKind::ALL {
        m.contribute::<engine::app::ChartPatches>(ChartPatch::add_subconto(
            kind.account().code(),
            <Contract as Kind>::CODE,
        ));
    }
    crate::extensions::register(m);
}
