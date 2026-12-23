//! «Правонаступництво» (`trade.succession`, ЦКУ ст. 104, 106–109, ст. 512 ч. 1 п. 2) with its print
//! form «Бухгалтерська довідка про перенесення розрахунків до правонаступника»: when a counterparty
//! is reorganized, its rights and duties pass to the successors by the act of transfer or the
//! distribution balance (ст. 104 ч. 1, ст. 107 ч. 2, ст. 109 ч. 2), so its settlements with us
//! (debts and advances, of both sides, contract by contract) pass to the contracts of the successor
//! on the same accounts:
//!
//! | balance of the predecessor | entry |
//! |---|---|
//! | the buyer's debt | Дт 361 «правонаступник» Кт 361 «попередник» |
//! | the advance received | Дт 681 «попередник» Кт 681 «правонаступник» (+ the VAT of the advance on 643) |
//! | our debt to the supplier | Дт 631 «попередник» Кт 631 «правонаступник» |
//! | our advance to the supplier | Дт 371 «правонаступник» Кт 371 «попередник» (+ the tax credit of the advance on 644) |
//!
//! A reorganization is not an object of VAT (пп. 196.1.7 ПКУ), and the first event of the contract
//! passes with the balance (`Cap::PartyChange`): the successor's payment of the debt, our shipment
//! to it within the advance of the predecessor and the goods it delivers within our advance are no
//! first events, so there is no new tax invoice (п. 187.1, 198.2: «що сталася раніше»). The
//! document is dated the day the termination of the predecessor is recorded in ЄДР (ст. 104 ч. 5);
//! for a spin-off, the day the new person is registered **(unverified)**.

pub mod model;

pub mod print {
    pub mod succession_note;
}

use std::collections::BTreeMap;

use engine::caps::ChangeBasis;
use engine::document::Phase;
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::settlements::{Balance, Deal, Moved, SettlementRecord, SettlementsReadExt, Transfer};
use engine::typed::{Ref, TypedRow};

use super::codes::SUCCESSION;
use super::common::party_change::{advance_vat, hryvnia_resident, validation_messages};
use super::common::{Side, settlement_balance};
use crate::model::accounts::TradeAccounts;
pub use model::{
    Reorganization, Succession, SuccessionHeader, SuccessionRow, SuccessionTables, SuccessionTotals,
};

/// The fields of the header, of a row and the table.
const F: <SuccessionHeader as engine::typed::FieldSet>::Ids = SuccessionHeader::F;
const R: <SuccessionRow as engine::typed::FieldSet>::Ids = SuccessionRow::F;

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(SuccessionType)
        .legal_paths(engine::settlements::register::RULES)
        .typed::<Succession>();
}

pub struct SuccessionType;

/// The predecessor's settlements before the document, by contract and side, as the register amount
/// (a debt is positive, an advance negative). The counterparty is the first dimension of the
/// register, so this reads its key (bounded).
fn balances(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    predecessor: Id,
) -> Result<BTreeMap<(Id, Side), Amount>> {
    let s = SettlementRecord::F;
    let rows = ctx.key_balance(
        engine::settlements::REGISTER,
        &doc.org,
        MomentBound::Before(doc.moment()),
        &RegKey::of(predecessor),
        &[s.contract.name(), s.side.name()],
    )?;
    let mut out = BTreeMap::new();
    for r in rows {
        let (Some(contract), Some(side)) = (
            r.ref_id(s.contract)?,
            r.dim(s.side.name()).and_then(Side::parse),
        ) else {
            continue;
        };
        let amount = r.amount(s.amount.name())?;
        if !amount.is_zero() {
            out.insert((contract, side), amount);
        }
    }
    Ok(out)
}

