//! The operations equated to the withdrawal of capital of a Дія Сіті resident on the special
//! conditions, and the deductions from their payment (pure data of the norm, no `ctx`):
//!
//! * [`WithdrawalKind`]: the kinds of операцій, прирівняних до виведення капіталу, by пп. 141.9¹.2
//!   ПКУ (звірено) and the objects of the 18 % rate that п. 136.8 ПКУ excludes from 9 %
//!   (пп. 141.9¹.2.16, 141.9¹.2.17, 141.9¹.3, 141.9¹.4). It is data of the norm, so a correction of
//!   the reading changes only this list; the rate of a kind is [`WithdrawalKind::high_rate`], a
//!   `match` over every kind, so a new kind does not compile until its rate is chosen.
//! * [`Deduction`]: the «у тому числі» rows that the form of the appendix ДІЯ subtracts from the
//!   total row of a payment; they are the fields of the document `closing.capital_withdrawal`.

use crate::model::norms::{
    DIIA_CAPITAL_TAX_RATE, DIIA_CAPITAL_TAX_RATE_HIGH, IMPROPER_ADVANTAGE_CRIME,
    IMPROPER_ADVANTAGE_OFFICIAL,
};
use engine::norms::keys::NormSwitch;
use engine::norms::{Norm, NotInForce};
use engine::typed::FieldEnum;
use kernel::Percent;

