//! Reads and computations over the data that several parts of the module share (closing steps,
//! reports, use cases, the print form and the tax form): the income book, ЄСВ, the fixed tax of
//! groups 1–2, the general system, the limit, the declaration, payments, the tax calendar and the
//! employees.

pub mod activity;
pub mod commission_twice;
pub mod declaration;
pub mod esv;
pub mod fixed_month;
pub mod general;
pub mod income;
pub mod limit;
pub mod obligations;
pub mod opening;
pub mod payments;
pub mod prior_refunds;
pub mod staff;
