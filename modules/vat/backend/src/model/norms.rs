//! The module's legal norms as typed keys over dated data in `pri_core_norm_versions`; the built-in
//! versions are in the data file `norms/vat.yaml`.

use chrono::NaiveDate;
use engine::norms::keys::{
    Norm, NormChoice, NormList, NormRow, NormSwitch, NormVariants, NotInForce, def,
};
use engine::norms::{NUMBER, NormColumn, NormKind, NormUnit, NormVariant};
use kernel::{Days, Exact};

use crate::domain::rules::{MinBasePenalty, Regime};

/// A regime's norm variant, with the code and label of [`Regime`].
const fn variant(r: Regime) -> NormVariant {
    NormVariant {
        code: r.code(),
        label: r.label(),
    }
}

impl NormVariants for Regime {
    const VARIANTS: &'static [NormVariant] = &[
        variant(Regime::General),
        variant(Regime::Transitional2022),
        variant(Regime::Martial),
    ];

    fn of_code(code: &str) -> Option<Self> {
        Regime::parse(code)
    }
}

impl NormVariants for MinBasePenalty {
    const VARIANTS: &'static [NormVariant] = &[
        NormVariant {
            code: "VAT",
            label: "відсоток суми ПДВ за шкалою (п. 120-1.1 ПКУ; п. 90 підрозд. 2 розд. XX ПКУ)",
        },
        NormVariant {
            code: "VOLUME",
            label: "2 % обсягу постачання без ПДВ, не більше 1 020 грн (п. 120-1.1 ПКУ)",
        },
        NormVariant {
            code: "VOLUME_DISPUTED",
            label: "2 % обсягу постачання без ПДВ, не більше 1 020 грн, з попередженням про суму за шкалою від ПДВ",
        },
    ];

    fn of_code(code: &str) -> Option<Self> {
        match code {
            "VAT" => Some(MinBasePenalty::Vat),
            "VOLUME" => Some(MinBasePenalty::Volume),
            "VOLUME_DISPUTED" => Some(MinBasePenalty::VolumeDisputed),
            _ => None,
        }
    }
}

