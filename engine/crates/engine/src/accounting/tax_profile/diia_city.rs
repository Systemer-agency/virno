//! A Дія Сіті resident (data only).
//!
//! * The periodic record `diia_city_status` of an organization (in `pri_core_info_records`, like
//!   the accounting policy): `resident`, `statusDate`, `profitRegime`, `qualifiedIncomeOk`,
//!   `startup` (acquired under ч. 3 ст. 5 Закону № 1667-IX), `defenceCity` (also a Дефенс Сіті
//!   resident). Дія Сіті is a status, not a tax system: `organization.taxSystem` stays `GENERAL`.
//! * The profit tax regimes of a resident ([`ProfitRegime`]). The kinds of operations taxed as
//!   capital withdrawal are the enumeration `WithdrawalKind` of `mod-closing`.
//!
//! Calculations that depend on the status (PDFO 5 %, the minimum ESV, the tax on withdrawn capital)
//! read it as the regime on a date, `ctx.tax_regime(org, date)` ([`super::regime`]), not from the
//! raw record. Norms: Закон № 1667-IX «Про стимулювання розвитку цифрової економіки в Україні»,
//! ст. 5 (вимоги до резидента); ПКУ п. 141.10 (обрання особливих умов), п. 137.10 (unverified).

use chrono::{Datelike, NaiveDate};
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::regime::special_record;
use crate::ctx::WriteCtx;
use crate::error::{Error, FieldError, Result};
use crate::info_meta::InfoRegisterDef;
use crate::meta::FieldMeta;
use crate::posting::PostingReads;

/// The periodic record of the status of a Дія Сіті resident, kept per organization (no dimensions).
pub const DIIA_CITY_STATUS: &str = "diia_city_status";

/// Profit tax regime of a resident (`profitRegime`): the general conditions (ст. 134 ПКУ, 18 %)
/// or the special conditions — the tax on withdrawn capital (п. 141.10 ПКУ, 9 %).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::typed::FieldEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProfitRegime {
    #[default]
    #[value(
        code = "GENERAL",
        label = "Загальні умови: податок з фінансового результату (ст. 134 ПКУ)"
    )]
    General,
    #[value(
        code = "SPECIAL",
        label = "Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)"
    )]
    Special,
}

/// Value of a `diia_city_status` record.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "the stored record of the status of a Дія Сіті resident: resident, the qualifying income met, a startup, a resident of Defence City — independent facts of the register, read by name"
)]
pub struct DiiaCityStatus {
    /// The organization is entered in the register of Дія Сіті residents.
    pub resident: bool,
    /// Date of the entry in the register (the status is acquired on it).
    pub status_date: Option<NaiveDate>,
    pub profit_regime: ProfitRegime,
    /// Manual flag «the share of qualified income is kept» (checked by Мінцифри; only a warning).
    pub qualified_income_ok: bool,
    /// The status was acquired under ч. 3 ст. 5 Закону № 1667-IX (a newly registered company):
    /// only such a resident has the transition period of пп. 170.14¹.6 ПКУ and абз. 4 ч. 14¹ ст. 8
    /// Закону № 2464-VI for the requirement of 9 specialists.
    pub startup: bool,
    /// The resident is also a Дефенс Сіті resident. From 05.10.2025 such a resident does not get
    /// the preferential PDFO and ESV of a Дія Сіті resident: Закон № 4577-IX added «(крім резидента
    /// Дія Сіті, який одночасно має статус резидента Дефенс Сіті)» to пп. 170.14¹.2 ПКУ and ч. 14¹
    /// ст. 8 Закону № 2464-VI. The Дефенс Сіті status itself came with that law (unverified), so
    /// the flag needs no date besides the record's own.
    pub defence_city: bool,
}

