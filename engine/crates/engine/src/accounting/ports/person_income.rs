//! Ports for the income of individuals paid outside the payroll:
//!
//! * [`PersonIncome`] «Доходи фізичних осіб»: the rows of annex 4ДФ of the tax calculation (наказ
//!   Мінфіну від 13.01.2015 № 4 у ред. наказу № 243) that a module other than the payroll accrues
//!   and pays, namely the dividends of the participants who are individuals (ознака доходу 109, ПКУ
//!   пп. 164.2.8; ПДФО і військовий збір утримуються під час нарахування, пп. 170.5.4). The finance
//!   module provides it (the document «Нарахування дивідендів»); the core provides the income from
//!   a natural person's sale of movable property to the organization acting as tax agent (ознака
//!   105, п. 173.3 ПКУ; [`crate::movable_sale::income`]), a row per purchase. The payroll module
//!   files the calculation with these rows besides its own.
//! * [`DividendPayments`]: the dividends that a money payment pays, before the ПДФО and the
//!   military levy withheld at the accrual. This is the base of the tax on withdrawn capital of a
//!   Дія Сіті resident on the special conditions, due on the date of the payment (ПКУ пп. 135.2.1.1
//!   «дивідендів, які виплачуються», пп. 137.10.4.1 «сплачено кошти», пп. 170.5.4: the ПДФО and the
//!   levy are withheld from the dividends, so they do not reduce the base; the accepted reading).
//!   The finance module provides it; the closing module fills the document of the tax on withdrawn
//!   capital «на підставі» the payment and checks that every payment of dividends has one.
//!
//! Without a provider (an application without the finance module) `ctx.port::<dyn …>()` is `None`:
//! there is no such income.

use kernel::{Amount, Date, Id, Period, Year};

use crate::accounting::caps::Cap;
use crate::accounting::cash::HolderKind;
use crate::error::{Error, Result};
use crate::kinds::Counterparty;
use crate::posting::PostingReads;
use crate::typed::{DocFields, FieldEnum, Ref};

/// A row of annex 4ДФ for one individual for a month (a counterparty of kind `PERSON` or `FOP`
/// acting as an individual).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonIncomeRow {
    /// The counterparty (the participant).
    pub counterparty: Id,
    /// РНОКПП (графа 2).
    pub rnokpp: String,
    /// Ознака доходу (графа 6): `109` for dividends, `105` for the sale of movable property.
    pub income_code: String,
    /// Графа 3а: accrued in the month.
    pub accrued: Amount,
    /// Графа 3: paid in the month (before the taxes withheld).
    pub paid: Amount,
    /// Графа 4а / 4: ПДФО accrued (withheld) / transferred with the payment.
    pub pdfo_accrued: Amount,
    pub pdfo_paid: Amount,
    /// Графа 5а / 5: the military levy.
    pub ml_accrued: Amount,
    pub ml_paid: Amount,
    /// The accrual document (to link a finding to it).
    pub document: Option<Id>,
}

/// «Доходи фізичних осіб» outside the payroll.
#[engine_macros::scoped]
pub trait PersonIncome: Send + Sync {
    /// The 4ДФ rows of `org` for `period` by counterparty and income code (rows of a month
    /// without any amount are left out).
    fn rows(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
    ) -> Result<Vec<PersonIncomeRow>>;
}

/// The year whose profit a dividend decision distributes, «за результатами податкового (звітного)
/// періоду» of ПКУ абз. 2 п. 60 підрозд. 4 розд. XX. It is a type of its own, never the tax period
/// of a payment (a payment in 2026 of the profit of 2025 is taxed in 2026, and the object of 2025
/// reduces its base). A field of the decision (a number, `2025`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(transparent)]
pub struct ProfitPeriod(Year);

impl ProfitPeriod {
    /// The profit of the calendar year `year`.
    pub fn of(year: Year) -> Self {
        ProfitPeriod(year)
    }

    /// The calendar year.
    pub fn year(self) -> Year {
        self.0
    }

    /// The year as a number (`2025`).
    pub fn number(self) -> i32 {
        self.0.get()
    }
}

impl std::fmt::Display for ProfitPeriod {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.number())
    }
}

impl crate::typed::FieldValue for ProfitPeriod {
    const KINDS: &'static [crate::meta::FieldKind] = &[crate::meta::FieldKind::Int];
    fn field_meta(name: &str, label: &str) -> crate::meta::FieldMeta {
        // A year, whatever the field is called («Прибуток року»): 2025, not «2 025».
        crate::meta::FieldMeta::int(name, label).semantic(crate::meta::FieldSemantic::Year)
    }
    fn read_value(key: &str, v: Option<&serde_json::Value>) -> Result<Option<Self>> {
        let Some(n) = crate::fields::value::opt_i64(key, v)? else {
            return Ok(None);
        };
        let invalid = || {
            Error::field(
                key,
                format!("Рік прибутку {n}: очікується рік, наприклад 2025"),
            )
        };
        let year = i32::try_from(n).map_err(|_| invalid())?;
        let year = Year::new(year).map_err(|_| invalid())?;
        Ok(Some(ProfitPeriod(year)))
    }
    fn write_value(&self) -> serde_json::Value {
        serde_json::Value::from(self.number())
    }
}

