//! Operations (види операцій) of money documents.

use engine::core_catalogs::{CashFlowActivity, INSURANCE_GROUP, TaxRoot};
use engine::meta::PartyRole;
use engine::settlements::Side;

/// Direction of money relative to the holder (`IN` / `OUT` in the results of the methods).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "CashDirection")]
pub enum Direction {
    /// Money comes in (Дт 311/301).
    In,
    /// Money goes out (Кт 311/301).
    Out,
}

impl Direction {
    pub fn sign(self) -> i8 {
        match self {
            Direction::In => 1,
            Direction::Out => -1,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Direction::In => "IN",
            Direction::Out => "OUT",
        }
    }
}

/// A kind of money document operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    // incoming
    CustomerPayment,
    SupplierRefund,
    Loan,
    CashDeposit,
    BankWithdrawal,
    AccountableReturn,
    AcquiringSettlement,
    // financial contracts (mod-finance)
    LoanCollection,
    InterestReceived,
    LeaseReceipt,
    DepositReturn,
    OtherIncome,
    // outgoing
    SupplierPayment,
    CustomerRefund,
    TaxPayment,
    SalaryPayment,
    BankFee,
    VatAccountTopup,
    OwnTransfer,
    AccountableIssue,
    LoanRepayment,
    CashWithdrawal,
    BankDeposit,
    // financial contracts (mod-finance)
    LoanFee,
    LoanIssue,
    LeasePayment,
    DepositPlacement,
    /// Дт 671 Кт 311 / 301: the dividends left to pay to a participant after the taxes withheld
    /// at the accrual (Закон № 2275-VIII ст. 26 ч. 1; ПКУ пп. 170.5.4).
    DividendPayment,
    OtherExpense,
}

impl Op {
    /// The operation under a financial contract that the finance module's port settles
    /// (`engine::ports::FinanceOperation`, direction included); `None` if this is not one of them.
    pub fn finance_operation(self) -> Option<engine::ports::FinanceOperation> {
        use engine::ports::FinanceOperation as F;
        Some(match self {
            Op::Loan => F::Loan,
            Op::LoanRepayment => F::LoanRepayment,
            Op::LoanFee => F::LoanFee,
            Op::LoanIssue => F::LoanIssue,
            Op::LoanCollection => F::LoanCollection,
            Op::InterestReceived => F::InterestReceived,
            Op::LeasePayment => F::LeasePayment,
            Op::LeaseReceipt => F::LeaseReceipt,
            Op::DepositPlacement => F::DepositPlacement,
            Op::DepositReturn => F::DepositReturn,
            Op::CustomerPayment
            | Op::SupplierRefund
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AccountableReturn
            | Op::AcquiringSettlement
            | Op::OtherIncome
            | Op::SupplierPayment
            | Op::CustomerRefund
            | Op::TaxPayment
            | Op::SalaryPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AccountableIssue
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::DividendPayment
            | Op::OtherExpense => return None,
        })
    }