/// Metadata of the register for `meta.infoRegisters` and the report builder.
pub fn info_register() -> InfoRegisterDef {
    InfoRegisterDef::new(
        DIIA_CITY_STATUS,
        "Статус резидента Дія Сіті",
        crate::Overlap::Exclusive,
        crate::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .value(FieldMeta::boolean("resident", "Резидент Дія Сіті"))
    .value(FieldMeta::date(
        "statusDate",
        "Дата внесення до реєстру резидентів Дія Сіті",
    ))
    .value(FieldMeta::enumeration(
        "profitRegime",
        "Режим оподаткування прибутку",
        ProfitRegime::OPTIONS,
    ))
    .value(FieldMeta::boolean(
        "qualifiedIncomeOk",
        "Частку кваліфікованих доходів дотримано",
    ))
    .value(FieldMeta::boolean(
        "startup",
        "Статус набуто за ч. 3 ст. 5 Закону № 1667-IX (перехідний період щодо 9 спеціалістів)",
    ))
    .value(FieldMeta::boolean(
        "defenceCity",
        "Одночасно резидент Дефенс Сіті (без пільг ПДФО і ЄСВ, Закон № 4577-IX)",
    ))
}

/// A derived flag of the organization profile: the organization has (or had) a record «резидент Дія
/// Сіті» in [`DIIA_CITY_STATUS`]. The hook of [`register`] adds it to the profile (it is not stored
/// in the organization data), and it controls which sections for residents are shown.
pub const DIIA_CITY_RESIDENT: &str = "diiaCityResident";

/// Registers the information register of the status and the flag [`DIIA_CITY_RESIDENT`] of the
/// organization profile.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.register(info_register());
    app.org_profile_hook(|ctx, org, profile| {
        let resident = ctx
            .diia_city_history(&org.id)?
            .iter()
            .any(|(_, s)| s.resident);
        profile.insert(DIIA_CITY_RESIDENT.into(), json!(resident));
        Ok(())
    });
}

/// Reads the status records of a Дія Сіті resident (the record in force and the history) for the
/// status methods and the checks of a new record. Whether the organization is a resident on a date,
/// and how its profit is taxed, comes from `ctx.tax_regime(org, date)` ([`super::regime`]), the
/// single source of that answer.
pub trait DiiaCityReadExt {
    /// The status record in force on a date with its validity start (`None` if never set).
    fn diia_city_status(
        &self,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Option<(NaiveDate, DiiaCityStatus)>>;

    /// History of the status records of an organization, oldest first.
    fn diia_city_history(&self, org: &Id) -> Result<Vec<(NaiveDate, DiiaCityStatus)>>;
}

/// Every context that can read what a posting reads (`ReadCtx`, `PostingCtx`, `WriteCtx`,
/// `PrintCtx`).
impl<R: PostingReads> DiiaCityReadExt for R {
    fn diia_city_status(
        &self,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Option<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn PostingReads = self;
        reads.diia_city_status(org, date)
    }

    fn diia_city_history(&self, org: &Id) -> Result<Vec<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn PostingReads = self;
        reads.diia_city_history(org)
    }
}

/// The posting reads get the status the same way the bounded reads do.
impl DiiaCityReadExt for dyn PostingReads + '_ {
    fn diia_city_status(
        &self,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Option<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn crate::posting::BoundedReads = self;
        reads.diia_city_status(org, date)
    }

    fn diia_city_history(&self, org: &Id) -> Result<Vec<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn crate::posting::BoundedReads = self;
        reads.diia_city_history(org)
    }
}

/// The status of a resident of Дія Сіті is a bounded read: the records of one organization in an
/// information register.
impl DiiaCityReadExt for dyn crate::posting::BoundedReads + '_ {
    fn diia_city_status(
        &self,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Option<(NaiveDate, DiiaCityStatus)>> {
        match self.slice_last(DIIA_CITY_STATUS, Some(org), date, &[])? {
            None => Ok(None),
            Some(rec) => Ok(Some((rec.period, serde_json::from_value(rec.value)?))),
        }
    }

    fn diia_city_history(&self, org: &Id) -> Result<Vec<(NaiveDate, DiiaCityStatus)>> {
        self.info_history(DIIA_CITY_STATUS, Some(org), &[])?
            .into_iter()
            .map(|r| Ok((r.period, serde_json::from_value(r.value)?)))
            .collect()
    }
}

