//! The registers of financial contracts on the bank documents of the cash module: receiving or
//! repaying a loan, paying interest, and placing or returning a deposit move `finance.debt` and
//! `finance.accrual`. The movements are those of the port `DebtSettlement` that money documents
//! post with ([`crate::ports::debt_settlement`]). The extensions declare the registers, so they
//! join the `related` of the bank documents, and the documents may move them
//! (`engine.movement_register_granted`).

use engine::caps::refs::{MoneyPaymentBank, MoneyReceiptBank};
use engine::extension::{Extension, RegisterKey};
use engine::typed::{ByCap, NoFields, NoTables};

use crate::registers::{AccrualRecord, DebtRecord};

/// The module's registers that a bank document moves.
const REGISTERS: &[RegisterKey] = &[
    RegisterKey::of::<DebtRecord>(),
    RegisterKey::of::<AccrualRecord>(),
];

/// A bank receipt under a financial contract (a loan received, a loan or a deposit returned).
pub struct DebtOnBankReceipt;

impl Extension for DebtOnBankReceipt {
    type On = ByCap<MoneyReceiptBank>;
    type Fields = NoFields;
    type Tables = NoTables;
    const MOVES: &'static [RegisterKey] = REGISTERS;
}

/// A bank payment under a financial contract (a loan repaid, the interest, a deposit placed).
pub struct DebtOnBankPayment;

impl Extension for DebtOnBankPayment {
    type On = ByCap<MoneyPaymentBank>;
    type Fields = NoFields;
    type Tables = NoTables;
    const MOVES: &'static [RegisterKey] = REGISTERS;
}
