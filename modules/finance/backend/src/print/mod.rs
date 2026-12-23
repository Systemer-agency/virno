//! Print forms of the module:
//!
//! | code | form | target |
//! |---|---|---|
//! | `finance.schedule_print` | Графік платежів за договором | `finance.schedule` (default) |
//! | `finance.lease_present_value` | Розрахунок теперішньої вартості орендних платежів | `finance.lease_recognition` (default; НП(С)БО 14 розд. II п. 1) |
//! | `finance.interest_statement_print` | Довідка-розрахунок відсотків, the primary document of the accrual (951/732) | report `finance.interest_statement` (default) |
//!
//! The forms carry the details required by ст. 9 Закону № 996-XIV (the title, number and date, the
//! organization, the content and amount of the operation, the responsible persons and their
//! signatures). Each form is in the folder of its document (`documents/<code>/print/<form>.rs`) or
//! report (`reports/<code>/print/<form>.rs`), which registers it; [`common`] holds only what
//! several forms share.

pub(crate) mod common;