/// A kind of operation equated to the withdrawal of capital (п. 135.2, пп. 141.9¹.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WithdrawalKind {
    #[value(code = "DIVIDENDS", label = "Виплата дивідендів")]
    Dividends,
    #[value(
        code = "INTEREST_NONRESIDENT_RELATED",
        label = "Проценти за борговими зобов'язаннями перед пов'язаною особою — нерезидентом (пп. 135.2.1.4, 135.2.1.5 ПКУ)"
    )]
    InterestNonresidentRelated,
    // пп. 135.2.1.4 (a person that is no resident of Дія Сіті on the special conditions, except
    // resident banks) and 135.2.1.5 «б», «в» (a non-resident that is not a related person)
    #[value(
        code = "INTEREST_OTHER",
        label = "Проценти особі, яка не є резидентом Дія Сіті на особливих умовах: резиденту України, крім банку (пп. 135.2.1.4 ПКУ), або непов'язаному нерезиденту (пп. 135.2.1.5 «б», «в» ПКУ)"
    )]
    InterestOther,
    #[value(
        code = "FIN_AID_NONRESIDENT",
        label = "Фінансова допомога особі, яка не є резидентом Дія Сіті на особливих умовах"
    )]
    FinAidNonresident,
    #[value(
        code = "FREE_TRANSFER_NONRESIDENT",
        label = "Безоплатне надання товарів, робіт, послуг особі, яка не є резидентом Дія Сіті на особливих умовах"
    )]
    FreeTransferNonresident,
    #[value(code = "INVESTMENT_ABROAD", label = "Інвестиції за кордон")]
    InvestmentAbroad,
    #[value(
        code = "NONRESIDENT_OVERDUE_365",
        label = "Прострочена понад 365 днів заборгованість нерезидента"
    )]
    NonresidentOverdue365,
    #[value(code = "ROYALTY_EXCESS", label = "Роялті понад встановлену межу")]
    RoyaltyExcess,
    #[value(
        code = "CAPITAL_CONTRIBUTION",
        label = "Внесок до статутного капіталу особи, яка не є резидентом Дія Сіті на особливих умовах (пп. 141.9¹.2.11 ПКУ)"
    )]
    CapitalContribution,
    #[value(
        code = "JOINT_ACTIVITY_CONTRIBUTION",
        label = "Внесок у спільну діяльність особі, яка не є резидентом Дія Сіті на особливих умовах (пп. 141.9¹.2.11 ПКУ)"
    )]
    JointActivityContribution,
    #[value(
        code = "TRUST_MANAGEMENT",
        label = "Кошти, майно в довірче управління особі, яка не є резидентом Дія Сіті на особливих умовах (пп. 141.9¹.2.11 ПКУ)"
    )]
    TrustManagement,
    #[value(
        code = "SINGLE_TAX_PAYMENTS_EXCESS",
        label = "Оплата платникам єдиного податку понад 20 % витрат попереднього року (пп. 141.9¹.2.12 ПКУ)"
    )]
    SingleTaxPaymentsExcess,
    #[value(
        code = "OWN_ACCOUNTS_ABROAD",
        label = "Переказ коштів на власні рахунки за кордоном (пп. 141.9¹.2.13 ПКУ)"
    )]
    OwnAccountsAbroad,
    #[value(
        code = "PENALTIES_RELATED",
        label = "Штрафи, пеня, неустойка, відшкодування збитків пов'язаній особі або платникові податку на прибуток, прибуток якого звільнено від оподаткування (пп. 141.9¹.2.14 ПКУ)"
    )]
    PenaltiesRelated,
    #[value(
        code = "FINANCE_LEASE_NOT_IMPORTED",
        label = "Лізингові платежі нерезиденту за об'єкт, не ввезений в Україну за 365 днів (пп. 137.10.6 ПКУ)"
    )]
    FinanceLeaseNotImported,
    #[value(
        code = "ARM_LENGTH_SALE",
        label = "Продаж нижче ціни «витягнутої руки» — сума перевищення (пп. 141.9¹.2.15, 141.9¹.3 ПКУ, 18 %)"
    )]
    ArmLengthSale,
    #[value(
        code = "ARM_LENGTH_PURCHASE",
        label = "Придбання вище ціни «витягнутої руки» — сума перевищення (пп. 141.9¹.2.15, 141.9¹.3 ПКУ, 18 %)"
    )]
    ArmLengthPurchase,
    #[value(
        code = "IMPROPER_ADVANTAGE_OFFICIAL",
        label = "Операція з метою надання неправомірної вигоди службовій особі (пп. 141.9¹.2.16 ПКУ, 18 %)"
    )]
    ImproperAdvantageOfficial,
    #[value(
        code = "IMPROPER_ADVANTAGE_CRIME",
        label = "Операція з метою неправомірної вигоди під час кримінального правопорушення (пп. 141.9¹.2.17 ПКУ, 18 %)"
    )]
    ImproperAdvantageCrime,
    #[value(
        code = "CFC_ADJUSTED_PROFIT",
        label = "Скоригований прибуток контрольованої іноземної компанії (пп. 141.9¹.4 ПКУ, 18 %)"
    )]
    CfcAdjustedProfit,
    // The rest of пп. 141.9¹.2 (2.2, 2.2¹, 2.3, 2.7 «а», «б», 2.9). For 2.2, 2.2¹, 2.3, 2.9 the
    // base is the excess of the payment over its deductions (пп. 135.2.1.2, 135.2.1.2¹, 135.2.1.3,
    // 135.2.1.11); if no payment is entered, the accountant enters the base.
    #[value(
        code = "PARTICIPANT_EXIT",
        label = "Виплата власнику корпоративних прав у зв'язку з виходом, ліквідацією, зворотним викупом — перевищення над внеском і вартістю придбання (пп. 141.9¹.2.2 ПКУ)"
    )]
    ParticipantExit,
    #[value(
        code = "OWN_SECURITIES_REDEMPTION",
        label = "Погашення або викуп власних цінних паперів, крім акцій, — перевищення над вартістю придбання (пп. 141.9¹.2.2¹ ПКУ)"
    )]
    OwnSecuritiesRedemption,
    #[value(
        code = "JOINT_ACTIVITY_PAYMENT",
        label = "Виплата в межах спільної діяльності — перевищення над внеском (пп. 141.9¹.2.3 ПКУ)"
    )]
    JointActivityPayment,
    #[value(
        code = "LOAN_NOT_CREDITED_NONRESIDENT",
        label = "Погашення нерезиденту боргу за кредитом (позикою), не зарахованим на рахунок в українському банку (пп. 141.9¹.2.7 «а» ПКУ)"
    )]
    LoanNotCreditedNonresident,
    #[value(
        code = "PENALTIES_NONRESIDENT",
        label = "Штрафи, пеня, неустойка, відшкодування збитків нерезиденту — пов'язаній особі або з переліків КМУ (пп. 141.9¹.2.7 «б», 135.2.1.9.2 ПКУ)"
    )]
    PenaltiesNonresident,
    // пп. 135.2.1.9.4: outside its exclusions «а»–«в» (the result received before the payment or
    // within 365 days, the resale abroad, the electronic services by subscription)
    #[value(
        code = "SERVICES_NONRESIDENT",
        label = "Придбання робіт (послуг) у нерезидента, результат яких не отримано за 365 днів, — без виключень пп. 135.2.1.9.4 «а»–«в» (пп. 141.9¹.2.7 «г» ПКУ)"
    )]
    ServicesNonresident,
    #[value(
        code = "COMMISSION_NONRESIDENT",
        label = "Кошти нерезиденту за договором комісії, доручення, агентським — без виключень пп. 135.2.1.11 «а»–«г» (пп. 141.9¹.2.9 ПКУ)"
    )]
    CommissionNonresident,
    #[value(
        code = "OTHER",
        label = "Інша операція, прирівняна до виведення капіталу"
    )]
    Other,
}

