//! «Операція з виведення капіталу (Дія Сіті)» (`closing.capital_withdrawal`): one operation of a
//! Дія Сіті resident on the special conditions that is an object of the tax on withdrawn capital
//! (п. 135.2, п. 141.9¹ ПКУ). The header holds the kind, the counterparty, the basis document, the
//! base, the rate (a dated norm by the kind: 9 %, or 18 % for the objects п. 136.8 excludes), the
//! tax on the income of a non-resident that reduces the tax (п. 141.4 ПКУ, column 5 of the appendix
//! ДІЯ) and the tax.
//!
//! The reduction never exceeds the tax of the operation (пп. 137.10.1 абз. 2 ПКУ): the register
//! keeps the used part `min(credit, base × rate)` ([`used_credit`]), so the appendix ДІЯ, which
//! sums the operations by kind, gives the same tax as the entries.
//!
//! Posting on the date of the operation writes Дт 981 Кт 641 (subconto «Податок на прибуток»), or
//! Дт 443 by the policy option `capitalTaxCharge`, and the register
//! `closing.capital_withdrawal_tax`.
//!
//! **The dividends**: the object is the dividends «які виплачуються» (пп. 135.2.1.1), and the
//! liability arises in the year «сплачено кошти» (пп. 137.10.4.1), so it follows the date of the
//! **payment**, not of the decision. The base is the dividends paid before the ПДФО and the
//! military levy withheld from them (пп. 135.2.1.1: «дивідендів, які виплачуються»; пп. 170.5.4:
//! the taxes are withheld from the dividends). The document is entered «на підставі» the money
//! payment (Дт 671 Кт 311 / 301). It takes the date of the payment, the kind «Виплата дивідендів»,
//! the participant, the whole payment (row 1 of the appendix ДІЯ) and the base. The base is the
//! part of the accrued dividends that the payment settles, less the reduction by the object of the
//! year of the profit if that year had a part on the general conditions (ПКУ абз. 2 п. 60 підрозд.
//! 4 розд. XX; once for all the payments of that profit). It comes from the port `DividendPayments`
//! of the finance module: a partial payment gives only its part; without the document of the
//! accrual, the base is the amount paid; without the port, the concept is absent and no payment
//! pays dividends. The rule `closing.dividends_paid_capital_tax` warns of a payment of dividends by
//! a resident on the special conditions without this document.
//!
//! **The whole payment and the deductions** (the form of the appendix ДІЯ): for the exit of a
//! participant (2.2), the redemption of own securities (2.2¹), the joint activity (2.3) and the
//! commission of a non-resident (2.9), the base is the excess of the payment over the contribution
//! (the cost of acquisition, the funds of the non-resident). The document holds the whole payment
//! (`payment`, the total row 3 / 7 / 11 / 26) and the deductions (rows 3.1–5, 7.1–9, 11.1–12,
//! 26.1–26.4, [`DEDUCTIONS`]); the base is computed as the «позитивне значення» of the difference.
//! Without `payment`, the base is entered directly. Example: payment 100 000,00, contribution
//! 30 000,00 → base 70 000,00, tax 6 300,00.
//!
//! One operation that is an object under several kinds is taxed once, by the largest base (ПКУ
//! п. 141.11: «оподатковується один раз за максимальною базою оподаткування», for the grounds of
//! пп. 141.9¹.2.1–141.9¹.2.14; checked against the source). So a second posted document on the same
//! basis document is rejected (1006), with the way to change the first one.

pub mod print {
    pub mod capital_withdrawal_certificate;
}

use crate::rules::notices::ClosingDocNotice;
use engine::acc;
use engine::caps::refs::{MoneyPaymentBank, MoneyPaymentCash};
use engine::document::BasedOnCheck;
use engine::kinds::{Counterparty, Tax};
use engine::links::Executes;
use engine::meta::Condition;
use engine::notice::Notice;
use engine::ports::DividendPayment;
use engine::prelude::*;
use engine::typed::{
    AnyDoc, ByCap, CapSource, DocDraft, DocFields, DocInvariants, DocTotals, FieldId, FieldSet,
    FromBasis, Kind, Link, NoFields, Ref, RegisterRecord, Remainder, Taken, TypedRow,
};
use kernel::Percent;

use crate::domain::format::money;
use crate::model::MODULE;
use crate::model::policy::ClosingPolicy;
use crate::queries::capital_tax::{
    CAPITAL_TAX_SOURCE, Deduction, WithdrawalKind, base_of_payment, deduction_kinds, dia_row,
    payment_kinds, payment_of, rate_of, tax_of, used_credit,
};
use crate::registers::capital_withdrawal_tax::CapitalTaxRecord;

engine::document_kind!(
    /// «Операція з виведення капіталу (Дія Сіті)».
    pub CapitalWithdrawal = "closing.capital_withdrawal"
);
engine::typed_document!(
    CapitalWithdrawal => header = WithdrawalHeader, totals = WithdrawalTotals
);

/// The codes of kinds, for a condition of the form.
fn codes(kinds: &[WithdrawalKind]) -> Vec<&'static str> {
    kinds.iter().map(|k| k.code()).collect()
}

