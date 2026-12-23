//! The norms of legislation that the module declares, as typed keys: the daily cash settlement
//! limits (п. 6 розд. II Положення НБУ № 148), the tax-free per diem (пп. 170.9.1 ПКУ), and the
//! numbers of days for the salary cash and for accountable advances (Положення НБУ № 148, ПКУ
//! пп. 170.9.2–170.9.4). Their built-in versions are in the data file `norms/cash.yaml`.

use engine::norms::keys::{Norm, NotInForce, def};
use engine::norms::{
    NUMBER as KD, NormChoice, NormDef, NormGroup, NormKind, NormVariant, NormVariants, in_group,
};
use kernel::{Amount, CurAmount, PerDay};

/// Добові в межах України (неоподатковувані): 0,1 мінімальної зарплати на 1 січня (пп. 170.9.1
/// ПКУ).
pub const PER_DIEM_UA: Norm<PerDay> = Norm::per_day(def(
    "cash.per_diem_ua",
    "Добові в межах України (неоподатковувані)",
    NormKind::Amount,
    Some(2),
));

/// Гранична сума готівкових розрахунків між суб'єктами господарювання протягом дня (п. 6
/// розд. II Положення НБУ № 148).
pub const CASH_LIMIT_BUSINESS: Norm<Amount> = Norm::amount(def(
    "cash.limit_business",
    "Гранична сума готівкових розрахунків між суб'єктами господарювання протягом дня",
    NormKind::Amount,
    Some(2),
));

/// Гранична сума готівкових розрахунків з фізичною особою протягом дня (п. 6 розд. II Положення
/// НБУ № 148).
pub const CASH_LIMIT_INDIVIDUAL: Norm<Amount, NotInForce> = Norm::amount(def(
    "cash.limit_individual",
    "Гранична сума готівкових розрахунків з фізичною особою протягом дня",
    NormKind::Amount,
    Some(2),
))
.or_not_in_force();

/// Tax-free per diem abroad, euros per day (пп. 170.9.1 ПКУ в ред. Закону № 1797-VIII, from
/// 01.01.2017). Not in force before 01.01.2017, when the limit was in hryvnias:
/// [`PER_DIEM_ABROAD_UAH`].
pub const PER_DIEM_ABROAD_EUR: Norm<CurAmount, NotInForce> = Norm::eur(def(
    "cash.per_diem_abroad_eur",
    "Добові за кордоном (неоподатковувані), євро на добу",
    KD,
    Some(2),
))
.or_not_in_force();

/// Tax-free per diem abroad, hryvnias per day, until 31.12.2016: 0,75 of the minimum wage on 1
/// January of the year for each calendar day (пп. «а» пп. 170.9.1 ПКУ; before 01.01.2015 from
/// абз. 4 пп. 140.1.7). From 01.01.2017 the limit is in euros: [`PER_DIEM_ABROAD_EUR`] (Закон
/// № 1797-VIII). Not in force from 01.01.2017.
pub const PER_DIEM_ABROAD_UAH: Norm<PerDay, NotInForce> = Norm::per_day(def(
    "cash.per_diem_abroad_uah",
    "Добові за кордоном (неоподатковувані), гривень на добу (до 31.12.2016)",
    NormKind::Amount,
    Some(2),
))
.or_not_in_force();

/// The number of working days, including the day of receipt, for which cash received to pay wages
/// may be kept in the desk above its limit (п. 18 розд. II Положення НБУ № 148).
pub const SALARY_CASH_DAYS: Norm<u32> = Norm::day_count(def(
    "cash.salary_cash_working_days",
    "Строк зберігання в касі понад ліміт залишку готівки на виплати, пов'язані з оплатою праці, робочих днів",
    NormKind::Integer,
    None,
));

/// The working days, the day of the advance included, for which cash is advanced for the
/// economic needs (п. 19 розд. II Положення НБУ № 148).
pub const ISSUE_DAYS: Norm<u32> = Norm::day_count(def(
    "cash.accountable_issue_working_days",
    "Строк, на який видається готівка під звіт на господарські потреби, робочих днів",
    NormKind::Integer,
    None,
));

