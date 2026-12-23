//! Operations of an export or an import of goods under the currency supervision of their limit term
//! (Закон № 2473-VIII ст. 13; Постанова НБУ № 18 п. 14-2, 14-3, 14-6) that are not settled for the
//! bank on a date: the read model of the report `trade.fx_settlement_terms`, of the warning of a
//! debt offset with a nonresident and of the closing step `trade.settlements_check`.
//!
//! **What is under the term.** The settlements (`settlements`) of a contract with a nonresident:
//! * on the customer side, a sale that is an export of goods (`exportSale`, the customs declaration
//!   ЕК-10): the term runs from the date of the declaration (ст. 13 ч. 2);
//! * on the supplier side, an advance paid by money under a contract marked «Імпорт: аванс під
//!   граничним строком» (`crate::extensions::contract`), for an import of goods or of services
//!   alike (Інструкція НБУ № 7 розд. II п. 6 пп. 2, розд. III п. 9 пп. 3, 4): the term runs from
//!   the payment (ст. 13 ч. 3) until the delivery.
//!
//! An operation smaller in hryvnias than the norm `trade.fx_settlement_min_amount` on its date is
//! not under the term (п. 14-3 пп. 1); a date without a version of `trade.fx_settlement_term_days`
//! has no term. **The term** of an operation is that of the version on its date. A good in a row of
//! the list `trade.fx_settlement_special_terms` (Постанова НБУ № 67 п. 1-2 – 1-5, by the УКТ ЗЕД
//! code on the item card; for an advance, the code on the contract card) has that row's term; a
//! sale of goods with different terms takes the shortest.
//!
//! **What delivers an import.** A delivery by the supplier (the settlements grow) settles the
//! advances, the oldest first. A receipt with a posted customs declaration
//! (`trade.customs_declaration`) delivers at the moment of the latest of its declarations, earlier
//! or later than the receipt: the bank ends the supervision by the ІМ-40 declaration of the
//! register (п. 9 пп. 3). A receipt without one, and an act of services, deliver at their own
//! moment.
//!
//! **A minor remainder.** After a payment, a delivery or an offset that ends the supervision, an
//! operation whose unsettled remainder in hryvnias, at the rate of the day of that event, is less
//! than `trade.fx_settlement_min_amount` of that day is settled for the bank (Інструкція № 7
//! розд. III п. 9 пп. 1); a remainder equal to it stays, provisionally.
//!
//! **What settles it for the bank.** The movements of the contract are taken in their order, in the
//! contract currency (the revaluations change only the hryvnias and are skipped), the oldest debt
//! paid first. A decrease of the debt by an offset of mutual claims (`Cap::DebtOffset`) on a date
//! when the switch `trade.fx_offset_keeps_supervision` is in force settles the debt in the books
//! but not for the bank (п. 14-6): the operation stays unpaid, with that part as «погашено
//! заліком».

use std::collections::{BTreeMap, HashMap};

use engine::core_catalogs::ItemData;
use engine::prelude::*;
use engine::settlements::{SettlementRecord, Side};
use engine::typed::{AnyDocRef, RegisterRecord, TypedRow};
use kernel::{CurAmount, Currency, Exact, Moment, Rounding};

use crate::documents::codes::{CUSTOMS_DECLARATION, SALES_INVOICE};
use crate::documents::common::GOODS;
use crate::documents::model::SaleGoodsRow;
use crate::documents::sales_invoice::SalesInvoiceHeader;
use crate::domain::fx_term;
use crate::extensions::contract::ContractStats;
use crate::model::norms::{
    FX_MIN_AMOUNT, FX_OFFSET_KEEPS_SUPERVISION, FX_PENALTY_RATE, FX_SPECIAL_TERMS, FX_TERM_COUNT,
    FX_TERM_DAYS, FxDirection,
};

/// The kind of the operation: an export of goods (the proceeds are due within the term from the
/// customs declaration) or an advance for an import of goods or of services (the delivery is due
/// within the term from the payment). The labels are those of the «Операція» column and of the
/// report's filter.
#[derive(engine::typed::FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxKind {
    #[value(code = "EXPORT", label = "Експорт товарів")]
    Export,
    #[value(code = "IMPORT_ADVANCE", label = "Аванс за імпорт")]
    ImportAdvance,
}

