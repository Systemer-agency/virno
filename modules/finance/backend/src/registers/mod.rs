//! The module's registers, one file per register: its code, its definition and the movements
//! written to it.
//!
//! * [`finance.debt`] (balance): the principal (`principal`, `principal_overdue`) and the accrued
//!   interest (`interest`) of every contract, in hryvnias and in the contract currency;
//! * [`finance.accrual`] (balance): the interest accrued per interest period.
//!
//! The register reads shared by several places are in [`crate::queries`] (`balances`, `timeline`,
//! `accrual`).

pub mod finance_accrual;
pub mod finance_debt;

pub use finance_accrual::{ACCRUAL, AccrualRecord, accrual_movement};
pub use finance_debt::{DEBT, DebtPart, DebtRecord, DebtSide, debt_movement};

use engine::ModuleBuilder;

/// Registers the accumulation registers.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let bank = engine::cash::HolderKind::Bank;
    // Declares the ledger mirrors of the loans received and issued; `finance.accrual` is the
    // interest of the calculation periods, not a balance of 684.
    m.register(finance_debt::def())
        .mirror(finance_debt::mirror())
        .mirror(finance_debt::lender_mirror())
        // A loan is received and repaid by bank account (50, 60, 684) with documents of another
        // module, so they are named by their capabilities.
        .legal_path_of(
            finance_debt::AMOUNT_RULE.code,
            engine::caps::Cap::MoneyReceipt(bank),
        )
        .legal_path_of(
            finance_debt::AMOUNT_RULE.code,
            engine::caps::Cap::MoneyPayment(bank),
        );
    m.register(finance_accrual::def());
    // Adds the contract key to the lender's accounts (377 already has the subconto).
    for account in finance_debt::LENDER_CONTRACT_ACCOUNTS {
        m.contribute::<engine::app::ChartPatches>(engine::accounts::ChartPatch::add_subconto(
            account,
            <engine::kinds::Contract as engine::typed::Kind>::CODE,
        ));
    }
    // The principal is not negative after any document.
    m.rule(finance_debt::PrincipalNonnegative);
}
