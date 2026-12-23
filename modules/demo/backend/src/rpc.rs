//! Parameters of the RPC methods that the templates call, as structures instead of `json!` objects
//! keyed by parameter name. Card or document data inside them is an [`engine::typed::Body`] of its
//! structure.

use chrono::NaiveDate;
use engine::prelude::*;
use serde::Serialize;

/// `catalog.save {type, item: {code?, name, data}}`.
#[derive(Serialize)]
struct CatalogSave<'a> {
    #[serde(rename = "type")]
    catalog_type: &'a str,
    item: CatalogItemIn<'a>,
}

#[derive(Serialize)]
struct CatalogItemIn<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'a str>,
    name: &'a str,
    data: Value,
}

fn to_value(params: impl Serialize) -> Result<Value> {
    serde_json::to_value(params).map_err(|e| Error::internal(e.to_string()))
}

/// Parameters of `catalog.save` for a new item `name` of `catalog_type` with the code `code`
/// (`None`: numbered by the catalog) and the card `data`.
pub(crate) fn catalog_save(
    catalog_type: &str,
    code: Option<&str>,
    name: &str,
    data: impl Into<Value>,
) -> Result<Value> {
    to_value(CatalogSave {
        catalog_type,
        item: CatalogItemIn {
            id: None,
            code,
            name,
            data: data.into(),
        },
    })
}

/// Parameters of `catalog.save` that saves the item `id` of `catalog_type` again with the name
/// `name` and the card `data` (to give a card what exists only later in the template).
pub(crate) fn catalog_update(
    catalog_type: &str,
    id: Id,
    name: &str,
    data: impl Into<Value>,
) -> Result<Value> {
    to_value(CatalogSave {
        catalog_type,
        item: CatalogItemIn {
            id: Some(id),
            code: None,
            name,
            data: data.into(),
        },
    })
}

/// `rates.set {currency, date, rate}`.
#[derive(Serialize)]
struct RatesSet<'a> {
    currency: &'a str,
    date: NaiveDate,
    rate: &'a str,
}

/// The parameters of `rates.set`: the НБУ rate of `currency` on `date`.
pub(crate) fn rates_set(currency: &str, date: NaiveDate, rate: &str) -> Result<Value> {
    to_value(RatesSet {
        currency,
        date,
        rate,
    })
}

/// `policy.set {org, validFrom, policy}`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PolicySet<'a> {
    org: Id,
    valid_from: String,
    policy: &'a AccountingPolicy,
}

/// The parameters of `policy.set`: the policy of `org` from `from` (`Demo::policy_from`: 1
/// January of the demo year or the later start of accounting).
pub(crate) fn policy_set(org: Id, from: NaiveDate, policy: &AccountingPolicy) -> Result<Value> {
    to_value(PolicySet {
        org,
        valid_from: from.to_string(),
        policy,
    })
}

/// `ui.prefs.set {values: {workingPeriod, selectedOrg}}`.
#[derive(Serialize)]
struct UiPrefsSet {
    values: UiPrefs,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct UiPrefs {
    working_period: Period,
    selected_org: Id,
}

/// The parameters of `ui.prefs.set`: the client opens on `period` of `org`.
pub(crate) fn ui_prefs_set(period: Period, org: Id) -> Result<Value> {
    to_value(UiPrefsSet {
        values: UiPrefs {
            working_period: period,
            selected_org: org,
        },
    })
}

/// `{org, year}`: the parameters for closing a year and for listing its months.
#[derive(Serialize)]
struct OrgYear {
    org: Id,
    year: i32,
}

/// The parameters `{org, year}` (`closing.year.close`).
pub(crate) fn org_year(org: Id, year: i32) -> Result<Value> {
    to_value(OrgYear { org, year })
}

/// `{org, year, actions: false}` of `closing.month.list`: the month statuses only. The seeding
/// summary counts the closed months; the commands of the screen, each judged by the closing plan,
/// are not its job.
#[derive(Serialize)]
struct MonthStatuses {
    org: Id,
    year: i32,
    actions: bool,
}

/// The parameters of `closing.month.list` that read the statuses of the months alone.
pub(crate) fn month_statuses(org: Id, year: i32) -> Result<Value> {
    to_value(MonthStatuses {
        org,
        year,
        actions: false,
    })
}

/// `{org, all: true}` of `closing.afterUpdate.step`: the seeding re-closes every closed month from
/// the first whose norm changed (`scenario::calendar::reclose`).
#[derive(Serialize)]
struct AfterUpdate {
    org: Id,
    all: bool,
}

/// The parameters `{org, all: true}` of `closing.afterUpdate.step`.
pub(crate) fn after_update(org: Id) -> Result<Value> {
    to_value(AfterUpdate { org, all: true })
}

/// `norms.versions.set {code, validFrom, value, status, legalRef}`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NormsVersionsSet<'a, V: Serialize> {
    code: &'a str,
    valid_from: NaiveDate,
    value: V,
    status: &'a str,
    legal_ref: &'a str,
}

/// Parameters of `norms.versions.set`: an enacted value of the norm of the law `code` from
/// `valid_from` by the act `legal_ref`.
pub(crate) fn norms_enacted(
    code: &str,
    valid_from: NaiveDate,
    value: impl Serialize,
    legal_ref: &str,
) -> Result<Value> {
    to_value(NormsVersionsSet {
        code,
        valid_from,
        value,
        status: "ENACTED",
        legal_ref,
    })
}

/// `org.diiaCityStatus.set`: the status of a resident of Дія Сіті from `validFrom`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DiiaCityStatusSet<'a> {
    pub org: Id,
    pub valid_from: NaiveDate,
    pub resident: bool,
    pub status_date: NaiveDate,
    pub profit_regime: &'a str,
    pub qualified_income_ok: bool,
    pub startup: bool,
}

impl DiiaCityStatusSet<'_> {
    /// The parameters of the call.
    pub(crate) fn params(&self) -> Result<Value> {
        to_value(self)
    }
}
