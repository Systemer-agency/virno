//! The transfers on commission of a contract that are still at the agent: the goods of every
//! transfer, in the order of the transfers (FIFO), minus what the earlier reports, returns and
//! write-offs of the contract took. A sale at a price other than the price of the transfer changes
//! the compensation of that supply (п. 192.1 ПКУ); a return is valued at the price of the transfer
//! by default. The VAT of the parts still at the agents is the debit of 643 that the module
//! explains (`ports::vat_liability`).

use std::collections::{BTreeMap, VecDeque};

use engine::kinds::{Contract, Counterparty, Item};
use engine::prelude::*;
use engine::typed::{AnyDocRef, FieldId, Kind, Ref, TableId, TypedRow};

use crate::documents::agent_stock_writeoff::{AgentStockWriteoffHeader, AgentStockWriteoffTables};
use crate::documents::codes::{
    AgentStockWriteoff, ConsignmentReport, ConsignmentReturn, ConsignmentTransfer,
};
use crate::documents::common::{A, G, prices};
use crate::documents::consignment_report::{ConsignmentReportHeader, ConsignmentReportTables};
use crate::documents::consignment_return::{ConsignmentReturnHeader, ConsignmentReturnTables};
use crate::documents::consignment_transfer::{
    ConsignmentTransferHeader, ConsignmentTransferTables,
};

/// A part of a transfer still at the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// The transfer.
    pub transfer: Ref<ConsignmentTransfer>,
    pub qty: Qty,
    /// The amount with VAT of the part at the price of the transfer.
    pub gross: Amount,
    /// The part's VAT (from the first event of the transfer).
    pub vat: Amount,
}

/// A part of a sale (or a return) taken from one transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    pub transfer: Ref<ConsignmentTransfer>,
    pub qty: Qty,
    /// Its amount with VAT at the price of the transfer.
    pub gross: Amount,
}

/// The module's documents that move goods at a commission agent: a transfer adds a layer, the
/// others take from the layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CommissionDoc {
    Transfer,
    Report,
    Return,
    Writeoff,
}

impl CommissionDoc {
    const ALL: [CommissionDoc; 4] = [
        CommissionDoc::Transfer,
        CommissionDoc::Report,
        CommissionDoc::Return,
        CommissionDoc::Writeoff,
    ];

    fn code(self) -> &'static str {
        match self {
            CommissionDoc::Transfer => ConsignmentTransfer::CODE,
            CommissionDoc::Report => ConsignmentReport::CODE,
            CommissionDoc::Return => ConsignmentReturn::CODE,
            CommissionDoc::Writeoff => AgentStockWriteoff::CODE,
        }
    }

    fn of(code: &str) -> Option<CommissionDoc> {
        CommissionDoc::ALL.into_iter().find(|d| d.code() == code)
    }

    /// The header's agent field (every type of the module has it as a party field).
    fn counterparty(self) -> FieldId<Ref<Counterparty>> {
        match self {
            CommissionDoc::Transfer => ConsignmentTransferHeader::F.counterparty.any(),
            CommissionDoc::Report => ConsignmentReportHeader::F.counterparty.any(),
            CommissionDoc::Return => ConsignmentReturnHeader::F.counterparty.any(),
            CommissionDoc::Writeoff => AgentStockWriteoffHeader::F.counterparty.any(),
        }
    }

    /// The header's contract field.
    fn contract(self) -> FieldId<Ref<Contract>> {
        match self {
            CommissionDoc::Transfer => ConsignmentTransferHeader::F.contract.any(),
            CommissionDoc::Report => ConsignmentReportHeader::F.contract.any(),
            CommissionDoc::Return => ConsignmentReturnHeader::F.contract.any(),
            CommissionDoc::Writeoff => AgentStockWriteoffHeader::F.contract.any(),
        }
    }

    /// The name of the goods table (its rows begin with the goods block `G`).
    fn goods(self) -> &'static str {
        fn name<R>(t: TableId<R, impl Sized>) -> &'static str {
            t.name()
        }
        match self {
            CommissionDoc::Transfer => name(ConsignmentTransferTables::F.goods),
            CommissionDoc::Report => name(ConsignmentReportTables::F.goods),
            CommissionDoc::Return => name(ConsignmentReturnTables::F.goods),
            CommissionDoc::Writeoff => name(AgentStockWriteoffTables::F.goods),
        }
    }
}

/// The parts of the transfers still at the agents by `(contract, item)`, oldest first.
pub type Layers = BTreeMap<(Ref<Contract>, Ref<Item>), VecDeque<Layer>>;

/// Returns the parts of the transfers of `contract` still at the agent for `item` just before
/// `doc`, from the module's posted documents of the contract up to its moment, `doc` itself
/// excluded. The documents of the agent (the counterparty of `doc`, which owns the contract) are
/// read through the index of the parties; the return form prices its rows by these parts.
pub fn open_layers(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    contract: Ref<Contract>,
    item: Ref<Item>,
) -> Result<VecDeque<Layer>> {
    let at = engine::stock::stock_moment(doc);
    let Some(kind) = CommissionDoc::of(&doc.doc_type) else {
        return Err(Error::internal(format!(
            "частини передач на комісію читає документ модуля, а не «{}»",
            doc.doc_type
        )));
    };
    let Some(agent) = doc.header.read(kind.counterparty())? else {
        return Ok(VecDeque::new());
    };
    let types = CommissionDoc::ALL.map(|d| d.code());
    let docs =
        ctx.posted_documents_of_party(&doc.org, &types, agent.into(), None, Some(doc.date))?;
    let mut all = fold_layers(ctx, docs, at, Some(AnyDocRef(doc.id)), Some(contract))?;
    // saturate: a key without movements has a zero balance
    Ok(all.remove(&(contract, item)).unwrap_or_default())
}