impl WithdrawalKind {
    /// The kind of a stored code. A new database keeps only the codes of the list (the typed field
    /// of the document writes them), so an unknown code is a read error, not «Інша операція».
    pub fn of(code: &str) -> engine::prelude::Result<WithdrawalKind> {
        WithdrawalKind::parse(code).ok_or_else(|| {
            engine::prelude::Error::internal(format!(
                "Невідомий код виду операції, прирівняної до виведення капіталу: «{code}»"
            ))
        })
    }

    /// The kind is taxed at the rate of п. 136.1 ПКУ (18 %) instead of 9 %: п. 136.8 ПКУ
    /// «крім підпунктів 141.9¹.2.16, 141.9¹.2.17, 141.9¹.3, 141.9¹.4».
    pub fn high_rate(self) -> bool {
        match self {
            WithdrawalKind::ArmLengthSale
            | WithdrawalKind::ArmLengthPurchase
            | WithdrawalKind::ImproperAdvantageOfficial
            | WithdrawalKind::ImproperAdvantageCrime
            | WithdrawalKind::CfcAdjustedProfit => true,
            WithdrawalKind::Dividends
            | WithdrawalKind::InterestNonresidentRelated
            | WithdrawalKind::InterestOther
            | WithdrawalKind::FinAidNonresident
            | WithdrawalKind::FreeTransferNonresident
            | WithdrawalKind::InvestmentAbroad
            | WithdrawalKind::NonresidentOverdue365
            | WithdrawalKind::RoyaltyExcess
            | WithdrawalKind::CapitalContribution
            | WithdrawalKind::JointActivityContribution
            | WithdrawalKind::TrustManagement
            | WithdrawalKind::SingleTaxPaymentsExcess
            | WithdrawalKind::OwnAccountsAbroad
            | WithdrawalKind::PenaltiesRelated
            | WithdrawalKind::FinanceLeaseNotImported
            | WithdrawalKind::ParticipantExit
            | WithdrawalKind::OwnSecuritiesRedemption
            | WithdrawalKind::JointActivityPayment
            | WithdrawalKind::LoanNotCreditedNonresident
            | WithdrawalKind::PenaltiesNonresident
            | WithdrawalKind::ServicesNonresident
            | WithdrawalKind::CommissionNonresident
            | WithdrawalKind::Other => false,
        }
    }

    /// The switch that makes the kind an object of the tax, with the provision its date comes from:
    /// for the kinds of «неправомірна вигода» (пп. 141.9¹.2.16, 141.9¹.2.17 ПКУ, Закон № 4112-IX).
    /// `None` means the kind is an object for as long as the tax exists (from 01.01.2022).
    pub fn object_switch(self) -> Option<(NormSwitch, &'static str)> {
        match self {
            WithdrawalKind::ImproperAdvantageOfficial => Some((
                IMPROPER_ADVANTAGE_OFFICIAL,
                "п. 74-1 підрозд. 10 розд. XX ПКУ",
            )),
            WithdrawalKind::ImproperAdvantageCrime => {
                Some((IMPROPER_ADVANTAGE_CRIME, "п. 74-1 підрозд. 10 розд. XX ПКУ"))
            }
            WithdrawalKind::Dividends
            | WithdrawalKind::InterestNonresidentRelated
            | WithdrawalKind::InterestOther
            | WithdrawalKind::FinAidNonresident
            | WithdrawalKind::FreeTransferNonresident
            | WithdrawalKind::InvestmentAbroad
            | WithdrawalKind::NonresidentOverdue365
            | WithdrawalKind::RoyaltyExcess
            | WithdrawalKind::CapitalContribution
            | WithdrawalKind::JointActivityContribution
            | WithdrawalKind::TrustManagement
            | WithdrawalKind::SingleTaxPaymentsExcess
            | WithdrawalKind::OwnAccountsAbroad
            | WithdrawalKind::PenaltiesRelated
            | WithdrawalKind::FinanceLeaseNotImported
            | WithdrawalKind::ParticipantExit
            | WithdrawalKind::OwnSecuritiesRedemption
            | WithdrawalKind::JointActivityPayment
            | WithdrawalKind::LoanNotCreditedNonresident
            | WithdrawalKind::PenaltiesNonresident
            | WithdrawalKind::ServicesNonresident
            | WithdrawalKind::CommissionNonresident
            | WithdrawalKind::ArmLengthSale
            | WithdrawalKind::ArmLengthPurchase
            | WithdrawalKind::CfcAdjustedProfit
            | WithdrawalKind::Other => None,
        }
    }

