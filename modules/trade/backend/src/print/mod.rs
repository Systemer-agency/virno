//! Print forms of the trade module. A form lives in the folder of its document or report; this folder
//! holds what several forms share (`common.rs`) and the order of the menu. Templates live in
//! `modules/trade/backend/templates/`.
//!
//! | Form | Targets | Default |
//! |---|---|---|
//! | `trade.sales_waybill` — Видаткова накладна | `trade.sales_invoice` | yes, unless the sale has services only |
//! | `trade.invoice` — Рахунок на оплату | `trade.customer_invoice`, `trade.sales_invoice` | for `trade.customer_invoice` |
//! | `trade.services_act` — Акт надання послуг (виконаних робіт) | `trade.sales_invoice` | for a sale of services only |
//! | `trade.goods_receipt` — Прибуткова накладна | `trade.purchase_receipt` | yes |
//! | `trade.purchase_adjustment_note` — Довідка про коригування вартості надходження | `trade.purchase_adjustment` | yes |
//! | `trade.additional_costs_allocation` — Довідка-розрахунок розподілу додаткових витрат на придбання | `trade.additional_costs` | yes |
//! | `trade.return_waybill` — Накладна на повернення | `trade.customer_return`, `trade.supplier_return` | yes |
//! | `trade.adjustment_act` — Акт коригування вартості поставки | `trade.sales_adjustment` | yes |
//! | `trade.offset_act` — Акт взаємозаліку | `trade.debt_offset` | yes |
//! | `trade.offset_notice` — Заява про зарахування зустрічних однорідних вимог | `trade.debt_offset` | no |
//! | `trade.refund_demand` — Вимога про повернення переплати | `trade.refund_demand` | yes |
//! | `trade.debt_transfer_act` — Акт переведення боргу | `trade.debt_transfer` | yes |
//! | `trade.claim_assignment_act` — Акт приймання-передачі права вимоги | `trade.claim_assignment` | yes |
//! | `trade.succession_note` — Бухгалтерська довідка про перенесення розрахунків до правонаступника | `trade.succession` | yes |
//! | `trade.reconciliation_act` — Акт звірки взаєморозрахунків | report `trade.reconciliation_act` | yes |
//! | `trade.customs_summary` — Довідка до митної декларації | `trade.customs_declaration` | yes |
//! | `trade.transport_note_1tn` — Товарно-транспортна накладна (форма № 1-ТН) | `trade.transport_note` | yes |
//!
//! Registration order is the menu order: the waybill stays the default form of a sale because
//! it is registered before the invoice.

pub(crate) mod common;
pub(crate) mod party_change;

use engine::ModuleBuilder;

use crate::documents::{
    additional_costs, claim_assignment, customer_invoice, customer_return, customs_declaration,
    debt_offset, debt_transfer, purchase_adjustment, purchase_receipt, refund_demand,
    sales_adjustment, sales_invoice, succession, transport_note,
};
use crate::reports::reconciliation_act;

/// Registers the print forms of the module in menu order. Each form lives in the folder of its
/// document (`documents/<code>/print/`) or report (`reports/<code>/print/`); one list keeps the
/// order of the menu across them (the waybill before the invoice).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.print_form(sales_invoice::print::sales_waybill::SalesWaybill);
    m.print_form(customer_invoice::print::invoice::Invoice);
    m.print_form(sales_invoice::print::services_act::ServicesAct);
    m.print_form(purchase_receipt::print::goods_receipt::GoodsReceipt);
    m.print_form(purchase_adjustment::print::adjustment_note::PurchaseAdjustmentNote);
    m.print_form(additional_costs::print::allocation_note::AllocationNote);
    m.print_form(customer_return::print::return_waybill::ReturnWaybill);
    m.print_form(sales_adjustment::print::adjustment_act::AdjustmentAct);
    m.print_form(debt_offset::print::offset_act::OffsetAct);
    m.print_form(debt_offset::print::offset_notice::OffsetNotice);
    m.print_form(refund_demand::print::refund_demand::RefundDemandForm);
    m.print_form(debt_transfer::print::debt_transfer_act::DebtTransferAct);
    m.print_form(claim_assignment::print::claim_assignment_act::ClaimAssignmentAct);
    m.print_form(succession::print::succession_note::SuccessionNote);
    m.print_form(reconciliation_act::print::reconciliation_act::ReconciliationActForm);
    m.print_form(customs_declaration::print::customs_summary::CustomsSummary);
    m.print_form(transport_note::print::transport_note_1tn::TransportNote1Tn);
}
