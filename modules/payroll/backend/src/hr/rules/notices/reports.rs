//! The notices shown above the report tables of the «Кадри» area (`ReportResult::notice`): the data
//! for the Pension Fund portal (Порядок № 28-1) and military registration.

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// The notices of the reports of the area «Кадри».
    pub enum HrReportNotice {
        /// The term of the заява-розрахунок of a leaf has passed and it is not filed.
        PfuClaimOverdue = "hr.pfu_claim_overdue" => NoticeSpec {
            label: "Строк подання заяви-розрахунку минув",
            kind: NoticeKind::Warning,
            condition: "Минуло 5 робочих днів з дати рішення про призначення страхової виплати, а \
                        номера поданої заяви-розрахунку в листку немає",
            norm: NoticeNorm::law("Порядок № 28-1", "п. 4"),
            fix: Fix::field("payroll.sick_leave", "claimRef", "Подайте заяву-розрахунок і внесіть її номер і дату в листок"),
        },
        /// The Fund may finance a different sum from the one the program counted (the
        /// «warning»-tone reasons in the explanation of the sum).
        PfuClaimSumMayDiffer = "hr.pfu_claim_sum_may_differ" => NoticeSpec {
            label: "ПФУ може профінансувати іншу суму",
            kind: NoticeKind::Info,
            condition: "Пояснення суми за рахунок Фонду проведеного листка має застереження: \
                        округлення денної виплати, частку граничної суми, базу з мінімальної \
                        заробітної плати",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The deadline for the notice of payment has passed.
        PfuPaymentNoticeOverdue = "hr.pfu_payment_notice_overdue" => NoticeSpec {
            label: "Строк подання повідомлення про виплату минув",
            kind: NoticeKind::Warning,
            condition: "Минуло 30 календарних днів з дати зарахування страхових коштів, а \
                        повідомлення про виплату не подано",
            norm: NoticeNorm::law("Порядок № 28-1", "п. 11, 13"),
            fix: Fix::field("payroll.sick_leave", "paymentNoticeDate", "Подайте повідомлення про виплату і внесіть дату його подання в листок"),
        },
        /// A sick-leave or maternity certificate financed by the Fund whose benefit is not paid
        /// yet.
        PfuPaymentNoticeUnpaid = "hr.pfu_payment_notice_unpaid" => NoticeSpec {
            label: "Допомогу ще не виплачено",
            kind: NoticeKind::Info,
            condition: "Страхові кошти за листком зараховано, а виплати зарплати за місяць \
                        нарахування допомоги не проведено",
            norm: NoticeNorm::Reading,
            fix: Fix::Informational,
        },
        /// The military control on a date before 01.04.2014: the age limit depended on the rank.
        MilitaryAgeLimitUnknown = "hr.military_age_limit_unknown" => NoticeSpec {
            label: "Граничний вік перебування в запасі не визначено",
            kind: NoticeKind::Info,
            condition: "Звіт військового обліку сформовано на дату до 01.04.2014, коли граничний вік \
                        перебування в запасі залежав від військового звання",
            norm: NoticeNorm::law("Закон «Про військовий обов'язок і військову службу»", "ст. 28 (у ред. до 01.04.2014)"),
            fix: Fix::Informational,
        },
    }
}