/// The header of the operation: its kind, the recipient, the basis document, the payment with
/// its deductions, the base, the rate, the credit of п. 141.4 ПКУ and the tax.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WithdrawalHeader {
    #[field(
        label = "Вид операції",
        default_value(json!(WithdrawalKind::Dividends.code())),
        hint = "Операція з виведення капіталу (Дія Сіті) (п. 135.2 ПКУ)",
        // The column «Вид операції» of the journals (`doc.list` `operation$`).
        meta = |f: engine::meta::FieldMeta| f.role(engine::meta::FieldRole::Operation)
    )]
    pub kind: WithdrawalKind,
    /// The person the operation pays (provides) the capital to: its role follows the
    /// kind of the operation ([`crate::model::roles::withdrawal_role`]).
    #[field(
        label = "Контрагент",
        party(
            by = Self::F.kind,
            roles = crate::model::roles::withdrawal_role,
            settles
        )
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(
        key,
        label = "Документ-підстава",
        hint = "Виплата, переказ, акт: одна операція оподатковується один раз — за максимальною базою (п. 141.11 ПКУ)",
        meta = basis_choice
    )]
    pub basis: Option<Link<Executes, AnyDoc>>,
    #[field(
        label = "Сума виплати",
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(Self::F.kind, &codes(&payment_kinds()))),
        hint = "Загальний рядок додатка ДІЯ; база = виплата мінус вирахування"
    )]
    pub payment: Option<Amount>,
    #[field(flatten)]
    pub deductions: WithdrawalDeductions,
    #[field(
        label = "Зменшення на об'єкт оподаткування року прибутку",
        read_only,
        computed,
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(Self::F.kind, &[WithdrawalKind::Dividends.code()])),
        hint = "Дивіденди з прибутку року на загальних умовах: база — лише перевищення над об'єктом оподаткування того року, один раз за всіма виплатами (п. 60 підрозд. 4 розд. XX ПКУ). Рахується з рішень про дивіденди"
    )]
    pub pre_transition_reduction: Option<Amount>,
    #[field(
        label = "База оподаткування",
        hint = "Сума виплати (вартість майна, робіт, послуг) за операцією, грн; для контрольованої операції — сума коригування до ціни «витягнутої руки» (пп. 141.9¹.3 ПКУ)"
    )]
    pub base: Amount,
    #[field(
        label = "Ставка податку, %",
        ctor = decimal,
        read_only,
        hint = "Береться з норм законодавства на дату документа за видом операції"
    )]
    pub rate_percent: Option<Percent>,
    #[field(
        label = "Податок на доходи нерезидента, що зменшує податок",
        hint = "Нарахований (сплачений) за п. 141.4 ПКУ з цієї виплати — графа 5 додатка ДІЯ; зменшує податок операції не більше ніж на його суму (пп. 137.10.1 ПКУ)"
    )]
    pub nonresident_tax: Option<Amount>,
    #[field(
        label = "Податок на виведений капітал",
        read_only,
        hint = "Рахується: база оподаткування × ставка мінус податок на доходи нерезидента, не менше нуля"
    )]
    pub tax: Option<Amount>,
}

/// The basis document. For dividends, the picker offers the payments of dividends; «Показати всі»
/// lifts that filter, because another document can still be a basis.
fn basis_choice(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::value(&format!("@{}", DIVIDEND_PAYMENTS.code), json!(true))
            .soft()
            .when(Condition::field_in(
                WithdrawalHeader::F.kind,
                &[WithdrawalKind::Dividends.code()],
            ))
            .message("{value} не виплачує дивідендів (Дт 671)"),
    )
}

/// The deductions of the whole payment: the «у тому числі» rows of the appendix ДІЯ the form
/// subtracts from the total row, each shown for the kinds whose row has it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WithdrawalDeductions {
    #[field(
        label = Deduction::Resident.label(),
        hint = Deduction::Resident.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Resident))))
    )]
    pub deduction_resident: Option<Amount>,
    #[field(
        label = Deduction::Person.label(),
        hint = Deduction::Person.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Person))))
    )]
    pub deduction_person: Option<Amount>,
    #[field(
        label = Deduction::DividendShares.label(),
        hint = Deduction::DividendShares.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::DividendShares))))
    )]
    pub deduction_dividend_shares: Option<Amount>,
    #[field(
        label = Deduction::DeemedDividends.label(),
        hint = Deduction::DeemedDividends.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::DeemedDividends))))
    )]
    pub deduction_deemed_dividends: Option<Amount>,
    #[field(
        label = Deduction::Banks.label(),
        hint = Deduction::Banks.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Banks))))
    )]
    pub deduction_banks: Option<Amount>,
    #[field(
        label = Deduction::Nonprofit.label(),
        hint = Deduction::Nonprofit.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Nonprofit))))
    )]
    pub deduction_nonprofit: Option<Amount>,
    #[field(
        label = Deduction::Advertising.label(),
        hint = Deduction::Advertising.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Advertising))))
    )]
    pub deduction_advertising: Option<Amount>,
    #[field(
        label = Deduction::PersonalIncome.label(),
        hint = Deduction::PersonalIncome.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::PersonalIncome))))
    )]
    pub deduction_personal_income: Option<Amount>,
    #[field(
        label = Deduction::FringeBenefits.label(),
        hint = Deduction::FringeBenefits.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::FringeBenefits))))
    )]
    pub deduction_fringe_benefits: Option<Amount>,
    #[field(
        label = Deduction::Pension.label(),
        hint = Deduction::Pension.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Pension))))
    )]
    pub deduction_pension: Option<Amount>,
    #[field(
        label = Deduction::SpecialistLoan.label(),
        hint = Deduction::SpecialistLoan.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::SpecialistLoan))))
    )]
    pub deduction_specialist_loan: Option<Amount>,
    #[field(
        label = Deduction::ForgivenDebt.label(),
        hint = Deduction::ForgivenDebt.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::ForgivenDebt))))
    )]
    pub deduction_forgiven_debt: Option<Amount>,
    #[field(
        label = Deduction::IrrevocableAid.label(),
        hint = Deduction::IrrevocableAid.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::IrrevocableAid))))
    )]
    pub deduction_irrevocable_aid: Option<Amount>,
    #[field(
        label = Deduction::Membership.label(),
        hint = Deduction::Membership.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Membership))))
    )]
    pub deduction_membership: Option<Amount>,
    #[field(
        label = Deduction::PaidWithin365.label(),
        hint = Deduction::PaidWithin365.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::PaidWithin365))))
    )]
    pub deduction_paid_within365: Option<Amount>,
    #[field(
        label = Deduction::ProfitTaxPayers.label(),
        hint = Deduction::ProfitTaxPayers.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::ProfitTaxPayers))))
    )]
    pub deduction_profit_tax_payers: Option<Amount>,
    #[field(
        label = Deduction::PermanentEstablishment.label(),
        hint = Deduction::PermanentEstablishment.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::PermanentEstablishment))))
    )]
    pub deduction_permanent_establishment: Option<Amount>,
    #[field(
        label = Deduction::Contribution.label(),
        hint = Deduction::Contribution.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Contribution))))
    )]
    pub deduction_contribution: Option<Amount>,
    #[field(
        label = Deduction::Acquisition.label(),
        hint = Deduction::Acquisition.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Acquisition))))
    )]
    pub deduction_acquisition: Option<Amount>,
    #[field(
        label = Deduction::AcquisitionAbroad.label(),
        hint = Deduction::AcquisitionAbroad.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::AcquisitionAbroad))))
    )]
    pub deduction_acquisition_abroad: Option<Amount>,
    #[field(
        label = Deduction::NonresidentFunds.label(),
        hint = Deduction::NonresidentFunds.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::NonresidentFunds))))
    )]
    pub deduction_nonresident_funds: Option<Amount>,
    #[field(
        label = Deduction::Purchases.label(),
        hint = Deduction::Purchases.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Purchases))))
    )]
    pub deduction_purchases: Option<Amount>,
    #[field(
        label = Deduction::Sales.label(),
        hint = Deduction::Sales.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Sales))))
    )]
    pub deduction_sales: Option<Amount>,
    #[field(
        label = Deduction::Securities.label(),
        hint = Deduction::Securities.hint(),
        meta = |f: FieldMeta| f.visible_when(Condition::field_in(WithdrawalHeader::F.kind, &codes(&deduction_kinds(Deduction::Securities))))
    )]
    pub deduction_securities: Option<Amount>,
}