    /// Code stored in `header.operation`.
    pub fn code(self) -> &'static str {
        match self {
            Op::CustomerPayment => engine::cash::OP_CUSTOMER_PAYMENT,
            Op::SupplierRefund => "SUPPLIER_REFUND",
            Op::Loan => "LOAN",
            Op::CashDeposit => "CASH_DEPOSIT",
            Op::BankWithdrawal => "BANK_WITHDRAWAL",
            Op::AccountableReturn => "ACCOUNTABLE_RETURN",
            Op::AcquiringSettlement => "ACQUIRING_SETTLEMENT",
            Op::OtherIncome | Op::OtherExpense => "OTHER",
            Op::SupplierPayment => "SUPPLIER_PAYMENT",
            Op::CustomerRefund => "CUSTOMER_REFUND",
            Op::TaxPayment => engine::cash::OP_TAX_PAYMENT,
            Op::SalaryPayment => "SALARY_PAYMENT",
            Op::BankFee => "BANK_FEE",
            Op::VatAccountTopup => "VAT_ACCOUNT_TOPUP",
            Op::OwnTransfer => "OWN_TRANSFER",
            Op::AccountableIssue => "ACCOUNTABLE_ISSUE",
            Op::LoanRepayment => "LOAN_REPAYMENT",
            Op::CashWithdrawal => "CASH_WITHDRAWAL",
            Op::BankDeposit => "BANK_DEPOSIT",
            Op::LoanCollection => "LOAN_COLLECTION",
            Op::InterestReceived => "INTEREST_RECEIVED",
            Op::LeaseReceipt | Op::LeasePayment => "LEASE_PAYMENT",
            Op::DepositReturn => "DEPOSIT_RETURN",
            Op::LoanFee => "LOAN_FEE",
            Op::LoanIssue => "LOAN_ISSUE",
            Op::DepositPlacement => "DEPOSIT_PLACEMENT",
            Op::DividendPayment => "DIVIDEND_PAYMENT",
        }
    }

    /// Label shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Op::CustomerPayment => "Оплата від покупця",
            Op::SupplierRefund => "Повернення коштів постачальником",
            Op::Loan => "Отримання кредиту (позики)",
            Op::CashDeposit => "Внесення готівки на рахунок",
            Op::BankWithdrawal => "Отримання готівки з банку",
            Op::AccountableReturn => "Повернення підзвітної суми",
            Op::AcquiringSettlement => "Відшкодування за еквайрингом",
            Op::OtherIncome => "Інше надходження",
            Op::SupplierPayment => "Оплата постачальнику",
            Op::CustomerRefund => "Повернення коштів покупцю",
            Op::TaxPayment => "Сплата податків і зборів",
            Op::SalaryPayment => "Виплата заробітної плати",
            Op::BankFee => "Банківська комісія",
            Op::VatAccountTopup => "Поповнення електронного рахунку в СЕА ПДВ",
            Op::OwnTransfer => "Переказ на власний рахунок",
            Op::AccountableIssue => "Видача під звіт",
            Op::LoanRepayment => "Погашення кредиту (позики)",
            Op::CashWithdrawal => "Зняття готівки в касу",
            Op::BankDeposit => "Здача готівки в банк",
            Op::OtherExpense => "Інше списання",
            Op::LoanCollection => "Повернення виданої позики",
            Op::InterestReceived => "Отримання відсотків",
            Op::LeaseReceipt => "Орендна плата від орендаря",
            Op::DepositReturn => "Повернення депозиту",
            Op::LoanFee => "Комісія за кредитом",
            Op::LoanIssue => "Видача позики",
            Op::LeasePayment => "Орендний платіж",
            Op::DepositPlacement => "Розміщення депозиту",
            Op::DividendPayment => "Виплата дивідендів",
        }
    }

    pub fn direction(self) -> Direction {
        match self {
            Op::CustomerPayment
            | Op::SupplierRefund
            | Op::Loan
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AccountableReturn
            | Op::AcquiringSettlement
            | Op::LoanCollection
            | Op::InterestReceived
            | Op::LeaseReceipt
            | Op::DepositReturn
            | Op::OtherIncome => Direction::In,
            Op::SupplierPayment
            | Op::CustomerRefund
            | Op::TaxPayment
            | Op::SalaryPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AccountableIssue
            | Op::LoanRepayment
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::LoanFee
            | Op::LoanIssue
            | Op::LeasePayment
            | Op::DepositPlacement
            | Op::DividendPayment
            | Op::OtherExpense => Direction::Out,
        }
    }

    /// Settlement side for operations with counterparties' debts and advances.
    pub fn side(self) -> Option<Side> {
        match self {
            Op::CustomerPayment | Op::CustomerRefund => Some(Side::Customer),
            Op::SupplierPayment | Op::SupplierRefund => Some(Side::Supplier),
            Op::Loan
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AccountableReturn
            | Op::AcquiringSettlement
            | Op::LoanCollection
            | Op::InterestReceived
            | Op::LeaseReceipt
            | Op::DepositReturn
            | Op::OtherIncome
            | Op::TaxPayment
            | Op::SalaryPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AccountableIssue
            | Op::LoanRepayment
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::LoanFee
            | Op::LoanIssue
            | Op::LeasePayment
            | Op::DepositPlacement
            | Op::DividendPayment
            | Op::OtherExpense => None,
        }
    }

    /// Whether the payment reduces the counterparty's balance (payment) rather than an advance
    /// (refund).
    pub fn is_refund(self) -> bool {
        matches!(self, Op::CustomerRefund | Op::SupplierRefund)
    }

    pub fn needs_counterparty(self) -> bool {
        self.side().is_some() || matches!(self, Op::Loan | Op::LoanRepayment) || self.is_financial()
    }

    /// Operations under financial contracts that only the finance module posts
    /// (the port `engine::ports::DebtSettlement`).
    pub fn is_financial(self) -> bool {
        matches!(
            self,
            Op::LoanCollection
                | Op::InterestReceived
                | Op::LeaseReceipt
                | Op::DepositReturn
                | Op::LoanFee
                | Op::LoanIssue
                | Op::LeasePayment
                | Op::DepositPlacement
        )
    }

    /// Operations that settle a contract with financial terms: those that only the finance module
    /// posts and the loan operations, which this module posts itself under ordinary contracts.
    pub fn uses_finance(self) -> bool {
        self.is_financial() || matches!(self, Op::Loan | Op::LoanRepayment)
    }

    /// The contract kinds (`contract.kind`) acceptable for the operation. Customer operations
    /// accept the customer-side kinds («З покупцем», «Інший» and module kinds such as «З
    /// комісіонером»), supplier operations accept the supplier-side ones, and other operations do
    /// not restrict the kind. `build` completes the lists from the registry of contract kinds
    /// (`engine::settlements::CUSTOMER_SIDE`).
    pub fn contract_kinds(self) -> Option<&'static [&'static str]> {
        match self.side()? {
            Side::Customer => Some(engine::core_catalogs::CUSTOMER_SIDE),
            Side::Supplier => Some(engine::core_catalogs::SUPPLIER_SIDE),
        }
    }

    /// Text of a contract of the wrong kind (the text of `money_common::validate::check_contract`).
    pub fn contract_kind_message(self) -> Option<String> {
        let what = match self.side()? {
            Side::Customer => "з покупцем",
            Side::Supplier => "з постачальником",
        };
        Some(format!(
            "Операція «{}» потребує договору {what}, а «{{value}}» має інший вид",
            self.label()
        ))
    }

    /// Operations that name the counterparty without a contract: the participant a dividend is
    /// paid to (the subconto of 671, Інструкція № 291).
    pub fn names_participant(self) -> bool {
        self == Op::DividendPayment
    }

    /// The role of the counterparty in the operation: depending on the operation, the same field
    /// `counterparty` holds a supplier, a buyer, the Treasury or a participant. `None` if the
    /// operation has no counterparty or no single role (interest received is paid by a borrower or
    /// by the bank holding a deposit, depending on the contract).
    pub const fn counterparty_role(self) -> Option<PartyRole> {
        match self {
            Op::CustomerPayment | Op::CustomerRefund => Some(PartyRole::BUYER),
            Op::SupplierPayment | Op::SupplierRefund => Some(PartyRole::SUPPLIER),
            Op::Loan | Op::LoanRepayment | Op::LoanFee => Some(PartyRole::LENDER),
            Op::LoanIssue | Op::LoanCollection => Some(PartyRole::BORROWER),
            Op::LeaseReceipt => Some(PartyRole::LESSEE),
            Op::LeasePayment => Some(PartyRole::LESSOR),
            Op::DepositPlacement | Op::DepositReturn => Some(PartyRole::BANK),
            Op::DividendPayment => Some(PartyRole::PARTICIPANT),
            Op::TaxPayment => Some(PartyRole::TREASURY),
            Op::InterestReceived
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AccountableReturn
            | Op::AcquiringSettlement
            | Op::OtherIncome
            | Op::SalaryPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AccountableIssue
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::OtherExpense => None,
        }
    }

    /// The role of the employee of the operation.
    pub const fn employee_role(self) -> Option<PartyRole> {
        match self {
            Op::SalaryPayment => Some(PartyRole::EMPLOYEE),
            Op::AccountableIssue | Op::AccountableReturn => Some(PartyRole::ACCOUNTABLE_PERSON),
            Op::CustomerPayment
            | Op::SupplierRefund
            | Op::Loan
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AcquiringSettlement
            | Op::OtherIncome
            | Op::SupplierPayment
            | Op::CustomerRefund
            | Op::TaxPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::LoanRepayment
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::LoanCollection
            | Op::InterestReceived
            | Op::LeaseReceipt
            | Op::DepositReturn
            | Op::LoanFee
            | Op::LoanIssue
            | Op::LeasePayment
            | Op::DepositPlacement
            | Op::DividendPayment
            | Op::OtherExpense => None,
        }
    }

    pub fn needs_employee(self) -> bool {
        matches!(
            self,
            Op::SalaryPayment | Op::AccountableIssue | Op::AccountableReturn
        )
    }

    /// Code of the default cash-flow item («Зміни у виборі статті за
    /// замовчуванням»). For payments with a split this is the item of the debt part; the
    /// advance part uses [`Op::advance_cash_flow`]. The contract activity
    /// ([`contract_cash_flow`]), the tax account ([`tax_cash_flow`]) and the corresponding
    /// account of «Інше» ([`infer_cash_flow`]) refine it.
    pub fn cash_flow(self) -> &'static str {
        match self {
            Op::CustomerPayment => "customer_receipts",
            Op::SupplierPayment => "supplier_payments",
            // A refund of an advance received is an outflow of line 3140, a refund by a supplier an
            // inflow of line 3020.
            Op::CustomerRefund => "advance_refunds_paid",
            Op::SupplierRefund => "advance_refunds_received",
            Op::Loan => "borrowings_received",
            Op::LoanRepayment => "borrowings_repaid",
            Op::CashDeposit
            | Op::BankWithdrawal
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::VatAccountTopup
            | Op::OwnTransfer
            // Reimbursement of card sales moves money between own accounts (333 → 311); the bank
            // commission goes to `bank_fees`.
            | Op::AcquiringSettlement => "own_transfers",
            Op::AccountableReturn | Op::AccountableIssue => "accountable",
            Op::TaxPayment => "taxes",
            Op::SalaryPayment => "salary",
            Op::BankFee => "bank_fees",
            Op::OtherIncome | Op::OtherExpense => "other",
            // mod-finance classifies the legs of a repayment.
            Op::LoanCollection => "loans_repaid_to_us",
            Op::InterestReceived => "interest_received",
            Op::LeaseReceipt => "operating_lease_receipts",
            Op::DepositReturn => "fin_investments_sale",
            Op::LoanFee => "other_financing_out",
            Op::LoanIssue => "loans_given",
            Op::LeasePayment => "finance_lease_paid",
            Op::DepositPlacement => "fin_investments_purchase",
            // НП(С)БО 1, дод. 3, рядок 3355 «Витрачання на сплату дивідендів»
            Op::DividendPayment => "dividends_paid",
        }
    }

    /// The cash-flow item that the operation alone decides («стаття заповнюється з виду операції»):
    /// the form fills it in when the operation is chosen. It is `None` when the posting refines the
    /// item by the contract, the debt, the tax or the corresponding account
    /// ([`contract_cash_flow`], [`Op::advance_cash_flow`], [`tax_cash_flow`], [`infer_cash_flow`]),
    /// or when another module classifies the legs (loans, leases, deposits). A filled field would
    /// then freeze a wrong item, so the field stays blank and says what the posting takes.
    pub fn fixed_cash_flow(self) -> Option<&'static str> {
        match self {
            Op::DividendPayment
            | Op::SalaryPayment
            | Op::AccountableIssue
            | Op::AccountableReturn
            | Op::BankFee
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AcquiringSettlement => Some(self.cash_flow()),
            Op::CustomerPayment
            | Op::SupplierRefund
            | Op::Loan
            | Op::LoanCollection
            | Op::InterestReceived
            | Op::LeaseReceipt
            | Op::DepositReturn
            | Op::OtherIncome
            | Op::SupplierPayment
            | Op::CustomerRefund
            | Op::TaxPayment
            | Op::LoanRepayment
            | Op::LoanFee
            | Op::LoanIssue
            | Op::LeasePayment
            | Op::DepositPlacement
            | Op::OtherExpense => None,
        }
    }

    /// Cash-flow item of the advance part of a split payment: advances received (3015) and
    /// advances paid (3135).
    pub fn advance_cash_flow(self) -> &'static str {
        match self {
            Op::CustomerPayment => "advances_received",
            Op::SupplierPayment => "advances_paid",
            Op::SupplierRefund
            | Op::Loan
            | Op::CashDeposit
            | Op::BankWithdrawal
            | Op::AccountableReturn
            | Op::AcquiringSettlement
            | Op::LoanCollection
            | Op::InterestReceived
            | Op::LeaseReceipt
            | Op::DepositReturn
            | Op::OtherIncome
            | Op::CustomerRefund
            | Op::TaxPayment
            | Op::SalaryPayment
            | Op::BankFee
            | Op::VatAccountTopup
            | Op::OwnTransfer
            | Op::AccountableIssue
            | Op::LoanRepayment
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::LoanFee
            | Op::LoanIssue
            | Op::LeasePayment
            | Op::DepositPlacement
            | Op::DividendPayment
            | Op::OtherExpense => self.cash_flow(),
        }
    }

    /// Operation by code among the allowed ones.
    pub fn parse(code: &str, allowed: &[Op]) -> Option<Op> {
        allowed.iter().copied().find(|o| o.code() == code)
    }

    /// Every operation, in the order of the [`Op::next`] chain. The list is closed: the module's
    /// test checks that it matches the chain, and a new variant does not compile without its place
    /// in the chain and its nature.
    pub const ALL: [Op; 29] = [
        Op::CustomerPayment,
        Op::SupplierRefund,
        Op::Loan,
        Op::CashDeposit,
        Op::BankWithdrawal,
        Op::AccountableReturn,
        Op::AcquiringSettlement,
        Op::LoanCollection,
        Op::InterestReceived,
        Op::LeaseReceipt,
        Op::DepositReturn,
        Op::OtherIncome,
        Op::SupplierPayment,
        Op::CustomerRefund,
        Op::TaxPayment,
        Op::SalaryPayment,
        Op::BankFee,
        Op::VatAccountTopup,
        Op::OwnTransfer,
        Op::AccountableIssue,
        Op::LoanRepayment,
        Op::CashWithdrawal,
        Op::BankDeposit,
        Op::LoanFee,
        Op::LoanIssue,
        Op::LeasePayment,
        Op::DepositPlacement,
        Op::DividendPayment,
        Op::OtherExpense,
    ];

    /// The operation after `op` in the closed list ([`Op::ALL`]): the first one after `None`,
    /// `None` after the last one. An exhaustive `match`: a new operation has to take its place.
    pub const fn next(op: Option<Op>) -> Option<Op> {
        match op {
            None => Some(Op::CustomerPayment),
            Some(Op::CustomerPayment) => Some(Op::SupplierRefund),
            Some(Op::SupplierRefund) => Some(Op::Loan),
            Some(Op::Loan) => Some(Op::CashDeposit),
            Some(Op::CashDeposit) => Some(Op::BankWithdrawal),
            Some(Op::BankWithdrawal) => Some(Op::AccountableReturn),
            Some(Op::AccountableReturn) => Some(Op::AcquiringSettlement),
            Some(Op::AcquiringSettlement) => Some(Op::LoanCollection),
            Some(Op::LoanCollection) => Some(Op::InterestReceived),
            Some(Op::InterestReceived) => Some(Op::LeaseReceipt),
            Some(Op::LeaseReceipt) => Some(Op::DepositReturn),
            Some(Op::DepositReturn) => Some(Op::OtherIncome),
            Some(Op::OtherIncome) => Some(Op::SupplierPayment),
            Some(Op::SupplierPayment) => Some(Op::CustomerRefund),
            Some(Op::CustomerRefund) => Some(Op::TaxPayment),
            Some(Op::TaxPayment) => Some(Op::SalaryPayment),
            Some(Op::SalaryPayment) => Some(Op::BankFee),
            Some(Op::BankFee) => Some(Op::VatAccountTopup),
            Some(Op::VatAccountTopup) => Some(Op::OwnTransfer),
            Some(Op::OwnTransfer) => Some(Op::AccountableIssue),
            Some(Op::AccountableIssue) => Some(Op::LoanRepayment),
            Some(Op::LoanRepayment) => Some(Op::CashWithdrawal),
            Some(Op::CashWithdrawal) => Some(Op::BankDeposit),
            Some(Op::BankDeposit) => Some(Op::LoanFee),
            Some(Op::LoanFee) => Some(Op::LoanIssue),
            Some(Op::LoanIssue) => Some(Op::LeasePayment),
            Some(Op::LeasePayment) => Some(Op::DepositPlacement),
            Some(Op::DepositPlacement) => Some(Op::DividendPayment),
            Some(Op::DividendPayment) => Some(Op::OtherExpense),
            Some(Op::OtherExpense) => None,
        }
    }

    /// The nature of the operation's money. The module that moves the money declares it, and the
    /// income book of a single tax payer reads it from the core register `money_nature`, never from
    /// the operation code. The sign of the movement is the direction of the operation
    /// ([`Op::direction`]).
    pub const fn nature(self) -> OpNature {
        use engine::cash::MoneyNature as N;
        OpNature::Of(match self {
            Op::CustomerPayment | Op::CustomerRefund => N::Sale,
            Op::SupplierPayment | Op::SupplierRefund => N::Purchase,
            Op::Loan | Op::LoanRepayment => N::Loan,
            // ПКУ пп. 1 п. 292.1: money moving between own holders (through 333 / 334, to another
            // own account, to the VAT account of the СЕА) is never income.
            Op::CashDeposit
            | Op::BankWithdrawal
            | Op::CashWithdrawal
            | Op::BankDeposit
            | Op::VatAccountTopup
            | Op::OwnTransfer => N::InternalTransfer,
            Op::AccountableReturn | Op::AccountableIssue => N::Accountable,
            // The acquirer credits the card sales of the checks less its commission (the gross
            // amount is the field «Сума операцій за картками»).
            Op::AcquiringSettlement => N::AcquirerCredit,
            // A loan given and a deposit come back, so neither is income.
            Op::LoanCollection | Op::DepositReturn | Op::LoanIssue | Op::DepositPlacement => {
                N::Lending
            }
            // Interest is a passive income (not of an individual entrepreneur on the single tax,
            // the income of a legal entity).
            Op::InterestReceived => N::PassiveIncome,
            Op::LeaseReceipt => N::OtherIncome,
            Op::LeasePayment | Op::LoanFee => N::OtherExpense,
            Op::TaxPayment => N::Tax,
            Op::SalaryPayment => N::Salary,
            Op::BankFee => N::BankFee,
            Op::DividendPayment => N::Dividends,
            Op::OtherIncome | Op::OtherExpense => return OpNature::ByCorrAccount,
        })
    }
}

