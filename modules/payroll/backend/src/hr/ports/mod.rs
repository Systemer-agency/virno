//! The ports this area provides: the personnel records (`engine::ports::Staffing`: the hire and
//! dismissal orders, the long absences, the headcount of a month) and the months of the wages paid
//! on a date (`engine::ports::WagePayments`: the period in the purpose of a tax payment). So the
//! single tax (the employee limits) and the financial statements (the category of an enterprise)
//! count employees without depending on this crate or naming its registers, documents and methods.

mod staffing;
mod wage_payments;

use engine::ModuleBuilder;

pub use staffing::StaffingPort;
pub use wage_payments::WagePaymentsPort;

/// Provides the ports of the area.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn engine::ports::Staffing>(StaffingPort)
        // The months of the wages paid on a date: the period of the taxes paid with them.
        .contribute::<dyn engine::ports::WagePayments>(WagePaymentsPort);
}
