//! The catalogue of the notices of the module `payroll` (the framework is `engine::notice`),
//! registered by `crate::model::register`, by part of the area. This file has the averages and the
//! benefits ([`PayrollNotice`]); the closing steps ([`closing`]), the documents ([`documents`]),
//! the cards, the forms, the reports and the statistics have files of their own.

pub mod cards;
pub mod closing;
pub mod documents;
pub mod forms;
pub mod reports;
pub mod stat;

pub use cards::PayrollCardNotice;
pub use closing::PayrollClosingNotice;
pub use documents::PayrollDocNotice;
pub use forms::PayrollFormNotice;
pub use reports::PayrollReportNotice;
pub use stat::PayrollStatNotice;

use engine::notice::{Fix, Notice, NoticeCatalog, NoticeKind, NoticeNorm, NoticeSpec};
use engine::prelude::*;

use crate::payroll::domain::rules::average::avg_reasons as r;

/// The action for warnings about an average: record the document again.
const RECORD_AGAIN: &str =
    "Відкрийте документ і запишіть його повторно — запис перерахує середній заробіток і суми";

engine::notices! {
    /// Notices of the `payroll` module.
    pub enum PayrollNotice {
        /// The person card has no «Стать» (when saved, a card takes it from a valid РНОКПП, so this
        /// one has no such РНОКПП): the report is not exported with an invented figure; the remark
        /// links to the card.
        PersonSexUnknown = "payroll.person_sex_unknown" => NoticeSpec {
            label: "Стать невідома",
            kind: NoticeKind::Error,
            condition: "У картці фізичної особи працівника звіту не вказано стать, а РНОКПП \
                        немає або він не проходить перевірку контрольної цифри",
            norm: NoticeNorm::law(
                "Податковий розрахунок (наказ Мінфіну від 13.01.2015 № 4)",
                "додаток 1 (Д1), графа 06 «Стать»",
            ),
            fix: Fix::catalog(
                "person",
                "Відкрийте картку фізичної особи й заповніть «Стать»",
            ),
        },
        /// Closing a month with indexed wages when an employee has no base month. Whether a month
        /// is indexed is decided by the calculation alone (`calc::indexation::indexation_applies`):
        /// a Дія Сіті resident that does not index has no indexation, and neither does a month of
        /// suspension.
        IndexationBaseMissing = "payroll.indexation_base_missing" => NoticeSpec {
            label: "Не встановлено базовий місяць індексації",
            kind: NoticeKind::Info,
            condition: "Зарплата місяця індексується (організація не резидент Дія Сіті, що не \
                        індексує, і дію закону про індексацію не зупинено), а для працівника \
                        немає базового місяця ні в картці, ні в документі «Встановлення \
                        базового місяця індексації», ні встановленого законом про бюджет",
            norm: NoticeNorm::law("Закон № 1282-XII", "ч. 1 ст. 4; Порядок № 1078, п. 1-1"),
            fix: Fix::document(
                "payroll.indexation_base",
                "Оформіть документ «Встановлення базового місяця індексації» або заповніть базовий місяць у картці працівника",
            ),
        },
        /// The annual limit of a Дія Сіті specialist in a year when accounting starts after 1
        /// January: a specialist the resident engaged before the start (by the employment timeline
        /// or a gig contract) has no income entered for the time before it.
        DiiaLimitBeforeStart = "payroll.diia_limit_before_start" => NoticeSpec {
            label: "Дохід спеціаліста Дія Сіті до початку обліку не внесено",
            kind: NoticeKind::Info,
            condition: "Рік почався раніше за початок обліку в програмі, у місяцях до нього \
                        організація була резидентом Дія Сіті, спеціаліст працював або мав \
                        гіг-контракт до початку обліку в цьому році, а в документі «Дохід \
                        спеціалістів Дія Сіті до початку обліку» рядка для нього немає",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.diia_limit_opening",
                "Внесіть документом «Дохід спеціалістів Дія Сіті до початку обліку» дохід за ставкою 5 %, нарахований спеціалістові з 1 січня (нуль, якщо доходу не було)",
            ),
        },
        /// The base period of an average reaches back before the start of accounting, and
        /// «Початкові дані для середнього заробітку» has no earnings for those months: the average
        /// comes out understated, so it is reported rather than computed silently.
        AverageMonthsUnknown = "payroll.average_months_unknown" => NoticeSpec {
            label: "Немає заробітку місяців до початку обліку",
            kind: NoticeKind::Warning,
            condition: "Розрахунковий період середнього заробітку охоплює місяці до початку \
                        обліку в програмі, а заробітку цих місяців немає ні в нарахуваннях, ні в \
                        документі «Початкові дані для середнього заробітку»",
            norm: NoticeNorm::law(
                "Порядок № 100; Порядок № 1266",
                "Порядок № 100, п. 2; Порядок № 1266, п. 3, 25",
            ),
            fix: Fix::document(
                "payroll.history",
                "Внесіть заробіток цих місяців документом «Початкові дані для середнього заробітку» і запишіть документ повторно",
            ),
        },
        /// A month of the base period has been worked but not accrued yet: the average is
        /// preliminary (no benefit is assigned until it is accrued).
        AverageMonthNotAccrued = "payroll.average_month_not_accrued" => NoticeSpec {
            label: "Середній заробіток попередній: місяць не нараховано",
            kind: NoticeKind::Warning,
            condition: "У розрахунковому періоді середнього заробітку є відпрацьований місяць, \
                        зарплату за який ще не нараховано",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.accrual",
                "Нарахуйте зарплату за цей місяць, потім запишіть документ повторно — запис перерахує суму",
            ),
        },
        /// Less than a calendar month of employment before the insured event: the base period of
        /// п. 27 of Порядок № 1266 is not computed yet, so the benefit is not assigned (a
        /// provisional decision).
        EmployedUnderAMonth = "payroll.employed_under_a_month" => NoticeSpec {
            label: "Менше календарного місяця роботи перед страховим випадком",
            kind: NoticeKind::Warning,
            condition: "Працівник у трудових відносинах менше календарного місяця перед \
                        настанням страхового випадку (непрацездатності чи відпустки у зв'язку з \
                        вагітністю та пологами)",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.accrual",
                "Визначте суму допомоги поза програмою й внесіть її рядком виду нарахування допомоги в «Нарахування зарплати» місяця",
            ),
        },
        /// A document paid by an average was reposted without being recorded again after its base
        /// changed: its sums no longer match the accruals.
        AverageStale = "payroll.average_stale" => NoticeSpec {
            label: "Розрахунок середнього заробітку застарів",
            kind: NoticeKind::Warning,
            condition: "Документ, оплачений за середнім заробітком, проводиться без повторного \
                        запису, а середній заробіток за нарахуваннями розрахункового періоду \
                        тепер інший",
            norm: NoticeNorm::Reading,
            fix: Fix::method("doc.save", RECORD_AGAIN),
        },
        /// At the closing of the last month of the base period, a posted document paid by an
        /// average pays less than the accruals now give: the difference is to be accrued, and the
        /// closing stops until the document is recorded again.
        AverageUnderpaid = "payroll.average_underpaid" => NoticeSpec {
            label: "Недоплата за середнім заробітком",
            kind: NoticeKind::Error,
            condition: "Проведений документ, оплачений за середнім заробітком, подія якого — у \
                        місяці після закритого, платить менше, ніж дає середній заробіток за \
                        нарахуваннями всього розрахункового періоду",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "doc.save",
                "Відкрийте документ і запишіть його повторно — запис донарахує різницю; потім повторіть розрахунок зарплати місяця, яким датовано документ, якщо її вже нараховано",
            ),
        },
        /// The same, but the document pays more. The excess is not withheld without the employee's
        /// consent (п. 1 ч. 2 ст. 127 КЗпП), so this is a warning. If the amount is not paid yet,
        /// the document is recorded again; if it is paid, the document states the decision.
        AverageOverpaid = "payroll.average_overpaid" => NoticeSpec {
            label: "Переплата за середнім заробітком",
            kind: NoticeKind::Warning,
            condition: "Проведений документ, оплачений за середнім заробітком, подія якого — у \
                        місяці після закритого, платить більше, ніж дає середній заробіток за \
                        нарахуваннями всього розрахункового періоду, і рішення щодо переплати в \
                        документі не зазначено",
            norm: NoticeNorm::Reading,
            fix: Fix::method(
                "doc.save",
                "Переплату ще не виплачено — запишіть документ повторно, запис зменшить суму; виплачено — зазначте в документі рішення щодо переплати",
            ),
        },
        /// The Pension Fund's share computed from the unrounded daily average differs from the
        /// amount in the Fund's examples, which round the daily payment first. The Fund's position
        /// is only a warning, not the rule.
        BenefitPfuDailyRounded = "payroll.benefit_pfu_daily_rounded" => NoticeSpec {
            label: "Сума допомоги інша, ніж у прикладах ПФУ",
            kind: NoticeKind::Warning,
            condition: "Сума допомоги коштом ПФУ, порахована з неокругленої середньоденної, \
                        відрізняється від суми з денною виплатою, округленою до копійки, як у \
                        прикладах ПФУ",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.accrual",
                "Якщо ПФУ профінансує іншу суму, відкоригуйте різницю в нарахуванні зарплати за повідомленням ПФУ",
            ),
        },
        /// The sick leave average of a specialist of a Дія Сіті resident is computed from the
        /// minimum wage on which the contribution was paid; the Pension Fund may finance less if it
        /// counts from the accrued salary.
        SickDiiaMinWageBase = "payroll.sick_diia_min_wage_base" => NoticeSpec {
            label: "Середню пораховано з мінімальної зарплати, з якої сплачено внесок",
            kind: NoticeKind::Warning,
            condition: "У розрахунковому періоді лікарняного спеціаліста резидента Дія Сіті є \
                        місяць, у якому внесок сплачено з мінімальної зарплати, більшої за \
                        нараховану, і сума коштом ПФУ з нарахованої була б меншою",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.accrual",
                "Якщо ПФУ профінансує меншу суму, відкоригуйте різницю в нарахуванні зарплати за повідомленням ПФУ",
            ),
        },
        /// The need of the vacation reserve of an employee is an estimate by the months known:
        /// the employee and the months without the earnings.
        VacationReserveEstimateEmployee = "payroll.vacation_reserve_estimate_employee" => NoticeSpec {
            label: "Забезпечення відпусток працівника — оцінка",
            kind: NoticeKind::Warning,
            condition: "На дату інвентаризації забезпечення відпусток заробіток частини \
                        розрахункового періоду працівника невідомий: середньоденну пораховано за \
                        наявними місяцями",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.history",
                "Внесіть заробіток місяців без даних документом «Початкові дані для середнього заробітку»",
            ),
        },
        /// The vacation reserve as a whole is computed from incomplete data.
        VacationReserveEstimate = "payroll.vacation_reserve_estimate" => NoticeSpec {
            label: "Забезпечення відпусток розраховано за неповними даними",
            kind: NoticeKind::Warning,
            condition: "Хоча б для одного працівника забезпечення відпусток на дату \
                        інвентаризації — оцінка за наявними місяцями",
            norm: NoticeNorm::Reading,
            fix: Fix::document(
                "payroll.history",
                "Внесіть початкові дані заробітку: залишок забезпечення буде переглянуто на наступну дату балансу",
            ),
        },
    }
}

