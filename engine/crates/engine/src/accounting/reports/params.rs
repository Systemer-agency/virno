//! The parameters of the base reports as structures. `#[derive(ReportParams)]` provides the
//! parameter metadata (`meta.reports[].params`, the same as the hand-written ones) and reads them
//! into typed values, with the lenient rules and texts of `engine::fields::Fields` and every error
//! of a field reported at once (1001). The period of a report ([`PeriodParams`]) is the block that
//! every report over a period flattens.

use chrono::NaiveDate;
use serde_json::Value;

use super::params_object;
use crate::error::{Error, Result};
use crate::kinds::Organization;
use crate::typed::{FieldEnum, Ref, ReportParams};

/// The organization and the period of a report (`report::period_params`).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PeriodParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Початок періоду")]
    pub from: NaiveDate,
    #[field(label = "Кінець періоду")]
    pub to: NaiveDate,
}

impl PeriodParams {
    /// `from`–`to`: an error when the period starts after it ends (`report::Params::range`).
    pub fn range(&self) -> Result<(NaiveDate, NaiveDate)> {
        if self.from > self.to {
            return Err(Error::field(
                Self::F.from.name(),
                "Початок періоду пізніший за кінець",
            ));
        }
        Ok((self.from, self.to))
    }

    /// The organization.
    pub fn org(&self) -> kernel::Id {
        self.org.id()
    }
}

/// The parameters of a call of a report: an object (or none), read as the structure `P`.
pub fn read<P: ReportParams>(params: &Value) -> Result<P> {
    P::read(&params_object(params)?)
}

/// Parses a code of the enum `E` given in the text parameter `field`, failing with the report's own
/// error text (`«Невідомий вид «X»: «CREDIT», «DEBIT» або «BOTH»»`). So that the parameter keeps
/// its own message, it is declared as a text with the options of `E`
/// (`ctor = enumeration(E::OPTIONS)`) and parsed here.
pub fn code_of<E: FieldEnum>(
    field: &str,
    value: Option<&str>,
    unknown: impl FnOnce(&str) -> String,
) -> Result<Option<E>> {
    match value {
        None => Ok(None),
        Some(v) => E::parse(v)
            .map(Some)
            .ok_or_else(|| Error::field(field, unknown(v))),
    }
}
