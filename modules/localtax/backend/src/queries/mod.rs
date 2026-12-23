//! The module's reads shared by several places: the yearly calculation of the objects from the
//! database (used by the closing step, the reports, the returns, the calendar and the use cases),
//! the communities and the tax calendar.

pub mod calendar;
pub mod communities;
pub mod land;
pub mod property;
pub mod transport;