/// The nature of the money of an operation ([`Op::nature`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpNature {
    /// The operation alone determines it.
    Of(engine::cash::MoneyNature),
    /// «Інше надходження» / «Інше списання»: the role of the corresponding account determines it
    /// ([`engine::cash::MoneyNature::of_counter_account`]; an account without a role gives
    /// «Потребує класифікації»).
    ByCorrAccount,
}

/// The cash-flow item of a settlement payment under a contract of investing or financing activity
/// («оплата за договором `activity = investing` → `noncurrent_purchase` (3260), аванс за ним — теж
/// 3260»). `None` if the operating items of the operation apply.
pub fn contract_cash_flow(op: Op, activity: CashFlowActivity) -> Option<&'static str> {
    match (activity, op) {
        (CashFlowActivity::Operating, _) => None,
        (CashFlowActivity::Investing, Op::CustomerPayment) => Some("noncurrent_sale"),
        (CashFlowActivity::Investing, Op::SupplierPayment) => Some("noncurrent_purchase"),
        (CashFlowActivity::Investing, Op::CustomerRefund) => Some("other_investing_out"),
        (CashFlowActivity::Investing, Op::SupplierRefund) => Some("other_investing_in"),
        (CashFlowActivity::Financing, Op::CustomerPayment | Op::SupplierRefund) => {
            Some("other_financing_in")
        }
        (CashFlowActivity::Financing, Op::SupplierPayment | Op::CustomerRefund) => {
            Some("other_financing_out")
        }
        _ => None,
    }
}

