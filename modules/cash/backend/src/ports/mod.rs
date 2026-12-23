//! Core ports that the module provides and consumes. It provides the deadlines of advance reports
//! ([`accountable_deadlines`], for the reserve for doubtful debts on 372) and the payments of the
//! invoices for payment (`engine::ports::InvoicePayments`: [`crate::queries::invoice_payments`]).
//! It consumes the payee of a payment to a budget that another module settles itself
//! ([`budget_payee`], local taxes) and the split of a payment under a contract with financial terms
//! ([`debt_settlement`], the finance module). Both consumed ports are optional: without a provider
//! the module posts on its own.

pub mod accountable_deadlines;
pub mod budget_payee;
pub mod debt_settlement;

/// Provides the port of the module.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::AccountableDeadlines>(accountable_deadlines::DeadlinesPort);
    m.contribute::<dyn engine::ports::InvoicePayments>(
        crate::queries::invoice_payments::InvoicePaymentsPort,
    );
}
