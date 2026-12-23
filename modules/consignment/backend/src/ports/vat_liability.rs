//! The module's `engine::ports::VatLiabilityExplainer`: the VAT of the goods handed over to a
//! commission agent and not sold, returned or written off by the end of a day.
//!
//! **Basis.** A transfer on commission is a supply (пп. «е» пп. 14.1.191 ПКУ). Its tax invoice
//! charges the liabilities on the date of the transfer (п. 187.1 ПКУ), which is Дт 643 Кт 641 in
//! the model of the program, as for an advance (Інструкція № 291, субрах. 643). The revenue (Дт 70х
//! Кт 643) comes only with the agent's report (НП(С)БО 15 п. 8). Until the report, the debit of 643
//! [комісіонер; договір] is the VAT of the goods at the agent at the price of the transfer, that
//! is, of the transferred parts still at the agent ([`crate::queries::transfers`], FIFO of the
//! transfers).

use chrono::NaiveDate;
use engine::core_catalogs::ContractData;
use engine::kinds::Contract;
use engine::ports::{Explained643, VatLiabilityExplainer};
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};

use crate::documents::common::contract_kind;
use crate::model::AgentKind;
use crate::queries::transfers::layers_before;

/// The provider of the port.
pub struct GoodsAtAgents;

impl VatLiabilityExplainer for GoodsAtAgents {
    fn explained_643(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        on: NaiveDate,
    ) -> Result<Vec<Explained643>> {
        let layers = layers_before(ctx, org, on, Moment::end_of(on), None, None)?;
        let mut by_contract: std::collections::BTreeMap<Ref<Contract>, Amount> = Default::default();
        for ((contract, _), parts) in layers {
            let vat: Amount = parts.iter().map(|l| l.vat).sum();
            *by_contract.entry(contract).or_default() += vat;
        }
        let mut out = Vec::new();
        for (contract, vat) in by_contract {
            if vat.is_zero() {
                continue;
            }
            let Some(card) = ctx.catalog_item_opt(&contract.id())? else {
                continue;
            };
            let Some(counterparty) = card.data.read(ContractData::F.counterparty)? else {
                continue;
            };
            out.push(Explained643 {
                counterparty: counterparty.id(),
                contract: contract.id(),
                vat,
            });
        }
        Ok(out)
    }

    /// A contract with a commission agent: its 643 is «товари в комісіонера» by default
    /// (otherwise: a manual operation or a row of the opening balances on it).
    fn default_643_kind(
        &self,
        ctx: &dyn engine::BoundedReads,
        contract: &Id,
    ) -> Result<Option<engine::vat::Kind643>> {
        let Some(card) = ctx.catalog_item_opt(contract)? else {
            return Ok(None);
        };
        Ok(
            (AgentKind::of_contract_kind(&contract_kind(&card)?) == Some(AgentKind::Commission))
                .then_some(engine::vat::Kind643::Consignment),
        )
    }
}