/// The cash-flow item of a tax payment, chosen by the tax's settlement account: ЄСВ (65x) is a
/// payment of social contributions (line 3110), the rest are taxes (3115). The groups and
/// sub-accounts of the kinds of payment are those of the core (`engine::core_catalogs`).
pub fn tax_cash_flow(account: &str) -> &'static str {
    if account.starts_with(INSURANCE_GROUP) {
        "social_contributions"
    } else {
        "taxes"
    }
}

/// Typical corresponding accounts of the cash-flow items (column «Типова
/// кор. рахунку»), unambiguous ones only: `(direction, account prefix, item)`.
const CORR_ITEMS: &[(Direction, &str, &str)] = &[
    // inflows: the credited account
    (Direction::In, "36", "customer_receipts"),
    (Direction::In, "34", "customer_receipts"),
    (Direction::In, "70", "customer_receipts"),
    (Direction::In, TaxRoot::Taxes.code(), "tax_refunds"),
    (Direction::In, TaxRoot::Levies.code(), "tax_refunds"),
    (Direction::In, "48", "target_financing"),
    (Direction::In, "681", "advances_received"),
    (Direction::In, "371", "advance_refunds_received"),
    (Direction::In, "63", "advance_refunds_received"),
    (Direction::In, "732", "interest_on_balances"),
    (Direction::In, "374", "penalties_received"),
    (Direction::In, "715", "penalties_received"),
    (Direction::In, "713", "operating_lease_receipts"),
    (Direction::In, "14", "fin_investments_sale"),
    (Direction::In, "35", "fin_investments_sale"),
    (Direction::In, "741", "fin_investments_sale"),
    (Direction::In, "10", "noncurrent_sale"),
    (Direction::In, "11", "noncurrent_sale"),
    (Direction::In, "12", "noncurrent_sale"),
    (Direction::In, "286", "noncurrent_sale"),
    (Direction::In, "731", "dividends_received"),
    (Direction::In, "183", "loans_repaid_to_us"),
    (Direction::In, "40", "equity_received"),
    (Direction::In, "42", "equity_received"),
    (Direction::In, "46", "equity_received"),
    (Direction::In, "50", "borrowings_received"),
    (Direction::In, "52", "borrowings_received"),
    (Direction::In, "55", "borrowings_received"),
    (Direction::In, "60", "borrowings_received"),
    // outflows: the debited account
    (Direction::Out, "63", "supplier_payments"),
    (Direction::Out, "20", "supplier_payments"),
    (Direction::Out, "22", "supplier_payments"),
    (Direction::Out, "23", "supplier_payments"),
    (Direction::Out, "28", "supplier_payments"),
    (Direction::Out, "39", "supplier_payments"),
    (Direction::Out, "91", "supplier_payments"),
    (Direction::Out, "92", "supplier_payments"),
    (Direction::Out, "93", "supplier_payments"),
    (Direction::Out, "66", "salary"),
    (Direction::Out, INSURANCE_GROUP, "social_contributions"),
    (Direction::Out, TaxRoot::Taxes.code(), "taxes"),
    (Direction::Out, TaxRoot::Levies.code(), "taxes"),
    (Direction::Out, "371", "advances_paid"),
    (Direction::Out, "681", "advance_refunds_paid"),
    (Direction::Out, "36", "advance_refunds_paid"),
    (Direction::Out, "14", "fin_investments_purchase"),
    (Direction::Out, "35", "fin_investments_purchase"),
    (Direction::Out, "10", "noncurrent_purchase"),
    (Direction::Out, "11", "noncurrent_purchase"),
    (Direction::Out, "12", "noncurrent_purchase"),
    (Direction::Out, "15", "noncurrent_purchase"),
    (Direction::Out, "183", "loans_given"),
    (Direction::Out, "45", "own_shares_buyback"),
    (Direction::Out, "50", "borrowings_repaid"),
    (Direction::Out, "52", "borrowings_repaid"),
    (Direction::Out, "55", "borrowings_repaid"),
    (Direction::Out, "60", "borrowings_repaid"),
    (Direction::Out, "61", "borrowings_repaid"),
    (Direction::Out, "671", "dividends_paid"),
    (Direction::Out, "684", "interest_paid"),
    (Direction::Out, "531", "finance_lease_paid"),
];