    /// The dated rate norm of the kind: `closing.diia_capital_tax_rate_high` (18 %, п. 136.1 ПКУ)
    /// for [`WithdrawalKind::high_rate`], `closing.diia_capital_tax_rate` (9 %, п. 136.8) for the
    /// others. Both are «не діє» before 01.01.2022 (Закон № 1946-IX), when the tax did not exist.
    pub fn rate_norm(self) -> Norm<Percent, NotInForce> {
        if self.high_rate() {
            DIIA_CAPITAL_TAX_RATE_HIGH
        } else {
            DIIA_CAPITAL_TAX_RATE
        }
    }

    /// The legal basis of the kind's rate (the paragraphs of the Tax Code).
    pub fn rate_basis(self) -> &'static str {
        if self.high_rate() {
            "п. 136.1, п. 136.8 ПКУ"
        } else {
            "п. 136.8 ПКУ"
        }
    }
}

/// A deduction from the whole payment of a kind: one of the «у тому числі» rows of the appendix ДІЯ
/// that the form subtracts from the total row. Each is a field of the document
/// `closing.capital_withdrawal` (`deduction…`); the rows of a kind are in its
/// [`crate::queries::capital_tax::DiaRow::deductions`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Deduction {
    /// deductionResident: «У т. ч. резиденту Дія Сіті на особливих умовах» (Рядок 1.1, 3.1, 7.1, 11.1, 14.1, 18.1, 24.1, 28.9).
    Resident,
    /// deductionPerson: «У т. ч. фізичній особі (п. 170.2 ПКУ)» (Рядок 3.2, 7.2, 28.8).
    Person,
    /// deductionDividendShares: «Дивіденди акціями без зміни часток» (Рядок 1.2).
    DividendShares,
    /// deductionDeemedDividends: «Прирівняні до дивідендів» (Рядок 1.3).
    DeemedDividends,
    /// deductionBanks: «Банкам-резидентам» (Рядок 14.3).
    Banks,
    /// deductionNonprofit: «Неприбутковим організаціям» (Рядок 16.1, 18.4).
    Nonprofit,
    /// deductionAdvertising: «Рекламні заходи» (Рядок 16.2).
    Advertising,
    /// deductionPersonalIncome: «Оподатковується ПДФО» (Рядок 16.3, 18.6).
    PersonalIncome,
    /// deductionFringeBenefits: «Додаткові блага спеціалістам» (Рядок 16.4).
    FringeBenefits,
    /// deductionPension: «Пенсійні внески і страхування» (Рядок 16.5).
    Pension,
    /// deductionSpecialistLoan: «Поворотна допомога спеціалісту» (Рядок 18.5).
    SpecialistLoan,
    /// deductionForgivenDebt: «Прощений борг фізособи» (Рядок 18.7).
    ForgivenDebt,
    /// deductionIrrevocableAid: «Безповоротна допомога (пп. 14.1.257)» (Рядок 18.8).
    IrrevocableAid,
    /// deductionMembership: «Внески до міжнародних організацій» (Рядок 18.9).
    Membership,
    /// deductionPaidWithin365: «Оплата в межах 365 днів» (Рядок 24.3).
    PaidWithin365,
    /// deductionProfitTaxPayers: «Платникам податку на прибуток» (Рядок 24.4).
    ProfitTaxPayers,
    /// deductionPermanentEstablishment: «Постійному представництву нерезидента» (Рядок 28.7).
    PermanentEstablishment,
    /// deductionContribution: «Вартість внеску» (Рядок 4 (внесок до статутного капіталу) або 12 (надане у спільну діяльність) додатка ДІЯ).
    Contribution,
    /// deductionAcquisition: «Вартість придбання» (Рядок 5 (акції, частки) або 8 (цінні папери, розрахунки в Україні) додатка ДІЯ).
    Acquisition,
    /// deductionAcquisitionAbroad: «Вартість придбання (розрахунки не в Україні)» (Рядок 9 додатка ДІЯ).
    AcquisitionAbroad,
    /// deductionNonresidentFunds: «Кошти (майно) нерезидента, що повертаються» (Рядок 26.1 додатка ДІЯ).
    NonresidentFunds,
    /// deductionPurchases: «Закуплено за дорученням нерезидента» (Рядок 26.2 додатка ДІЯ).
    Purchases,
    /// deductionSales: «Виручка від продажу майна нерезидента» (Рядок 26.3 додатка ДІЯ).
    Sales,
    /// deductionSecurities: «Кошти нерезидента за цінні папери» (Рядок 26.4 додатка ДІЯ).
    Securities,
}

