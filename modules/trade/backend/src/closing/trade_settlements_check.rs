//! Closing step `trade.settlements_check`: diagnostics of the trade documents and settlements of a
//! month (no movements).
//!
//! * `trade.unposted_document` (warning): a trade document of the month is still a draft;
//! * `trade.mutual_debts_offset` (info): a counterparty owes us and we owe it at the same time
//!   (hryvnia contracts), so a debt offset is possible. This is the module's rule
//!   ([`crate::rules::mutual_debts`]), called through the registry;
//! * `trade.advance_and_debt` (info): on one side of a counterparty there is an advance under one
//!   contract and a debt under another;
//! * `trade.fx_settlement_term` (warning): the limit term for the settlements of an export or of an
//!   import advance has run out by the end of the month and the bank still sees it unpaid (Закон
//!   № 2473-VIII ст. 13 ч. 5, Постанова НБУ № 18 п. 14-2; [`fx_term_diagnostics`]);
//! * `trade.fx_overpayment_idle` (warning): a buyer's advance in a foreign currency has not moved
//!   since before the month. If the parties agreed to return it in money, «Вимога про повернення
//!   переплати» makes it a monetary item from its date ([`idle_overpayments`]).

use std::collections::BTreeMap;

use engine::format;
use engine::prelude::*;
use engine::{Gate, RuleScope};

use crate::documents::codes::{
    CUSTOMER_RETURN, DEBT_OFFSET, PURCHASE_RECEIPT, SALES_ADJUSTMENT, SALES_INVOICE,
    SUPPLIER_RETURN,
};
use crate::documents::common::{UAH, contract_currency};
use crate::reports::RECONCILIATION_ACT;
use crate::rules::TradeNotice;
use engine::notice::Notice;

/// Code of the step.
pub const CODE: &str = "trade.settlements_check";

/// See the module documentation.
pub struct SettlementsCheck;

/// Balances of one counterparty: per side, per contract.
#[derive(Default)]
struct CounterpartyBalances {
    customer: Vec<(Id, Amount, bool)>,
    supplier: Vec<(Id, Amount, bool)>,
}