/// Cash-flow item of «Інше надходження» / «Інше списання» by the corresponding account (the
/// longest matching prefix of [`CORR_ITEMS`]); `other` (3095 / 3190) when nothing matches.
///
/// ```
/// use mod_cash::model::ops::{Direction, infer_cash_flow};
/// assert_eq!(infer_cash_flow(Direction::Out, "684"), "interest_paid");
/// assert_eq!(infer_cash_flow(Direction::In, "4011"), "equity_received");
/// assert_eq!(infer_cash_flow(Direction::Out, "377"), "other");
/// ```
pub fn infer_cash_flow(direction: Direction, account: &str) -> &'static str {
    CORR_ITEMS
        .iter()
        .filter(|(d, prefix, _)| *d == direction && account.starts_with(prefix))
        .max_by_key(|(_, prefix, _)| prefix.len())
        .map(|(_, _, item)| *item)
        // saturate: an account without its own item gets the item «other»
        .unwrap_or("other")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The list of operations is closed: it is the [`Op::next`] chain, with each operation once.
    #[test]
    fn every_operation_is_in_the_closed_list_once() {
        let mut chain = Vec::new();
        let mut op = Op::next(None);
        while let Some(o) = op {
            assert!(!chain.contains(&o), "{o:?} twice");
            chain.push(o);
            op = Op::next(Some(o));
        }
        assert_eq!(chain, Op::ALL);
    }

    /// Money moving between own holders, and money lent or deposited that comes back, is never
    /// income (ПКУ пп. 1 п. 292.1); interest is passive income.
    #[test]
    fn the_nature_of_the_operations_that_are_no_income() {
        use engine::cash::MoneyNature as N;
        for op in [
            Op::OwnTransfer,
            Op::VatAccountTopup,
            Op::CashDeposit,
            Op::BankWithdrawal,
        ] {
            assert_eq!(op.nature(), OpNature::Of(N::InternalTransfer), "{op:?}");
        }
        for op in [Op::DepositReturn, Op::LoanCollection] {
            assert_eq!(op.nature(), OpNature::Of(N::Lending), "{op:?}");
        }
        assert_eq!(
            Op::InterestReceived.nature(),
            OpNature::Of(N::PassiveIncome)
        );
        assert_eq!(
            Op::AcquiringSettlement.nature(),
            OpNature::Of(N::AcquirerCredit)
        );
        assert_eq!(Op::OtherIncome.nature(), OpNature::ByCorrAccount);
    }

    #[test]
    fn sides_and_cash_flows() {
        assert_eq!(Op::CustomerPayment.side(), Some(Side::Customer));
        assert_eq!(Op::SupplierRefund.side(), Some(Side::Supplier));
        assert!(Op::CustomerRefund.is_refund());
        assert!(!Op::SupplierPayment.is_refund());
        assert_eq!(Op::CustomerPayment.advance_cash_flow(), "advances_received");
        assert_eq!(Op::SupplierPayment.advance_cash_flow(), "advances_paid");
        assert_eq!(Op::SupplierPayment.cash_flow(), "supplier_payments");
        assert_eq!(Op::CustomerRefund.cash_flow(), "advance_refunds_paid");
        assert_eq!(Op::SupplierRefund.cash_flow(), "advance_refunds_received");
        assert_eq!(Op::Loan.cash_flow(), "borrowings_received");
        assert_eq!(Op::LoanRepayment.cash_flow(), "borrowings_repaid");
        assert_eq!(Op::TaxPayment.cash_flow(), "taxes");
        assert_eq!(Op::AcquiringSettlement.cash_flow(), "own_transfers");
        assert_eq!(Op::AcquiringSettlement.direction(), Direction::In);
        assert_eq!(Op::DividendPayment.direction(), Direction::Out);
        assert_eq!(Op::DividendPayment.cash_flow(), "dividends_paid");
        assert!(Op::DividendPayment.names_participant());
        assert!(!Op::DividendPayment.needs_counterparty());
    }

    #[test]
    fn tax_items_by_account() {
        assert_eq!(tax_cash_flow("651"), "social_contributions");
        assert_eq!(tax_cash_flow("641"), "taxes");
        assert_eq!(tax_cash_flow("642"), "taxes");
    }

    #[test]
    fn contract_activity_items() {
        use CashFlowActivity::*;
        assert_eq!(contract_cash_flow(Op::SupplierPayment, Operating), None);
        assert_eq!(
            contract_cash_flow(Op::SupplierPayment, Investing),
            Some("noncurrent_purchase")
        );
        assert_eq!(
            contract_cash_flow(Op::CustomerPayment, Investing),
            Some("noncurrent_sale")
        );
        assert_eq!(
            contract_cash_flow(Op::SupplierRefund, Financing),
            Some("other_financing_in")
        );
        assert_eq!(contract_cash_flow(Op::Loan, Investing), None);
    }

    #[test]
    fn items_inferred_from_the_corresponding_account() {
        // The longest matching prefix wins: 681 is an advance refund, 641 a tax.
        assert_eq!(
            infer_cash_flow(Direction::Out, "681"),
            "advance_refunds_paid"
        );
        assert_eq!(infer_cash_flow(Direction::In, "6411"), "tax_refunds");
        assert_eq!(
            infer_cash_flow(Direction::Out, "6511"),
            "social_contributions"
        );
        assert_eq!(infer_cash_flow(Direction::Out, "671"), "dividends_paid");
        assert_eq!(
            infer_cash_flow(Direction::In, "732"),
            "interest_on_balances"
        );
        assert_eq!(infer_cash_flow(Direction::In, "601"), "borrowings_received");
        assert_eq!(
            infer_cash_flow(Direction::Out, "152"),
            "noncurrent_purchase"
        );
        // 377 is used for many kinds of settlements: no default
        assert_eq!(infer_cash_flow(Direction::In, "377"), "other");
        assert_eq!(infer_cash_flow(Direction::Out, "949"), "other");
    }
}
