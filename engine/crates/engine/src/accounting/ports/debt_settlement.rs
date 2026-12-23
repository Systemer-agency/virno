//! The port for financial contracts: how a payment under a loan, a deposit or a lease is split, and
//! what part of a long-term liability is current.
//!
//! `mod-finance` keeps the terms, schedules and interest of the contracts and provides the port
//! (`app.provide::<dyn DebtSettlement>(…)`); the money documents of `mod-cash` and the closing step
//! of the current portions of `mod-closing` consume it (`ctx.port::<dyn DebtSettlement>()`) without
//! depending on that crate. Without a provider (tests of a single module) the lookup returns `None`
//! and the documents behave as usual.
//!
//! **Amounts**: what a money document pays is a [`CurAmount`] in the currency of its money holder,
//! the rate at which it becomes hryvnias is an [`FxRate`] of that currency, and a leg opposite the
//! holder is a [`Valued`]: the amount in the holder currency with its hryvnias (the hryvnias of the
//! payment at the rate, or the book value of a settled part). The current part of a long-term
//! liability is a [`CurAmount`] in the currency of the contract, so a currency code and a bare
//! number never travel separately.

use kernel::{CurAmount, Currency, FxRate, Id, MomentBound, Valued};

use crate::accounting::cash::MoneyNature;
use crate::accounting::catalogs::CashFlowActivity;
use crate::catalog::CatalogItem;
use crate::document::Document;
use crate::error::Result;
use crate::gl::GlEntry;
use crate::posting::PostingReads;
use crate::registers::RegMovement;

/// A money document's operation under a financial contract: the closed list that the money module
/// maps its operations to and the finance module settles. It is a typed port, so another module
/// does not parse the operation codes of `mod-cash` (`coupling-enum-code`). The direction is part
/// of the operation: a lessee's lease payment and the lease received by a lessor are two
/// operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FinanceOperation {
    /// «Отримання кредиту (позики)» (a receipt).
    Loan,
    /// «Погашення кредиту (позики)» (a payment).
    LoanRepayment,
    /// «Комісія за кредитом» (a payment).
    LoanFee,
    /// «Видача позики» (a payment).
    LoanIssue,
    /// «Повернення позики» (a receipt).
    LoanCollection,
    /// «Отримання відсотків» (a receipt).
    InterestReceived,
    /// «Орендний платіж» (a payment): the organization is the lessee.
    LeasePayment,
    /// «Орендна плата від орендаря» (a receipt): the organization is the lessor.
    LeaseReceipt,
    /// «Розміщення депозиту» (a payment).
    DepositPlacement,
    /// «Повернення депозиту» (a receipt).
    DepositReturn,
}

impl FinanceOperation {
    /// Whether money comes in (a receipt) rather than goes out (a payment).
    pub fn incoming(self) -> bool {
        match self {
            FinanceOperation::Loan
            | FinanceOperation::LoanCollection
            | FinanceOperation::InterestReceived
            | FinanceOperation::LeaseReceipt
            | FinanceOperation::DepositReturn => true,
            FinanceOperation::LoanRepayment
            | FinanceOperation::LoanFee
            | FinanceOperation::LoanIssue
            | FinanceOperation::LeasePayment
            | FinanceOperation::DepositPlacement => false,
        }
    }
}

/// What a money document asks the finance module to settle.
#[derive(Debug, Clone)]
pub struct SettlementRequest<'a> {
    /// The money document (its own stored movements are left out of the state).
    pub doc: &'a Document,
    /// The state the payment is measured against: before the document.
    pub bound: MomentBound,
    /// The document's operation under a financial contract, including its direction. `None` for an
    /// operation the finance module does not settle, such as a payment to a supplier.
    pub operation: Option<FinanceOperation>,
    /// Contract of the document.
    pub contract: Id,
    /// The document amount in the currency of the money holder (`UAH`, `USD`).
    pub amount: CurAmount,
    /// NBU rate of the holder currency on the document date ([`FxRate::uah`] for the hryvnia).
    pub rate: FxRate,
    /// The nature of the money in the operation itself (from the money module's table of
    /// operations). The principal has this nature unless the contract gives it another.
    pub nature: MoneyNature,
}