/// The deduction of a field of [`WithdrawalDeductions`], for both the posted and the draft
/// reading.
macro_rules! deduction_of {
    ($ty:ty) => {
        impl $ty {
            /// The amount of the deduction.
            pub fn of(&self, d: Deduction) -> Option<Amount> {
                match d {
                    Deduction::Resident => self.deduction_resident,
                    Deduction::Person => self.deduction_person,
                    Deduction::DividendShares => self.deduction_dividend_shares,
                    Deduction::DeemedDividends => self.deduction_deemed_dividends,
                    Deduction::Banks => self.deduction_banks,
                    Deduction::Nonprofit => self.deduction_nonprofit,
                    Deduction::Advertising => self.deduction_advertising,
                    Deduction::PersonalIncome => self.deduction_personal_income,
                    Deduction::FringeBenefits => self.deduction_fringe_benefits,
                    Deduction::Pension => self.deduction_pension,
                    Deduction::SpecialistLoan => self.deduction_specialist_loan,
                    Deduction::ForgivenDebt => self.deduction_forgiven_debt,
                    Deduction::IrrevocableAid => self.deduction_irrevocable_aid,
                    Deduction::Membership => self.deduction_membership,
                    Deduction::PaidWithin365 => self.deduction_paid_within365,
                    Deduction::ProfitTaxPayers => self.deduction_profit_tax_payers,
                    Deduction::PermanentEstablishment => self.deduction_permanent_establishment,
                    Deduction::Contribution => self.deduction_contribution,
                    Deduction::Acquisition => self.deduction_acquisition,
                    Deduction::AcquisitionAbroad => self.deduction_acquisition_abroad,
                    Deduction::NonresidentFunds => self.deduction_nonresident_funds,
                    Deduction::Purchases => self.deduction_purchases,
                    Deduction::Sales => self.deduction_sales,
                    Deduction::Securities => self.deduction_securities,
                }
            }
        }
    };
}
deduction_of!(WithdrawalDeductions);
deduction_of!(WithdrawalDeductionsDraft);

impl Deduction {
    /// The field of the document that holds the deduction.
    pub fn field(self) -> FieldId<Amount, WithdrawalDeductions> {
        let f = WithdrawalDeductions::F;
        match self {
            Deduction::Resident => f.deduction_resident,
            Deduction::Person => f.deduction_person,
            Deduction::DividendShares => f.deduction_dividend_shares,
            Deduction::DeemedDividends => f.deduction_deemed_dividends,
            Deduction::Banks => f.deduction_banks,
            Deduction::Nonprofit => f.deduction_nonprofit,
            Deduction::Advertising => f.deduction_advertising,
            Deduction::PersonalIncome => f.deduction_personal_income,
            Deduction::FringeBenefits => f.deduction_fringe_benefits,
            Deduction::Pension => f.deduction_pension,
            Deduction::SpecialistLoan => f.deduction_specialist_loan,
            Deduction::ForgivenDebt => f.deduction_forgiven_debt,
            Deduction::IrrevocableAid => f.deduction_irrevocable_aid,
            Deduction::Membership => f.deduction_membership,
            Deduction::PaidWithin365 => f.deduction_paid_within365,
            Deduction::ProfitTaxPayers => f.deduction_profit_tax_payers,
            Deduction::PermanentEstablishment => f.deduction_permanent_establishment,
            Deduction::Contribution => f.deduction_contribution,
            Deduction::Acquisition => f.deduction_acquisition,
            Deduction::AcquisitionAbroad => f.deduction_acquisition_abroad,
            Deduction::NonresidentFunds => f.deduction_nonresident_funds,
            Deduction::Purchases => f.deduction_purchases,
            Deduction::Sales => f.deduction_sales,
            Deduction::Securities => f.deduction_securities,
        }
    }

    /// The amount of the deduction in a draft of the header (zero when blank).
    pub fn amount_of(self, h: &WithdrawalHeaderDraft) -> Amount {
        // saturate: a blank deduction of the draft deducts nothing
        h.deductions.of(self).unwrap_or(Amount::ZERO)
    }
}

