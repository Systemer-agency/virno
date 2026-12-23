//! The accounting core's rules on the books: «register = ledger» for `settlements`, `stock`, `cash`
//! and `accountable` (amount, quantity, currency, derived from the declarations of their mirrors),
//! the state rule of `stock`, and the core rules on the period lock of the write API, the life
//! cycle of a recorder, the subconto of entries, the trial balance, the audit chain, document
//! history, balances by the nature of the accounts, the chart, parameters and policy, the mirrors
//! at the end of every month, money exchange rates and revaluation, and the required analytics. The
//! framework (rule trait, the mirror declaration, `LedgerMatch`, the checks) is
//! [`crate::platform::integrity`]. The mirror of a core service's register lives with the register
//! in the folder of that service (`settlements`, `cash`, `stock`, `accountable`); this list keeps
//! the order of the rules.

mod balances;
mod base_date;
mod base_side;
mod books;
mod chart;
mod contract_side;
pub(crate) mod declared;
mod documents;
mod entries;
mod lifecycle;
pub(crate) mod links;
mod mirrors;
mod nonresident_mode;
pub(crate) mod notices;
pub(crate) mod numbering;
mod period_lock;
mod rates;
mod reports;
mod schema_guards;
mod stock_zero_qty_zero_amount;
mod subconto;
mod tax_entries;
mod valued_zero_qty_zero_amount;

pub use crate::accounting::accountable::register::accountable_matches_ledger;
pub use crate::accounting::cash::register::{
    BANK_ACCOUNTS, CASH_DESK_ACCOUNTS, cash_currency_matches_ledger, cash_matches_ledger,
};
pub use crate::accounting::fx::invariants::{
    ADVANCES_NOT_REVALUED, AdvancesNotRevalued, ENTRY_MONEY_FX_RATE, EntryMoneyFxRate,
    FX_MONETARY_REVALUED, FX_SETTLEMENT_FIRST_EVENT_RATE, FxMonetaryRevalued,
    FxSettlementFirstEventRate,
};
pub use crate::accounting::settlements::invariants::{
    ADVANCE_ACCOUNTS_SIGN, AdvanceAccountsSign, CONTRACT_PAYMENTS_HAVE_VAT_EVENTS,
    ContractPaymentsHaveVatEvents, OpeningSettlementsCurrencyAmount,
    SETTLEMENTS_DEBT_ADVANCE_SPLIT, SETTLEMENTS_PARTY_ACCOUNT, SETTLEMENTS_VAT_MATCHES_EVENTS,
    SETTLEMENTS_VAT_WITHIN_AMOUNT, SettlementsDebtAdvanceSplit, SettlementsNoVatOutsideVat,
    SettlementsPartyAccount, SettlementsVatMatchesEvents, SettlementsVatWithinAmount,
};
pub use crate::accounting::settlements::register::{
    CUSTOMER_ACCOUNTS, SUPPLIER_ACCOUNTS, settlements_currency_matches_ledger,
    settlements_match_ledger,
};
pub use crate::accounting::stock::register::{
    is_stock_account, stock_matches_ledger, stock_qty_matches_ledger,
};
pub use crate::accounting::vat::invariants::{
    VAT_AMOUNT_EQUALS_BASE_TIMES_RATE, VAT_AMOUNT_EQUALS_BASE_TIMES_RATE_RULE,
    VAT_EVENTS_MATCH_DOCUMENT_TOTALS, VAT_EVENTS_MATCH_DOCUMENT_TOTALS_RULE,
    VAT_RATE_VALID_ON_DATE, VAT_RATE_VALID_ON_DATE_RULE,
};
pub use balances::{
    BalanceSideByKind, CONTRA_NOT_EXCEEDING_BASE, OPENING_ACCOUNT, OffBalanceNotNegative,
    OpeningAccountZero,
};
pub use base_date::{BASE_DATE_NOT_BEFORE, BaseDateNotBefore};
pub use base_side::{BASE_SIDE_CONSISTENT, BaseSideConsistent};
pub use books::{AuditChainIntact, DocumentHistoryConsistent, TrialBalanceBalanced};
pub use chart::{
    CHART_ATTRIBUTES_FROZEN, CHART_LEAF_STAYS_LEAF, ChartAttributesFrozen, ChartLeafStaysLeaf,
    NormHasLegalRef, NormTimelineContinuous, PolicyFromFirstDocument,
};
pub use contract_side::{CONTRACT_KIND_MATCHES_SIDE, ContractKindMatchesSide};
pub use documents::{
    MOVEMENT_DATE_IN_OPERATION_PERIOD, MovementDateInOperationPeriod, NO_PHYSICAL_DELETE,
    NoPhysicalDelete, POSTED_HAS_MOVEMENTS, PostedHasMovements,
};
pub(crate) use entries::opening_document;
pub use entries::{
    ENTRY_CURRENCY_ON_CURRENCY_ACCOUNT, ENTRY_SUBCONTO_ACTIVE, EntryCurrencyOnCurrencyAccount,
    EntrySubcontoActive, OPENING_ACCOUNT_ONLY_OPENING_DOCS, OpeningAccountOnlyOpeningDocs,
};
pub use lifecycle::{EntryOrgIsRecorderOrg, UnpostedHasNoMovements};
pub use mirrors::{REGISTER_MATCHES_LEDGER_MONTH_END, RegisterMatchesLedgerMonthEnd};
pub use nonresident_mode::{NONRESIDENT_CONTRACT_MODE_CONFIRMED, NonresidentContractModeConfirmed};
pub use numbering::{DOCUMENT_NUMBERING_CONTINUOUS, DocumentNumberingContinuous};
pub use period_lock::PeriodLockMovements;
pub use rates::{RATE_FOR_CURRENCY_OPERATION, RateForCurrencyOperation};
pub use reports::{LedgerReportsConsistent, TrialBalanceChain};
pub use schema_guards::{SCHEMA_GUARDS_MATCH, SchemaGuardsMatch};
pub use stock_zero_qty_zero_amount::StockZeroQtyZeroAmount;
pub use subconto::{
    ENTRY_REQUIRED_SUBCONTO, EntryRequiredSubconto, EntrySubcontoSameOrg, EntrySubcontoType,
    missing_kinds, required_kinds,
};
pub use tax_entries::{TAX_ENTRY_ON_CARD_ACCOUNT, TaxEntryOnCardAccount};
pub use valued_zero_qty_zero_amount::ValuedZeroQtyZeroAmount;

