//! `org.diiaCityStatus.set {org, validFrom, resident, statusDate?, profitRegime?,
//! qualifiedIncomeOk?, startup?, defenceCity?}` sets the status of a Дія Сіті resident from a date
//! (a periodic record, like the accounting policy). Losing the status is a later record with
//! `resident: false`.
//!
//! The record is written whole, so a field the caller leaves out means «not changed», not «no»: it
//! takes the value of the record in force on `validFrom` (that very record, if it starts on that
//! date). The flags determine the PDFO and ESV rates, so a client that does not know one must not
//! clear it. An explicit `false` clears a flag; losing the status clears them all, since only a
//! resident has them.

use super::{DiiaCityStatusRecord, status_json};
use crate::accounting::tax_profile::diia_city::{DiiaCityReadExt, DiiaCityWriteExt};
use crate::ctx::WriteCtx;
use crate::diia_city::{DiiaCityStatus, ProfitRegime};
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct DiiaCitySetStatusInput {
        org: ["required", "uuid"],
        validFrom: ["required", "date"],
        resident: ["required", "boolean"],
        statusDate: "date",
        profitRegime: {"one_of": ProfitRegime},
        qualifiedIncomeOk: "boolean",
        startup: "boolean",
        defenceCity: "boolean",
    }
}

/// The caller's value, or else the one in the record in force.
fn given_or<T>(given: Option<T>, in_force: T) -> T {
    // saturate: not a default: the field is not changed, so it keeps the value in force
    given.unwrap_or(in_force)
}

pub struct OrgDiiaCityStatusSet;

/// The saved record and the profile rule warnings (a legal entity on the single tax moves to the
/// profit tax from the quarter after the acquisition).
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[schemars(rename = "DiiaCityStatusSetResult")]
pub struct DiiaCityStatusSetResult {
    #[serde(flatten)]
    pub record: DiiaCityStatusRecord,
    pub warnings: crate::notice::Notices,
}

crate::receipt! {
    /// What `org.diiaCityStatus.set` wrote: the organization's record from the date, and the
    /// profile rule warnings computed by the save.
    pub struct DiiaCityStatusWritten {
        pub org: kernel::Id,
        pub valid_from: chrono::NaiveDate,
        pub warnings: crate::usecase::Notices,
    }
}

impl Command for OrgDiiaCityStatusSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "org.diiaCityStatus.set";
    /// The Дія Сіті status is part of the accounting setup (`setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::accounting::access::SETUP);
    const DESCRIPTION: &'static str = "Встановлення статусу резидента Дія Сіті з дати";
    const DETAILS: &'static str = "Запис на дату замінюється цілком. Поле, якого немає в запиті, лишається, як у записі, чинному на дату «Діє з»: ознаки визначають ставки ПДФО і ЄСВ, тож мовчки не знімаються. Ознаку знімає явне false; втрата статусу (resident: false) знімає режим і всі ознаки.";
    /// The date of the record is in a locked period.
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::PeriodLocked,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("validFrom", "Діє з"),
        ("statusDate", "Дата внесення до реєстру"),
        ("profitRegime", "Режим оподаткування прибутку"),
        (
            "qualifiedIncomeOk",
            "Частку кваліфікованих доходів дотримано",
        ),
        ("startup", "Статус набуто за ч. 3 ст. 5"),
        ("defenceCity", "Одночасно резидент Дефенс Сіті"),
    ];
    type Input = DiiaCitySetStatusInput;
    type Output = DiiaCityStatusWritten;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<DiiaCityStatusSetResult>()
    }

    /// The saved record as `org.diiaCityStatus.get` returns it on `validFrom` (without
    /// `isResident`), with the warnings.
    fn respond(
        &self,
        done: &DiiaCityStatusWritten,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        // The command has just written a record on `validFrom`: none in force there is a broken
        // write, not «the status was never set».
        let Some((from, status)) = ctx.diia_city_status(&done.org, done.valid_from)? else {
            return Err(crate::error::Error::internal(
                "запис статусу резидента Дія Сіті не прочитано після збереження",
            ));
        };
        Ok(serde_json::to_value(DiiaCityStatusSetResult {
            record: status_json(&done.org, Some(from), &status),
            warnings: done.warnings.notices().clone(),
        })?)
    }

    fn execute(
        &self,
        input: DiiaCitySetStatusInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<DiiaCityStatusWritten> {
        let valid_from = *input.valid_from;
        // The request's event: acquiring or changing the status keeps what the record in force
        // says, and losing it keeps nothing.
        let gains_or_changes = input.resident;
        let in_force = if gains_or_changes {
            ctx.read()
                .diia_city_status(&input.org, valid_from)?
                .map(|(_, status)| status)
        } else {
            None
        };
        // saturate: with no record in force, or with the status lost, there is nothing to keep: the
        // general conditions without flags
        let kept = in_force.unwrap_or_default();
        let status = DiiaCityStatus {
            resident: input.resident,
            status_date: input.status_date.map(|d| d.into_inner()),
            profit_regime: given_or(input.profit_regime.map(|r| r.get()), kept.profit_regime),
            qualified_income_ok: given_or(input.qualified_income_ok, kept.qualified_income_ok),
            startup: given_or(input.startup, kept.startup),
            defence_city: given_or(input.defence_city, kept.defence_city),
        };
        let warnings = ctx.set_diia_city_status(&input.org, valid_from, &status)?;
        Ok(DiiaCityStatusWritten {
            org: *input.org,
            valid_from,
            warnings: warnings.into(),
        })
    }
}