/// The total of the document (the tax; not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct WithdrawalTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The rate of the kind of a draft on a date (`None` if there is no kind or no rate on the date):
/// the form shows the rate when it can, and posting reads it by [`rate_of`] and fails without it.
pub(super) fn rate_or_none(
    ctx: &dyn engine::BoundedReads,
    kind: Option<WithdrawalKind>,
    date: Date,
) -> Result<Option<Percent>> {
    match kind {
        Some(kind) => engine::unless_refused(rate_of(ctx, kind, date)),
        None => Ok(None),
    }
}

impl DocumentType for CapitalWithdrawal {
    fn meta(&self) -> DocumentTypeMeta {
        let (h, d) = (WithdrawalHeader::F, WithdrawalDeductions::F);
        DocumentTypeMeta::of(
            CapitalWithdrawal::CODE,
            "Операція з виведення капіталу (Дія Сіті)",
            "Операції з виведення капіталу (Дія Сіті)",
)
.total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ВК-")
        // The payment according to the decisions, the reduction of п. 60 and the base of the single
        // tax come from the history of the books. A command computes them; the form runs it on a
        // new draft and on an accepted change of what they depend on: the kind, the basis (the
        // payment) and the date.
        .command(
            DocumentCommand::new(FILL_WITHDRAWAL, "Заповнити")
                .hint("Сума виплати дивідендів за рішеннями, зменшення бази за п. 60 підрозд. 4 розд. XX ПКУ, база оплат платникам єдиного податку — з даних обліку")
                .needs(&[h.kind.name()])
                .on_new()
                .on_change(&[h.kind.name(), h.basis.name(), "date"]),
        )
        .moves(&[CapitalTaxRecord::CODE])
        // Dividends are taxed on the date they are paid.
        .based_on_capability(Cap::MoneyPayment(engine::cash::HolderKind::Bank))
        .based_on_capability(Cap::MoneyPayment(engine::cash::HolderKind::Cash))
        // The tax of a payment arises on the date the money is paid (пп. 137.10.4.1 ПКУ), so the
        // operation is not dated before its payment.
        .base_date(
            BaseDate::consumes("податок на виведений капітал виникає на дату виплати (пп. 137.10.4.1 ПКУ)")
                .field_on_date(h.basis.name()),
        )
        // An operation «на підставі» a payment is that payment. Its recipient (the participant who
        // was paid the dividends) is the counterparty of the register and of the certificate, and
        // the base is what the payment paid that participant (пп. 135.2.1.1 ПКУ; Закон № 996-XIV
        // ст. 9 ч. 2, the content of the operation). Read-only while the payment is its base.
        .base_side(
            BaseSide::header(h.counterparty)
                .fixed()
                .message("Операцію введено на підставі «{base}», одержувач якої — «{expected}»: податок на виведений капітал з цієї виплати стосується його, а не «{value}»"),
        )
        .header_of::<WithdrawalHeader>()
        // Semantic groups: the operation, the payment with the deductions of rows 3.1–9 and
        // 11.1–12, the funds of a non-resident (rows 26.1–26.4), the tax.
        .facet("Підстава", &[h.kind.name(), h.counterparty.name(), h.basis.name()])
        .facet(
            "Сума",
            &[
                h.payment.name(),
                h.pre_transition_reduction.name(),
                d.deduction_resident.name(),
                d.deduction_person.name(),
                d.deduction_contribution.name(),
                d.deduction_acquisition.name(),
                d.deduction_acquisition_abroad.name(),
            ],
        )
        // The non-taxable «у тому числі» rows of rows 1, 14, 16, 18, 24, 28, grouped by meaning (at
        // most eight fields in a group): dividends, interest, property and royalties; the free
        // provision of rows 16.1–16.5 (two of them are also rows 18.4, 18.6); the aid of rows 18.5,
        // 18.7–18.9.
        .facet(
            "Неоподатковуване",
            &[
                d.deduction_dividend_shares.name(),
                d.deduction_deemed_dividends.name(),
                d.deduction_banks.name(),
                d.deduction_paid_within365.name(),
                d.deduction_profit_tax_payers.name(),
                d.deduction_permanent_establishment.name(),
            ],
        )
        .facet(
            "Неоподатковувані блага",
            &[
                d.deduction_nonprofit.name(),
                d.deduction_advertising.name(),
                d.deduction_personal_income.name(),
                d.deduction_fringe_benefits.name(),
                d.deduction_pension.name(),
            ],
        )
        .facet(
            "Неоподатковувана допомога",
            &[
                d.deduction_specialist_loan.name(),
                d.deduction_forgiven_debt.name(),
                d.deduction_irrevocable_aid.name(),
                d.deduction_membership.name(),
            ],
        )
        .facet(
            "Кошти нерезидента",
            &[
                d.deduction_nonresident_funds.name(),
                d.deduction_purchases.name(),
                d.deduction_sales.name(),
                d.deduction_securities.name(),
            ],
        )
        .facet(
            "Податки",
            &[
                h.base.name(),
                h.rate_percent.name(),
                h.nonresident_tax.name(),
                h.tax.name(),
            ],
        )
    }

    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        if !pays_dividends(ctx, src)? {
            return Ok(BasedOnCheck::unavailable(
                "Документ не виплачує дивідендів (Дт 671): податок на виведений капітал на його підставі не нараховується",
            ));
        }
        if !ctx.tax_regime(&src.org, src.date)?.special_conditions() {
            return Ok(BasedOnCheck::unavailable(format!(
                "Податок на виведений капітал нараховує лише резидент Дія Сіті на особливих умовах оподаткування (п. 141.10 ПКУ), а на {} організація на загальних умовах або не є резидентом",
                kernel::format_date_ua(src.date)
            )));
        }
        Ok(BasedOnCheck::available()
            .needs_post()
            .label("Податок на виведений капітал з виплачених дивідендів"))
    }

    /// The basis document chosen in the form fills the document as «на підставі» does: a payment of
    /// dividends gives the date, the kind, the participant and the base; another document gives
    /// only the counterparty, when it is blank.
    fn fields_changed(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        let f = WithdrawalHeader::F;
        if !changed.iter().any(|c| c == f.basis.name()) {
            return Ok(());
        }
        let h = WithdrawalHeader::read_draft(&doc.header).strict()?;
        let Some(basis) = h.basis else {
            return Ok(());
        };
        let Some(src) = ctx.document_opt(&basis.id())? else {
            return Ok(());
        };
        if !choose_dividends_basis(ctx, doc, &src)?
            && h.counterparty.is_none()
            && let Some(party) = src.header.read(f.counterparty)?
        {
            doc.header.write(f.counterparty, party);
        }
        Ok(())
    }

    /// The warnings of the kind. For the kinds that name the nonresidents of the lists of
    /// пп. 135.2.1.5, 135.2.1.9.2 ПКУ (the edition in force on the date names the lists; Закон
    /// № 3813-IX з 01.01.2025), the accountant classifies the counterparty, not the program. An
    /// operation other than the dividends under the policy «за рахунок власного капіталу» still has
    /// the entry Дт 981 ([`crate::queries::capital_tax::EQUITY_NOT_DIVIDENDS`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            engine::document::Phase::Edit => {}
            engine::document::Phase::Commit | engine::document::Phase::Withdraw => {
                return Ok(());
            }
        }
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = WithdrawalHeader::read_draft(&doc.header).value;
        // Row 2 of the appendix ДІЯ is less than its formula by the reduction of п. 60, so the
        // return is filed with the supplement of п. 46.4 ПКУ.
        if h.pre_transition_reduction.is_some_and(|r| r.is_positive()) {
            out.notice(Notice::new(
                ClosingDocNotice::PreTransitionReduction,
                "Зменшення бази за п. 60 підрозд. 4 розд. XX ПКУ: у додатку ДІЯ рядок 1 — уся виплата, рядок 2 — менший за формулу бланка (рядок 1 − 1.1 − 1.2 − 1.3) на це зменшення. Декларацію подають з доповненням за п. 46.4 ПКУ — програма пропонує позначку «Наявність доповнення» і текст",
            ).at(WithdrawalHeader::F.pre_transition_reduction.name()));
        }
        let Some(kind) = h.kind else {
            return Ok(());
        };
        if ClosingPolicy::from_policy(&ctx.policy(&doc.org, doc.date)?)?
            .capital_tax_charge
            .overridden_for(kind)
        {
            out.notice(
                Notice::new(
                    ClosingDocNotice::CapitalTaxEquityNotDividends,
                    format!(
                        "«{}»: {}",
                        kind.label(),
                        crate::queries::capital_tax::EQUITY_NOT_DIVIDENDS
                    ),
                )
                .at(WithdrawalHeader::F.kind.name()),
            );
        }
        if !kind.names_listed_nonresidents() {
            return Ok(());
        }
        let Some((lists, _)) =
            crate::model::norms::CAPITAL_NONRESIDENT_LISTS.version(ctx, doc.date)?
        else {
            return Ok(());
        };
        out.notice(Notice::new(
            ClosingDocNotice::CapitalNonresidentLists,
            format!(
                "«{}»: на {} об'єкт — операції з нерезидентами переліків пп. 135.2.1 ПКУ: {}. Чи належить контрагент до них, програма не перевіряє",
                kind.label(),
                kernel::format_date_ua(doc.date),
                lists.text()
            ),
        ).at(WithdrawalHeader::F.kind.name()));
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = WithdrawalHeader::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = WithdrawalHeader::read_draft(&doc.header).value;
        // The payment and deduction fields of another kind are cleared. For a kind with the payment
        // entered, the base is the payment less the deductions.
        let row = h.kind.and_then(dia_row);
        let applies = |d: Deduction| row.is_some_and(|r| r.deductions.iter().any(|(x, _)| *x == d));
        if !h.kind.is_some_and(|k| payment_kinds().contains(&k)) {
            doc.header.unset(f.payment);
        }
        for d in Deduction::ALL {
            if !applies(d) {
                doc.header.unset(d.field());
            }
        }
        // For the dividends of the profit of a year before the special conditions, the reduction by
        // the object of that year comes from the decisions; there is none for another kind or for a
        // basis that pays no dividends.
        // saturate(input): `fill` reads the input of a form, a card or a draft before its save —
        // the generic check of the save names a malformed field
        let h = WithdrawalHeader::read_draft(&doc.header).value;
        // The reduction itself is a running total over the whole history of the payments of
        // dividends. «Заповнити» ([`fill_amounts`]) computes it; the form runs it on a new draft
        // and on a change of the kind, the basis and the date, and the form keeps the result.
        let reduction = match paid_by(ctx, &h)? {
            // saturate: a blank reduction is none
            Some(_) => h.pre_transition_reduction.unwrap_or(Amount::ZERO),
            None => {
                // Not dividends paid by a payment: no reduction of п. 60 at all.
                doc.header.unset(f.pre_transition_reduction);
                Amount::ZERO
            }
        };
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = WithdrawalHeader::read_draft(&doc.header).value;
        if let Some((payment, deductions)) = payment_of(&h) {
            let by = base_of_payment(payment, &deductions, reduction);
            doc.header.write(f.base, by.base.amount());
        }
        // пп. 141.9¹.2.12: an empty base of «Оплата платникам єдиного податку понад 20 %» takes
        // what the ledger gives up to the date of the operation and the operations of that kind
        // have not declared yet (`queries::single_tax`, the same function as РІ 3.1.15); a base
        // that the accountant entered stays.
        // saturate(input): `fill` reads the input of a form, a card or a draft before its save —
        // the generic check of the save names a malformed field
        let h = WithdrawalHeader::read_draft(&doc.header).value;
        // saturate: before the form has the kind, the date or the rate, the tax is 0 (posting
        // rejects it)
        let rate = rate_or_none(ctx, h.kind, doc.date)?.unwrap_or(Percent::ZERO);
        let tax = tax_of(
            // saturate: the base is not filled yet, so the tax is 0 (posting rejects a base ≤ 0)
            h.base.unwrap_or(Amount::ZERO),
            rate,
            // saturate: no tax of a non-resident paid — no credit (п. 141.10 ПКУ)
            h.nonresident_tax.unwrap_or(Amount::ZERO),
        );
        doc.header.write(f.rate_percent, rate);
        doc.header.write(f.tax, tax);
        doc.totals.write(WithdrawalTotals::F.total, tax);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = WithdrawalHeader::read(&doc.header)?;
        // saturate: no tax of a non-resident paid — no credit (п. 141.10 ПКУ)
        let credit = h.nonresident_tax.unwrap_or(Amount::ZERO);
        let rate = crate::queries::capital_tax::rate_of(ctx, h.kind, doc.date)?;
        let tax = tax_of(h.base, rate, credit);
        let used = used_credit(h.base, rate, credit);
        let charge = ClosingPolicy::from_policy(&ctx.policy()?)?.capital_tax_charge;
        let tax_item = ctx.require_catalog_by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
        let mut set = MovementSet::new();
        if !tax.is_zero() {
            set.entry(
                GlEntry::between(
                    charge.account_for(h.kind).account(),
                    engine::acc::TAXES.account(),
                    tax,
                )
                .cr_subs([tax_item.id])
                .source(CAPITAL_TAX_SOURCE)
                .content(format!(
                    "Податок на виведений капітал: {} — {} × {}%{}",
                    h.kind.label(),
                    money(h.base),
                    rate,
                    if used.is_zero() {
                        String::new()
                    } else {
                        format!(" − {}", money(used))
                    }
                )),
            );
        }
        set.movement(
            CapitalTaxRecord {
                kind: h.kind,
                counterparty: h.counterparty,
                return_kind: None,
                base: h.base,
                credit: used,
                tax,
                returned: Amount::ZERO,
            }
            .receipt(),
        );
        Ok(set)
    }
}

