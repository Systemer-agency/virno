//! Reports of the module, one per file; a report with a print form is a folder with the form in
//! `print/`:
//!
//! | code | report |
//! |---|---|
//! | `finance.contracts` | Реєстр кредитів, позик, депозитів і оренди |
//! | `finance.interest_statement` | Довідка-розрахунок відсотків (print form `finance.interest_statement_print`) |
//! | `finance.lease_disclosure` | Розкриття інформації про оренду |

pub mod finance_contracts;
pub mod finance_interest_statement;
pub mod lease_disclosure;

pub use finance_contracts::{CONTRACTS, ContractsReport};
pub use finance_interest_statement::{INTEREST_STATEMENT, InterestStatement};
pub use lease_disclosure::{LEASE_DISCLOSURE, LeaseDisclosure};

use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::typed::ReportParams;

/// Registers the reports with their print forms.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(ContractsReport).place(crate::model::SECTION, 210);
    finance_interest_statement::register(m);
    m.report(LeaseDisclosure);
    for p in lease_disclosure::placements() {
        m.menu(Menu::place(ItemRef::report(LEASE_DISCLOSURE), p));
    }
}

/// Reads a report's parameters into its structure (`ReportParams`).
pub(crate) fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    P::read(&engine::report::params_object(params)?)
}
