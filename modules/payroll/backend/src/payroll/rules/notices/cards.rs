//! Notices of the payroll cards and the payroll policy (`payroll.*`): the warnings on an accrual
//! kind card (`CardChecks::notice`), on the Дія Сіті activity of an item (`Checks::notice` of its
//! extension) and on the «Зарплата» section of the accounting policy (`PolicyIssues::notice`).

use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};

engine::notices! {
    /// Notices of the payroll cards and the payroll policy.
    pub enum PayrollCardNotice {
        /// A kind of the user with the default component «основна заробітна плата».
        AccrualKindWageFundDefault = "payroll.accrual_kind_wage_fund_default" => NoticeSpec {
            label: "Складова фонду оплати праці — типова «основна»",
            kind: NoticeKind::Warning,
            condition: "Власний вид нарахування з ручним способом розрахунку має типову складову \
                        «основна заробітна плата»",
            norm: NoticeNorm::law("Інструкція № 5", "розд. 2"),
            fix: Fix::field("payroll.accrual_kind", "wageFund", "Перевірте складову: премії й доплати — додаткова, річні й разові премії — інші заохочувальні"),
        },
        /// A kind in the wage fund without the single contribution.
        AccrualKindFundWithoutEsv = "payroll.accrual_kind_fund_without_esv" => NoticeSpec {
            label: "Вид у фонді оплати праці без ЄСВ",
            kind: NoticeKind::Warning,
            condition: "Вид нарахування входить у фонд оплати праці, а ЄСВ з нього не нараховується",
            norm: NoticeNorm::law("Інструкція № 5", "розд. 3"),
            fix: Fix::field("payroll.accrual_kind", "wageFund", "Перевірте складову: разова матеріальна допомога, вихідна допомога — поза фондом"),
        },
        /// The annual limit of пп. 170.7.3 ПКУ for a payment from the wage fund.
        AccrualKindAnnualLimitInFund = "payroll.accrual_kind_annual_limit_in_fund" => NoticeSpec {
            label: "Річний ліміт допомоги для виплати з фонду оплати праці",
            kind: NoticeKind::Warning,
            condition: "У картці виду нарахування позначено річний ліміт пп. 170.7.3 ПКУ, а вид \
                        входить у фонд оплати праці чи з нього нараховується ЄСВ",
            norm: NoticeNorm::law("ПКУ; Інструкція № 5", "пп. 170.7.3 ПКУ; п. 2.3.3, 3.31 Інструкції № 5"),
            fix: Fix::field("payroll.accrual_kind", "annualExemptLimit", "Зніміть позначку річного ліміту або перевірте складову фонду"),
        },
        /// A Дія Сіті resident's item has no activity kind.
        ItemDiiaActivityMissing = "payroll.item_diia_activity_missing" => NoticeSpec {
            label: "Не вказано вид діяльності Дія Сіті номенклатури",
            kind: NoticeKind::Warning,
            condition: "У базі є резидент Дія Сіті, а записана номенклатура не має виду діяльності \
                        Дія Сіті",
            norm: NoticeNorm::law("Закон № 1667-IX", "п. 4 ч. 1, ч. 4 ст. 5"),
            fix: Fix::field("item", "diiaActivity", "Оберіть вид діяльності або «Не кваліфікований»"),
        },
        /// The vacation reserve switched off by an organization that must keep it: refused.
        VacationReserveOffRefused = "payroll.vacation_reserve_off_refused" => NoticeSpec {
            label: "Без забезпечення відпусток — лише мікропідприємству",
            kind: NoticeKind::Error,
            condition: "У новій редакції облікової політики забезпечення виплат відпусток вимкнено, а \
                        організація не мікропідприємство й не непідприємницьке товариство",
            norm: NoticeNorm::Reading,
            fix: Fix::policy("payroll.vacationReserve", "Увімкніть «Забезпечення виплат відпусток (471)» або вкажіть у картці організації категорію «Мікропідприємство»"),
        },
        /// The same in an accounting policy edition that is already saved: only a warning.
        VacationReserveOffKept = "payroll.vacation_reserve_off_kept" => NoticeSpec {
            label: "Забезпечення відпусток вимкнено в записаній редакції",
            kind: NoticeKind::Warning,
            condition: "Забезпечення виплат відпусток вимкнено в уже записаній редакції облікової \
                        політики, а організація не мікропідприємство й не непідприємницьке товариство",
            norm: NoticeNorm::Reading,
            fix: Fix::policy("payroll.vacationReserve", "Увімкніть «Забезпечення виплат відпусток (471)» або вкажіть у картці організації категорію «Мікропідприємство»"),
        },
    }
}