/// The structural invariants of «Операція з виведення капіталу (Дія Сіті)»
/// (`engine::typed::DocInvariants`): the resident of Дія Сіті on the special conditions, the base,
/// the payment and its deductions, the tax of a non-resident, the rate on the date, the tax once
/// per basis (п. 141.11 ПКУ). The pipeline runs them on posting with the generic checks and reports
/// every error at once (1001).
impl DocInvariants for CapitalWithdrawal {
    type Reading = DocDraft<CapitalWithdrawal>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = WithdrawalHeader::F;
        let date = doc.doc.date;
        if !ctx.tax_regime(&doc.doc.org, date)?.special_conditions() {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Податок на виведений капітал нараховує лише резидент Дія Сіті на особливих умовах оподаткування (п. 141.10 ПКУ), а на {} організація на загальних умовах або не є резидентом. Перевірте статус резидента Дія Сіті і дату операції",
                    kernel::format_date_ua(date)
                ),
            ));
        }
        let h = &doc.header;
        // saturate: a blank base is rejected right below (when no payment gives it)
        let base = h.base.unwrap_or(Amount::ZERO);
        let by_payment = payment_of(h);
        // A payment not above the deductions gives the base 0 (позитивне значення): the appendix
        // still shows the operation, and the tax is zero.
        if by_payment.is_none() && !base.is_positive() {
            errors.push(FieldError::new(
                f.base.name(),
                "База оподаткування має бути більшою за нуль",
            ));
        }
        if h.payment.is_some_and(|p| p.is_negative()) {
            errors.push(FieldError::new(
                f.payment.name(),
                "Сума виплати не може бути від'ємною",
            ));
        }
        for d in Deduction::ALL {
            if d.amount_of(h).is_negative() {
                errors.push(FieldError::new(
                    d.field().name(),
                    format!("«{}» не може бути від'ємною", d.label()),
                ));
            }
        }
        if by_payment.is_none() && Deduction::ALL.iter().any(|d| d.amount_of(h).is_positive()) {
            errors.push(FieldError::new(
                f.payment.name(),
                "Вирахування зменшують суму виплати: заповніть суму виплати (загальний рядок додатка ДІЯ)",
            ));
        }
        // saturate: no tax of a non-resident paid — no credit (a negative one is rejected here)
        let credit = h.nonresident_tax.unwrap_or(Amount::ZERO);
        if credit.is_negative() {
            errors.push(FieldError::new(
                f.nonresident_tax.name(),
                "Податок на доходи нерезидента не може бути від'ємним",
            ));
        }
        if let Some(kind) = h.kind {
            if credit.is_positive() && dia_row(kind).is_some_and(|r| !r.credit_column) {
                errors.push(FieldError::new(
                    f.nonresident_tax.name(),
                    format!(
                        "Для операцій виду «{}» податок на доходи нерезидента не зменшує податку операції: у рядку додатка ДІЯ немає графи 5",
                        kind.label()
                    ),
                ));
            }
            // The operations of пп. 141.9¹.2.16, 2.17 ПКУ (неправомірна вигода) are objects of the
            // tax from the date of the switch of the kind (Закон № 4112-IX, п. 74-1 підрозд. 10
            // розд. XX); no date is ever written here.
            if let Some((switch, by)) = kind.object_switch()
                && !switch.in_force(ctx, date)?
            {
                let from = switch
                    .versions(ctx)?
                    .into_iter()
                    .filter(|v| v.status.applies() && v.value.trim() == "1" && v.valid_from > date)
                    .map(|v| v.valid_from)
                    .min();
                errors.push(FieldError::new(
                    f.kind.name(),
                    match from {
                        Some(from) => format!(
                            "Операції виду «{}» прирівнюються до виведення капіталу, але цей вид застосовується з {} ({by}): на {} такого об'єкта оподаткування немає",
                            kind.label(),
                            kernel::format_date_ua(from),
                            kernel::format_date_ua(date)
                        ),
                        None => format!(
                            "Операції виду «{}» на {} не прирівнюються до виведення капіталу (норма законодавства «{}»)",
                            kind.label(),
                            kernel::format_date_ua(date),
                            switch.code()
                        ),
                    },
                ));
            }
            // The rates are «не діє» before 01.01.2022 because the tax did not exist then (Закон
            // № 1946-IX, п. 136.8 ПКУ), so the error goes to the document date.
            if kind.rate_norm().on(ctx, date)?.is_none() {
                errors.push(FieldError::new(
                    "date",
                    crate::domain::withdrawal::before_capital_tax_text(date),
                ));
            }
        }
        // Checks the one-basis rule only once the operation itself is valid: it rejects the
        // posting, not a field.
        if !errors.is_empty() {
            return Ok(());
        }
        check_one_basis(ctx, &doc.doc, h, base)
    }
}