/// The deal of a contract of a row: of the organization and of the counterparty, of a kind of
/// the side (`engine::settlements::load_deal` for a row).
fn row_deal(
    ctx: &dyn PostingReads,
    doc: &Document,
    side: Side,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    path: String,
    errors: &mut Vec<FieldError>,
) -> Result<Option<Deal>> {
    let item = ctx.catalog_item_of(
        <engine::kinds::Contract as engine::typed::Kind>::CODE,
        &contract.id(),
    )?;
    let c = engine::core_catalogs::ContractData::F;
    let before = errors.len();
    if item.org.is_some_and(|o| o != doc.org) {
        errors.push(FieldError::new(
            path.clone(),
            format!(
                "Договір «{}» укладено іншою організацією. Оберіть договір цієї організації.",
                item.name
            ),
        ));
    }
    if item.data.read(c.counterparty)?.map(|r| r.id()) != Some(counterparty.id()) {
        errors.push(FieldError::new(
            path.clone(),
            format!(
                "Договір «{}» укладено з іншим контрагентом. Оберіть договір контрагента «{}».",
                item.name,
                ctx.repr(&counterparty.to_string())?
            ),
        ));
    }
    let kinds = ctx.settlements().contract_kinds(side);
    if !item
        .data
        .read(c.kind)?
        .is_some_and(|k| kinds.contains(&k.as_str()))
    {
        errors.push(FieldError::new(
            path.clone(),
            format!(
                "Договір «{}» не підходить для розрахунків зі стороною «{}»",
                item.name,
                side.label()
            ),
        ));
    }
    if errors.len() > before {
        return Ok(None);
    }
    let deal = engine::settlements::deal::deal_of(ctx, counterparty.id(), &item)?;
    hryvnia_resident(&deal, &path, errors);
    Ok((errors.len() == before).then_some(deal))
}

/// The path of a column of a row of the table (`rows[2].amount`).
fn path(i: usize, field: &str) -> String {
    format!("{}[{i}].{field}", SuccessionTables::F.rows.name())
}

impl DocumentType for SuccessionType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            SUCCESSION,
            "Правонаступництво контрагента",
            "Правонаступництво контрагентів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&["settlements"])
        .capability(Cap::PartyChange(ChangeBasis::Succession))
        .number_prefix("ПРН-")
        .printable()
        .header_of::<SuccessionHeader>()
        .tables_of::<SuccessionTables>()
        .totals_of::<SuccessionTotals>()
    }

    /// Fills the rows from the predecessor's settlements while the table is empty (every contract
    /// with a balance, the whole balance), then every row's balance and the total.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let predecessor = doc.header.read(F.counterparty)?.map(|c| c.id());
        let found = match predecessor {
            Some(p) => balances(ctx, doc, p)?,
            None => BTreeMap::new(),
        };
        if doc.rows(SuccessionTables::F.rows.name()).is_empty() {
            for ((contract, side), amount) in &found {
                let mut row = Row::new();
                row.write(R.side, *side);
                row.write(R.contract, engine::typed::Ref::new(*contract));
                row.write(R.amount, amount.abs());
                doc.rows_mut(SuccessionTables::F.rows.name()).push(row);
            }
        }
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let drafts = doc.table_draft(SuccessionTables::F.rows).value;
        let mut total = Amount::ZERO;
        for (row, d) in doc
            .rows_mut(SuccessionTables::F.rows.name())
            .iter_mut()
            .zip(&drafts)
        {
            let balance = match (d.contract, d.side) {
                (Some(c), Some(side)) => {
                    // saturate: a contract without settlements on the date has no balance
                    found.get(&(c.id(), side)).copied().unwrap_or(Amount::ZERO)
                }
                _ => Amount::ZERO,
            };
            row.write(R.rest, balance);
            // saturate: a row without the amount adds nothing to the total
            total += d.amount.unwrap_or(Amount::ZERO);
        }
        doc.totals.write(SuccessionTotals::F.total, total);
        Ok(())
    }

    /// Checks the rows, their contracts and amounts on posting (1001, all errors together): reads
    /// the deals of the contracts ([`row_deal`]) as the posting does.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || out.shows_warnings() {
            return Ok(());
        }
        if let Err(e) = plan(ctx, doc) {
            out.errors(validation_messages(e)?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let moves = plan(ctx, doc)?;
        let acc = TradeAccounts::from_policy(&ctx.policy()?)?;
        let content = format!("Правонаступництво, {}", doc.number);
        let mut set = MovementSet::new();
        let mut errors = Vec::new();
        // The balance each key had before the document, less what the rows above took.
        let mut left: BTreeMap<(Id, Id, Side), Balance> = BTreeMap::new();
        for m in &moves {
            let key = (m.from.counterparty, m.from.contract, m.side);
            let balance = match left.get(&key) {
                Some(b) => *b,
                None => settlement_balance(
                    ctx,
                    engine::typed::Ref::new(m.from.counterparty),
                    engine::typed::Ref::new(m.from.contract),
                    m.side,
                )?,
            };
            let (moved, available, vat) = if balance.amount.is_positive() {
                (
                    Moved::Debt,
                    balance.debt(),
                    balance.debt_vat_share(m.amount),
                )
            } else {
                (
                    Moved::Advance,
                    balance.advance(),
                    balance.advance_vat_share(m.amount),
                )
            };
            if m.amount > available {
                errors.push(FieldError::new(
                    path(m.row, R.amount.name()),
                    format!(
                        "Сума {} більша за залишок розрахунків з попередником за договором на дату документа ({})",
                        engine::format::amount(m.amount),
                        engine::format::amount(available)
                    ),
                ));
                continue;
            }
            let rest = match moved {
                Moved::Debt => balance.amount - m.amount,
                Moved::Advance => balance.amount + m.amount,
            };
            left.insert(
                key,
                Balance::uah(rest).with_vat(
                    balance.vat
                        - match moved {
                            Moved::Debt => vat,
                            Moved::Advance => -vat,
                        },
                ),
            );
            let (entry, movements) = engine::settlements::transfer(
                &acc.settlements,
                &Transfer {
                    side: m.side,
                    moved,
                    from: &m.from,
                    to: &m.to,
                    amount: m.amount,
                    vat,
                },
                content.clone(),
            );
            set.entry(entry);
            for mv in movements {
                set.movement(mv);
            }
            if moved == Moved::Advance && vat.is_positive() {
                advance_vat(ctx, m.side, &m.from, &m.to, vat, &content, &mut set)?;
            }
        }
        Error::check(errors)?;
        Ok(set)
    }
}

