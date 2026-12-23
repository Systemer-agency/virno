//! Counting without `as`: [`kernel::count::Tally`] returns the number of items of an iterator in
//! the type of the count itself (`tally`: `i64`; `days` / `working_days`: [`kernel::Days`] /
//! [`kernel::WorkingDays`]; `day_count`: `u32`). Re-exported for the module's imports (it is
//! defined in `kernel`).

pub use kernel::count::Tally;
