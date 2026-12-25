//! Pure rules and arithmetic of the module without `ctx`, with unit tests next to them: the
//! deadlines, the classification of money movements, the parts of an income under the limit, the
//! reporting periods and the rows of the declaration, ЄСВ за себе.

pub mod calendar;
pub mod classify;
pub mod commission_income;
pub mod decl_period;
pub mod declaration;
pub mod esv;
pub mod income_split;
pub mod lease_depreciation;