impl ClosingStep for SettlementsCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Перевірка розрахунків з контрагентами"
    }

    fn order(&self) -> u32 {
        45
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let mut out = StepOutcome::default();
        let drafts = cx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(
                [
                    SALES_INVOICE,
                    CUSTOMER_RETURN,
                    SALES_ADJUSTMENT,
                    PURCHASE_RECEIPT,
                    SUPPLIER_RETURN,
                    DEBT_OFFSET,
                ]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            status: Some(DocStatus::Draft),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        for d in drafts {
            let title = cx
                .document_title(&d.id)?
                .unwrap_or_else(|| d.number.clone());
            out.diagnostics.push(Diagnostic::from(
                Notice::new(
                    TradeNotice::UnpostedDocument,
                    format!("«{title}» не проведено"),
                )
                .cause(
                    "Документ збережено як чернетку: його суми не потрапили в облік і розрахунки",
                )
                .link(Link::Document { id: d.id }),
            ));
        }

        let at = MomentBound::end_of_day(period.last_day());
        let rows = cx.balance(
            "settlements",
            org,
            at,
            &DimFilter::new(),
            &["counterparty", "contract", "side"],
        )?;
        let mut by_cp: BTreeMap<Id, CounterpartyBalances> = BTreeMap::new();
        // buyers' advances in a foreign currency for `trade.fx_overpayment_idle`, taken from the
        // same balances without reading the register again
        let mut overpaid = Vec::new();
        let f = engine::settlements::SettlementRecord::F;
        for r in rows {
            let (Some(cp), Some(contract)) = (r.ref_id(f.counterparty)?, r.ref_id(f.contract)?)
            else {
                continue;
            };
            let currency = match cx.catalog_item_opt(&contract)? {
                Some(c) => Some(contract_currency(&cx.read(), &c)?),
                None => None,
            };
            let uah = currency.as_deref() == Some(UAH);
            let entry = by_cp.entry(cp).or_default();
            let amount = r.amount(engine::settlements::SettlementRecord::F.amount.name())?;
            let item = (contract, amount, uah);
            if r.dim("side") == Some("SUPPLIER") {
                entry.supplier.push(item);
            } else {
                entry.customer.push(item);
                let cur = r.amount(engine::settlements::SettlementRecord::F.cur_amount.name())?;
                if let Some(currency) = currency.filter(|c| c != UAH)
                    && cur.is_negative()
                    && amount.is_negative()
                {
                    let currency = kernel::Currency::parse(&currency)
                        .map_err(|e| Error::validation(e.to_string()))?;
                    overpaid.push(Overpaid {
                        counterparty: cp,
                        contract,
                        cur: kernel::CurAmount::new(cur, currency),
                    });
                }
            }
        }
        let names = cx.names();
        let from = period.first_day();
        let to = period.last_day();
        for (cp, b) in &by_cp {
            let cp_name = names.get(&cp.to_string());
            let act = Link::Report {
                code: RECONCILIATION_ACT.to_string(),
                params: json!({"org": org, "from": from, "to": to, "counterparty": cp}),
            };
            for (side, rows) in [("покупцем", &b.customer), ("постачальником", &b.supplier)]
            {
                let advance = rows.iter().find(|(_, a, _)| a.is_negative());
                let debt = rows.iter().find(|(_, a, _)| a.is_positive());
                if let (Some((adv_contract, adv, _)), Some((debt_contract, owed, _))) =
                    (advance, debt)
                {
                    out.diagnostics.push(
                        Diagnostic::from(Notice::new(TradeNotice::AdvanceAndDebt, format!(
                                "{cp_name}: аванс {} за договором «{}» і борг {} за договором «{}»",
                                format::amount(-*adv),
                                names.get(&adv_contract.to_string()),
                                format::amount(*owed),
                                names.get(&debt_contract.to_string())
                            ),
                        )
                        .cause(format!(
                            "Розрахунки з {side} ведуться за договорами: аванс одного договору не зараховується в борг іншого"
                        ))
                        .link(act.clone())),
                    );
                }
            }
        }
        out.diagnostics
            .extend(fx_term_diagnostics(&cx.read(), org, period.last_day())?);
        out.diagnostics
            .extend(idle_overpayments(&cx.read(), org, period, overpaid)?);
        out.diagnostics.extend(cx.check_rules(
            org,
            period,
            &RuleScope::rules(&[crate::rules::mutual_debts::CODE]),
            Gate::Close,
        )?);
        out.skipped = out.diagnostics.is_empty();
        Ok(out)
    }
}

/// A warning for each operation under currency supervision whose limit term has run out by `at`
/// (the last day of the month), with the penalty estimated as of that day. The program does not
/// book the penalty (the tax authority decides it, ст. 13 ч. 8 Закону № 2473-VIII).
fn fx_term_diagnostics(ctx: &ReadCtx<'_>, org: &Id, at: Date) -> Result<Vec<Diagnostic>> {
    use crate::queries::fx_supervision::{self, FxKind, open_operations};
    let mut out = Vec::new();
    let names = ctx.names();
    for op in open_operations(ctx, *org, MomentBound::end_of_day(at), None)? {
        let pen = fx_supervision::penalty(ctx, &op, at)?;
        if pen.days == 0 {
            continue;
        }
        let what = match op.kind {
            FxKind::Export => format!(
                "Експорт за {}: не надійшло {} {}",
                op.title,
                format::amount(op.unpaid),
                op.currency.as_str()
            ),
            FxKind::ImportAdvance => format!(
                "Аванс за імпорт товарів ({}): не поставлено товару на {} {}",
                op.title,
                format::amount(op.unpaid),
                op.currency.as_str()
            ),
        };
        out.push(
            Diagnostic::from(Notice::new(TradeNotice::FxSettlementTerm, format!(
                    "{}, {what}: граничний строк розрахунків ({} днів, п. 14-2 Постанови НБУ № 18) сплив {}",
                    names.get(&op.counterparty.to_string()),
                    op.term_days,
                    format::date(op.deadline)
                ),
            )
            .cause(format!(
                "Пеня — за кожен день прострочення (ст. 13 ч. 5 Закону № 2473-VIII): на {} — {} дн., орієнтовно {}. Пеню нараховує податковий орган; програма її не проводить",
                format::date(at),
                pen.days,
                format::money(pen.amount)
            ))
            .link(Link::Report {
                code: crate::reports::FX_SETTLEMENT_TERMS.to_string(),
                params: serde_json::to_value(TermsLink { org: *org, date: at })?,
            })),
        );
    }
    Ok(out)
}