impl PayrollNotice {
    /// Turns a stored message of this catalogue back into its notice: the calculation stamp of a
    /// document paid by an average keeps its warnings as messages (`domain::average_stamp`), and
    /// its check returns them as notices. `None` if the message is not from this catalogue (a stamp
    /// written before it had a code: the check computes the warnings again).
    pub(crate) fn of_message(e: &FieldError) -> Option<Notice> {
        let code = e.code.as_deref()?;
        let c = PayrollNotice::ALL
            .iter()
            .copied()
            .find(|n| n.code() == code)?;
        let n = Notice::on(c, e.clone());
        Some(match &e.cause {
            Some(cause) => n.cause(cause.clone()),
            None => n,
        })
    }

    /// The notices for messages a calculation keeps as messages (the gaps of an average, the stamp,
    /// the verdict on a stale average). Each belongs to this catalogue: a message without its code
    /// is a defect of the program, not a warning to drop.
    pub(crate) fn kept(es: Vec<FieldError>) -> Result<Vec<Notice>> {
        es.iter()
            .map(|e| {
                Self::of_message(e).ok_or_else(|| {
                    Error::internal(format!(
                        "попередження «{}» не має коду каталогу попереджень зарплати",
                        e.message
                    ))
                })
            })
            .collect()
    }

    /// [`PayrollNotice::of_message`] for every message; `None` if any of them is not from this
    /// catalogue.
    pub(crate) fn of_messages(es: &[FieldError]) -> Option<Vec<Notice>> {
        es.iter().map(Self::of_message).collect()
    }

    /// The notice for a «warning»-tone reason in a benefit explanation (the Pension Fund's share of
    /// a sick leave, the maternity benefit).
    pub(crate) fn of_benefit_reason(code: &str) -> Result<PayrollNotice> {
        match code {
            r::BENEFIT_PFU_DAILY_ROUNDED => Ok(PayrollNotice::BenefitPfuDailyRounded),
            r::SICK_DIIA_MIN_WAGE_BASE => Ok(PayrollNotice::SickDiiaMinWageBase),
            other => Err(Error::internal(format!(
                "причина розрахунку допомоги {other} не має коду в каталозі попереджень"
            ))),
        }
    }
}