/// An operation under the term that is not settled for the bank on the requested date.
#[derive(Debug, Clone, PartialEq)]
pub struct FxOperation {
    /// The document of the operation: the sale of the export, the payment of the advance.
    pub document: Id,
    pub kind: FxKind,
    pub counterparty: Id,
    pub contract: Id,
    /// The currency of the contract (`UAH` for a hryvnia contract).
    pub currency: Currency,
    /// The day the term runs from: the date of the customs declaration, of the payment.
    pub start: Date,
    /// «МД № … від …» for an export, the number of the payment for an advance.
    pub title: String,
    /// What is unpaid for the bank, in the contract currency.
    pub unpaid: Amount,
    /// The part of it settled in the books by offsets (п. 14-6).
    pub offset: Amount,
    /// The term in days, from the version on the date of the operation.
    pub term_days: u32,
    /// The last day of the term.
    pub deadline: Date,
}

/// An operation's penalty estimate on a date (ст. 13 ч. 5): the days overdue, the rate on the
/// violation day (`None` for a hryvnia contract or a rate not loaded) and the amount.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Penalty {
    pub days: i64,
    pub rate: Option<Rate>,
    pub amount: Amount,
}

/// Estimates the penalty of `op` on `at`.
pub fn penalty(ctx: &dyn PostingReads, op: &FxOperation, at: Date) -> Result<Penalty> {
    let days = fx_term::days_overdue(op.deadline, at);
    if days == 0 {
        return Ok(Penalty {
            days,
            rate: None,
            amount: Amount::ZERO,
        });
    }
    let violation = fx_term::violation_day(op.deadline);
    let (rate, uah) = if op.currency.is_uah() {
        (None, op.unpaid)
    } else {
        match engine::fx::fx_rate_on(ctx, op.currency, violation)? {
            Some(r) => (
                Some(r.rate()),
                kernel::FxRate::convert(r, CurAmount::new(op.unpaid, op.currency))
                    .map_err(|e| Error::internal(e.to_string()))?,
            ),
            None => (None, Amount::ZERO),
        }
    };
    let amount = match FX_PENALTY_RATE.on(ctx, violation)? {
        Some(p) => fx_term::penalty(uah, p, days),
        None => Amount::ZERO,
    };
    Ok(Penalty { days, rate, amount })
}

/// One open debt in the queue of a contract: the controlled operation it is (an index into the
/// operations), or a debt with no term, and its open amount in the currency.
struct Open {
    op: Option<usize>,
    open: Amount,
}

/// An operation being built.
struct Building {
    op: FxOperation,
    open: Amount,
    offset: Amount,
}