/// Parameters of a warning's link to the report of the limit terms.
#[derive(serde::Serialize)]
struct TermsLink {
    org: Id,
    date: Date,
}

/// A buyer's advance under a contract in a foreign currency at the end of the month (the register
/// `settlements`, the side of the customer, negative in the currency and in hryvnias).
struct Overpaid {
    counterparty: Id,
    contract: Id,
    /// The balance in the currency of the contract (negative).
    cur: kernel::CurAmount,
}

/// Warns about buyers' advances under contracts in a foreign currency (`overpaid`, from the
/// balances of the step) whose last movement in the currency was before the month: such an
/// overpayment has stayed unchanged for longer than the period. An advance is a non-monetary item
/// and is not revalued at the balance date (НП(С)БО 21 п. 7). If the parties have determined that
/// it is to be returned in money, it is a monetary item from the date of that document, which the
/// program learns of only from «Вимога про повернення переплати». A buyer's demand that was known
/// before the balance date but entered later is a reason to repost the month (НП(С)БО 6 п. 17; a
/// later demand does not change it).
fn idle_overpayments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    overpaid: Vec<Overpaid>,
) -> Result<Vec<Diagnostic>> {
    use engine::settlements::{REGISTER, SettlementRecord, Side, filter};
    let f = SettlementRecord::F;
    let at = MomentBound::end_of_day(period.last_day());
    let names = ctx.names();
    let mut out = Vec::new();
    for Overpaid {
        counterparty: cp,
        contract,
        cur,
    } in overpaid
    {
        // Finds the last movement of the contract in the currency (a revaluation of its hryvnias
        // moves no currency).
        let q = engine::registers::MovementQuery::new(REGISTER, *org)
            .filter(filter(cp, contract, Side::Customer))
            .through(at);
        let mut last: Option<Date> = None;
        for m in ctx.movements(&q)? {
            if !m.row.amount(f.cur_amount.name())?.is_zero() {
                last = last.max(Some(m.moment.date));
            }
        }
        let Some(last) = last.filter(|d| *d < period.first_day()) else {
            continue;
        };
        out.push(
            Diagnostic::from(Notice::new(TradeNotice::FxOverpaymentIdle, format!(
                    "{}: переплата {} {} за договором «{}» без руху з {}",
                    names.get(&cp.to_string()),
                    format::amount(-cur.amount()),
                    cur.currency().as_str(),
                    names.get(&contract.to_string()),
                    format::date(last)
                ),
            )
            .cause("Переплата покупця в іноземній валюті — аванс, немонетарна стаття: на дату балансу її не переоцінюють (НП(С)БО 21 п. 7). Якщо сторони визначили, що її повернуть грошима, від дати такого документа вона монетарна стаття: курсові різниці — на дату балансу й на дату повернення (п. 4, 7, 8)")
            .link(Link::Report {
                code: crate::reports::SETTLEMENTS.to_string(),
                params: serde_json::to_value(SettlementsLink {
                    org: *org,
                    date: period.last_day(),
                    side: Side::Customer.code(),
                })?,
            })),
        );
    }
    Ok(out)
}

/// The parameters of a warning's link to the report on settlements with buyers.
#[derive(serde::Serialize)]
struct SettlementsLink {
    org: Id,
    date: Date,
    side: &'static str,
}