/// Returns the parts of the transfers still at the agents just before `at`, by `(contract, item)`,
/// from the module's posted documents through `to`, leaving `exclude` out. Covers only one contract
/// when `contract` is given.
pub fn layers_before(
    ctx: &dyn PostingReads,
    org: &Id,
    to: Date,
    at: Moment,
    exclude: Option<AnyDocRef>,
    contract: Option<Ref<Contract>>,
) -> Result<Layers> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(CommissionDoc::ALL.map(|d| d.code().to_string()).to_vec()),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    fold_layers(ctx, docs, at, exclude, contract)
}

/// Folds the module's posted documents `docs` (in the order of the books) into the layers before
/// `at`, leaving `exclude` out; only one contract when `contract` is given.
fn fold_layers(
    ctx: &dyn engine::BoundedReads,
    docs: Vec<Document>,
    at: Moment,
    exclude: Option<AnyDocRef>,
    contract: Option<Ref<Contract>>,
) -> Result<Layers> {
    let mut out = Layers::new();
    for d in docs {
        if exclude == Some(AnyDocRef(d.id)) || d.moment() >= at {
            continue;
        }
        let Some(kind) = CommissionDoc::of(&d.doc_type) else {
            continue;
        };
        let Some(c) = d.header.read(kind.contract())? else {
            continue;
        };
        if contract.is_some_and(|x| x != c) {
            continue;
        }
        let prices = prices(ctx, &d.org, d.date, Some(c))?;
        let rates = engine::vat::VatRates::on(ctx, d.date)?;
        // A transfer's VAT is computed on the total amount of its rows at each rate.
        let mut lines = Vec::new();
        for row in d.rows(kind.goods()) {
            lines.push((
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                row.read(A.amount)?.unwrap_or_default(),
                row.read(A.vat_rate)?,
            ));
        }
        let vats = prices.vats_of(&rates, &lines);
        for (row, (vat, gross)) in d.rows(kind.goods()).iter().zip(vats) {
            let Some(item) = row.read(G.item)? else {
                continue;
            };
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let qty = row.read(G.qty)?.unwrap_or_default();
            match kind {
                CommissionDoc::Transfer => {
                    out.entry((c, item)).or_default().push_back(Layer {
                        transfer: Ref::new(d.id),
                        qty,
                        gross,
                        vat,
                    });
                }
                CommissionDoc::Report | CommissionDoc::Return | CommissionDoc::Writeoff => {
                    if let Some(layers) = out.get_mut(&(c, item)) {
                        take(layers, qty);
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Takes `qty` from the oldest layers and returns the parts taken (less than `qty` if the layers
/// run out).
pub fn take(layers: &mut VecDeque<Layer>, qty: Qty) -> Vec<Taken> {
    let mut rest = qty;
    let mut out = Vec::new();
    while rest.is_positive() {
        let Some(front) = layers.front_mut() else {
            break;
        };
        let q = rest.min_of(front.qty);
        let gross = q.share_of(front.qty, front.gross);
        let vat = q.share_of(front.qty, front.vat);
        out.push(Taken {
            transfer: front.transfer,
            qty: q,
            gross,
        });
        front.qty -= q;
        front.gross -= gross;
        front.vat -= vat;
        rest -= q;
        if front.qty.is_zero() {
            layers.pop_front();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }
    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_sale_takes_the_oldest_transfers_at_their_prices() {
        let (t1, t2) = (Ref::new(Id::new()), Ref::new(Id::new()));
        // 10 × 1 200,00 = 12 000,00; 5 × 1 300,00 = 6 500,00
        let mut layers: VecDeque<Layer> = [
            Layer {
                transfer: t1,
                qty: q("10"),
                gross: a("12000"),
                vat: a("2000"),
            },
            Layer {
                transfer: t2,
                qty: q("5"),
                gross: a("6500"),
                vat: a("1083.33"),
            },
        ]
        .into();
        // 12: 10 of t1 (12 000,00) + 2 of t2 (6 500 × 2 / 5 = 2 600,00)
        let taken = take(&mut layers, q("12"));
        assert_eq!(
            taken,
            vec![
                Taken {
                    transfer: t1,
                    qty: q("10"),
                    gross: a("12000")
                },
                Taken {
                    transfer: t2,
                    qty: q("2"),
                    gross: a("2600")
                }
            ]
        );
        assert_eq!(layers.len(), 1);
        assert_eq!((layers[0].qty, layers[0].gross), (q("3"), a("3900")));
        // VAT 1 083,33 × 3 / 5 = 649,998 → 650,00 left (433,33 taken)
        assert_eq!(layers[0].vat, a("650"));
        // More than is left: only what there is.
        assert_eq!(take(&mut layers, q("5")).len(), 1);
        assert!(layers.is_empty());
    }
}
