//! `engine.contract_kind_matches_side`: a contract used in settlements with a supplier (631, 632,
//! 371 and the supplier accounts of the policy) is a supplier-side contract: «З постачальником»,
//! «Інший» or a module's contract kind of that side. A contract used in settlements with a buyer
//! (361, 362, 681) is a customer-side one. A «З покупцем» contract on 631 (a card created from the
//! cell of a manual operation that took the default kind) is rejected by the supplier's documents
//! and makes the reports by contract kind wrong.
//!
//! The rule reads the register `settlements` (a mirror of the ledger, whose side is the side of the
//! account) and reports every pair (contract, side) with movements where the contract's kind does
//! not serve the side. It is a warning: the movements stay, and the accountant changes the kind on
//! the card or moves the settlements to a contract of the side.

use std::collections::BTreeSet;

use kernel::Id;
use serde::Serialize;

use crate::accounting::catalogs::ContractData;
use crate::accounting::settlements::{SettlementRecord, SettlementsReadExt, Side};
use crate::error::Result;
use crate::kinds::Contract;
use crate::platform::closing::Link;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::registers::MovementQuery;
use crate::typed::Kind;

/// The code of `engine.contract_kind_matches_side`.
pub const CONTRACT_KIND_MATCHES_SIDE: &str = "engine.contract_kind_matches_side";

/// `engine.contract_kind_matches_side`.
pub struct ContractKindMatchesSide;

impl Invariant for ContractKindMatchesSide {
    fn code(&self) -> &str {
        CONTRACT_KIND_MATCHES_SIDE
    }

    fn label(&self) -> &str {
        "Договір розрахунків з постачальником (631, 632, 371) — виду «З постачальником» чи «Інший», з покупцем (361, 362, 681) — «З покупцем» чи «Інший»"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291: рах. 36 «Розрахунки з покупцями та замовниками», 63 «Розрахунки з постачальниками та підрядниками», субрах. 371, 681"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Інструкція про застосування Плану рахунків (наказ Мінфіну від 30.11.1999 № 291)",
                "рах. 36, 63, субрах. 371, 681",
                2026,
                12,
                19,
            ))
            .area("settlements")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.24.0")
            .cost(Cost::PerOrgPeriod)
    }

    /// The contracts of `org` with settlements on a side their kind does not serve, once per check.
    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        _area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let f = SettlementRecord::F;
        let mut pairs: BTreeSet<(Id, Side)> = BTreeSet::new();
        for m in ctx
            .read
            .movements(&MovementQuery::new(SettlementRecord::CODE, *org))?
        {
            let (Some(contract), Some(side)) = (
                crate::stored_id(m.row.dim(f.contract.name()), "вимір «Договір» розрахунків")?,
                m.row.dim(f.side.name()).and_then(Side::parse),
            ) else {
                continue;
            };
            pairs.insert((contract, side));
        }
        let settlements = ctx.read.app().settlements();
        for (contract, side) in pairs {
            let Some(card) = ctx.read.catalog_item_opt(&contract)? else {
                continue;
            };
            let kind = card.data_draft::<ContractData>().strict()?.kind;
            let Some(kind) = kind.as_deref() else {
                continue;
            };
            if settlements.contract_kinds(side).contains(&kind) {
                continue;
            }
            let (whose, accounts, expected) = match side {
                Side::Supplier => (
                    "з постачальником",
                    "631, 632, 371",
                    "«З постачальником» чи «Інший»",
                ),
                Side::Customer => ("з покупцем", "361, 362, 681", "«З покупцем» чи «Інший»"),
            };
            out.push(
                Finding::new(format!(
                    "Договір «{}» має вид, що не веде розрахунків {whose}, а за ним є розрахунки на {accounts}",
                    card.name
                ))
                .org(*org)
                .field(format!("data.{}", ContractData::F.kind.name()))
                .key(super::links::value(&ContractSideKey { contract, side: side.code() }))
                .link(Link::Catalog {
                    catalog_type: <Contract as Kind>::CODE.to_string(),
                    id: contract,
                })
                .cause(format!("Розрахунки {whose} ведуть за договором виду {expected}: документи цієї сторони не приймають договір іншого виду, звіти за видом договору його не бачать"))
                .fix(format!("Відкрийте договір і оберіть вид {expected}; якщо договір справді з іншою стороною — перенесіть розрахунки ручною операцією на договір потрібного виду")),
            );
        }
        Ok(())
    }
}

/// The key of a finding: the contract and the side.
#[derive(Serialize)]
struct ContractSideKey {
    contract: Id,
    side: &'static str,
}
