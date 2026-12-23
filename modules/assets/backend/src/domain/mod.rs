//! Pure depreciation arithmetic without ctx, with the hand-checked unit tests next to it:
//! the methods of П(С)БО 7 п. 26 and ПКУ п. 138.3.1 ([`method`]), the estimates and the base
//! points of a plan ([`estimates`]), the amounts of a month ([`accrual`]), the amounts in
//! messages ([`text`]), the term in months ([`term`]).

pub mod accrual;
pub mod estimates;
pub mod method;
pub mod term;
pub mod text;
