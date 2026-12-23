//! «Розрахунки з контрагентами» (the `settlements` service): the single implementation of
//! settlements with customers and suppliers that every module uses.
//!
//! | file | what |
//! |---|---|
//! | [`register`] | the register `settlements` (per counterparty, contract and [`Side`]), its «register = ledger» rule `engine.settlements_match_ledger` and the register side of an entry the accountant types in (manual operation, opening balances) |
//! | [`accounts`] | the debt and advance accounts of a side by the party, domestic 361 / 631 and foreign 362 / 632 (a nonresident, whatever the currency of the contract: [`foreign_accounts`]); the core policy section `settlement_accounts` ([`SettlementAccounts`]) |
//! | [`main_contract`] | «Основний договір»: the mark on the card and the contract that a blank contract field of a document gets on saving (created when there is none) |
//! | [`kinds`] | the contract kinds of a side: an open registry (`m.contribute::<ContractKinds>(…)`, `ctx.settlements().contract_kinds(side)`) |
//! | [`deal`] | the counterparty and contract of a document, checked against each other ([`load_deal`]) |
//! | [`service`] | the movement together with its entry ([`SettlementMove`]), accrual of a debt ([`accrue_valued`]), the advance offset ([`offset_advance_valued`]), the split of a payment ([`split_valued`]), netting within a contract ([`net`]; against a future supply, [`net_into_advance`]), the part of a return over the debt |
//! | [`payments`] | the contract settlements an entry side moves ([`contract_side`]): one answer to «is this money paid under a contract of supply» for the money documents and the rule for their VAT events |
//! | [`queries`] | the balance of a contract before a document ([`balance`]), the ledger position of a contract ([`Position`]), the contracts of a counterparty |
//! | [`fx`] | the arithmetic of the exchange difference on a settled foreign-currency debt, for payments, refunds and returns (the calculator `fx_settlement`, `crate::accounting::fx::debt`, books it) |
//! | [`aging`] | the debt by how long it has been unpaid (FIFO over the latest increases) |
//! | [`balance`] | the balances per contract at the end of a day (`settlements.balance.list`) |
//! | [`invariants`] | the rules of the books: the VAT of settlements = the VAT events (`engine.settlements_vat_matches_events`), the money paid under a contract = its `PAYMENT` events (`engine.contract_payments_have_vat_events`), the sign of the advance accounts by contract (`engine.advance_accounts_sign`), the debt / advance split = the register (`engine.settlements_debt_advance_split`) |
//! | [`split`] | the calculator `settlement_split` «Уточнення розрахунків»: the debt/advance split of every document follows the register when documents are unposted, changed or back-dated |
//!
//! Law: Інструкція до Плану рахунків (наказ Мінфіну № 291) — рах. 36 «Розрахунки з покупцями та
//! замовниками», 63 «Розрахунки з постачальниками та підрядниками», субрах. 371 «Розрахунки за
//! виданими авансами», 681 «Розрахунки за авансами одержаними»: аналітичний облік — за кожним
//! покупцем (постачальником) і договором; Закон № 996-XIV ст. 9 ч. 3 абз. 2 — дані аналітичного
//! обліку тотожні синтетичному.

pub mod accounts;
pub mod aging;
pub mod allocation;
pub mod balance;
pub mod deal;
pub mod fx;
pub mod invariants;
pub mod invoice;
pub mod kinds;
pub mod main_contract;
pub mod payments;
pub mod queries;
pub mod register;
pub mod service;
pub mod split;

