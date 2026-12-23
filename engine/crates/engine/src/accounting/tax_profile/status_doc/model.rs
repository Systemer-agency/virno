//! The structure of the core «Податковий статус»: the header [`TaxStatusHeader`] holds the system,
//! the group and the rate, the VAT status with the date of the registration, the large taxpayer,
//! and the dates of the state registration and of the termination. The module `fop` keeps the part
//! of a single tax payer (the rate of the groups 1–2, the exemptions, the kinds of activity) as its
//! extension of the document (`ByCap<…>`).
//!
//! The codes match those of the older `mod-fop` document (`fop.tax_status`), so requests and cases
//! use the same values.

use crate::meta::Condition;
use chrono::NaiveDate;

use crate::platform::typed::{DocFields, FieldEnum};

crate::document_kind!(
    /// «Податковий статус» of every organization.
    pub TaxStatus = "tax_status"
);
crate::typed_document!(TaxStatus => header = TaxStatusHeader, tables = crate::typed::NoTables);

/// Taxation system (the field `system` of «Податковий статус»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum System {
    /// Спрощена система (єдиний податок).
    #[value(code = "SINGLE", label = "Спрощена (єдиний податок)")]
    Single,
    /// Загальна система.
    #[value(code = "GENERAL", label = "Загальна")]
    General,
}

/// Group of the single tax (п. 291.4 ПКУ). The 4th group is not a system of an organization.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Group {
    #[value(code = "1", label = "Група 1")]
    G1,
    #[value(code = "2", label = "Група 2")]
    G2,
    #[value(code = "3", label = "Група 3")]
    G3,
}

impl Group {
    pub fn number(self) -> u8 {
        match self {
            Group::G1 => 1,
            Group::G2 => 2,
            Group::G3 => 3,
        }
    }

    /// Groups 1 and 2 pay a fixed monthly rate (п. 293.2 ПКУ).
    pub fn is_fixed(self) -> bool {
        matches!(self, Group::G1 | Group::G2)
    }

    /// `organization.taxSystem` of the group.
    pub fn tax_system(self) -> &'static str {
        match self {
            Group::G1 => "SINGLE_1",
            Group::G2 => "SINGLE_2",
            Group::G3 => "SINGLE_3",
        }
    }
}

/// The rate of the single tax of the 3rd group that the payer chose (пп. 1, 2 п. 293.3 ПКУ): with
/// the VAT paid separately or with the VAT included in the single tax. The code names the choice,
/// not the percentage, which is the norm on the date (in 2015 the same choices meant 2 % and 4 %).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ThirdGroupRate {
    #[value(code = "WITHOUT_VAT", label = "Ставка неплатника ПДВ (п. 293.3 ПКУ)")]
    Five,
    #[value(code = "WITH_VAT", label = "Ставка платника ПДВ (п. 293.3 ПКУ)")]
    Three,
    /// The special regime of the martial law (п. 9 підрозд. 8 розд. XX ПКУ, 01.04.2022–31.07.2023):
    /// 2 % of the income, a month as the tax period, without the VAT, on an application.
    #[value(
        code = "TWO_PERCENT",
        label = "Ставка воєнного стану (п. 9 підрозд. 8 розд. XX ПКУ)"
    )]
    Two,
}

impl ThirdGroupRate {
    /// The rate of the core profile ([`super::super::Rate3`]).
    pub fn rate3(self) -> super::super::Rate3 {
        match self {
            ThirdGroupRate::Three => super::super::Rate3::Vat3,
            ThirdGroupRate::Five => super::super::Rate3::NoVat5,
            ThirdGroupRate::Two => super::super::Rate3::Martial2,
        }
    }
}

/// The VAT reporting period of the status (п. 202.1, 202.3 ПКУ), a field of the document. A legal
/// entity has only the month; from 01.01.2027 a ФОП — платник ПДВ may choose the quarter (Закон
/// № 5064-IX). A return reads [`crate::accounting::tax_profile::vat_period::VatPeriod`], built from
/// the profile.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatPeriodChoice {
    #[value(code = "MONTH", label = "Календарний місяць (п. 202.1 ПКУ)")]
    Month,
    #[value(code = "QUARTER", label = "Календарний квартал (п. 202.3 ПКУ)")]
    Quarter,
}

