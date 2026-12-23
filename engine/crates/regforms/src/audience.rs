//! Who files a form and which tab of «Регламентована звітність» it is on. The module that registers
//! the form declares both, and the server decides (the client computes neither from module codes).
//!
//! * [`PayerKind`]: the form is one of a pair the DPS has, one for a legal entity (`J…`) and one
//!   for an individual entrepreneur (`F…`, with `HTIN` instead of `TIN`):
//!   [`FormPackage::for_payer`];
//! * [`FilingCondition`]: a condition on the organization profile (`Visibility`, the same
//!   conditions as for menu sections) with the text that says why the organization does not file
//!   the form: [`FormPackage::filed_when`];
//! * [`FormArea`]: the tab of a module's forms (a contribution to [`crate::FormAreas`]); Держстат
//!   forms (format `DERZHSTAT`) share a separate tab whichever module registers them.
//!
//! The tax status in the profile is that of the form's reporting period.
//! `regforms.form.list {org, year}` judges the form by every status in force in some period of the
//! year and shows it if it applies under one of them; a form with no periods in the year (made for
//! a document, or a version not in force) is judged by today's status.

use engine::sections::{OrgProfile, Visibility};
use serde::Serialize;
use serde_json::json;

use crate::format::XmlFormat;
use crate::package::FormPackage;

/// The payer kind a form is for, when the DPS has a pair of forms, one for each kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformPayerKind")]
pub enum PayerKind {
    /// A legal entity (`J…`, `TIN`).
    Legal,
    /// An individual entrepreneur — ФОП (`F…`, `HTIN`).
    Fop,
}

impl PayerKind {
    /// Determined by the letter of the code: `F…` is a form for an individual (наказ № 729: the
    /// first character of `C_DOC` is `F` for a natural person), any other is a form for a legal
    /// entity.
    pub fn of_code(code: &str) -> PayerKind {
        if code.starts_with('F') {
            PayerKind::Fop
        } else {
            PayerKind::Legal
        }
    }

    /// The profile condition: the organization is of this kind.
    fn condition(self) -> FilingCondition {
        match self {
            PayerKind::Legal => FilingCondition::new(
                Visibility::legal_entity(),
                "Форма для юридичної особи, а організація — ФОП",
            ),
            PayerKind::Fop => FilingCondition::new(
                Visibility::fop(),
                "Форма для фізичної особи — підприємця, а організація — юридична особа",
            ),
        }
    }
}

/// A condition for filing a form, checked against the organization profile with its tax status in
/// the reporting period, plus the text that explains why the organization does not file the form.
#[derive(Debug, Clone, PartialEq)]
pub struct FilingCondition {
    pub when: Visibility,
    pub reason: String,
}

impl FilingCondition {
    pub fn new(when: Visibility, reason: &str) -> Self {
        FilingCondition {
            when,
            reason: reason.to_string(),
        }
    }
}

/// The tax system of the profile is the single tax of some group (`organization.taxSystem`:
/// `SINGLE_1` … `SINGLE_3`, ПКУ гл. 1 розд. XIV; the 4th group is not a system of an
/// organization).
pub fn single_tax() -> Visibility {
    Visibility::single_tax()
}

/// The tax system of the profile is the general one (`organization.taxSystem` = `GENERAL`).
pub fn general_system() -> Visibility {
    Visibility::flag(engine::ProfileFlag::GeneralSystem)
}

/// A tab of «Регламентована звітність»: a code (the filter `/regforms?module=<code>` of a section's
/// screen) and its label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormArea {
    pub code: String,
    pub label: String,
}

impl FormArea {
    pub fn new(code: &str, label: &str) -> Self {
        FormArea {
            code: code.to_string(),
            label: label.to_string(),
        }
    }
}

/// The tab of the Держстат forms: 1-ПВ, 3-борг, 9-ЗЕЗ and the statistical financial statements
/// together, whichever module registers them, like the «Статистика» section of BAS and M.E.Doc.
pub fn derzhstat_area() -> FormArea {
    FormArea::new("derzhstat", "Держстат")
}

/// The tab of a form: Держстат for its forms, else the tab its module declared, else a tab of
/// the module (`module`, `module_label`).
pub fn area_of(
    package: &FormPackage,
    declared: Option<&FormArea>,
    module: &str,
    module_label: &str,
) -> FormArea {
    match (package.format, declared) {
        (XmlFormat::Derzhstat, _) => derzhstat_area(),
        (XmlFormat::Dps, Some(area)) => area.clone(),
        (XmlFormat::Dps, None) => FormArea::new(module, module_label),
    }
}

/// A tax status in force in a reporting period: the system (`GENERAL`, `SINGLE_<n>`) and the VAT
/// payer status.
pub struct StatusInPeriod<'a> {
    pub tax_system: &'a str,
    pub vat_payer: bool,
}

