//! Money between own holders: «кошти в дорозі» (`CASH_DEPOSIT`, `BANK_WITHDRAWAL`,
//! `CASH_WITHDRAWAL`, `BANK_DEPOSIT` through 333 / 334), own transfers and the VAT account
//! top-up (`OWN_TRANSFER`, `VAT_ACCOUNT_TOPUP`: Дт 311/СЕА Кт 311/поточний), and
//! «Відшкодування за еквайрингом» (`ACQUIRING_SETTLEMENT`): the bank reimburses card sales kept
//! on 333 less its commission — Дт 311 Кт 333 (the amount credited) and Дт 92 Кт 333 (the
//! commission). 333 / 334 carry the cash-flow item.

use engine::acc;
use engine::cash::{Holder, HolderKind};
use engine::kinds::{CashFlowItem, ExpenseItem};
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::TypedRow;

use crate::documents::money_common::shared::MoneyShared;
use engine::typed::{Currencies, FieldSet};

use super::{BANK_FEES, GENERAL_EXPENSES, Input, Plan, cash_flow, expense_account, transit_subs};
use crate::documents::bank_receipt::model::{BankReceiptHeader, BankReceiptOp};
use crate::documents::common::seeded_ref;

/// Account for operations through «кошти в дорозі»: 333 in the national currency, 334 in a
/// foreign one (Інструкція № 291, рахунок 33).
fn transit_account(foreign: bool) -> &'static str {
    if foreign {
        engine::acc::CASH_IN_TRANSIT_FOREIGN.code()
    } else {
        engine::acc::CASH_IN_TRANSIT_UAH.code()
    }
}

/// Cash handed in to the bank or received from it, through «кошти в дорозі».
pub(super) fn transit(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total, foreign) = (i.ctx, i.doc, i.op, i.total, i.foreign);
    let cfi = cash_flow(ctx, doc, op.cash_flow())?;
    let transit = transit_account(foreign);
    plan.leg(
        transit,
        transit_subs(i.chart, transit, cfi),
        total,
        cfi,
        op.label(),
    );
    Ok(())
}

/// A transfer to another own bank account (the VAT account top-up included).
pub(super) fn own_account(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    let field = MoneyShared::F.target_bank_account;
    let target_id = doc.header.read_req(field)?.id();
    let target = Holder::load(
        ctx,
        HolderKind::Bank,
        &doc.org,
        engine::cash::HolderRef::new(target_id),
    )
    .map_err(|e| e.with_field_prefix(field.name()))?;
    let cfi = cash_flow(ctx, doc, op.cash_flow())?;
    let subs = vec![
        target.id.to_string(),
        // saturate: a blank cash-flow item stays blank in the entry
        cfi.map(|c| c.to_string()).unwrap_or_default(),
    ];
    plan.leg(&target.gl, subs, total, cfi, op.label());
    // ПКУ пп. 1 п. 292.1: money credited to another own account (the VAT account of the СЕА
    // included) is not income
    plan.regs.extend(target.cash_movement(
        1,
        total,
        engine::cash::MoneyNature::InternalTransfer,
    )?);
    Ok(())
}

/// Seeded expense item of the acquiring commission («Комісія за еквайринг» → 92).
pub const ACQUIRING_FEE_ITEM: &str = "acquiring_fee";

/// The fields of the «Відшкодування за еквайрингом» variant of a «Надходження на банківський
/// рахунок».
struct Acquiring {
    gross_amount: Option<Amount>,
    fee: Option<Amount>,
    period_from: Option<Date>,
    period_to: Option<Date>,
    expense_item: Option<Id>,
}

