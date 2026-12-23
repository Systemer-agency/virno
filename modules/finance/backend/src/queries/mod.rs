//! Reads of the module shared by several places:
//!
//! * [`balances`]: a part of `finance.debt`, the interest of a period in `finance.accrual`, the net
//!   ledger balance of a contract account;
//! * [`timeline`]: a contract's principal day by day, the schedule in force, the interest periods
//!   and the overdue principal;
//! * [`interest_periods`]: the interest periods over days, that is what a period accrues by a given
//!   day and over a range of days, with one function for the closing and «Довідка-розрахунок
//!   відсотків»;
//! * [`accrual`]: the interest each period still lacks and the entries that post it;
//! * [`lease_settlement`]: the debt and the advance of a currency operating lease on the contract
//!   account, and the payments that made up the advance;
//! * [`fee`]: the loan origination fee in the amortised cost of the liability;
//! * [`dividends`]: the dividend rates, the exemption of пп. 170.5.5 ПКУ, the payments of accrued
//!   dividends and the 4ДФ rows of individual participants;
//! * the read models of the RPC methods, reports and print forms: [`schedule`]
//!   (`finance.schedule.calculate`), [`contract_state`] (`finance.contractState.get`),
//!   [`lease_measure`] (`finance.lease.calculate`), [`interest_calc`]
//!   (`finance.interest.calculate`).

pub mod accrual;
pub mod balances;
pub mod contract_state;
pub mod dividends;
pub mod fee;
pub mod interest_calc;
pub mod interest_periods;
pub mod lease_measure;
pub mod lease_settlement;
pub mod schedule;
pub mod timeline;
