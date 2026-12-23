//! `rates.*` — НБУ exchange rates by date.

mod check;
mod get;
mod list;
mod set;

pub use check::{RatesCheck, RatesCheckInput};
pub use get::{RatesGet, RatesGetInput};
pub use list::{RatesList, RatesListInput};
pub use set::{RatesSet, RatesSetInput};

use crate::app::CoreBuilder;

/// Param labels of the rate methods.
pub(crate) const LABELS: &[(&str, &str)] = &[
    ("currency", "Валюта (код)"),
    ("date", "Дата курсу"),
    ("rate", "Курс"),
];

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(RatesSet)
        .usecase(RatesCheck)
        .usecase(RatesGet)
        .usecase(RatesList);
}
