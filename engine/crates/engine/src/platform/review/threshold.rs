//! Review thresholds: numbers of professional judgement that no law sets («борг давній, якщо
//! старший за N днів»), each with versions, effective dates and a basis, kept in a data file of the
//! owner module and compiled into the binary. A number the law sets is a norm of the legislation
//! (`pri_core_norm_versions`), not a threshold: the basis `NORM` in a thresholds file fails
//! `build`. No threshold is stored in the database, and a key in the code carries no value.
//!
//! ```yaml
//! # mod-x/review/x.yaml
//! trade.old_debt_days:
//!   - from: 2020-01-01
//!     value: "90"
//!     basis: METHODOLOGIST          # EXPERT | METHODOLOGIST | OWNER | INTERIM
//!     ref: "<the source>, «Давні борги»"
//!     note: "…"
//! ```

use std::marker::PhantomData;

use chrono::NaiveDate;
use kernel::{Amount, Days, Decimal, Percent};
use serde::{Deserialize, Serialize};

use super::ctx::ReviewCtx;
use crate::error::Result;

/// The unit of a threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewThresholdUnit")]
pub enum ThresholdUnit {
    Days,
    Percent,
    Amount,
}

impl ThresholdUnit {
    /// The unit for the accountant.
    pub fn label(self) -> &'static str {
        match self {
            ThresholdUnit::Days => "днів",
            ThresholdUnit::Percent => "%",
            ThresholdUnit::Amount => "грн",
        }
    }

    /// Whether `value` is valid for the unit (days: a whole number ≥ 0; percent and amount: a
    /// decimal ≥ 0).
    pub fn parses(self, value: &str) -> bool {
        match self {
            ThresholdUnit::Days => value.parse::<i64>().is_ok_and(|n| n >= 0),
            ThresholdUnit::Percent | ThresholdUnit::Amount => value
                .parse::<Decimal>()
                .is_ok_and(|d| !d.is_sign_negative()),
        }
    }
}

/// The declaration of a threshold: its code (`<space>.<name>`, D03), its label and its unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ThresholdDef {
    pub code: &'static str,
    pub label: &'static str,
    pub unit: ThresholdUnit,
}

/// A value a threshold of a unit reads into.
pub trait ThresholdValue: Sized {
    const UNIT: ThresholdUnit;
    fn read(text: &str) -> std::result::Result<Self, String>;
}

impl ThresholdValue for Days {
    const UNIT: ThresholdUnit = ThresholdUnit::Days;
    fn read(text: &str) -> std::result::Result<Self, String> {
        text.parse::<i64>()
            .map(Days::new)
            .map_err(|e| e.to_string())
    }
}

impl ThresholdValue for Percent {
    const UNIT: ThresholdUnit = ThresholdUnit::Percent;
    fn read(text: &str) -> std::result::Result<Self, String> {
        text.parse::<Decimal>()
            .map(Percent::new)
            .map_err(|e| e.to_string())
    }
}

impl ThresholdValue for Amount {
    const UNIT: ThresholdUnit = ThresholdUnit::Amount;
    fn read(text: &str) -> std::result::Result<Self, String> {
        text.parse::<Decimal>()
            .map(Amount::new)
            .map_err(|e| e.to_string())
    }
}

/// A typed key of a threshold: a constant of the owner crate. The unit is the type.
#[derive(Debug, Clone, Copy)]
pub struct Threshold<T> {
    def: ThresholdDef,
    _value: PhantomData<fn() -> T>,
}

impl Threshold<Days> {
    pub const fn days(code: &'static str, label: &'static str) -> Self {
        Threshold::of(code, label, ThresholdUnit::Days)
    }
}

impl Threshold<Percent> {
    pub const fn percent(code: &'static str, label: &'static str) -> Self {
        Threshold::of(code, label, ThresholdUnit::Percent)
    }
}

impl Threshold<Amount> {
    pub const fn amount(code: &'static str, label: &'static str) -> Self {
        Threshold::of(code, label, ThresholdUnit::Amount)
    }
}

impl<T> Threshold<T> {
    const fn of(code: &'static str, label: &'static str, unit: ThresholdUnit) -> Self {
        Threshold {
            def: ThresholdDef { code, label, unit },
            _value: PhantomData,
        }
    }

    /// The declaration (`ReviewMeta::thresholds`).
    pub const fn def(&self) -> ThresholdDef {
        self.def
    }

    pub const fn code(&self) -> &'static str {
        self.def.code
    }
}

impl<T: ThresholdValue> Threshold<T> {
    /// The value of the version in force on `date`, or `None` if no version covers the date (the
    /// review does not apply then).
    pub fn on(&self, ctx: &ReviewCtx<'_>, date: NaiveDate) -> Result<Option<T>> {
        let registry = super::ReviewRegistry::of(ctx.read().app());
        let Some(v) = registry.threshold_on(self.def.code, date) else {
            return Ok(None);
        };
        T::read(&v.value).map(Some).map_err(|e| {
            crate::error::Error::internal(format!(
                "поріг перевірки «{}»: значення «{}» не розбирається ({e}; його перевіряє build)",
                self.def.code, v.value
            ))
        })
    }
}