/// Creates the operation «на підставі» a payment of dividends with [`fill_head_from_dividends`].
/// The basis is a money payment of another module, accepted by its capability (a bank or a cash
/// payment) and read as a document (the date and the entries of the payment).
macro_rules! from_dividend_payment {
    ($($cap:ty),* $(,)?) => {$(
        impl FromBasis<ByCap<$cap>> for CapitalWithdrawal {
            fn from_basis(
                basis: &CapSource<NoFields>,
                taken: &Taken,
                ctx: &dyn engine::InteractiveReads,
                doc: &mut Document,
            ) -> Result<Remainder<()>> {
                // «Заповнити», which the form runs on the new draft (`onNew`), fills the amounts.
                fill_head_from_dividends(ctx, doc, &basis.doc)?;
                Ok(taken.whole())
            }
        }
    )*};
}

from_dividend_payment!(MoneyPaymentBank, MoneyPaymentCash);

/// Whether the money document `src` pays dividends, judged by its own entries (Дт 671 Кт money)
/// through the port `DividendPayments` of the finance module, a read by the key of the payment.
/// Without the port no payment pays dividends.
pub(crate) fn pays_dividends(ctx: &dyn engine::BoundedReads, src: &Document) -> Result<bool> {
    match ctx.port::<dyn engine::ports::DividendPayments>() {
        Some(port) => port.pays(ctx, Ref::new(src.org), &src.id),
        None => Ok(false),
    }
}