/// Whether the organization of `profile` files `package`. `Ok` means it does under some of
/// `statuses` (those of the reporting periods of the year; if there are none, `profile` as it is,
/// with today's status); `Err` says why not.
///
/// The reason is that of the first condition that fails in every status. If each condition holds in
/// some status but never all in the same one, the reason is that of the first condition that fails
/// in the first status.
pub fn filed_by(
    package: &FormPackage,
    profile: &OrgProfile,
    statuses: &[StatusInPeriod<'_>],
) -> Result<(), String> {
    let conditions: Vec<FilingCondition> = package
        .payer
        .map(PayerKind::condition)
        .into_iter()
        .chain(package.filed_when.iter().cloned())
        .collect();
    if conditions.is_empty() {
        return Ok(());
    }
    let profiles: Vec<OrgProfile> = if statuses.is_empty() {
        vec![profile.clone()]
    } else {
        statuses
            .iter()
            .map(|s| {
                let mut data = profile.data().clone();
                data.insert(
                    engine::tax_profile::history::TAX_SYSTEM.into(),
                    json!(s.tax_system),
                );
                data.insert(
                    engine::tax_profile::history::VAT_PAYER.into(),
                    json!(s.vat_payer),
                );
                OrgProfile::from_data(&data)
            })
            .collect()
    };
    // The display profile of each period (the forms move to `ProfileOn` later).
    let undated = chrono::NaiveDate::MIN;
    let profiles: Vec<engine::profile_flags::DisplayProfile<'_>> = profiles
        .iter()
        .map(|p| engine::profile_flags::DisplayProfile::new(p, undated))
        .collect();
    if profiles
        .iter()
        .any(|p| conditions.iter().all(|c| c.when.holds(p)))
    {
        return Ok(());
    }
    let never = conditions
        .iter()
        .find(|c| profiles.iter().all(|p| !c.when.holds(p)));
    let first = || {
        profiles
            .first()
            .and_then(|p| conditions.iter().find(|c| !c.when.holds(p)))
    };
    // Some condition fails in the first status, or the form would have been filed in it.
    match never.or_else(first) {
        Some(c) => Err(c.reason.clone()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    /// A profile of the given kind and tax status (the card fields of `history`).
    fn profile(kind: &str, tax_system: &str, vat_payer: bool) -> OrgProfile {
        let data: serde_json::Map<String, Value> = [
            ("kind", Value::from(kind)),
            (
                engine::tax_profile::history::TAX_SYSTEM,
                Value::from(tax_system),
            ),
            (
                engine::tax_profile::history::VAT_PAYER,
                Value::from(vat_payer),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        OrgProfile::from_data(&data)
    }

    fn vat_form(code: &str) -> FormPackage {
        FormPackage::new(code)
            .periods(&[crate::InYear::Month])
            .for_payer(PayerKind::of_code(code))
            .filed_when(
                Visibility::flag(engine::ProfileFlag::VatPayer),
                "Організація не є платником ПДВ",
            )
    }

    #[test]
    fn the_status_of_some_period_decides() {
        let fop = profile("FOP", "SINGLE_3", false);
        let f = vat_form("F0200126");
        assert_eq!(
            filed_by(&f, &fop, &[]),
            Err("Організація не є платником ПДВ".to_string())
        );
        let year = [
            StatusInPeriod {
                tax_system: "SINGLE_3",
                vat_payer: false,
            },
            StatusInPeriod {
                tax_system: "SINGLE_3",
                vat_payer: true,
            },
        ];
        assert_eq!(filed_by(&f, &fop, &year), Ok(()));
        // The payer kind fails in every status, so its reason is returned, not the VAT one.
        let j = vat_form("J0200126");
        assert_eq!(
            filed_by(&j, &fop, &year[..1]),
            Err("Форма для юридичної особи, а організація — ФОП".to_string())
        );
    }

    #[test]
    fn the_kind_of_payer_by_the_letter_of_the_code() {
        assert_eq!(PayerKind::of_code("F0103309"), PayerKind::Fop);
        assert_eq!(PayerKind::of_code("J0103509"), PayerKind::Legal);
        assert_eq!(PayerKind::of_code("S0301016"), PayerKind::Legal);
    }

    #[test]
    fn the_single_tax_is_any_group() {
        // The 4th group is not a system of an organization.
        for (system, single) in [("SINGLE_1", true), ("SINGLE_3", true), ("GENERAL", false)] {
            let p = profile("LEGAL", system, false);
            let on = chrono::NaiveDate::MIN;
            assert_eq!(
                single_tax().holds(&engine::profile_flags::DisplayProfile::new(&p, on)),
                single,
                "{system}"
            );
        }
    }
}