/// An interactive read use case reads the status as the bounded reads do.
impl DiiaCityReadExt for dyn crate::InteractiveReads + '_ {
    fn diia_city_status(
        &self,
        org: &Id,
        date: NaiveDate,
    ) -> Result<Option<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn crate::posting::BoundedReads = self;
        reads.diia_city_status(org, date)
    }

    fn diia_city_history(&self, org: &Id) -> Result<Vec<(NaiveDate, DiiaCityStatus)>> {
        let reads: &dyn crate::posting::BoundedReads = self;
        reads.diia_city_history(org)
    }
}

/// The first day of the quarter after the quarter of `date` (15.03.2025 → 01.04.2025).
pub fn after_quarter_of(date: NaiveDate) -> NaiveDate {
    kernel::dates::next_day(kernel::dates::last_day_of_quarter(date))
}

/// Errors in the dates of the special conditions; `previous` is the record in force the day before
/// `valid_from`.
///
/// * The special conditions start «з першого числа місяця, наступного за кварталом, у якому
///   юридичну особу внесено до реєстру» (пп. 141.10.2 ПКУ), that is, not before the quarter after
///   the date of the entry. A resident on the general conditions switches to them «з першого числа
///   місяця, наступного за кварталом» of the application. The record of the change is therefore
///   dated the first day of a quarter.
/// * A resident that keeps the status leaves them only from 1 January: both the refusal (заява не
///   пізніше ніж за 10 днів до нового року, пп. 141.10.4) and the return because of the share of
///   qualified income (пп. 137.10.8 «а»). The loss of the status (`resident = false`) has a
///   separate date (пп. 137.10.8 «б»: the special conditions last to the end of its quarter).
pub(crate) fn regime_dates(
    valid_from: NaiveDate,
    status: &DiiaCityStatus,
    previous: Option<&DiiaCityStatus>,
) -> Vec<FieldError> {
    let mut errors = Vec::new();
    let was_special = previous.is_some_and(special_record);
    if special_record(status) {
        if let Some(d) = status.status_date
            && valid_from < after_quarter_of(d)
        {
            errors.push(FieldError::new(
                "validFrom",
                format!(
                    "Особливі умови оподаткування застосовуються з першого числа місяця, наступного за кварталом, у якому організацію внесено до реєстру резидентів Дія Сіті (пп. 141.10.2 ПКУ): статус набуто {}, тож запис з особливими умовами може діяти не раніше {}. До цієї дати внесіть запис «Загальні умови»",
                    kernel::format_date_ua(d),
                    kernel::format_date_ua(after_quarter_of(d))
                ),
            ));
        } else if !was_special && valid_from != after_quarter_of(valid_from - chrono::Days::new(1))
        {
            errors.push(FieldError::new(
                "validFrom",
                format!(
                    "Перехід на особливі умови оподаткування діє з першого числа місяця, наступного за кварталом (пп. 141.10.2 ПКУ): запис має діяти з 1 січня, 1 квітня, 1 липня або 1 жовтня, а не з {}",
                    kernel::format_date_ua(valid_from)
                ),
            ));
        }
    } else if was_special && status.resident && (valid_from.month(), valid_from.day()) != (1, 1) {
        errors.push(FieldError::new(
            "validFrom",
            format!(
                "Резидент, який зберігає статус, повертається до загальних умов з 1 січня (відмова — пп. 141.10.4 ПКУ, частка кваліфікованих доходів — пп. 137.10.8 «а» ПКУ): запис має діяти з 1 січня, а не з {}. Втрату статусу записуйте позначкою «не резидент» — тоді особливі умови діють до кінця кварталу запису (пп. 137.10.8 «б»)",
                kernel::format_date_ua(valid_from)
            ),
        ));
    }
    errors
}

