//! The «Кадри» indicators for the terms of contracts and probation and for reservation (plan
//! «Робоче місце ділянки»):
//!
//! * **«Строки договорів і випробувань»**: the rows of the report «Строки договорів і випробувань»
//!   as of today within the panel's horizon, without the temporary transfers (the program restores
//!   those terms itself): a fixed-term contract ending (п. 2 ст. 36 КЗпП: dismiss or keep); a
//!   fixed-term contract whose term has passed while the employee still works, which is not overdue
//!   («вважається продовженою на невизначений строк», ч. 1 ст. 39-1), but the card is to be
//!   corrected; the probation ending (ст. 28; its end is moved by the days the employee did not
//!   work, ч. 3 ст. 27); a civil-law or gig contract ending (ст. 631 ЦК; п. 2 ч. 3 ст. 18 Закону
//!   № 1667-IX; one still performed after its term is extended for the same term, ч. 2 ст. 18). A
//!   warning, never an error, and so is the report row.
//! * **«Критерії бронювання»**: the reserved employees whose salary in the last month with a posted
//!   «Нарахування зарплати» (this month or the previous one) is below the threshold, the
//!   enterprise's average salary below its threshold and the quota exceeded (the `low` rows of the
//!   report «Контроль критеріїв бронювання» for that month); and the deferrals that end within
//!   `hr.expiring_soon_days` from today. A month without a posted payroll is not checked. A
//!   warning, because the Порядок sets no deadline for the application on the salary (пп. 12 п. 31,
//!   п. 32 Порядку № 76), and the quota's ten working days run from the day it is exceeded
//!   (п. 9-2), which the report does not know.
//!
//! A tile shows no person's name or amount, only the number, the nearest date and the report.

use engine::Severity;
use engine::access::Perm;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use engine::typed::{FieldSet, Ref, TypedRow};

use super::signals::{capitalized, report};
use crate::domain::text::fmt_date;
use crate::hr::documents::reservation::RESERVATION;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::military::reservation_on;
use crate::hr::reports::common::OrgParams;
use crate::hr::reports::hr_contract_control::{Check, rows as contract_rows};
use crate::hr::reports::hr_reservation_check::{
    ReservationCheck, ReservationCheckParams, ReservationCheckRow, STATE,
};
use crate::model::settings::EXPIRING_SOON_DAYS;
use crate::payroll::rules::coverage::accrued_months;

/// The code of «Строки договорів і випробувань».
pub const CONTRACT_TERMS: &str = "hr.contract_terms";
/// The code of «Критерії бронювання».
pub const RESERVATION_CRITERIA: &str = "hr.reservation_criteria";

const CONTRACT_CONTROL: &str = "hr.contract_control";
const RESERVATION_CHECK: &str = "hr.reservation_check";
const CONTRACT_SUBJECTS: &[Perm] = &[Perm::report(CONTRACT_CONTROL)];
const RESERVATION_SUBJECTS: &[Perm] = &[Perm::report(RESERVATION_CHECK)];

fn count_of(n: usize) -> u32 {
    // saturate: a line count is shown as is; it cannot exceed u32::MAX
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// «Строки договорів і випробувань».
struct ContractTerms;

impl SignalSource for ContractTerms {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            CONTRACT_TERMS,
            "Строки договорів і випробувань",
            "Строкові трудові договори, що закінчуються в горизонті панелі (звільнення за п. 2 \
             ст. 36 КЗпП або продовження), і ті, строк яких минув, а працівник працює далі — дія \
             договору вважається продовженою на невизначений строк (ч. 1 ст. 39-1 КЗпП), уточніть \
             картку; випробування, що закінчується в горизонті (дні, коли працівник фактично не \
             працював, до строку не зараховуються — ч. 3 ст. 27 КЗпП); договори ЦПД і \
             гіг-контракти, строк яких закінчується в горизонті (гіг-контракт, який сторони \
             виконують і після строку, вважається продовженим на такий самий строк — ч. 2 ст. 18 \
             Закону № 1667-IX)",
            CONTRACT_SUBJECTS,
        )
        .task("Переглянути строки договорів і випробувань")
        .place(Section::Hr, 20)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let today = scope.today;
        let rows: Vec<_> = contract_rows(&read, &scope.org, today, scope.horizon_days)?
            .into_iter()
            .filter(|l| l.check != Check::TempTransferEnd)
            .collect();
        let of = |checks: &[Check]| -> Vec<Date> {
            rows.iter()
                .filter(|l| checks.contains(&l.check))
                .map(|l| l.row.deadline)
                .collect()
        };
        let expired = of(&[Check::ContractExpired]);
        let ending = of(&[Check::ContractEnd]);
        let probation = of(&[Check::ProbationEnd]);
        let contracts = of(&[Check::GphContractEnd, Check::GigContractEnd]);
        let mut parts = Vec::new();
        if !expired.is_empty() {
            parts.push(format!(
                "строк договору минув, працівник працює — {}: дія договору вважається продовженою на невизначений строк, уточніть картку",
                expired.len()
            ));
        }
        for (dates, what) in [
            (&ending, "строкові трудові договори закінчуються"),
            (&probation, "випробування закінчується"),
            (&contracts, "договори ЦПД і гіг-контракти закінчуються"),
        ] {
            if let Some(d) = dates.iter().min() {
                parts.push(format!(
                    "{what} — {}, найближче {}",
                    dates.len(),
                    fmt_date(*d)
                ));
            }
        }
        let nearest = ending
            .iter()
            .chain(&probation)
            .chain(&contracts)
            .min()
            .copied()
            .or_else(|| expired.iter().min().copied());
        let mut v = SignalValue::new(
            count_of(rows.len()),
            capitalized(parts.join("; ")),
            Severity::Warning,
            report(
                CONTRACT_CONTROL,
                &[
                    ("date", Value::from(today.to_string())),
                    ("days", Value::from(scope.horizon_days)),
                ],
            ),
        );
        if let Some(d) = nearest {
            v = v.date(d);
        }
        Ok(v)
    }
}

