//! The contract settlements that an entry side moves, whatever document books it: one answer to «is
//! this money paid under a contract of supply» for the money documents (the settlement operations,
//! and «Інше надходження» / «Інше списання» with a corresponding account) and for the rule
//! `engine.contract_payments_have_vat_events`.
//!
//! A side counts as contract settlements ([`ContractSide`]) when its account keeps the counterparty
//! and the contract, and:
//!
//! * the register `settlements` keeps the account (361, 362, 681 for the customer; 631, 632, 371
//!   for the supplier; or the accounts the policy names instead): every contract counts, on the
//!   side of the account (Інструкція № 291, рах. 36, 63, субрах. 371, 681);
//! * or no register keeps it (377 «Розрахунки з іншими дебіторами», 685 «Розрахунки з іншими
//!   кредиторами» …) and the contract is a sale (the customer: the sale of a non-current asset on
//!   377) or a purchase (the supplier). A «Інший» contract on such an account is a loan, financial
//!   help or a claim, not a supply (the hint of the kind; Інструкція № 291 субрах. 377, 685), so
//!   its money is not a payment for goods. An account that another register keeps (a loan of
//!   `mod-finance`, a local tax) never counts.

use crate::kinds::{Contract, Counterparty};
use crate::typed::Kind;
use kernel::Id;

use super::{REGISTER, Side};
use crate::error::Result;
use crate::register_side::RegisterAccounts;
use crate::typed::TypedRow;

/// The contract kinds whose settlements outside the register `settlements` are settlements of a
/// supply, each with its side.
pub const SUPPLY_CONTRACTS: [(&str, Side); 2] =
    [("SALE", Side::Customer), ("PURCHASE", Side::Supplier)];

/// The contract settlements that an entry side moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContractSide {
    pub side: Side,
    pub counterparty: Id,
    pub contract: Id,
    /// Whether the register `settlements` keeps the account (its movement is the register movement
    /// of the side); `false` for an account outside it (377 with a sale).
    pub in_register: bool,
}

/// Returns the contract settlements that a side on `account` with the subconto `subs` moves (see
/// the module documentation); `None` if these are not settlements of a supply.
pub fn contract_side(
    ctx: &dyn crate::posting::BoundedReads,
    accounts: &RegisterAccounts,
    account: &str,
    subs: &[Option<String>; 3],
) -> Result<Option<ContractSide>> {
    let Some(acc) = accounts.chart.get(account) else {
        return Ok(None);
    };
    let id = |kind: &str, what: &str| {
        let text = acc
            .subconto_index(kind)
            .and_then(|i| subs.get(i).cloned().flatten());
        crate::stored_id(text.as_deref(), what)
    };
    let (Some(counterparty), Some(contract)) = (
        id(Counterparty::CODE, "аналітика «Контрагент» проводки")?,
        id(Contract::CODE, "аналітика «Договір» проводки")?,
    ) else {
        return Ok(None);
    };
    let side = match accounts.side_mirror(ctx, account, subs)? {
        Some(ms) if ms.register() == REGISTER => {
            return Ok(ms
                .when(super::SettlementRecord::F.side.name())
                .and_then(Side::parse)
                .map(|side| ContractSide {
                    side,
                    counterparty,
                    contract,
                    in_register: true,
                }));
        }
        // A loan, a local tax: the register of another module.
        Some(_) => return Ok(None),
        None => {
            let kind = ctx
                .catalog_item_opt(&contract)?
                .filter(|c| c.catalog_type == Contract::CODE)
                .map(|c| {
                    c.data
                        .read_or_default(crate::core_catalogs::ContractData::F.kind)
                })
                .transpose()?;
            SUPPLY_CONTRACTS
                .iter()
                .find(|(k, _)| kind.as_deref() == Some(*k))
                .map(|(_, side)| *side)
        }
    };
    Ok(side.map(|side| ContractSide {
        side,
        counterparty,
        contract,
        in_register: false,
    }))
}

/// Whether money paid or received on the `side` of a contract is a payment (the customer pays us,
/// we pay the supplier) rather than a refund of one: money in from a customer, money out to a
/// supplier.
pub fn is_payment(side: Side, money_in: bool) -> bool {
    match side {
        Side::Customer => money_in,
        Side::Supplier => !money_in,
    }
}