/// The reason of a document «Податковий статус».
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StatusReason {
    #[value(code = "INITIAL", label = "Стан на початок ведення обліку в програмі")]
    Initial,
    #[value(code = "REGISTRATION", label = "Державна реєстрація")]
    Registration,
    #[value(
        code = "SYSTEM_CHANGE",
        label = "Перехід на іншу систему оподаткування"
    )]
    SystemChange,
    #[value(code = "GROUP_CHANGE", label = "Зміна групи")]
    GroupChange,
    #[value(code = "RATE_CHANGE", label = "Зміна ставки")]
    RateChange,
    #[value(code = "VAT_REGISTRATION", label = "Реєстрація платником ПДВ")]
    VatRegistration,
    #[value(
        code = "VAT_CANCELLATION",
        label = "Анулювання реєстрації платника ПДВ"
    )]
    VatCancellation,
    #[value(
        code = "LARGE_TAXPAYER",
        label = "Зміна статусу великого платника податків"
    )]
    LargeTaxpayer,
    #[value(
        code = "FORCED_TRANSITION",
        label = "Обов'язковий перехід (перевищення ліміту, порушення умов)"
    )]
    ForcedTransition,
    #[value(code = "TERMINATION", label = "Припинення діяльності")]
    Termination,
    #[value(code = "EXEMPTION_CHANGE", label = "Зміна пільг і звільнень")]
    ExemptionChange,
    /// A change of the kinds of activity alone, from any date: the rule of the first day of a
    /// quarter reads the difference between the statuses (a change of the group or the rate), not
    /// the reason. For the application to the register of single tax payers, п. 298.5 ПКУ gives the
    /// payers of the groups 1–2 until the 20th of the month after the month of the change; the 3rd
    /// group files under п. 298.6, with the return for the period (read in a secondary copy of
    /// ст. 298 on 09.12.2026; unverified: check in the official text whether п. 298.6 covers a
    /// change of the activities of group 3).
    #[value(
        code = "KVED_CHANGE",
        label = "Зміна видів діяльності",
        hint = "З будь-якої дати. Платник груп 1–2 подає заяву про зміни до реєстру платників єдиного податку не пізніше 20 числа місяця, наступного за місяцем змін (п. 298.5 ПКУ)"
    )]
    KvedChange,
    /// A change of the VAT reporting period of a ФОП — платник ПДВ (п. 202.3 ПКУ, ред. Закону
    /// № 5064-IX, з 01.01.2027): from the first day of a calendar quarter, on an application filed
    /// 15 calendar days before it, no more than once a year.
    #[value(
        code = "VAT_PERIOD_CHANGE",
        label = "Зміна звітного періоду з ПДВ",
        hint = "Лише для ФОП — платника ПДВ, з 01.01.2027: з першого числа кварталу; заяву подають за 15 календарних днів до початку кварталу, не частіше одного разу на рік (п. 202.3 ПКУ)"
    )]
    VatPeriodChange,
}

impl StatusReason {
    /// A change of the system, the group or the rate, a forced transition or the termination:
    /// the declaration of the single tax of the year is quarterly.
    pub fn is_a_change(self) -> bool {
        match self {
            StatusReason::SystemChange
            | StatusReason::GroupChange
            | StatusReason::RateChange
            | StatusReason::ForcedTransition
            | StatusReason::Termination => true,
            StatusReason::Initial
            | StatusReason::Registration
            | StatusReason::VatRegistration
            | StatusReason::VatCancellation
            | StatusReason::LargeTaxpayer
            | StatusReason::ExemptionChange
            | StatusReason::KvedChange
            | StatusReason::VatPeriodChange => false,
        }
    }
}

/// The header of «Податковий статус»: the status from the document date.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct TaxStatusHeader {
    #[field(label = "Підстава", default_value(serde_json::json!(StatusReason::Initial.code())))]
    pub reason: StatusReason,
    #[field(
        label = "Система оподаткування",
        default_value(serde_json::json!(System::General.code())),
        facet = "Податки"
    )]
    pub system: System,
    #[field(label = "Група", facet = "Податки")]
    pub group: Option<Group>,
    #[field(label = "Ставка групи 3", facet = "Податки")]
    pub rate: Option<ThirdGroupRate>,
    /// `explicit`: the register keeps `false` as the document has it.
    #[field(
        label = "Платник ПДВ",
        default_value(serde_json::json!(false)),
        facet = "Податки",
        explicit
    )]
    pub vat_payer: bool,
    /// The date of the registration as a VAT payer in the register (ст. 183 ПКУ): the payer status
    /// counts from it, even if it is before the start of the accounting (the overdraft of a new
    /// payer, п. 200¹.3 ПКУ).
    #[field(label = "Дата реєстрації платником ПДВ", facet = "Податки")]
    pub vat_registered_on: Option<NaiveDate>,
    /// The VAT reporting period (п. 202.1, 202.3 ПКУ); blank means the month.
    #[field(
        label = "Звітний період з ПДВ",
        default_value(serde_json::json!(VatPeriodChoice::Month.code())),
        hint = "Квартал може обрати лише ФОП — платник ПДВ, з 01.01.2027 (п. 202.3 ПКУ). Зміна — з першого числа кварталу",
        facet = "Звітний період з ПДВ",
        visible_when(Condition::field_in(Self::F.vat_payer, &["true"]))
    )]
    pub vat_period: Option<VatPeriodChoice>,
    /// The date of the application choosing the VAT reporting period (п. 202.3 ПКУ). The rules for
    /// a change read it: 15 calendar days before the quarter, once a year.
    #[field(
        label = "Дата заяви про обрання звітного періоду з ПДВ",
        hint = "Для зміни звітного періоду: заяву подають за 15 календарних днів до початку кварталу; новозареєстрований платник — протягом 15 календарних днів з дня реєстрації (п. 202.3 ПКУ)",
        facet = "Звітний період з ПДВ",
        visible_when(Condition::field_in(Self::F.vat_payer, &["true"]))
    )]
    pub vat_period_applied_on: Option<NaiveDate>,
    /// A large taxpayer (пп. 14.1.24 ПКУ): a status by the decision of the ДПС, not a choice of
    /// the accounting policy.
    #[field(
        label = "Великий платник податків",
        default_value(serde_json::json!(false)),
        facet = "Податки",
        explicit
    )]
    pub large_taxpayer: bool,
    #[field(label = "Дата державної реєстрації", facet = "Строки")]
    pub registration_date: Option<NaiveDate>,
    #[field(label = "Дата припинення", facet = "Строки")]
    pub termination_date: Option<NaiveDate>,
}
