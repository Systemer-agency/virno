//! Pure payroll arithmetic: every rule of the calculation as a function of plain values.
//! All roundings are to kopecks, `MidpointAwayFromZero` (via `Amount::new`).
//!
//! One file per area of the calculation, re-exported here so that every rule keeps its path
//! `crate::payroll::domain::rules::<name>`: [`salary`] (the time-based pay and the minimum wage
//! top-up), [`taxes`] (the social tax benefit, PDFO, the military levy, the ESV base),
//! [`average`] (the average earnings), [`indexation`], [`deductions`] (the order and limits of
//! deductions), [`pdfo_parts`] (the PDFO and the military levy by income feature) and [`split`] (amounts split into parts that add up).

pub mod average;
pub mod deductions;
pub mod hundred;
pub mod indexation;
pub mod pdfo_parts;
pub mod salary;
pub mod split;
pub mod taxes;

pub use average::*;
pub use deductions::*;
pub use hundred::Hundred;
pub use indexation::*;
pub use pdfo_parts::{FeatureTerm, PdfoByFeature, TaxPart, pdfo_by_code};
pub use salary::*;
pub use split::*;
pub use taxes::*;