/// The payment of dividends of the header: its basis, when the kind is «Дивіденди» and the basis
/// pays dividends.
fn paid_by(ctx: &dyn engine::BoundedReads, h: &WithdrawalHeaderDraft) -> Result<Option<Id>> {
    Ok(match (h.kind, h.basis) {
        (Some(WithdrawalKind::Dividends), Some(basis)) => match ctx.document_opt(&basis.id())? {
            Some(src) if pays_dividends(ctx, &src)? => Some(src.id),
            _ => None,
        },
        _ => None,
    })
}

/// Fills the head of the operation for the dividends paid by `src` with what the payment itself
/// tells (its own entries, a bounded read): the date of the payment (пп. 137.10.4.1 ПКУ), the kind,
/// the basis, and the participant when the payment pays one (the subconto of 671). [`fill_amounts`]
/// fills the amounts: the payment by the decisions and the reduction of п. 60. Returns `false` when
/// `src` pays no dividends.
fn fill_head_from_dividends(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    src: &Document,
) -> Result<bool> {
    if !pays_dividends(ctx, src)? {
        return Ok(false);
    }
    let f = WithdrawalHeader::F;
    doc.date = src.date;
    doc.header.write(f.kind, WithdrawalKind::Dividends);
    doc.header.write(f.basis, Link::new(src.id));
    let chart = ctx.chart()?;
    let mut parties: Vec<Id> = Vec::new();
    for e in ctx.recorder_entries(&src.id)? {
        if e.org != src.org || !chart.is_under(&e.entry.dr, acc::DIVIDENDS_PAYABLE.code()) {
            continue;
        }
        let Some(sub) = e.entry.dr_sub[0].as_deref() else {
            continue;
        };
        // The participant the payment wrote: another value is a broken entry.
        let id = Id::parse(sub).map_err(|_| {
            Error::internal(format!(
                "проводка виплати {}: аналітика рахунку 671 «{sub}» — не ідентифікатор",
                src.number
            ))
        })?;
        if !parties.contains(&id) {
            parties.push(id);
        }
    }
    if let [one] = parties.as_slice() {
        doc.header.write(f.counterparty, Ref::new(*one));
    }
    Ok(true)
}

/// Chooses the payment of dividends `src` as the basis: fills the head fields that it gives
/// ([`fill_head_from_dividends`]: the date of the payment, the kind, the participant) and clears
/// the amounts of another basis. The payment, the reduction of п. 60 and the base computed from
/// them are filled by [`fill_amounts`] («Заповнити»), which the form runs right after the change
/// (`onChange`). Returns `false` when `src` pays no dividends (nothing changed).
pub fn choose_dividends_basis(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    src: &Document,
) -> Result<bool> {
    if !fill_head_from_dividends(ctx, doc, src)? {
        return Ok(false);
    }
    let f = WithdrawalHeader::F;
    for field in [f.payment, f.pre_transition_reduction, f.base] {
        doc.header.unset(field);
    }
    Ok(true)
}