impl Deduction {
    /// All deductions, in the order of the document's fields.
    pub const ALL: [Deduction; 24] = [
        Deduction::Resident,
        Deduction::Person,
        Deduction::DividendShares,
        Deduction::DeemedDividends,
        Deduction::Banks,
        Deduction::Nonprofit,
        Deduction::Advertising,
        Deduction::PersonalIncome,
        Deduction::FringeBenefits,
        Deduction::Pension,
        Deduction::SpecialistLoan,
        Deduction::ForgivenDebt,
        Deduction::IrrevocableAid,
        Deduction::Membership,
        Deduction::PaidWithin365,
        Deduction::ProfitTaxPayers,
        Deduction::PermanentEstablishment,
        Deduction::Contribution,
        Deduction::Acquisition,
        Deduction::AcquisitionAbroad,
        Deduction::NonresidentFunds,
        Deduction::Purchases,
        Deduction::Sales,
        Deduction::Securities,
    ];

    /// The field label.
    pub fn label(self) -> &'static str {
        match self {
            Deduction::Resident => "У т. ч. резиденту Дія Сіті на особливих умовах",
            Deduction::Person => "У т. ч. фізичній особі (п. 170.2 ПКУ)",
            Deduction::DividendShares => "Дивіденди акціями без зміни часток",
            Deduction::DeemedDividends => "Прирівняні до дивідендів",
            Deduction::Banks => "Банкам-резидентам",
            Deduction::Nonprofit => "Неприбутковим організаціям",
            Deduction::Advertising => "Рекламні заходи",
            Deduction::PersonalIncome => "Оподатковується ПДФО",
            Deduction::FringeBenefits => "Додаткові блага спеціалістам",
            Deduction::Pension => "Пенсійні внески і страхування",
            Deduction::SpecialistLoan => "Поворотна допомога спеціалісту",
            Deduction::ForgivenDebt => "Прощений борг фізичної особи",
            Deduction::IrrevocableAid => "Безповоротна допомога (пп. 14.1.257)",
            Deduction::Membership => "Внески до міжнародних організацій",
            Deduction::PaidWithin365 => "Оплата в межах 365 днів",
            Deduction::ProfitTaxPayers => "Платникам податку на прибуток",
            Deduction::PermanentEstablishment => "Постійному представництву нерезидента",
            Deduction::Contribution => "Вартість внеску",
            Deduction::Acquisition => "Вартість придбання",
            Deduction::AcquisitionAbroad => "Вартість придбання (розрахунки не в Україні)",
            Deduction::NonresidentFunds => "Кошти (майно) нерезидента, що повертаються",
            Deduction::Purchases => "Закуплено за дорученням нерезидента",
            Deduction::Sales => "Виручка від продажу майна нерезидента",
            Deduction::Securities => "Кошти нерезидента за цінні папери",
        }
    }

    /// The hint of the field: the rows of the appendix ДІЯ.
    pub fn hint(self) -> &'static str {
        match self {
            Deduction::Resident => "Рядок 1.1, 3.1, 7.1, 11.1, 14.1, 18.1, 24.1, 28.9",
            Deduction::Person => "Рядок 3.2, 7.2, 28.8",
            Deduction::DividendShares => "Рядок 1.2",
            Deduction::DeemedDividends => "Рядок 1.3",
            Deduction::Banks => "Рядок 14.3",
            Deduction::Nonprofit => "Рядок 16.1, 18.4",
            Deduction::Advertising => "Рядок 16.2",
            Deduction::PersonalIncome => "Рядок 16.3, 18.6",
            Deduction::FringeBenefits => "Рядок 16.4",
            Deduction::Pension => "Рядок 16.5",
            Deduction::SpecialistLoan => "Рядок 18.5",
            Deduction::ForgivenDebt => "Рядок 18.7",
            Deduction::IrrevocableAid => "Рядок 18.8",
            Deduction::Membership => "Рядок 18.9",
            Deduction::PaidWithin365 => "Рядок 24.3",
            Deduction::ProfitTaxPayers => "Рядок 24.4",
            Deduction::PermanentEstablishment => "Рядок 28.7",
            Deduction::Contribution => {
                "Рядок 4 (внесок до статутного капіталу) або 12 (надане у спільну діяльність) додатка ДІЯ"
            }
            Deduction::Acquisition => {
                "Рядок 5 (акції, частки) або 8 (цінні папери, розрахунки в Україні) додатка ДІЯ"
            }
            Deduction::AcquisitionAbroad => "Рядок 9 додатка ДІЯ",
            Deduction::NonresidentFunds => "Рядок 26.1 додатка ДІЯ",
            Deduction::Purchases => "Рядок 26.2 додатка ДІЯ",
            Deduction::Sales => "Рядок 26.3 додатка ДІЯ",
            Deduction::Securities => "Рядок 26.4 додатка ДІЯ",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kinds of the rate 18 % (п. 136.8 ПКУ excludes пп. 141.9¹.2.16, 141.9¹.2.17, 141.9¹.3,
    /// 141.9¹.4), code by code; an unknown code is an error.
    #[test]
    fn the_high_rate_kinds() {
        let high: Vec<&str> = WithdrawalKind::OPTIONS
            .iter()
            .map(|(code, _)| *code)
            .filter(|code| WithdrawalKind::of(code).is_ok_and(WithdrawalKind::high_rate))
            .collect();
        assert_eq!(
            high,
            [
                "ARM_LENGTH_SALE",
                "ARM_LENGTH_PURCHASE",
                "IMPROPER_ADVANTAGE_OFFICIAL",
                "IMPROPER_ADVANTAGE_CRIME",
                "CFC_ADJUSTED_PROFIT",
            ]
        );
        assert!(WithdrawalKind::of("unknown").is_err());
    }
}

/// Which nonresidents the interest and penalty kinds of пп. 135.2.1.5, 135.2.1.9.2 ПКУ name,
/// depending on the edition of пп. 135.2.1 (Закон № 3813-IX, розд. II п. 1 абз. 5, з 01.01.2025).
/// This is the text of the warning, not part of the calculation (the accountant classifies the
/// counterparty).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NonresidentLists {
    /// To 31.12.2024: the states of пп. «в» пп. 39.2.1.1 and пп. 39.2.1.2, and the nonresidents of
    /// пп. «г» пп. 39.2.1.1.
    V2022,
    /// From 01.01.2025: the states of пп. 39.2.1.2 and the nonresidents whose legal form is in the
    /// list of пп. 39.2.1.2-1.
    V2025,
}