/// What a late registration is fined by, on the date of the document, for the consolidated tax
/// invoice on the excess of the tax base over the actual price (п. 201.4 ПКУ: абз. 11 before Закон
/// № 5064-IX, абз. 13 after; code 3 of the consolidated invoice, type 15, п. 15 Порядку № 1307) and
/// for an adjustment of it: VAT (the scale, as any document) before Закон № 466-IX; VOLUME from
/// 23.05.2020 (п. 120-1.1 абз. 12); VOLUME_DISPUTED from 28.11.2026: the same 2 %, and a document
/// whose registration deadline expires from that day also names the penalty by the scale, because
/// п. 120-1.1 still refers to «абзац одинадцятий» of the renumbered п. 201.4. There is a version
/// for every day from 01.01.2011.
pub const MIN_BASE_PENALTY: NormChoice<MinBasePenalty> = NormChoice::new(def(
    "vat.late_penalty_min_base",
    "Штраф за порушення строку реєстрації зведеної ПН на перевищення бази оподаткування над фактичною ціною і РК до неї (п. 120-1.1, п. 201.4 ПКУ)",
    NormKind::Code,
    None,
));
/// The regime of the registration deadlines of a tax invoice and an adjustment (п. 201.10 ПКУ;
/// п. 89 підрозд. 2 розд. XX ПКУ under martial law). There is a version for every day from
/// 01.01.2011: GENERAL; MARTIAL_2022 for 01.02–31.05.2022 (пп. 69.1 підрозд. 10 розд. XX ПКУ);
/// GENERAL from 01.06.2022; MARTIAL from 16.01.2023.
pub const REGIME: NormChoice<Regime> = NormChoice::new(def(
    "vat.reg_deadline_regime",
    "Режим строків реєстрації ПН/РК",
    NormKind::Code,
    None,
));
/// The day of the next month a tax invoice drawn up on the 1st–15th is registered by under martial
/// law (п. 89 підрозд. 2 розд. XX ПКУ).
pub const MARTIAL_FIRST: Norm<u32, NotInForce> = Norm::whole(def(
    "vat.reg_deadline_martial_1_15",
    "Строк реєстрації ПН/РК, складених 1–15 числа (воєнний стан): число наступного місяця",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The day of the next month a tax invoice drawn up on the 16th–31st is registered by under
/// martial law (п. 89 підрозд. 2 розд. XX ПКУ).
pub const MARTIAL_SECOND: Norm<u32, NotInForce> = Norm::whole(def(
    "vat.reg_deadline_martial_16_31",
    "Строк реєстрації ПН/РК, складених 16–31 числа (воєнний стан): число наступного місяця",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The day of the next month a tax invoice drawn up on the 16th–31st is registered by (п. 201.10
/// ПКУ).
pub const GENERAL_SECOND: Norm<u32, NotInForce> = Norm::whole(def(
    "vat.reg_deadline_general_16_31",
    "Строк реєстрації ПН/РК, складених 16–31 числа: число наступного місяця",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// A row of a late registration penalty scale: the number of days of delay (inclusive) from which
/// the percent of the VAT applies, until the next row. The last row has no end unless the norm
/// [`PENALTY_GENERAL_END_DAYS`] names one.
#[derive(Debug, Clone, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PenaltyRow {
    pub from_days: u32,
    pub percent: kernel::Percent,
}

impl NormRow for PenaltyRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "fromDays",
            label: "Затримка від, календарних днів",
            unit: NormUnit::Days,
        },
        NormColumn {
            name: "percent",
            label: "Штраф, % суми ПДВ",
            unit: NormUnit::Percent,
        },
    ];
}

/// The late registration penalty scale under martial law (п. 90 підрозд. 2 розд. XX ПКУ), read on
/// the date the document is drawn up.
pub const PENALTY_MARTIAL: NormList<PenaltyRow, NotInForce> = NormList::new(def(
    "vat.late_penalty_martial",
    "Шкала штрафів за порушення строку реєстрації ПН/РК (воєнний стан, п. 90 підрозд. 2 розд. XX ПКУ): затримка від днів — % суми ПДВ",
    NormKind::List,
    None,
))
.or_not_in_force();
/// The scale of the penalties for a late registration (п. 120-1.1 ПКУ). The redaction of the date
/// the document is drawn up says whether there is a penalty at all: no version means none (п. 35
/// підрозд. 2 розд. XX ПКУ: not for the documents drawn up before 01.10.2015). A later redaction in
/// force on the day of the registration replaces it.
pub const PENALTY_GENERAL: NormList<PenaltyRow, NotInForce> = NormList::new(def(
    "vat.late_penalty_general",
    "Шкала штрафів за порушення строку реєстрації ПН/РК (п. 120-1.1 ПКУ): затримка від днів — % суми ПДВ",
    NormKind::List,
    None,
))
.or_not_in_force();
/// The longest delay that the general scale of п. 120-1.1 ПКУ fines, read on the same date as the
/// scale. That redaction does not fine a longer delay by the scale at all, which is not a penalty
/// of 0 % (ред. 01.01–02.12.2017: «від 61 до 365 календарних днів» and no row after it). Without a
/// version the last row has no end.
pub const PENALTY_GENERAL_END_DAYS: Norm<u32, NotInForce> = Norm::day_count(def(
    "vat.late_penalty_general_end_days",
    "Шкала штрафів п. 120-1.1 ПКУ закінчується затримкою, календарних днів (понад — штраф шкалою не встановлено)",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The registration limit for an adjustment or a tax invoice, in days from the tax invoice date
/// (п. 192.1 абз. 2 ПКУ). A date without a version reads «не діє»: before 01.01.2017 п. 201.10 ПКУ
/// set no registration limit.
pub const MAX_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "vat.reg_max_days",
    "Граничний строк реєстрації ПН/РК в ЄРПН, календарних днів з дати складання ПН",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The deadline for written explanations and copies of documents after the registration of a tax
/// invoice or adjustment in ЄРПН is suspended: calendar days that follow the date it is drawn up
/// (Порядок прийняття рішень про реєстрацію / відмову в реєстрації ПН / РК, затв. наказом Мінфіну
/// від 12.12.2019 № 520, п. 6, у ред. наказу від 22.10.2024 № 527). Read on the date it is drawn
/// up; for a date without a version the deadline is not shown (the signal «Реєстрацію зупинено»).
pub const EXPLANATION_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "vat.suspension_explanation_days",
    "Строк подання пояснень і копій документів після зупинення реєстрації ПН/РК, календарних днів після дати складання (Порядок, затв. наказом Мінфіну від 12.12.2019 № 520, п. 6)",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// The term of the right to the tax credit by a tax invoice / adjustment of the supplier, days
/// from the date it is drawn up (п. 198.6 абз. 4–5 ПКУ).
pub const CREDIT_DAYS: Norm<Days> = Norm::days(def(
    "vat.tax_credit_days",
    "Строк права на податковий кредит, календарних днів з дати складення ПН/РК",
    NormKind::Integer,
    None,
));
/// The term of the right to the tax credit is interrupted while the registration of the supplier's
/// tax invoice or adjustment in ЄРПН is suspended (п. 198.6 ПКУ, п. 201.16). Read on the date the
/// document is drawn up; without a version the days of a suspension do not lengthen the term.
pub const CREDIT_SUSPENSION_INTERRUPTS: NormSwitch = NormSwitch::new(def(
    "vat.credit_term_suspension_interrupts",
    "Строк права на податковий кредит переривається на період зупинення реєстрації ПН/РК в ЄРПН (п. 198.6 ПКУ)",
    NormKind::Integer,
    None,
));
/// The last day of the right to the tax credit on a tax invoice or adjustment drawn up before
/// 01.01.2022 (п. 80 підрозд. 2 розд. XX ПКУ): 365 days from 01.01.2022, but no more than the 1095
/// days of its date. Read on the date it is drawn up.
pub const CREDIT_LAST_DAY_TRANSITIONAL: Norm<NaiveDate, NotInForce> = Norm::date(def(
    "vat.tax_credit_last_day_transitional",
    "Останній день права на податковий кредит за ПН/РК, складеними до 01.01.2022, РРРР-ММ-ДД (п. 80 підрозд. 2 розд. XX ПКУ)",
    NormKind::Code,
    None,
))
.or_not_in_force();
/// The late registration penalty for documents with zero-rated or VAT-exempt operations and for the
/// tax invoices of п. 198.5 «а»–«г» and ст. 199 ПКУ and their adjustments: a share of the supply
/// volume without VAT (п. 120-1.1 абз. 7–12 ПКУ, Закон № 466-IX).
pub const PENALTY_ZERO_RATE: Norm<Exact, NotInForce> = Norm::number(def(
    "vat.late_penalty_zero_rate",
    "Штраф за порушення строку реєстрації ПН/РК на операції за нульовою ставкою чи звільнені: частка обсягу постачання без ПДВ (п. 120-1.1 ПКУ)",
    NUMBER,
    None,
))
.or_not_in_force();
/// The cap on that penalty, UAH; before the law that introduced it there was no such penalty.
pub const PENALTY_ZERO_CAP: Norm<Exact, NotInForce> = Norm::number(def(
    "vat.late_penalty_zero_cap",
    "Найбільший штраф за порушення строку реєстрації ПН/РК на операції за нульовою ставкою чи звільнені, грн (п. 120-1.1 ПКУ)",
    NormKind::Amount,
    Some(2),
))
.or_not_in_force();
/// The deadline for an application with a complaint about a seller who did not register a tax
/// invoice: calendar days after the filing deadline of the return for the period of the breach
/// (п. 201.10 ПКУ), read on the registration deadline.
pub const COMPLAINT_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "vat.complaint_days",
    "Строк подання заяви зі скаргою на постачальника (п. 201.10 ПКУ), календарних днів після граничного строку декларації",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// ∑Овердрафт of п. 200¹.3 ПКУ: how many of the latest reporting months have their paid liabilities
/// averaged. Before the norm the figure does not exist.
pub const OVERDRAFT_MONTHS: Norm<u32, NotInForce> = Norm::months(def(
    "vat.overdraft_months",
    "∑Овердрафт (п. 200¹.3 ПКУ): кількість останніх звітних місяців",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// How many reporting months a new payer must be registered before ∑Овердрафт applies (п. 200¹.3
/// ПКУ: «строк такої реєстрації досягає 12 звітних (податкових) місяців»).
pub const OVERDRAFT_NEW_PAYER_MONTHS: Norm<u32, NotInForce> = Norm::months(def(
    "vat.overdraft_new_payer_months",
    "∑Овердрафт для нового платника (п. 200¹.3 ПКУ): звітних місяців з дати реєстрації",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// Days for the buyer to register a decreasing adjustment under martial law (п. 89 підрозд. 2
/// розд. XX ПКУ).
pub const BUYER_DAYS_MARTIAL: Norm<Days, NotInForce> = Norm::days(def(
    "vat.buyer_adjustment_days_martial",
    "Строк реєстрації покупцем РК на зменшення (воєнний стан), календарних днів з отримання",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// Days for the buyer to register a decreasing adjustment (п. 201.10 ПКУ).
pub const BUYER_DAYS_GENERAL: Norm<Days, NotInForce> = Norm::days(def(
    "vat.buyer_adjustment_days_general",
    "Строк реєстрації покупцем РК на зменшення, календарних днів з отримання",
    NormKind::Integer,
    None,
))
.or_not_in_force();
/// Calendar days after the last day of the month to register a consolidated tax invoice of п. 198.5
/// / п. 199.1 ПКУ and its adjustments (п. 201.10 ПКУ).
pub const CONSOLIDATED_DAYS: Norm<Days, NotInForce> = Norm::days(def(
    "vat.reg_deadline_consolidated_days",
    "Строк реєстрації зведеної ПН (п. 198.5, 199.1 ПКУ), календарних днів після місяця",
    NormKind::Integer,
    None,
))
.or_not_in_force();

/// The descriptions of the module's norms, for `norms.list` and the check in `norms.versions.set`.
/// A value that is not of the norm's kind (a whole non-negative number of days, a number, an
/// amount, a regime variant code) is rejected on write, so the rules read it without a fallback.
/// The penalty scales and the transitional date are codes, read by their own parsers.
pub const NORM_DEFS: &[engine::norms::NormDef] = &engine::norms::in_group(
    engine::norms::NormGroup::Vat,
    [
        REGIME.def(),
        MAX_DAYS.def(),
        CREDIT_DAYS.def(),
        CREDIT_SUSPENSION_INTERRUPTS.def(),
        BUYER_DAYS_MARTIAL.def(),
        BUYER_DAYS_GENERAL.def(),
        CONSOLIDATED_DAYS.def(),
        MARTIAL_FIRST.def(),
        MARTIAL_SECOND.def(),
        GENERAL_SECOND.def(),
        PENALTY_MARTIAL.def(),
        PENALTY_GENERAL.def(),
        PENALTY_GENERAL_END_DAYS.def(),
        PENALTY_ZERO_RATE.def(),
        PENALTY_ZERO_CAP.def(),
        MIN_BASE_PENALTY.def(),
        CREDIT_LAST_DAY_TRANSITIONAL.def(),
        COMPLAINT_DAYS.def(),
        EXPLANATION_DAYS.def(),
        OVERDRAFT_MONTHS.def(),
        OVERDRAFT_NEW_PAYER_MONTHS.def(),
        super::benefit_codes::BENEFIT_CODES.def(),
    ],
);

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::date;

    /// Documents drawn up from 16.01.2023 get the martial law deadlines; 01.02–31.05.2022 is the
    /// transitional period of пп. 69.1 підрозд. 10 розд. XX ПКУ; all other dates get the general
    /// deadlines.
    #[test]
    fn regime_history() {
        let rows: Vec<engine::NormVersion> =
            engine::norms::parse_norm_data(&engine::norm_data!("norms/vat.yaml"), "vat")
                .expect("the data file of the norms of VAT")
                .into_iter()
                .map(|b| b.version)
                .filter(|p| p.code == REGIME.code())
                .collect();
        // The rows of the data file, ascending: the latest one started by the day and not ended (a
        // row without «to» ends where the next one starts).
        let at = |day: &str| {
            let day = date(day);
            rows.iter()
                .rev()
                .find(|p| p.valid_from <= day && p.valid_to.is_none_or(|t| t >= day))
                .map(|p| (Regime::of_code(&p.value), p.legal_ref.as_str()))
        };
        assert_eq!(at("2011-01-01").map(|r| r.0), Some(Some(Regime::General)));
        assert_eq!(at("2022-01-31").map(|r| r.0), Some(Some(Regime::General)));
        assert_eq!(
            at("2022-02-01").map(|r| r.0),
            Some(Some(Regime::Transitional2022))
        );
        assert_eq!(
            at("2022-02-23").map(|r| r.0),
            Some(Some(Regime::Transitional2022))
        );
        assert_eq!(
            at("2022-05-31").map(|r| r.0),
            Some(Some(Regime::Transitional2022))
        );
        assert_eq!(at("2022-06-01").map(|r| r.0), Some(Some(Regime::General)));
        assert_eq!(at("2022-12-10").map(|r| r.0), Some(Some(Regime::General)));
        assert_eq!(at("2023-01-15").map(|r| r.0), Some(Some(Regime::General)));
        assert_eq!(at("2023-01-16").map(|r| r.0), Some(Some(Regime::Martial)));
        let (regime, legal_ref) = at("2026-06-01").expect("a version on 2026-06-01");
        assert_eq!(regime, Some(Regime::Martial));
        assert!(
            legal_ref.starts_with("ПКУ п. 89 підрозд. 2 розд. XX") && legal_ref.contains("2876-IX"),
            "{legal_ref}"
        );
    }

    #[test]
    fn credit_days_history() {
        // 365 from 29.07.2015, 1095 from 03.12.2017, 365 from 01.01.2022
        let rows: Vec<engine::NormVersion> =
            engine::norms::parse_norm_data(&engine::norm_data!("norms/vat.yaml"), "vat")
                .expect("the data file of the norms of VAT")
                .into_iter()
                .map(|b| b.version)
                .filter(|p| p.code == CREDIT_DAYS.code())
                .collect();
        let at = |day: &str| {
            let day = date(day);
            rows.iter()
                .find(|p| p.valid_from <= day && p.valid_to.is_none_or(|t| t >= day))
                .map(|p| p.value.as_str())
        };
        // The first redaction of п. 198.6 (01.01.2011 – 31.12.2014): 365 days too; 01.01–28.07.2015
        // (Закон № 71-VIII): 180 days for the late-registered tax invoices (C3 (в)).
        assert_eq!(at("2010-12-31"), None);
        assert_eq!(at("2014-12-31"), Some("365"));
        assert_eq!(at("2015-07-28"), Some("180"));
        assert_eq!(at("2015-07-29"), Some("365"));
        assert_eq!(at("2017-12-02"), Some("365"));
        assert_eq!(at("2017-12-03"), Some("1095"));
        assert_eq!(at("2021-12-31"), Some("1095"));
        assert_eq!(at("2022-01-01"), Some("365"));
        assert_eq!(at("2026-11-11"), Some("365"));
        assert_eq!(rows[0].act, "Закон № 2755-VI");
        assert!(rows[1].act.contains("№ 71-VIII"));
        assert!(rows[2].act.contains("№ 643-VIII"));
        assert!(rows[3].legal_ref.contains("№ 2198-VIII") || rows[3].act.contains("№ 2198-VIII"));
        assert!(rows[4].legal_ref.contains("№ 1914-IX") || rows[4].act.contains("№ 1914-IX"));
    }
}