/// The nature of the money in each part of a payment under a financial contract (read by the income
/// and expense books of a ФОП and of a single tax payer). The finance module, which knows the
/// contract, names both, and the money module writes them as given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartNatures {
    /// The principal (the body of a loan, a lease, a deposit).
    pub principal: MoneyNature,
    /// The interest (the reward of a lender or a lessor).
    pub interest: MoneyNature,
}

/// One correspondence opposite the money holder.
#[derive(Debug, Clone, PartialEq)]
pub struct SettlementLeg {
    pub account: String,
    pub subs: Vec<String>,
    /// The amount in the holder currency with its hryvnias (for the hryvnia the two are the same).
    pub money: Valued,
    /// Code of the seeded cash-flow item of the leg.
    pub cash_flow: &'static str,
    pub content: String,
}

/// How a payment under a financial contract is posted.
#[derive(Debug, Clone)]
pub struct Settlement {
    /// Legs opposite the money holder, in the order of ЦКУ ст. 534 (interest, then principal).
    pub legs: Vec<SettlementLeg>,
    /// Entries that do not involve the money holder: the interest accrued up to the payment
    /// date (Дт 951 Кт 684, Дт 373 Кт 732) and exchange differences of the settled items.
    pub entries: Vec<GlEntry>,
    /// Movements in the finance module's registers.
    pub movements: Vec<RegMovement>,
    /// The interest part of the payment, in the holder currency.
    pub interest: CurAmount,
    /// The principal part of the payment, in the holder currency.
    pub principal: CurAmount,
    /// The nature of the money in the principal and in the interest (a lessee's payment under a
    /// finance lease repays a liability for an asset).
    pub natures: PartNatures,
}

impl Settlement {
    /// An empty settlement in the holder currency `currency`, with parts of the natures `natures`.
    pub fn empty(currency: Currency, natures: PartNatures) -> Self {
        Settlement {
            legs: Vec::new(),
            entries: Vec::new(),
            movements: Vec::new(),
            interest: CurAmount::zero(currency),
            principal: CurAmount::zero(currency),
            natures,
        }
    }
}

/// The current part of a long-term liability of a financial contract on a balance date
/// the principal of the schedule payments due within 12 months after the date.
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentPortion {
    pub counterparty: Id,
    pub contract: Id,
    /// Long-term account of the contract (501–506, 531, 532, 55).
    pub long_account: String,
    /// Account of the current part (611 or 612).
    pub current_account: String,
    /// Subconto of the long-term account.
    pub long_subs: Vec<String>,
    /// Subconto of the current account.
    pub current_subs: Vec<String>,
    /// Target balance of the current account, in the contract currency (the hryvnia for a
    /// hryvnia liability).
    pub target: CurAmount,
}

impl CurrentPortion {
    /// The currency of a foreign-currency liability (`None` for the hryvnia).
    pub fn foreign_currency(&self) -> Option<Currency> {
        let c = self.target.currency();
        c.is_foreign().then_some(c)
    }
}

/// The finance module's service (implemented by `mod-finance`).
#[engine_macros::scoped]
pub trait DebtSettlement: Send + Sync {
    /// Whether the contract has financial terms (`contract.finKind`).
    fn is_financial(&self, ctx: &dyn crate::posting::BoundedReads, contract: &Id) -> Result<bool>;

    /// The activity kind of a contract, taken from its financial contract kind (`contract.finKind`,
    /// НП(С)БО 1 розд. I п. 3). The exchange difference of the contract's items follows it when the
    /// card leaves «Вид діяльності» blank ([`crate::accounting::fx::activity::contract_activity`]).
    /// `None` if the contract has no financial terms.
    fn kind_activity(&self, contract: &CatalogItem) -> Result<Option<CashFlowActivity>>;

    /// Splits a payment under a financial contract. `Ok(None)` if the contract is not a financial
    /// one: the operation keeps its usual behaviour. Field errors (`contract`, `amount`,
    /// `interestAmount`) are returned as `Error::Validation`.
    fn settle(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        req: &SettlementRequest<'_>,
    ) -> Result<Option<Settlement>>;

    /// Current parts of the long-term liabilities of financial contracts on a balance date.
    fn current_portions(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        date: chrono::NaiveDate,
    ) -> Result<Vec<CurrentPortion>>;
}