/// «Критерії бронювання».
struct ReservationCriteria;

/// The name of the total rows of «Контроль критеріїв бронювання».
const AVERAGE_ROW: &str = "Середня зарплата підприємства";
const QUOTA_ROW: &str = "Квота заброньованих";

impl SignalSource for ReservationCriteria {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            RESERVATION_CRITERIA,
            "Критерії бронювання",
            "Заброньовані працівники, нарахована зарплата яких за останній місяць з проведеним \
             нарахуванням нижча за поріг (абз. 3, 4 п. 8 Порядку бронювання, постанова КМУ № 76: \
             підстава анулювати відстрочку — пп. 12 п. 31; донарахуйте до порогу, доки місяць не \
             закрито, або керівник вирішує про заяву), відстрочки, що спливають, середня зарплата \
             підприємства нижча за поріг (абз. 3 пп. 6 п. 2 Критеріїв) і перевищена квота \
             заброньованих (заява про анулювання — протягом десяти робочих днів, п. 9-2)",
            RESERVATION_SUBJECTS,
        )
        .task("Перевірити критерії бронювання")
        .place(Section::Hr, 50)
        .today()
        // Builds the month's report «Контроль критеріїв бронювання» for every employee: 0,7–1,3 s
        // on a large database, above the 50 ms of a light signal.
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let today = scope.today;
        let current = Period::of(today);
        let target =
            |p: Period| report(RESERVATION_CHECK, &[("period", Value::from(p.to_string()))]);
        if read.app().document_meta(RESERVATION).is_none() {
            return Ok(SignalValue::new(
                0,
                String::new(),
                Severity::Warning,
                target(current),
            ));
        }
        // The deferrals that end within the setting from today.
        let soon = kernel::dates::add_days(today, EXPIRING_SOON_DAYS.get(&read)?.get());
        let mut expiring: Vec<(String, Date)> = Vec::new();
        for emp in Employee::list(&read, &scope.org)? {
            if emp.employment.is_contractor()
                || !Timeline::load(&read, &scope.org, &emp)?.is_employed_on(today)
            {
                continue;
            }
            if let Some(st) = reservation_on(&read, &scope.org, emp.reference(), today)?
                && st.status == "GRANTED"
                && let Some(to) = st.valid_to
                && to >= today
                && to <= soon
            {
                expiring.push((emp.name.clone(), to));
            }
        }
        // The last month with a posted payroll, this one or the previous: a month without it is not
        // «below the threshold».
        let accrued = accrued_months(&read, &scope.org, current.prev(), current)?;
        let month = [current, current.prev()]
            .into_iter()
            .find(|p| accrued.contains(p));
        let (mut low, mut average_low, mut quota_low) = (Vec::new(), false, false);
        if let Some(m) = month {
            let mut params = Row::new();
            ReservationCheckParams {
                org: OrgParams {
                    org: Ref::new(scope.org),
                },
                period: m,
                as_of: None,
            }
            .write(&mut params);
            let r = ReservationCheck.run(&read, &Value::Object(params))?;
            let f = ReservationCheckRow::F;
            for row in &r.rows {
                if row.cells.get(STATE.as_ref()).and_then(Value::as_str) != Some("low") {
                    continue;
                }
                match row.cells.read_req(f.name)?.as_str() {
                    AVERAGE_ROW => average_low = true,
                    QUOTA_ROW => quota_low = true,
                    name => low.push(name.to_string()),
                }
            }
        }
        let mut persons: Vec<&str> = low
            .iter()
            .map(String::as_str)
            .chain(expiring.iter().map(|(n, _)| n.as_str()))
            .collect();
        persons.sort_by_cached_key(|n| (engine::catalog::uk_sort_key(n), *n));
        persons.dedup();
        let count = persons.len() + usize::from(average_low) + usize::from(quota_low);
        let mut parts = Vec::new();
        if let (Some(m), false) = (month, low.is_empty()) {
            parts.push(format!(
                "зарплата нижча за поріг за {} — {}",
                m.label_ua(),
                low.len()
            ));
        }
        let nearest = expiring.iter().map(|(_, d)| *d).min();
        if let Some(d) = nearest {
            parts.push(format!(
                "відстрочка спливає — {}, найближча {}",
                expiring.len(),
                fmt_date(d)
            ));
        }
        if average_low {
            parts.push("середня зарплата підприємства нижча за поріг".to_string());
        }
        if quota_low {
            parts.push(
                "квоту заброньованих перевищено: заява про анулювання — протягом десяти робочих днів"
                    .to_string(),
            );
        }
        let mut v = SignalValue::new(
            count_of(count),
            capitalized(parts.join("; ")),
            Severity::Warning,
            // saturate: while no month is checked yet, the target is the report of this month,
            // which shows why
            target(month.unwrap_or(current)),
        );
        if let Some(d) = nearest {
            v = v.date(d);
        }
        Ok(v)
    }
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(ContractTerms);
    m.signals(ReservationCriteria);
}
