//! `org.diiaCityStatus.*`: the status of a Дія Сіті resident by date. The list of capital
//! withdrawal kinds is a method of the profit tax module (`profitTax.capitalWithdrawalKind.list`).

mod diia_city_status_get;
mod diia_city_status_list;
mod diia_city_status_set;

pub use diia_city_status_get::{DiiaCityStatusInput, OrgDiiaCityStatusGet};
pub use diia_city_status_list::{DiiaCityStatusHistoryInput, OrgDiiaCityStatusList};
pub use diia_city_status_set::{DiiaCitySetStatusInput, OrgDiiaCityStatusSet};

use chrono::NaiveDate;
use schemars::JsonSchema;
use serde::Serialize;

use crate::app::CoreBuilder;
use crate::diia_city::DiiaCityStatus;
use kernel::Id;

/// What a status record of the methods adds to the status.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiiaCityRecord {
    /// The date the record is valid from; `None` means there is no record and the defaults apply.
    pub valid_from: Option<NaiveDate>,
    pub org: Id,
    /// `org.diiaCityStatus.get`: the organization is a resident on the date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_resident: Option<bool>,
}

/// A status record as the methods return it:
/// `{resident, statusDate, profitRegime, qualifiedIncomeOk, startup, defenceCity, validFrom, org}`
/// (`validFrom: null` means there is no record and the defaults apply).
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct DiiaCityStatusRecord {
    #[serde(flatten)]
    pub status: DiiaCityStatus,
    #[serde(flatten)]
    pub record: DiiaCityRecord,
}

pub(crate) fn status_json(
    org: &Id,
    valid_from: Option<NaiveDate>,
    s: &DiiaCityStatus,
) -> DiiaCityStatusRecord {
    DiiaCityStatusRecord {
        status: s.clone(),
        record: DiiaCityRecord {
            valid_from,
            org: *org,
            is_resident: None,
        },
    }
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.usecase(OrgDiiaCityStatusGet)
        .usecase(OrgDiiaCityStatusSet)
        .usecase(OrgDiiaCityStatusList);
}