/// The errors of a status record, all at once, with the field paths of `org.diiaCityStatus.set`;
/// `previous` is the record in force the day before `valid_from`.
fn check(
    kind: crate::accounting::catalogs::OrgKind,
    valid_from: NaiveDate,
    status: &DiiaCityStatus,
    previous: Option<&DiiaCityStatus>,
) -> Vec<FieldError> {
    let mut errors = Vec::new();
    // The kind of the resident and the date of the entry are checked by the profile rules of every
    // surface (`super::rules`); the organization's tax system does not belong to this record.
    if status.resident {
        let verdict = super::rules::ProfileRules::check(
            &super::rules::ProfileDraft {
                kind,
                system: crate::accounting::catalogs::OrgTaxSystem::General,
                rate: None,
                vat_payer: false,
                has_employees: false,
                diia: Some(super::rules::DiiaDraft {
                    status_date: status.status_date,
                    special: status.profit_regime == ProfitRegime::Special,
                }),
                date: None,
                previous: None,
                at_state_registration: false,
                forced_transition: false,
                previous_registered_on: None,
            },
            &super::rules::ProfileNorms::default(),
        );
        for p in verdict.errors() {
            for field in &p.fields {
                let path = match field {
                    super::rules::ProfileField::DiiaStatusDate => "statusDate",
                    super::rules::ProfileField::DiiaSpecialFrom => "validFrom",
                    super::rules::ProfileField::DiiaResident
                    | super::rules::ProfileField::Kind
                    | super::rules::ProfileField::TaxSystem
                    | super::rules::ProfileField::Rate
                    | super::rules::ProfileField::VatPayer
                    | super::rules::ProfileField::HasEmployees
                    | super::rules::ProfileField::Date
                    | super::rules::ProfileField::Kveds => "resident",
                };
                errors.push(FieldError::new(path, p.message.clone()));
            }
        }
    }
    match status.status_date {
        Some(d) if status.resident && d > valid_from => errors.push(FieldError::new(
            "statusDate",
            format!(
                "Статус набуто {}, а запис діє з {}: запис не може діяти раніше набуття статусу",
                kernel::format_date_ua(d),
                kernel::format_date_ua(valid_from)
            ),
        )),
        _ => {}
    }
    if status.profit_regime == ProfitRegime::Special && !status.resident {
        errors.push(FieldError::new(
            "profitRegime",
            "Особливі умови (податок на виведений капітал) застосовує лише резидент Дія Сіті (п. 141.10 ПКУ)",
        ));
    }
    if status.startup && !status.resident {
        errors.push(FieldError::new(
            "startup",
            "Ознака «статус набуто за ч. 3 ст. 5 Закону № 1667-IX» стосується лише резидента Дія Сіті",
        ));
    }
    if status.defence_city && !status.resident {
        errors.push(FieldError::new(
            "defenceCity",
            "Ознака «одночасно резидент Дефенс Сіті» стосується лише резидента Дія Сіті (Закон № 4577-IX)",
        ));
    }
    errors.extend(regime_dates(valid_from, status, previous));
    errors
}

/// Setting the status of a Дія Сіті resident.
pub trait DiiaCityWriteExt {
    /// Sets the status of a Дія Сіті resident from a date. The status determines the payroll taxes
    /// and the profit tax of the period, so a closed period is not changed (reopen it first).
    /// Returns the warnings of the profile rules: when a legal entity on the single tax acquires
    /// the status, the record is kept, and the transition is made by a separate «Податковий статус»
    /// document.
    fn set_diia_city_status(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        status: &DiiaCityStatus,
    ) -> Result<crate::notice::Notices>;
}