/// The operations under the term that are not settled for the bank at `at`; `exclude` is a document
/// whose own movements are left out (a debt offset judging the debts before it).
pub fn open_operations(
    ctx: &dyn PostingReads,
    org: Id,
    at: MomentBound,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<FxOperation>> {
    // Reads all movements, not only those through `at`: a receipt after `at` whose customs
    // declaration is before it has delivered for the bank (Інструкція № 7 п. 9 пп. 3).
    let mut query = MovementQuery::new(SettlementRecord::CODE, org);
    if let Some(doc) = exclude {
        query = query.exclude_recorder(doc.id());
    }
    let declared = declarations(ctx, org)?;
    let mut by_contract: BTreeMap<(Id, Id, bool), Vec<Move>> = BTreeMap::new();
    // A record's amount in the contract currency is read with the currency of the contract card.
    let currencies = engine::typed::Currencies::of(ctx);
    for m in ctx.movements(&query)? {
        let r = SettlementRecord::from_movement_in(&m, &currencies)?;
        let (Some(cp), Some(contract)) = (r.counterparty, r.contract) else {
            continue;
        };
        let customer = r.side == Side::Customer;
        // A delivery by the supplier through a receipt with a customs declaration counts at the
        // moment of the declaration.
        let delivery = !customer && signed(&m, &r).is_positive();
        let moment = match declared.get(&m.recorder_id) {
            Some(d) if delivery => *d,
            Some(_) | None => m.moment,
        };
        if !at.includes(moment) {
            continue;
        }
        by_contract
            .entry((cp.id(), contract.id(), customer))
            .or_default()
            .push(Move { moment, m, r });
    }
    let mut out = Vec::new();
    for ((cp, contract, customer), mut moves) in by_contract {
        if !engine::settlements::accounts::is_nonresident(ctx, &cp)? {
            continue;
        }
        let card = ctx.catalog_item(&contract)?;
        let currency = Currency::parse(&engine::fx::currency_of(ctx, &card)?)
            .map_err(|e| Error::internal(e.to_string()))?;
        if !customer && card.data.read(ContractStats::F.import_goods)? != Some(true) {
            continue;
        }
        let import_code = card.data.read(ContractStats::F.import_uktzed)?;
        moves.sort_by_key(|mv| (mv.moment, mv.m.id));
        let deal = Deal {
            counterparty: cp,
            contract,
            currency,
            import_code,
        };
        out.extend(contract_operations(ctx, &deal, customer, &moves)?);
    }
    out.sort_by_key(|o| (o.start, o.document));
    Ok(out)
}

/// A settlement movement with the moment at which it counts for the bank.
struct Move {
    moment: Moment,
    m: StoredMovement,
    r: SettlementRecord,
}

/// The contract of the operations: its counterparty, its currency and the УКТ ЗЕД code of the goods
/// it imports (from the contract card).
struct Deal {
    counterparty: Id,
    contract: Id,
    currency: Currency,
    import_code: Option<String>,
}

/// The amount of a movement in the contract currency, signed (+ the debt grows).
fn signed(m: &StoredMovement, r: &SettlementRecord) -> Amount {
    if m.sign < 0 {
        -r.cur_amount.amount()
    } else {
        r.cur_amount.amount()
    }
}

/// The organization's receipts with a posted customs declaration, each with the moment of its
/// latest declaration.
fn declarations(ctx: &dyn PostingReads, org: Id) -> Result<HashMap<Id, Moment>> {
    // Loads the tables too, because the receipt is a field of the declaration's rows.
    let docs = ctx.all_documents(&DocFilter {
        org: Some(org),
        types: Some(vec![CUSTOMS_DECLARATION.into()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ..Default::default()
    })?;
    let mut out: HashMap<Id, Moment> = HashMap::new();
    for d in docs {
        let Some(receipt) = crate::documents::customs_declaration::receipt_id(&d)? else {
            continue;
        };
        let at = Moment::new(d.date, d.seq);
        out.entry(receipt)
            .and_modify(|m| *m = (*m).max(at))
            .or_insert(at);
    }
    Ok(out)
}

/// Whether the remainder `open`, in the operation's currency, is less than the minor amount on
/// `date` (the day of the last event, at that day's rate), so the bank ends the supervision
/// (Інструкція № 7 розд. III п. 9 пп. 1). Provisionally, an equal remainder is not less. Without a
/// version of the norm or without a rate it is not known to be minor.
fn minor_rest(
    ctx: &dyn engine::BoundedReads,
    currency: Currency,
    open: Amount,
    date: Date,
) -> Result<bool> {
    let Some(min) = FX_MIN_AMOUNT.on(ctx, date)? else {
        return Ok(false);
    };
    let uah = if currency.is_uah() {
        open
    } else {
        let Some(rate) = engine::fx::fx_rate_on(ctx, currency, date)? else {
            return Ok(false);
        };
        kernel::FxRate::convert(rate, CurAmount::new(open, currency))
            .map_err(|e| Error::internal(e.to_string()))?
    };
    Ok(uah < min)
}

/// Ends the supervision of those operations in `touched` whose remainder became minor on `date`.
fn end_minor(
    ctx: &dyn engine::BoundedReads,
    ops: &mut [Building],
    touched: &[usize],
    currency: Currency,
    date: Date,
) -> Result<()> {
    for &i in touched {
        if let Some(b) = ops.get_mut(i)
            && b.open.is_positive()
            && minor_rest(ctx, currency, b.open, date)?
        {
            b.open = Amount::ZERO;
        }
    }
    Ok(())
}

/// The operations of one contract and side, from its movements in order.
fn contract_operations(
    ctx: &dyn engine::BoundedReads,
    deal: &Deal,
    customer: bool,
    moves: &[Move],
) -> Result<Vec<FxOperation>> {
    let mut ops: Vec<Building> = Vec::new();
    let mut queue: Vec<Open> = Vec::new();
    // What the other side owes after the queue is covered: an advance received (customer) or the
    // advances paid (supplier; they are the operations themselves).
    let mut surplus = Amount::ZERO;
    for Move { moment, m, r } in moves {
        let cur = signed(m, r);
        if cur.is_zero() {
            // A revaluation or an exchange difference: hryvnias only.
            continue;
        }
        let doc_type = ctx.document_type_of(&m.recorder_id)?;
        let has = |cap: Cap| {
            doc_type
                .as_deref()
                .is_some_and(|t| ctx.app().document_has(t, cap))
        };
        if customer {
            if cur.is_positive() {
                // A new debt of the customer: first covered by an advance received.
                let covered = cur.min(surplus);
                surplus -= covered;
                let left = cur - covered;
                let op = export_operation(ctx, m, r, deal)?;
                let idx = op.map(|op| {
                    ops.push(Building {
                        op,
                        open: left,
                        offset: Amount::ZERO,
                    });
                    ops.len() - 1
                });
                if left.is_positive() {
                    queue.push(Open {
                        op: idx,
                        open: left,
                    });
                }
            } else {
                let keeps = has(Cap::DebtOffset)
                    && FX_OFFSET_KEEPS_SUPERVISION.in_force(ctx, m.moment.date)?;
                let (rest, touched) = cover(&mut queue, &mut ops, -cur, keeps);
                surplus += rest;
                if !keeps {
                    end_minor(ctx, &mut ops, &touched, deal.currency, moment.date)?;
                }
            }
        } else if cur.is_positive() {
            // A delivery: first settles the advances paid (the oldest first).
            let mut left = cur;
            let mut touched = Vec::new();
            for (i, b) in ops.iter_mut().enumerate() {
                if !left.is_positive() {
                    break;
                }
                let take = left.min(b.open);
                if take.is_positive() {
                    b.open -= take;
                    left -= take;
                    touched.push(i);
                }
            }
            end_minor(ctx, &mut ops, &touched, deal.currency, moment.date)?;
            if left.is_positive() {
                queue.push(Open {
                    op: None,
                    open: left,
                });
            }
        } else {
            // A payment: first pays the deliveries, the rest is an advance.
            let (rest, _) = cover(&mut queue, &mut ops, -cur, false);
            let money = has(Cap::MoneyPayment(engine::cash::HolderKind::Bank))
                || has(Cap::MoneyPayment(engine::cash::HolderKind::Cash));
            if rest.is_positive()
                && money
                && let Some(op) = advance_operation(ctx, m, r, rest, deal)?
            {
                ops.push(Building {
                    op,
                    open: rest,
                    offset: Amount::ZERO,
                });
            }
        }
    }
    Ok(ops
        .into_iter()
        .filter(|b| b.open.is_positive())
        .map(|b| FxOperation {
            unpaid: b.open,
            offset: b.offset.min(b.open),
            ..b.op
        })
        .collect())
}

/// Covers the queue with a decrease of `amount`, the oldest debt first; returns what is left and
/// the controlled operations it settled. An offset that keeps the supervision (`keeps`) settles a
/// controlled operation only in the books: its open amount stays, and the part is its «погашено
/// заліком».
fn cover(
    queue: &mut Vec<Open>,
    ops: &mut [Building],
    amount: Amount,
    keeps: bool,
) -> (Amount, Vec<usize>) {
    let mut left = amount;
    let mut touched = Vec::new();
    for q in queue.iter_mut() {
        if !left.is_positive() {
            break;
        }
        let take = left.min(q.open);
        q.open -= take;
        left -= take;
        if let Some(i) = q.op
            && let Some(b) = ops.get_mut(i)
        {
            if keeps {
                b.offset += take;
            } else {
                b.open -= take;
            }
            touched.push(i);
        }
    }
    queue.retain(|q| q.open.is_positive());
    (left, touched)
}

/// The term of an operation dated `start`, worth `uah`, with goods of the УКТ ЗЕД codes `codes`
/// (`None` for an unknown code). `None` if it is not under the term (no version of the term, or
/// smaller than the norm on the date). A good in a row of the special terms on the date has that
/// row's term; the operation takes the shortest of its goods' terms.
fn term_of(
    ctx: &dyn engine::BoundedReads,
    start: Date,
    uah: Amount,
    direction: FxDirection,
    codes: &[Option<String>],
) -> Result<Option<(u32, Date)>> {
    let Some(days) = FX_TERM_DAYS.on(ctx, start)? else {
        return Ok(None);
    };
    if let Some(min) = FX_MIN_AMOUNT.on(ctx, start)?
        && uah < min
    {
        return Ok(None);
    }
    // The counting under Закон № 2473-VIII. Before 07.02.2019 it is «не діє»: another law
    // (№ 185/94-ВР) applied, and its terms are not controlled (`FX_TERMS_BEFORE_2019`).
    let Some(count) = FX_TERM_COUNT.on(ctx, start)? else {
        return Ok(None);
    };
    let general = u32::try_from(days.get())
        .map_err(|_| Error::internal(format!("строк ЗЕД {} днів поза межами", days.get())))?;
    let special = match FX_SPECIAL_TERMS.version(ctx, start)? {
        Some((rows, _)) => rows
            .into_iter()
            .filter(|r| r.direction == direction)
            .collect(),
        None => Vec::new(),
    };
    let terms = codes.iter().map(|code| {
        code.as_deref().and_then(|c| {
            fx_term::special_days(special.iter().map(|r| (r.code.as_str(), r.days)), c)
        })
    });
    let days = fx_term::operation_days(terms, general);
    let cal = engine::calendar::NormCalendar::load(ctx)?;
    Ok(fx_term::deadline(&cal, start, days, count).map(|d| (days, d)))
}

/// A debt of the customer made by a sale that is an export of goods with a customs declaration.
fn export_operation(
    ctx: &dyn engine::BoundedReads,
    m: &StoredMovement,
    r: &SettlementRecord,
    deal: &Deal,
) -> Result<Option<FxOperation>> {
    let Some(doc) = ctx.document_opt(&m.recorder_id)? else {
        return Ok(None);
    };
    let h = SalesInvoiceHeader::F;
    if doc.doc_type != SALES_INVOICE
        || doc.header.read(h.export_sale)? != Some(true)
        || doc.rows(GOODS).is_empty()
    {
        return Ok(None);
    }
    // A blank declaration date means the date of the document (as the field hint says).
    let start = match doc.header.read(h.customs_declaration_date)? {
        Some(d) => d,
        None => doc.date,
    };
    let mut codes = Vec::new();
    for row in doc.rows(GOODS) {
        let code = match row.read(SaleGoodsRow::F.item)? {
            Some(item) => ctx
                .catalog_item_opt(&item.id())?
                .map(|card| card.data.read(ItemData::F.uktzed))
                .transpose()?
                .flatten(),
            None => None,
        };
        codes.push(code);
    }
    let Some((term_days, deadline)) = term_of(ctx, start, r.amount, FxDirection::Export, &codes)?
    else {
        return Ok(None);
    };
    let title = match doc.header.read(h.customs_declaration_number)? {
        Some(n) if !n.trim().is_empty() => {
            format!("МД № {} від {}", n.trim(), engine::format::date(start))
        }
        Some(_) | None => format!("МД від {}", engine::format::date(start)),
    };
    Ok(Some(FxOperation {
        document: doc.id,
        kind: FxKind::Export,
        counterparty: deal.counterparty,
        contract: deal.contract,
        currency: deal.currency,
        start,
        title,
        unpaid: Amount::ZERO,
        offset: Amount::ZERO,
        term_days,
        deadline,
    }))
}

/// An advance paid for an import of goods: the part `rest` of a money payment above the debt of
/// the contract.
fn advance_operation(
    ctx: &dyn engine::BoundedReads,
    m: &StoredMovement,
    r: &SettlementRecord,
    rest: Amount,
    deal: &Deal,
) -> Result<Option<FxOperation>> {
    let start = m.moment.date;
    // The advance's hryvnias are the share of the payment above the debt.
    let cur = r.cur_amount.amount();
    let uah = if rest == cur || cur.is_zero() {
        r.amount
    } else {
        (Exact::from(r.amount) * Exact::new(rest.decimal() / cur.decimal())).round(Rounding::Kopeck)
    };
    let codes = [deal.import_code.clone()];
    let Some((term_days, deadline)) = term_of(ctx, start, uah, FxDirection::Import, &codes)? else {
        return Ok(None);
    };
    let title = match ctx.document_opt(&m.recorder_id)? {
        Some(d) => format!("платіж № {} від {}", d.number, engine::format::date(d.date)),
        None => format!("платіж від {}", engine::format::date(start)),
    };
    Ok(Some(FxOperation {
        document: m.recorder_id,
        kind: FxKind::ImportAdvance,
        counterparty: deal.counterparty,
        contract: deal.contract,
        currency: deal.currency,
        start,
        title,
        unpaid: Amount::ZERO,
        offset: Amount::ZERO,
        term_days,
        deadline,
    }))
}