/// The banking days after the end of a trip or an action under report to file the report (ПКУ
/// пп. 170.9.2 before 01.04.2023).
pub const REPORT_BANKING_DAYS: Norm<u32, NotInForce> = Norm::day_count(def(
    "cash.accountable_report_banking_days",
    "Строк звіту про кошти під звіт після завершення відрядження чи дії, банківських днів (до 31.03.2023)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The number of banking days after the end of a trip within which the cash received with a payment
/// card during the trip is reported and its excess returned (ПКУ пп. 170.9.3 «а» в ред. Закону
/// № 71-VIII, until 31.03.2023; not in force from 01.04.2023).
pub const REPORT_CARD_CASH_BANKING_DAYS: Norm<u32, NotInForce> = Norm::day_count(def(
    "cash.accountable_report_card_cash_banking_days",
    "Строк звіту за відрядження, у якому готівку отримано з платіжної картки, банківських днів (до 31.03.2023)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The number of banking days after the end of a trip paid with a payment card without cash within
/// which the report is filed (ПКУ пп. 170.9.3 «б» в ред. Закону № 71-VIII, until 31.03.2023: «строк
/// подання … звіту … не перевищує 10 банківських днів»; not in force from 01.04.2023). The norm
/// reads both as a term and as a condition of the extension; the accepted reading, that of ДФС,
/// takes it as the term.
pub const REPORT_CARD_PAYMENT_BANKING_DAYS: Norm<u32, NotInForce> = Norm::day_count(def(
    "cash.accountable_report_card_payment_banking_days",
    "Строк звіту за відрядження, усі витрати якого оплачено платіжною карткою безготівково, банківських днів (до 31.03.2023)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The maximum number of banking days to which the employer may extend the term of the report for a
/// trip paid with a payment card without cash (ПКУ пп. 170.9.3 «б» в ред. Закону № 71-VIII, until
/// 31.03.2023; not in force from 01.04.2023).
pub const REPORT_CARD_EXTENSION_MAX_BANKING_DAYS: Norm<u32, NotInForce> = Norm::day_count(def(
    "cash.accountable_report_card_extension_max_banking_days",
    "Найбільший продовжений строк звіту за безготівкових розрахунків платіжною карткою у відрядженні, банківських днів (до 31.03.2023)",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The months after the month the trip or the action under report ends, to the end of which the
/// report is filed and the excess returned (ПКУ пп. 170.9.3, 170.9.4 from 01.04.2023).
pub const REPORT_MONTHS: Norm<u32, NotInForce> = Norm::months(def(
    "cash.accountable_report_months_after",
    "Строк звіту про кошти під звіт: місяців після місяця завершення відрядження чи дії",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The version of the form of «Звіт про використання коштів, виданих на відрядження або під звіт»
/// (наказ Мінфіну від 28.09.2015 № 841) in force on the date of the report; the print of «Авансовий
/// звіт» follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvanceReportFormRedaction {
    /// The first redaction (in force from 06.11.2015).
    Order841Of2015,
    /// The redaction of 19.04.2016 (z0477-16): «коштів, виданих…».
    Order841Of2016,
    /// The redaction of наказ № 239 від 09.05.2023 (from 13.07.2023): «коштів / електронних
    /// грошей», «платіжна інструкція».
    Order841Of2023,
}

impl AdvanceReportFormRedaction {
    /// Whether this is the version of наказ № 239 (from 13.07.2023).
    pub fn is_2023(self) -> bool {
        self == AdvanceReportFormRedaction::Order841Of2023
    }
}

impl NormVariants for AdvanceReportFormRedaction {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "ORDER_841_2015",
            label: "наказ № 841, перша редакція",
        },
        NormVariant {
            code: "ORDER_841_2016",
            label: "наказ № 841 у редакції від 19.04.2016",
        },
        NormVariant {
            code: "ORDER_841_2023",
            label: "наказ № 841 у редакції наказу № 239",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "ORDER_841_2015" => Some(AdvanceReportFormRedaction::Order841Of2015),
            "ORDER_841_2016" => Some(AdvanceReportFormRedaction::Order841Of2016),
            "ORDER_841_2023" => Some(AdvanceReportFormRedaction::Order841Of2023),
            _ => None,
        }
    }
}

/// The text that the print of an advance report dated before 06.11.2015 shows (a limitation of the
/// program): [`ADVANCE_REPORT_REDACTION`] is not in force before наказ Мінфіну № 841, and the forms
/// of the earlier orders are not built.
pub const ADVANCE_REPORT_FORM_BEFORE_841: &str = "Звіт датовано до 06.11.2015. Тоді діяла інша форма звіту про використання коштів, виданих на відрядження або під звіт (наказ ДПА України від 23.12.2010 № 996, з 25.01.2013 — наказ Мінфіну від 05.12.2012 № 1276, з 04.02.2014 — наказ Міндоходів від 24.12.2013 № 845). Програма цих форм не має: звіт надруковано без грифа затвердження, за розміткою форми наказу Мінфіну від 28.09.2015 № 841.";

/// The version of the advance report form on a date. Before 06.11.2015 it is not in force, as other
/// orders set the forms then ([`ADVANCE_REPORT_FORM_BEFORE_841`]).
pub const ADVANCE_REPORT_REDACTION: NormChoice<AdvanceReportFormRedaction, NotInForce> =
    NormChoice::new(def(
        "cash.advance_report_form",
        "Редакція форми звіту про використання коштів, виданих на відрядження або під звіт",
        NormKind::Code,
        None,
    ))
    .or_not_in_force();

/// The limit for VAT credit without a tax invoice, on cash register receipts: the total value of
/// goods/services received per day, without VAT (пп. «б» п. 201.11 ПКУ). A date without a version
/// is «не задано», and a receipt then gives no credit.
pub const RECEIPT_CREDIT_DAILY_LIMIT: Norm<Amount> = Norm::amount(def(
    "cash.receipt_vat_credit_daily_limit",
    "Податковий кредит за касовими чеками без податкової накладної: межа суми товарів/послуг за день без ПДВ (пп. «б» п. 201.11 ПКУ)",
    NormKind::Amount,
    Some(2),
));

/// The module's norms, in the group «Гроші». Registering them with `m.norms` lists them in
/// `norms.list` and gives `norms.versions.set` its checks (an amount, or a whole number of days or
/// months). A norm that no module declares is not written (D11).
pub const NORM_DEFS: &[NormDef] = &in_group(
    NormGroup::Money,
    [
        PER_DIEM_UA.def(),
        CASH_LIMIT_BUSINESS.def(),
        CASH_LIMIT_INDIVIDUAL.def(),
        PER_DIEM_ABROAD_EUR.def(),
        PER_DIEM_ABROAD_UAH.def(),
        SALARY_CASH_DAYS.def(),
        ISSUE_DAYS.def(),
        REPORT_BANKING_DAYS.def(),
        REPORT_CARD_CASH_BANKING_DAYS.def(),
        REPORT_CARD_PAYMENT_BANKING_DAYS.def(),
        REPORT_CARD_EXTENSION_MAX_BANKING_DAYS.def(),
        REPORT_MONTHS.def(),
        ADVANCE_REPORT_REDACTION.def(),
        RECEIPT_CREDIT_DAILY_LIMIT.def(),
    ],
);

#[cfg(test)]
mod tests {
    use super::*;

    /// the per diem in Ukraine is пп. 170.9.1 ПКУ; the cash limits are amounts to the
    /// kopeck.
    #[test]
    fn the_norms_of_cash_and_their_versions() {
        let rows = engine::norms::parse_norm_data(&engine::norm_data!("norms/cash.yaml"), "cash")
            .expect("the data file of the norms of cash");
        let per_diem: Vec<_> = rows
            .iter()
            .filter(|b| b.version.code == PER_DIEM_UA.code())
            .collect();
        assert!(!per_diem.is_empty());
        for b in per_diem {
            assert!(
                b.version.legal_ref.starts_with("ПКУ пп. 170.9.1"),
                "{}",
                b.version.legal_ref
            );
        }
        assert_eq!(CASH_LIMIT_BUSINESS.def().kind, NormKind::Amount);
        assert_eq!(CASH_LIMIT_INDIVIDUAL.def().kind, NormKind::Amount);
        assert_eq!(PER_DIEM_ABROAD_EUR.def().kind, KD);
        assert!(
            CASH_LIMIT_BUSINESS
                .def()
                .value_problem("10000.001")
                .is_some()
        );
        assert!(
            CASH_LIMIT_BUSINESS
                .def()
                .value_problem("10000.00")
                .is_none()
        );
    }
}