impl DiiaCityWriteExt for WriteCtx<'_> {
    fn set_diia_city_status(
        &mut self,
        org: &Id,
        valid_from: NaiveDate,
        status: &DiiaCityStatus,
    ) -> Result<crate::notice::Notices> {
        let item = self.catalog_item_of("organization", org)?;
        let previous = match valid_from.pred_opt() {
            Some(day) => self.read().diia_city_status(org, day)?.map(|(_, s)| s),
            None => None,
        };
        let mut errors = check(
            crate::accounting::catalogs::OrgKind::of(&item)?,
            valid_from,
            status,
            previous.as_ref(),
        );
        // The status of a Дефенс Сіті resident does not exist before its law (the norm of the core
        // `defence_city_regime`: Закон № 4577-IX, in force from 05.10.2025).
        let regime = crate::accounting::norms::keys::DEFENCE_CITY_REGIME;
        if status.defence_city && !regime.in_force(&self.read(), valid_from)? {
            let since = regime
                .versions(&self.read())?
                .into_iter()
                .find(|v| v.value.trim() == "1");
            errors.push(FieldError::new(
                "defenceCity",
                match since {
                    Some(v) => format!(
                        "Статус резидента Дефенс Сіті не може починатися раніше {}: цього дня набрав чинності {}, яким запроваджено правовий режим Дефенс Сіті (розділ V¹ Закону України «Про національну безпеку України»)",
                        kernel::format_date_ua(v.valid_from),
                        v.act
                    ),
                    None => format!(
                        "Статусу резидента Дефенс Сіті на {} немає: норма «{}» не діє",
                        kernel::format_date_ua(valid_from),
                        regime.code()
                    ),
                },
            ));
        }
        Error::check(errors)?;
        self.check_period_open(org, valid_from)?;
        let before = self
            .read()
            .slice_last(DIIA_CITY_STATUS, Some(org), valid_from, &[])?
            // saturate: no record: null in the JSON
            .map_or(Value::Null, |r| r.value);
        let after = serde_json::to_value(status)?;
        self.set_core_info(DIIA_CITY_STATUS, Some(org), valid_from, &[], after.clone())?;
        self.audit_entry(crate::audit::AuditEntry {
            action: "SET_DIIA_CITY_STATUS",
            entity: crate::audit::AuditEntity::Organization.into(),
            entity_id: org.to_string(),
            object_type: "organization".into(),
            label: item.name,
            org: Some(*org),
            version: None,
            details: json!({"validFrom": valid_from, "before": before, "after": after}),
        })?;
        self.notify(crate::audit::AuditEntity::DiiaCityStatus, org, "CHANGED");
        single_tax_warnings(&self.read(), org, valid_from, status)
    }
}