use crate::platform::app::CoreBuilder;
use crate::platform::integrity::Invariant;

/// Basis of the rules «register = ledger».
pub const LEDGER_NORM: &str = "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні оборотам і залишкам синтетичного обліку); Положення № 88 п. 1.3, 3.1; наказ № 356 п. 7, 13 (відповідність облікових регістрів записам)";

/// The redaction of Закон № 996-XIV the rules were checked against (01.04.2026, № 4791-IX).
pub const LEDGER_REDACTION: kernel::trace::Redaction = (2026, 4, 1);

/// The program version that introduced the first rules (`RuleMeta::since`).
pub const SINCE: &str = "0.5.0";

/// The program version that introduced the remaining rules (`RuleMeta::since`).
pub const SINCE_WAVE8: &str = "0.8.0";

/// The version of Закон № 996-XIV that the norms of the rules were checked against.
pub(crate) const REDACTION_996: kernel::trace::Redaction = LEDGER_REDACTION;

/// The accounting core's rules with their metadata: the mirrors of the shared registers (amount,
/// quantity, currency), the period lock of the write API, the life cycle of a recorder, the
/// subconto of entries, the books as a whole, balances by the nature of the accounts, the chart,
/// parameters and policy.
pub fn core_invariants() -> Vec<Box<dyn Invariant>> {
    let rules: Vec<Box<dyn Invariant>> = vec![
        Box::new(settlements_match_ledger()),
        Box::new(stock_matches_ledger()),
        Box::new(cash_matches_ledger()),
        Box::new(StockZeroQtyZeroAmount),
        // the period lock
        Box::new(PeriodLockMovements),
        // The quantities and the currency amounts of the mirrors.
        Box::new(stock_qty_matches_ledger()),
        Box::new(cash_currency_matches_ledger()),
        Box::new(settlements_currency_matches_ledger()),
        Box::new(EntryCurrencyOnCurrencyAccount),
        // The life cycle of a recorder.
        Box::new(UnpostedHasNoMovements),
        Box::new(EntryOrgIsRecorderOrg),
        // The subconto of the entries.
        Box::new(EntrySubcontoType),
        Box::new(EntrySubcontoSameOrg),
        Box::new(EntrySubcontoActive),
        // A tax entry goes to the account on the card of its tax.
        Box::new(TaxEntryOnCardAccount),
        // Т14: the typical correspondences of Інструкція № 291 as data
        Box::new(crate::accounting::chart::CorrespondenceAllowed),
        // The sub-account of 83 matches the wear account (a warning).
        Box::new(crate::accounting::costs::invariants::DepreciationSubaccount),
        // The books as a whole.
        Box::new(TrialBalanceBalanced),
        Box::new(AuditChainIntact),
        Box::new(SchemaGuardsMatch),
        Box::new(DocumentHistoryConsistent),
        Box::new(TrialBalanceChain),
        Box::new(LedgerReportsConsistent),
        // The balances by the nature of the accounts.
        Box::new(BalanceSideByKind),
        Box::new(OffBalanceNotNegative),
        Box::new(CONTRA_NOT_EXCEEDING_BASE),
        Box::new(OpeningAccountZero),
        Box::new(OpeningAccountOnlyOpeningDocs),
        // The chart, the norms, the policy.
        Box::new(ChartAttributesFrozen),
        Box::new(ChartLeafStaysLeaf),
        Box::new(crate::accounting::chart::ChartMatchesProgram),
        Box::new(NormTimelineContinuous),
        Box::new(NormHasLegalRef),
        Box::new(PolicyFromFirstDocument),
        // The register of the accountable persons.
        Box::new(accountable_matches_ledger()),
        // The registers at the end of the month.
        Box::new(RegisterMatchesLedgerMonthEnd),
        // the currency
        Box::new(FxMonetaryRevalued),
        Box::new(EntryMoneyFxRate),
        Box::new(RateForCurrencyOperation),
        // A purchase or a sale of currency books its result only.
        Box::new(crate::accounting::fx::exchange::CurrencyExchangeNet),
        // An exchange difference on the date of an operation is the calculators'
        Box::new(crate::accounting::fx::by_calculator::FxDifferenceByCalculator),
        // the required analytics
        Box::new(EntryRequiredSubconto),
        // The families: the numbering of the cash orders and tax invoices.
        Box::new(DocumentNumberingContinuous),
        // The documents and their records.
        Box::new(MovementDateInOperationPeriod),
        Box::new(PostedHasMovements),
        Box::new(NoPhysicalDelete),
        // A document «на підставі» has the same side as its base.
        Box::new(BaseSideConsistent),
        // A document that consumes its base is not dated before it.
        Box::new(BaseDateNotBefore),
        // Contracts with a nonresident buyer that the update set to «Експорт» are confirmed.
        Box::new(NonresidentContractModeConfirmed),
        // The kind of a contract suits the side of its settlements.
        Box::new(ContractKindMatchesSide),
        // The VAT base over `vat_events` and the VAT of settlements.
        Box::new(VAT_EVENTS_MATCH_DOCUMENT_TOTALS_RULE),
        Box::new(SettlementsVatMatchesEvents),
        // tr-c-01: the money paid under a contract is its `PAYMENT` events
        Box::new(ContractPaymentsHaveVatEvents),
        // Every movement of money has its nature
        Box::new(crate::accounting::cash::nature::CashHasNature),
        // The VAT of a settlement balance does not exceed the balance.
        Box::new(SettlementsVatWithinAmount),
        // No VAT in the settlements of a contract without VAT and in a supply of a non-payer
        Box::new(SettlementsNoVatOutsideVat),
        Box::new(VAT_RATE_VALID_ON_DATE_RULE),
        // The typed attributes the VAT reads read into their structures.
        Box::new(crate::accounting::vat::attrs::AttrsRead),
        Box::new(VAT_AMOUNT_EQUALS_BASE_TIMES_RATE_RULE),
        // the currency of settlements
        Box::new(AdvancesNotRevalued),
        Box::new(FxSettlementFirstEventRate),
        // The sign and the split of the settlements by contract.
        Box::new(AdvanceAccountsSign),
        Box::new(SettlementsDebtAdvanceSplit),
        // The debt is on the sub-account for its party (361 / 631 or 362 / 632).
        Box::new(SettlementsPartyAccount),
        // An opening of settlements under a currency contract has the amount in the currency.
        Box::new(OpeningSettlementsCurrencyAmount),
    ];
    // Adds the rules of every valued register of the stock service.
    let rules: Vec<Box<dyn Invariant>> = rules
        .into_iter()
        .chain(crate::accounting::stock::rules::rules())
        // Analytics R checked over the database: the ceiling and the kinds of an entry.
        .chain(crate::accounting::analytics::rules::rules())
        .collect();
    // The guarantees of the write API: the journal of the movements, the monthly totals, the limits
    // of the derived writers, the moment.
    rules
        .into_iter()
        .chain(crate::platform::integrity::guarantee_rules())
        .collect()
}