/// Computes the amounts of the operation from the history of the books («Заповнити», which the form
/// runs on a new draft and on a change of the kind, the basis and the date, never as part of a form
/// recalculation). For dividends paid by the basis these are the whole payment (row 1 of the
/// appendix ДІЯ), if neither it nor the base is entered (choosing a new basis clears them,
/// `fields_changed`), and the reduction of п. 60 (the running total of the dividend payments from
/// the profit of the years before the special conditions). For «Оплата платникам єдиного податку
/// понад 20 %» with a blank base it is what the ledger gives to the date (пп. 141.9¹.2.12;
/// `queries::single_tax`, the same function as РІ 3.1.15).
pub fn fill_amounts(ctx: &dyn engine::PostingReads, doc: &mut Document) -> Result<()> {
    let f = WithdrawalHeader::F;
    // saturate(input): `fill_amounts` reads the input of a form, card or draft before it is saved;
    // the generic save check names a malformed field
    let h = WithdrawalHeader::read_draft(&doc.header).value;
    if let Some(payment) = paid_by(ctx, &h)? {
        // Fills the payment only when the accountant has entered neither it nor the base (the basis
        // was chosen in the form). An entered base is kept, even if the accountant changes the kind
        // later (scenario `closing/diia-city-one-basis-max-base`).
        if h.payment.is_none() && h.base.is_none() {
            let gross: Amount = dividends_of(ctx, &payment)?.iter().map(|p| p.gross).sum();
            doc.header.write(f.payment, gross);
        }
        let reduction =
            crate::queries::capital_tax::pre_transition(ctx, &doc.org)?.reduction_of(&payment);
        doc.header.write(f.pre_transition_reduction, reduction);
    }
    if h.kind == Some(WithdrawalKind::SingleTaxPaymentsExcess)
        && h.base.is_none_or(|b| b.is_zero())
        && let Some(b) = crate::queries::single_tax::payments_base(ctx, &doc.org, doc.date)?
    {
        doc.header.write(f.base, b.remaining().max_of(Amount::ZERO));
    }
    Ok(())
}

/// The command «Заповнити» of the form.
pub const FILL_WITHDRAWAL: &str = "closing.capitalWithdrawal.fill";

/// The dividends that a money payment pays (through the port `DividendPayments` of the finance
/// module, whose document «Нарахування дивідендів» accrues them). Without the port the concept does
/// not exist and no payment pays dividends (a build without the finance module does not read its
/// payments a second time for the entries Дт 671).
pub(crate) fn dividends_of(
    ctx: &dyn engine::PostingReads,
    payment: &Id,
) -> Result<Vec<DividendPayment>> {
    match ctx.port::<dyn engine::ports::DividendPayments>() {
        Some(port) => port.of_payment(ctx, payment),
        None => Ok(Vec::new()),
    }
}

/// One operation that is several kinds at once is taxed once, by the largest base (п. 141.91 ПКУ;
/// unverified): another posted document on the same basis rejects this one.
fn check_one_basis(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    h: &WithdrawalHeaderDraft,
    base: Amount,
) -> Result<()> {
    let Some(basis) = h.basis else {
        return Ok(());
    };
    let mut f = DocFilter {
        org: Some(doc.org),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        limit: Some(1000),
        ..Default::default()
    };
    f.where_.push(WithdrawalHeader::K.basis.is(basis.id()));
    // Reads the posted operations by their structure (a posted one has its kind and its base).
    let Some(other) = ctx
        .find::<CapitalWithdrawal>(&f)?
        .into_iter()
        .find(|d| d.doc.id != doc.id)
    else {
        return Ok(());
    };
    let (other_base, other_kind) = (other.header.base, other.header.kind);
    let other = other.doc;
    let fix = if base > other_base {
        format!(
            "База цього виду ({}) більша: змініть вид і базу в документі {} на «{}» і {}",
            money(base),
            other.number,
            // saturate: the text of a draft without its kind yet
            h.kind.unwrap_or(WithdrawalKind::Other).label(),
            money(base)
        )
    } else {
        format!(
            "Більшу базу ({}) вже враховано документом {}: цей документ не проводьте",
            money(other_base),
            other.number
        )
    };
    Err(Error::business(format!(
        "За цією операцією податок на виведений капітал уже нараховано документом {} від {} («{}», база {}). Операція, що відповідає кільком підставам, оподатковується один раз за максимальною базою оподаткування (п. 141.11 ПКУ). {fix}",
        other.number,
        kernel::format_date_ua(other.date),
        other_kind.label(),
        money(other_base),
    )))
}

/// `@dividendPayments = true`: the organization's money documents that pay dividends (Дт 671,
/// through the port `DividendPayments` of the finance module; none without it), the basis of the
/// tax on the dividends paid (пп. 135.2.1.1, 137.10.4.1 ПКУ).
pub const DIVIDEND_PAYMENTS: ChoicePredicate = ChoicePredicate {
    code: "dividendPayments",
    target: "document",
    label: "Виплата дивідендів",
    eval: dividend_payments,
    holds: dividend_payment,
};

/// Checks [`DIVIDEND_PAYMENTS`] for one payment by its own entries (through the port, by the
/// payment's key).
fn dividend_payment(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg: _arg,
        on: _on,
        id,
    } = *q;
    match ctx.port::<dyn engine::ports::DividendPayments>() {
        Some(port) => port.pays(ctx, engine::typed::Ref::new(*org), id),
        None => Ok(false),
    }
}

fn dividend_payments(
    ctx: &ReadCtx<'_>,
    org: &Id,
    _arg: &Value,
    _on: Option<Date>,
) -> Result<std::collections::HashSet<Id>> {
    // Reads every payment of the organization: the tax document takes the date of the payment.
    let from = kernel::dates::FIRST_ACCEPTED;
    let to = kernel::dates::OPEN_END;
    let Some(port) = ctx.port::<dyn engine::ports::DividendPayments>() else {
        return Ok(std::collections::HashSet::new());
    };
    Ok(port
        .payments(ctx, org, from, to)?
        .into_iter()
        .map(|p| p.payment)
        .collect())
}

/// Registers the document type and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(CapitalWithdrawal)
        .place(MODULE, 50)
        .print(print::capital_withdrawal_certificate::CapitalWithdrawalCertificate)
        .typed::<CapitalWithdrawal>()
        .invariants()
        .based_on::<ByCap<MoneyPaymentBank>>()
        .based_on::<ByCap<MoneyPaymentCash>>();
    m.contribute::<engine::app::ChoicePredicates>(DIVIDEND_PAYMENTS);
}