/// A crate's data file with the versions of its thresholds:
/// `m.thresholds(engine::threshold_data!("review/x.yaml"))`.
#[derive(Debug, Clone, Copy)]
pub struct ThresholdData {
    /// `mod-x/review/x.yaml`.
    pub file: &'static str,
    pub text: &'static str,
}

/// The data file with the versions of the crate's thresholds, compiled into the binary; the path is
/// relative to the crate root.
#[macro_export]
macro_rules! threshold_data {
    ($path:literal) => {
        $crate::platform::review::ThresholdData {
            file: concat!(env!("CARGO_PKG_NAME"), "/", $path),
            text: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/", $path)),
        }
    };
}

/// The basis of a version of a threshold: never `NORM` (a number of the law is a norm).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewThresholdBasis")]
pub enum ThresholdBasis {
    Expert,
    Methodologist,
    Owner,
    Interim,
    /// Refused by `build`: kept to name the problem.
    Norm,
}

/// One version of a threshold.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewThresholdVersion")]
pub struct ThresholdVersion {
    pub from: NaiveDate,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<NaiveDate>,
    pub value: String,
    pub basis: ThresholdBasis,
    #[serde(rename = "ref")]
    pub reference: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FileVersion {
    from: NaiveDate,
    #[serde(default)]
    to: Option<NaiveDate>,
    value: String,
    basis: ThresholdBasis,
    #[serde(rename = "ref", default)]
    reference: String,
    #[serde(default)]
    note: String,
}

/// The versions of a data file by code, in the order of the file, or the problem of its text.
pub(crate) fn parse(
    data: &ThresholdData,
) -> std::result::Result<Vec<(String, Vec<ThresholdVersion>)>, String> {
    let map: serde_yaml::Mapping = serde_yaml::from_str(data.text)
        .map_err(|e| format!("файл порогів перевірок `{}`: {e}", data.file))?;
    let mut out = Vec::new();
    for (key, rows) in map {
        let Some(code) = key.as_str() else {
            return Err(format!(
                "файл порогів перевірок `{}`: ключ {key:?} — не код порога",
                data.file
            ));
        };
        let rows: Vec<FileVersion> = serde_yaml::from_value(rows).map_err(|e| {
            format!(
                "файл порогів перевірок `{}`, поріг «{code}»: {e}",
                data.file
            )
        })?;
        let versions = rows
            .into_iter()
            .map(|r| ThresholdVersion {
                from: r.from,
                to: r.to,
                value: r.value.trim().to_string(),
                basis: r.basis,
                reference: r.reference.trim().to_string(),
                note: r.note.trim().to_string(),
            })
            .collect();
        out.push((code.to_string(), versions));
    }
    Ok(out)
}

/// Finds the problems in the versions of one threshold (D02, D05): they must not overlap, the value
/// must fit the unit, the basis must not be `NORM` and the reference must not be empty.
pub(crate) fn problems(def: &ThresholdDef, versions: &[ThresholdVersion]) -> Vec<String> {
    let mut out = Vec::new();
    for v in versions {
        let at = kernel::format_date_ua(v.from);
        if !def.unit.parses(&v.value) {
            out.push(format!(
                "версія з {at}: значення «{}» — не {}",
                v.value,
                def.unit.label()
            ));
        }
        if v.basis == ThresholdBasis::Norm {
            out.push(format!(
                "версія з {at}: підстава NORM — число закону є нормою законодавства, а не порогом"
            ));
        }
        if v.reference.is_empty() {
            out.push(format!("версія з {at}: не названо підставу (ref)"));
        }
        if v.to.is_some_and(|to| to < v.from) {
            out.push(format!("версія з {at}: «діє по» раніше за «діє з»"));
        }
    }
    let mut sorted: Vec<&ThresholdVersion> = versions.iter().collect();
    sorted.sort_by_key(|v| v.from);
    for pair in sorted.windows(2) {
        if let [a, b] = pair
            && a.to.is_none_or(|to| to >= b.from)
        {
            out.push(format!(
                "версії з {} і з {} перетинаються",
                kernel::format_date_ua(a.from),
                kernel::format_date_ua(b.from)
            ));
        }
    }
    out
}

/// The version in force on `date`: among those whose interval contains the date, the one that
/// started last (the rule of `norms::in_force_among`).
pub(crate) fn in_force(
    versions: &[ThresholdVersion],
    date: NaiveDate,
) -> Option<&ThresholdVersion> {
    versions
        .iter()
        .filter(|v| v.from <= date && v.to.is_none_or(|to| to >= date))
        .max_by_key(|v| v.from)
}