/// The dividends a payment pays to one participant from one decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendPayment {
    /// The money document (Дт 671 Кт 30 / 31).
    pub payment: Id,
    pub date: Date,
    /// The participant; `None` if the entry has no counterparty in the subconto.
    pub counterparty: Option<Id>,
    /// The decision whose dividends this part settles; `None` for a payment above the dividends of
    /// the decisions, or without a participant.
    pub decision: Option<Id>,
    /// Paid in money (Дт 671 Кт 30 / 31).
    pub net: Amount,
    /// The dividends paid, before the ПДФО and the military levy withheld at the accrual (the part
    /// of the accrued dividends that this payment settles; a payment above the dividends of the
    /// documents counts at its own amount).
    pub gross: Amount,
}

/// Dividend payments.
#[engine_macros::scoped]
pub trait DividendPayments: Send + Sync {
    /// The payments of dividends of `org` dated `from..=to`, by payment and participant.
    fn payments(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        from: Date,
        to: Date,
    ) -> Result<Vec<DividendPayment>>;

    /// Whether the money document `payment` of `org` pays dividends, judged by its own entries (Дт
    /// the account of the dividends payable, Кт money). This is for checking one filled value of a
    /// form, by the key of the document; [`DividendPayments::payments`] gives the list.
    fn pays(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        org: crate::typed::Ref<crate::kinds::Organization>,
        payment: &Id,
    ) -> Result<bool>;

    /// The dividends that the money document `payment` pays; empty if it pays none.
    fn of_payment(&self, ctx: &dyn PostingReads, payment: &Id) -> Result<Vec<DividendPayment>>;

    /// The rows of the posted dividend decisions of `org` dated up to `to`, by decision and
    /// participant: the dividends due before the taxes withheld (the issuer's advance payment of
    /// the profit tax, ПКУ пп. 57.1-1.2, is computed from the dividends «що підлягають виплаті»).
    fn decisions(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        to: Date,
    ) -> Result<Vec<DividendDecisionRow>>;

    /// What the posted decisions of `org` say about the profit they distribute: the year of the
    /// profit and, for the profit of a year before the special conditions of Дія Сіті, the object
    /// of taxation of that year and the dividends of its profit paid outside the program.
    fn profits(&self, ctx: &dyn PostingReads, org: &Id) -> Result<Vec<DividendProfit>>;
}

/// What a posted dividend decision says about the profit it distributes (ПКУ абз. 2 п. 60 підрозд.
/// 4 розд. XX).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendProfit {
    /// The decision document.
    pub decision: Id,
    pub date: Date,
    /// The year of the profit; `None` if not stated.
    pub period: Option<ProfitPeriod>,
    /// The object of taxation of that year, line 04 of its return; `None` if not entered.
    pub object: Option<Amount>,
    /// The dividends of that year's profit paid outside the books of the program.
    pub paid_outside: Amount,
    /// The part of the decision's dividends that comes from the profit of the part of the year on
    /// the general conditions, when the year has both regimes; `None` if not stated.
    pub before_transition: Option<Amount>,
    /// The dividends of the decision before the taxes withheld.
    pub amount: Amount,
}

/// A participant of a posted decision on dividends.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividendDecisionRow {
    /// The document of the decision.
    pub decision: Id,
    pub date: Date,
    /// The participant.
    pub counterparty: Id,
    /// The dividends accrued to the participant, before the taxes withheld.
    pub amount: Amount,
}

/// The operation of a bank payment as [`DividendPaymentView`] reads it: only «Виплата дивідендів»;
/// any other operation of the payment reads as empty.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DividendPaymentOp {
    #[value(code = "DIVIDEND_PAYMENT", label = "Виплата дивідендів")]
    DividendPayment,
}

/// What a module reads from a bank payment of dividends ([`DividendPaymentBank`]): whether it pays
/// dividends, its amount and the participant paid. It serves an extension of `mod-finance`: the
/// advance payment of the issuer's profit tax (ПКУ пп. 57.1-1.2).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DividendPaymentView {
    #[field(label = "Вид операції")]
    pub operation: Option<DividendPaymentOp>,
    #[field(label = "Сума", default)]
    pub amount: Amount,
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
}

crate::cap_kind!(
    /// A bank payment seen through [`DividendPaymentView`]: the target of the extension by the
    /// module that accrues the dividends (`mod-finance`: the advance payment of the profit tax).
    pub DividendPaymentBank = Cap::MoneyPayment(HolderKind::Bank), view = DividendPaymentView
);

crate::cap_kind!(
    /// A cash payment through [`DividendPaymentView`] (the dividends paid from the cash desk give
    /// the advance payment of the profit tax as well).
    pub DividendPaymentCash = Cap::MoneyPayment(HolderKind::Cash), view = DividendPaymentView
);
