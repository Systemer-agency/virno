//! Taxes (`TAX_PAYMENT`: Дт the settlement account of the tax, 64x / 65x; modules that keep
//! settlements with a budget add their movements as extensions of the payment) and bank fees
//! (`BANK_FEE`: Дт the account of the expense item, 92 by default).

use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::{Currencies, FieldSet, Kind, Ref};

use super::{BANK_FEES, Input, Plan, cash_flow, expense_account};
use crate::documents::bank_payment::model::{BankPaymentHeader, BankPaymentOp};
use crate::model::ops::tax_cash_flow;

/// A tax (`TAX_PAYMENT`) or a bank fee (`BANK_FEE`) of «Списання з банківського рахунку», the only
/// document with these operations. The document is read through its structure: the variant of its
/// operation holds the fields of that operation, so the type guarantees that a tax payment has its
/// tax, and a new operation of the enum does not compile until it is handled here.
pub(super) fn post(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let h = BankPaymentHeader::read_in(&i.doc.header, &Currencies::of(i.ctx))?;
    match h.operation {
        BankPaymentOp::TaxPayment { tax, .. } => tax_payment(i, plan, tax),
        BankPaymentOp::BankFee { expense_item } => bank_fee(i, plan, expense_item),
        // The other operations are posted by their own groups (`super::build_plan`).
        other @ (BankPaymentOp::SupplierPayment { .. }
        | BankPaymentOp::CustomerRefund { .. }
        | BankPaymentOp::SalaryPayment { .. }
        | BankPaymentOp::VatAccountTopup { .. }
        | BankPaymentOp::OwnTransfer { .. }
        | BankPaymentOp::AccountableIssue { .. }
        | BankPaymentOp::LoanRepayment { .. }
        | BankPaymentOp::CashWithdrawal
        | BankPaymentOp::LoanFee { .. }
        | BankPaymentOp::LoanIssue { .. }
        | BankPaymentOp::LeasePayment { .. }
        | BankPaymentOp::DepositPlacement { .. }
        | BankPaymentOp::DividendPayment { .. }
        | BankPaymentOp::OtherExpense { .. }) => Err(Error::validation(format!(
            "Вид операції «{}» не є сплатою податку чи банківською комісією",
            other.kind().label()
        ))),
    }
}

/// A tax or a contribution paid to the budget.
fn tax_payment(i: &Input<'_>, plan: &mut Plan, tax: Ref<Tax>) -> Result<()> {
    let (ctx, doc, total) = (i.ctx, i.doc, i.total);
    let tax_id = tax.id();
    let tax = ctx.catalog_item_of(Tax::CODE, &tax_id)?;
    // The settlement account from the card of the tax, read the same way by every module.
    let account = engine::core_catalogs::tax_account(&tax)?;
    let subs = engine::analytics::resolve::slots_of(i.chart, &account, &[("tax", Some(tax_id))])
        .map(Option::unwrap_or_default)
        .to_vec();
    // ЄСВ (65x) — line 3110, other taxes — 3115
    plan.leg(
        &account,
        subs,
        total,
        cash_flow(ctx, doc, tax_cash_flow(&account))?,
        &format!("Сплата: {}", tax.name),
    );
    Ok(())
}

/// A bank commission on the expense item of the document, «Банківські послуги» if blank.
fn bank_fee(i: &Input<'_>, plan: &mut Plan, expense_item: Option<Ref<ExpenseItem>>) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    let item_id = match expense_item {
        Some(r) => r.id(),
        None => {
            ctx.require_catalog_by_code(ExpenseItem::CODE, BANK_FEES)?
                .id
        }
    };
    let item = ctx.catalog_item_of(ExpenseItem::CODE, &item_id)?;
    let account = expense_account(&item)?;
    let subs =
        engine::analytics::resolve::slots_of(i.chart, &account, &[("expense_item", Some(item_id))])
            .map(Option::unwrap_or_default)
            .to_vec();
    plan.leg(
        &account,
        subs,
        total,
        cash_flow(ctx, doc, op.cash_flow())?,
        op.label(),
    );
    Ok(())
}