use crate::acc;
pub use accounts::{
    POLICY_KEY, SettlementAccounts, SideAccounts, foreign_accounts, is_nonresident,
};
pub use deal::{DEAL_CONTRACT_FIELD, Deal, load_deal, load_document_deal};
pub use invoice::{DealKey, KeyedBalances, invoice_key};
pub use kinds::{
    CUSTOMER_SIDE, ContractKind, ContractKindDecl, ContractKinds, PURCHASE_CONTRACTS,
    SALE_CONTRACTS, SUPPLIER_SIDE, SettlementsReadExt, SettlementsView,
};
pub use payments::{ContractSide, contract_side};
pub use queries::{
    EntrySide, Position, PositionPart, balance, balance_at, contracts_of, filter, key, with_ledger,
};
pub use register::SettlementRecord;
pub use register::{
    CUSTOMER_ACCOUNTS, REGISTER, SUPPLIER_ACCOUNTS, default_contract, fill_contract,
    fill_only_contract, settlements_match_ledger,
};
pub use service::{
    Balance, FIRST_EVENT_VAT, FirstEventVat, INTO_ADVANCE, KEEP_ON_DEBT, LedgerParts, Moved,
    SettlementMove, SplitValued, Transfer, accrue_valued, advance_offset_in, debt_change,
    excess_over_debt, first_event_vat, keeps_on_debt, net, net_into_advance, nets_into_advance,
    nettable, offset_advance_valued, return_excess_in, settling_movement_valued, split_valued,
    total_in_uah_at, transfer, with_cur,
};
pub use split::SettlementSplit;

/// The side of settlements (dimension `side` of the register `settlements`): the counterparty
/// is our customer (it owes us, 36x, advances received 681) or our supplier (we owe it, 63x,
/// advances issued 371).
#[derive(crate::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Side {
    #[value(code = "CUSTOMER", label = "Покупець")]
    Customer,
    #[value(code = "SUPPLIER", label = "Постачальник")]
    Supplier,
}

impl Side {
    /// The other side.
    pub fn opposite(self) -> Side {
        match self {
            Side::Customer => Side::Supplier,
            Side::Supplier => Side::Customer,
        }
    }

    /// The default account for settlement debts in the chart of Наказ 291: 361 / 362 (domestic /
    /// foreign customers), 631 / 632 (suppliers). `foreign` comes from [`foreign_accounts`] (the
    /// counterparty, not the currency of the contract). The policy may name others
    /// ([`SettlementAccounts`]).
    pub fn debt_account(self, foreign: bool) -> &'static str {
        match (self, foreign) {
            (Side::Customer, false) => acc::DOMESTIC_CUSTOMERS.code(),
            (Side::Customer, true) => acc::FOREIGN_CUSTOMERS.code(),
            (Side::Supplier, false) => acc::SUPPLIERS.code(),
            (Side::Supplier, true) => acc::FOREIGN_SUPPLIERS.code(),
        }
    }

    /// Default advance account: 681 (advances received from customers), 371 (advances issued
    /// to suppliers).
    pub fn advance_account(self) -> &'static str {
        match self {
            Side::Customer => acc::ADVANCES_RECEIVED.code(),
            Side::Supplier => acc::ADVANCES_ISSUED.code(),
        }
    }
}

/// Registers the service: the built-in contract kinds and the calculator `settlement_split`.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.calculator(SettlementSplit);
    // A blank contract of a document gets the «Основний договір» of the counterparty.
    main_contract::register(app);
    // Every type that moves the settlements «на підставі» declares whether its base sets the deal
    // it settles (`Cap::Basis`).
    app.contribute::<crate::platform::app::BuildChecks>(invoice::basis_deal_check);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides() {
        for &s in Side::ALL {
            assert_eq!(Side::parse(s.code()), Some(s));
            assert_eq!(s.opposite().opposite(), s);
        }
        assert_eq!(Side::parse("x"), None);
        assert_eq!(Side::Customer.debt_account(false), "361");
        assert_eq!(Side::Customer.debt_account(true), "362");
        assert_eq!(Side::Supplier.debt_account(false), "631");
        assert_eq!(Side::Supplier.debt_account(true), "632");
        assert_eq!(Side::Customer.advance_account(), "681");
        assert_eq!(Side::Supplier.advance_account(), "371");
    }
}