/// The warnings of a resident record against the profile in force on its date. A legal entity on
/// the single tax stops paying it from the quarter after it acquires the status; the profile rules
/// ([`super::rules::ProfileRules`]), run without a date, give the warning with the day of the
/// transition.
fn single_tax_warnings(
    r: &dyn PostingReads,
    org: &Id,
    valid_from: NaiveDate,
    status: &DiiaCityStatus,
) -> Result<crate::notice::Notices> {
    if !status.resident {
        return Ok(crate::notice::Notices::default());
    }
    let Some(v) = super::status_doc::status_on(r, org, valid_from)? else {
        return Ok(crate::notice::Notices::default());
    };
    let tax = v.value().tax;
    let verdict = super::rules::ProfileRules::check(
        &super::rules::ProfileDraft {
            kind: tax.kind(),
            system: tax.system(),
            rate: tax.rate3(),
            vat_payer: tax.vat_payer(),
            has_employees: false,
            diia: Some(super::rules::DiiaDraft {
                status_date: status.status_date,
                special: status.profit_regime == ProfitRegime::Special,
            }),
            date: None,
            // The profile in force serves as the previous one: the 3 % rate after the VAT
            // cancellation keeps the day it counts from.
            previous: Some(tax),
            at_state_registration: false,
            forced_transition: false,
            previous_registered_on: None,
        },
        &super::rules::ProfileNorms {
            // The rate of the status in force, read on the date of the record, as every surface
            // does.
            martial_rate_open: super::rules::ProfileNorms::martial_rate_open(r, valid_from)?,
            floors: None,
            // No date of a change, so there is no VAT cancellation window to read.
            application_days: None,
        },
    );
    Ok(verdict
        .warnings()
        .filter_map(|p| p.notice("statusDate"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::catalogs::OrgKind;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn status_serde_and_checks() {
        let s: DiiaCityStatus = serde_json::from_value(json!({
            "resident": true, "statusDate": "2025-03-14", "profitRegime": "SPECIAL"
        }))
        .unwrap();
        assert_eq!(s.profit_regime, ProfitRegime::Special);
        assert!(!s.qualified_income_ok);
        let general = DiiaCityStatus {
            profit_regime: ProfitRegime::General,
            ..s.clone()
        };
        let fields = |e: Vec<FieldError>| e.into_iter().map(|e| e.field).collect::<Vec<_>>();
        assert!(check(OrgKind::Legal, d(2025, 3, 14), &general, None).is_empty());
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 3, 1), &general, None)),
            ["statusDate"]
        );
        assert_eq!(
            fields(check(OrgKind::Fop, d(2025, 3, 14), &general, None)),
            ["resident"]
        );
        let not_resident = DiiaCityStatus {
            profit_regime: ProfitRegime::Special,
            ..Default::default()
        };
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 3, 1), &not_resident, None)),
            ["profitRegime"]
        );
        let no_date = DiiaCityStatus {
            resident: true,
            ..Default::default()
        };
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 3, 1), &no_date, None)),
            ["statusDate"]
        );
        let marks_without_status = DiiaCityStatus {
            startup: true,
            defence_city: true,
            ..Default::default()
        };
        assert_eq!(
            fields(check(
                OrgKind::Legal,
                d(2025, 3, 1),
                &marks_without_status,
                None
            )),
            ["startup", "defenceCity"]
        );
        // пп. 141.10.2: the special conditions from the quarter after the entry
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 3, 14), &s, None)),
            ["validFrom"]
        );
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 3, 31), &s, Some(&general))),
            ["validFrom"]
        );
        assert!(check(OrgKind::Legal, d(2025, 4, 1), &s, Some(&general)).is_empty());
        assert!(check(OrgKind::Legal, d(2026, 1, 1), &s, Some(&general)).is_empty());
        // A change to the special conditions is allowed only on the first day of a quarter.
        assert_eq!(
            fields(check(OrgKind::Legal, d(2025, 5, 1), &s, Some(&general))),
            ["validFrom"]
        );
        // A later record with the same special conditions (the qualified income flag).
        assert!(check(OrgKind::Legal, d(2025, 5, 1), &s, Some(&s)).is_empty());
        // A refusal while the status is kept takes effect from 1 January (пп. 141.10.4, 137.10.8
        // «а»).
        assert_eq!(
            fields(check(OrgKind::Legal, d(2026, 6, 1), &general, Some(&s))),
            ["validFrom"]
        );
        assert!(check(OrgKind::Legal, d(2027, 1, 1), &general, Some(&s)).is_empty());
        // The loss of the status may fall on any date (пп. 137.10.8 «б»).
        let lost = DiiaCityStatus::default();
        assert!(check(OrgKind::Legal, d(2026, 6, 15), &lost, Some(&s)).is_empty());
        assert_eq!(after_quarter_of(d(2025, 3, 14)), d(2025, 4, 1));
        assert_eq!(after_quarter_of(d(2025, 12, 1)), d(2026, 1, 1));
        assert!(crate::info_meta::check(&info_register()).is_empty());
    }
}
