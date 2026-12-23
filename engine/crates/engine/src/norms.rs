//! `engine::norms`: from the platform, the model of a legal norm and the storage and reading of its
//! versions; from the accounting core, the stamp of a closed month with the norms it used, the
//! typed keys, the norms of Ukraine with their built-in versions, and the production calendar.

pub use crate::accounting::norms::{
    About, Absence, Gather, Halt, NormGap, NormOn, NormSource, gather,
};
pub use crate::accounting::norms::{
    Multiple, NORM_DEFS, NUMBER, Norm, NormChoice, NormFamilyKey, NormList, NormRow, NormSeries,
    NormSwitch, NormVariants, NotInForce, Unset, calendar, cover, keys, norm_def,
};
pub use crate::platform::ledger::norm_data::{BuiltinVersion, NormData, parse as parse_norm_data};
pub use crate::platform::ledger::norm_usage::{
    NormChange, NormReads, NormStamp, ReadSpan, StampVersion, changes as stamp_changes,
};
pub use crate::platform::ledger::norms::*;