/// One row to move: the deals of the predecessor and of the successor.
struct Move {
    row: usize,
    side: Side,
    from: Deal,
    to: Deal,
    amount: Amount,
}

/// The document's rows as moves, reporting all row errors together.
fn plan(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Move>> {
    let mut errors = Vec::new();
    let predecessor = doc.header.read(F.counterparty)?.map(|c| c.id());
    let successor = doc.header.read(F.successor)?.map(|c| c.id());
    if predecessor.is_some() && predecessor == successor {
        errors.push(
            F.successor
                .error("Правонаступник має бути іншою особою, ніж попередник"),
        );
    }
    let rows = doc.table_draft(SuccessionTables::F.rows).strict()?;
    if rows.is_empty() {
        errors.push(FieldError::new(
            SuccessionTables::F.rows.name(),
            "Немає розрахунків, що переходять: заповніть таблицю «Розрахунки»",
        ));
    }
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        // saturate: a blank amount is reported below as not above zero
        let amount = r.amount.unwrap_or(Amount::ZERO);
        if !amount.is_positive() {
            errors.push(FieldError::new(
                path(i, R.amount.name()),
                "Сума, що переходить, має бути більшою за нуль",
            ));
        }
        let to_party = r.successor.map(|s| s.id()).or(successor);
        if r.successor.is_some_and(|s| Some(s.id()) == predecessor) {
            errors.push(FieldError::new(
                path(i, R.successor.name()),
                "Правонаступник має бути іншою особою, ніж попередник",
            ));
        }
        let (Some(side), Some(contract), Some(succ_contract), Some(from_cp), Some(to_cp)) = (
            r.side,
            r.contract,
            r.successor_contract,
            predecessor,
            to_party,
        ) else {
            continue;
        };
        let from = row_deal(
            ctx,
            doc,
            side,
            Ref::new(from_cp),
            contract,
            path(i, R.contract.name()),
            &mut errors,
        )?;
        let to = row_deal(
            ctx,
            doc,
            side,
            Ref::new(to_cp),
            succ_contract,
            path(i, R.successor_contract.name()),
            &mut errors,
        )?;
        if let (Some(from), Some(to)) = (from, to) {
            out.push(Move {
                row: i,
                side,
                from,
                to,
                amount,
            });
        }
    }
    Error::check(errors)?;
    Ok(out)
}