/// The mirrors of the core services' registers, in the order the register side looks them up:
/// settlements, money, stock, accountable persons.
pub fn core_mirrors() -> Vec<crate::platform::integrity::Mirror> {
    vec![
        crate::accounting::settlements::register::mirror(),
        crate::accounting::cash::register::mirror(),
        crate::accounting::stock::register::mirror(),
        crate::accounting::accountable::register::mirror(),
    ]
}

/// Registers, in order, the rules of the shared registers and the declarations of their mirrors
/// (the mirrors' rules are among these rules, in the order of the rule catalog).
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    for rule in core_invariants() {
        app.invariant_boxed(rule);
    }
    for m in core_mirrors() {
        app.mirror_declared(m);
    }
    // Checks that the names used by rules declared as data exist.
    app.build_step(declared::check);
    // The typed sides of «Введення залишків» and «Ручна операція» are declared on their documents
    // (`docs::register`).
    app.standard_chart(crate::accounting::chart::chart_291);
    // On accounts with the `DerivedOnly` ceiling, analytics are read from the derived records.
    app.derived_analytics(|chart, account| {
        crate::accounting::analytics::ceiling::ceiling(chart, account)
            == crate::accounting::analytics::ceiling::Ceiling::DerivedOnly
    });
    // The notice catalog of the core and of the platform beneath it (a skipped step, a stale
    // document): the platform has no module of its own to register its catalog.
    app.notices::<notices::EngineNotice>();
    app.notices::<notices::closing::EngineClosingNotice>();
    app.notices::<crate::platform::notices::PlatformNotice>();
    app.notices::<notices::records::EngineRecordNotice>();
    app.notices::<notices::vat::EngineVatNotice>();
    app.notices::<notices::settlements::EngineSettlementNotice>();
    app.notices::<notices::policy::EnginePolicyNotice>();
}
