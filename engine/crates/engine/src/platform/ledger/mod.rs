//! The ledger: the chart of accounts model, general ledger entries, accumulation registers,
//! periodic information records, legal norms and the norms a month used ([`norm_usage`]),
//! calculators and negative balance control. It also holds the guarantees of the write API: the
//! limits of the derived writers ([`derived`]), the monthly totals ([`totals`]) and the trial
//! balance read from them ([`saldo`]), the movement journal with its hash chain ([`journal`]) over
//! the canonical digest of the rows ([`digest`]), sealed at commit ([`seal`]), and the single
//! declaration of the books' columns with their classes ([`columns`]).

pub mod accounts;
pub mod analytics_read;
pub mod attrs;
pub mod calc;
pub(crate) mod calc_reads;
pub mod canonical;
pub mod carried;
pub mod columns;
pub(crate) mod cutoff;
pub mod derived;
pub mod digest;
pub(crate) mod entry_rules;
pub mod folds;
pub mod gl;
pub mod info;
pub mod journal;
pub(crate) mod negative;
pub mod norm_data;
pub mod norm_usage;
pub mod norms;
pub mod projection;
pub mod query;
pub mod registers;
pub mod replace;
pub mod saldo;
pub(crate) mod seal;
pub(crate) mod sides;
pub mod source;
pub mod totals;
pub(crate) mod transform;
pub mod writer;
