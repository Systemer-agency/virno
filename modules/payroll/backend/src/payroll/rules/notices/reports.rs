//! Notices shown above the report tables of the «Зарплата» area (`ReportResult::notice`): the Дія
//! Сіті reports (qualified income, the annual report, the limit) and notes on how a report counts.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// Notices of the reports in the «Зарплата» area.
    pub enum PayrollReportNotice {
        /// How the report counts: the sources, the rounding, what the program does not do (the
        /// constant notes of a report above its table).
        ReportMethodNote = "payroll.report_method_note" => NoticeSpec {
            label: "Як звіт рахує показники",
            kind: NoticeKind::Info,
            condition: "Сформовано звіт, показники якого потребують пояснення методу: форми \
                        Держстату, строки виплати зарплати, звіти Дія Сіті",
            norm: NoticeNorm::Program {
                reason: "Бухгалтер бачить, з чого звіт складено і чого програма не враховує",
            },
            fix: Fix::Informational,
        },
        /// The qualified income share meets the requirement.
        DiiaShareMet = "payroll.diia_share_met" => NoticeSpec {
            label: "Вимогу щодо частки кваліфікованого доходу виконано",
            kind: NoticeKind::Info,
            condition: "Частка кваліфікованого доходу резидента Дія Сіті за період не менша за \
                        встановлену",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 4 ч. 1 ст. 5"),
            fix: Fix::Informational,
        },
        /// The qualified income share is below the requirement.
        DiiaShareNotMet = "payroll.diia_share_not_met" => NoticeSpec {
            label: "Вимогу щодо частки кваліфікованого доходу не виконано",
            kind: NoticeKind::Info,
            condition: "Частка кваліфікованого доходу резидента Дія Сіті за період менша за \
                        встановлену",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 4 ч. 1 ст. 5"),
            fix: Fix::Informational,
        },
        /// No total income: the share is not defined.
        DiiaShareUndefined = "payroll.diia_share_undefined" => NoticeSpec {
            label: "Частку кваліфікованого доходу не визначено",
            kind: NoticeKind::Info,
            condition: "За період немає загального доходу резидента (чистого доходу від \
                        реалізації, роялті)",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 4 ч. 1 ст. 5"),
            fix: Fix::Informational,
        },
        /// The annual report: the conditions of п. 2, 3 ч. 1 ст. 5 failed in some months.
        DiiaReportMonthsFailed = "payroll.diia_report_months_failed" => NoticeSpec {
            label: "Вимоги до резидента не виконано в частині місяців",
            kind: NoticeKind::Info,
            condition: "У звітному періоді звіту про відповідність є місяці, за які вимоги п. 2, 3 \
                        ч. 1 ст. 5 Закону № 1667-IX не виконано (за розрахунком чи вручну)",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 1 ч. 4 ст. 13"),
            fix: Fix::Informational,
        },
        /// The report of compliance of a year without it: the organization is not a resident in
        /// the year, or the norm of its term is not in force.
        DiiaReportUnavailable = "payroll.diia_report_unavailable" => NoticeSpec {
            label: "Звіту про відповідність за рік немає",
            kind: NoticeKind::Info,
            condition: "Організація не була резидентом Дія Сіті в році звіту, у році немає місяців \
                        пільгового режиму, або норма строку звіту на кінець року (дату статусу) \
                        не діє",
            norm: NoticeNorm::law("Закон № 1667-IX", "ст. 13"),
            fix: Fix::Informational,
        },
        /// The annual limit cannot be computed in hryvnias without the euro rate on 1 January.
        DiiaLimitRateMissing = "payroll.diia_limit_rate_missing" => NoticeSpec {
            label: "Немає курсу євро для річного ліміту Дія Сіті",
            kind: NoticeKind::Warning,
            condition: "Немає курсу EUR НБУ на 1 січня року звіту про ліміт доходу спеціалістів",
            norm: NoticeNorm::law("ПКУ", "пп. 170.14¹.3"),
            fix: Fix::method("rates.set", "Введіть курс EUR на 1 січня у довіднику «Курси валют»"),
        },
        /// The income before the start of accounting is taken from the document of the opening
        /// income.
        DiiaLimitOpeningUsed = "payroll.diia_limit_opening_used" => NoticeSpec {
            label: "Дохід до початку обліку — з документа вступного доходу",
            kind: NoticeKind::Info,
            condition: "Рік почався раніше за початок обліку, а дохід спеціалістів до нього внесено \
                        документом «Дохід спеціалістів Дія Сіті до початку обліку»",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
    }
}