/// The variant of the acquiring reimbursement, read by the structure of the document.
fn acquiring_of(ctx: &dyn BoundedReads, doc: &Document) -> Result<Acquiring> {
    match BankReceiptHeader::read_in(&doc.header, &Currencies::of(ctx))?.operation {
        BankReceiptOp::AcquiringSettlement {
            gross_amount,
            fee,
            period_from,
            period_to,
            fee_expense_item,
            ..
        } => Ok(Acquiring {
            gross_amount,
            fee,
            period_from,
            period_to,
            expense_item: fee_expense_item.map(|r| r.id()),
        }),
        // Posted by their own groups (`super::build_plan`).
        other @ (BankReceiptOp::CustomerPayment { .. }
        | BankReceiptOp::SupplierRefund { .. }
        | BankReceiptOp::Loan { .. }
        | BankReceiptOp::CashDeposit
        | BankReceiptOp::AccountableReturn { .. }
        | BankReceiptOp::LoanCollection { .. }
        | BankReceiptOp::InterestReceived { .. }
        | BankReceiptOp::LeaseReceipt { .. }
        | BankReceiptOp::DepositReturn { .. }
        | BankReceiptOp::OtherIncome { .. }) => Err(Error::validation(format!(
            "Вид операції «{}» не є відшкодуванням за еквайрингом",
            other.kind().label()
        ))),
    }
}

/// The reimbursement of card sales less the bank commission.
pub(super) fn acquiring(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    // The card sales of the Z-reports wait on 333; the bank credits them less its commission (Дт
    // 311 Кт 333 — internal movement) and the commission is an administrative expense (Дт 92 Кт
    // 333, П(С)БО 16 п. 18).
    let a = acquiring_of(ctx, doc)?;
    // saturate: a blank bank commission means none
    let fee = a.fee.unwrap_or(Amount::ZERO);
    let cfi = cash_flow(ctx, doc, op.cash_flow())?;
    plan.leg(
        acc::CASH_IN_TRANSIT_UAH.code(),
        transit_subs(i.chart, acc::CASH_IN_TRANSIT_UAH.code(), cfi),
        total,
        cfi,
        &acquiring_text(&a),
    );
    if fee.is_positive() {
        let item = match a.expense_item {
            Some(id) => Some(id),
            None => match seeded_ref::<ExpenseItem>(ctx, ACQUIRING_FEE_ITEM)? {
                Some(r) => Some(r.id()),
                None => seeded_ref::<ExpenseItem>(ctx, BANK_FEES)?.map(|r| r.id()),
            },
        };
        let account = match item {
            Some(id) => expense_account(&ctx.catalog_item_of(ExpenseItem::CODE, &id)?)?,
            None => GENERAL_EXPENSES.into(),
        };
        let fee_cfi = seeded_ref::<CashFlowItem>(ctx, BANK_FEES)?.map(|r| r.id());
        plan.extra.push(
            GlEntry::between(
                engine::typed::Account::parse(&account, &ctx.chart()?)?,
                engine::acc::CASH_IN_TRANSIT_UAH.account(),
                fee,
            )
            .dr_subs(
                engine::analytics::resolve::slots_of(i.chart, &account, &[("expense_item", item)])
                    .map(Option::unwrap_or_default)
                    .to_vec(),
            )
            .cr_subs(transit_subs(
                i.chart,
                acc::CASH_IN_TRANSIT_UAH.code(),
                fee_cfi,
            ))
            .content("Комісія банку за еквайринг"),
        );
    }
    Ok(())
}

/// «Відшкодування за еквайрингом за 10.11.2026–11.11.2026 (операції 4 800,00, комісія 72,00)».
fn acquiring_text(a: &Acquiring) -> String {
    let period = match (a.period_from, a.period_to) {
        (Some(f), Some(t)) if f == t => format!(" за {}", kernel::format_date_ua(f)),
        (Some(f), Some(t)) => format!(
            " за {}–{}",
            kernel::format_date_ua(f),
            kernel::format_date_ua(t)
        ),
        (Some(f), None) | (None, Some(f)) => format!(" за {}", kernel::format_date_ua(f)),
        (None, None) => String::new(),
    };
    format!(
        "Відшкодування за еквайрингом{period} (операції {}, комісія {})",
        // saturate: a blank part of the text is left out
        kernel::format_amount_ua(a.gross_amount.unwrap_or(Amount::ZERO)),
        // saturate: a blank part of the text is left out
        kernel::format_amount_ua(a.fee.unwrap_or(Amount::ZERO))
    )
}