impl NonresidentLists {
    /// The wording of the edition for the warning.
    pub fn text(self) -> &'static str {
        match self {
            NonresidentLists::V2022 => {
                "нерезиденти з держав (територій) переліків за пп. «в» пп. 39.2.1.1 і пп. 39.2.1.2 ПКУ та нерезиденти за пп. «г» пп. 39.2.1.1 (ред. до 01.01.2025)"
            }
            NonresidentLists::V2025 => {
                "нерезиденти з держав (територій) переліку за пп. 39.2.1.2 ПКУ та нерезиденти, організаційно-правова форма яких включена до переліку за пп. 39.2.1.2-1 (ред. Закону № 3813-IX з 01.01.2025)"
            }
        }
    }
}

impl WithdrawalKind {
    /// Whether the kind names the nonresidents on the lists of пп. 135.2.1.5 / 135.2.1.9.2 ПКУ.
    pub fn names_listed_nonresidents(self) -> bool {
        matches!(
            self,
            WithdrawalKind::InterestNonresidentRelated | WithdrawalKind::PenaltiesNonresident
        )
    }
}

/// The error for a withdrawal of capital dated before 01.01.2022: the tax on withdrawn capital did
/// not exist yet (Закон № 1946-IX, п. 136.8, пп. 137.10 ПКУ), so the rates are «не діє» before that
/// date.
pub fn before_capital_tax(date: chrono::NaiveDate) -> engine::Error {
    engine::Error::business(before_capital_tax_text(date))
}

/// The text of [`before_capital_tax`], also used as the error on the document's date field.
pub fn before_capital_tax_text(date: chrono::NaiveDate) -> String {
    format!(
        "Податку на виведений капітал на {} не було: його запроваджено з 01.01.2022 для резидентів Дія Сіті (Закон № 1946-IX, п. 136.8 ПКУ)",
        kernel::format_date_ua(date)
    )
}
