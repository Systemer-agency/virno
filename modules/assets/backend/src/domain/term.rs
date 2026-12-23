//! A term of an asset in whole months: the useful life of П(С)БО 7 п. 26 and of ПКУ п. 138.3.3,
//! kept and computed in months, while the minimum terms of the tax groups are set in years (ПКУ
//! пп. 138.3.3: «мінімально допустимі строки … років»). A useful life in months compared with a
//! minimum in years, or a count of months of use taken for a calendar month, is a compile error: a
//! minimum in years becomes months only through [`Months::of_years`].
//!
//! This is the `kernel` type ([`kernel::Months`]): the same count of months also serves the length
//! of service and the terms of payroll.

pub use kernel::Months;
