//! The ports of the accounting core: the traits through which a module provides the other modules
//! with a service for a shared concept. The mechanism (`app.provide::<dyn T>(…)`,
//! `ctx.port::<dyn T>()`) is in [`crate::platform::ports`]; the traits are defined here, so a
//! provider and its consumers depend only on `engine`.
//!
//! | Port | Provider | Consumers |
//! |---|---|---|
//! | [`DebtSettlement`] | mod-finance | mod-cash (money documents), mod-closing (current portions) |
//! | [`BudgetPayee`] | mod-localtax (the payee of a local tax; the field, check and movement belong to its extension of [`TaxPaymentBank`]) | mod-cash (`cash.bank_payment` «Сплата податків і зборів») |
//! | [`CostingProvider`] (the stock service, [`crate::accounting::stock`]) | mod-inventory | mod-production, mod-retail, mod-inventory (the cost estimate of document rows) |
//! | [`RetailPricing`] (the stock service) | mod-retail | mod-trade (a receipt into a shop at sale prices), mod-inventory (shops are rejected) |
//! | [`AssetUsage`] | mod-assets | mod-localtax (the closing step: disposed assets of the tax objects), mod-fop (the depreciation of a leased object of an entrepreneur) |
//! | [`LeasedAssets`] | mod-finance | mod-fop (the same: which objects are held under a finance lease) |
//! | [`ImportVat`] | mod-trade | mod-vat (line 11 of the VAT return, ΣМитн of the limit of the VAT account) |
//! | [`AssignedAdvances`] | mod-trade (the assignments of the right to the goods of an advance) | mod-vat (an incoming tax invoice registered after an assignment in the locked period charges its liabilities of п. 198.5 ПКУ and warns) |
//! | [`AccountableDeadlines`] | mod-cash | mod-closing (the days an accountable sum is overdue, for the reserve for doubtful debts) |
//! | [`InvoicePayments`] | mod-cash | mod-trade (the signal and the report «Рахунки покупцям без оплати») |
//! | [`AssetDisposals`] | mod-assets | mod-finance (the return of the object of a finance lease to the lessor: its disposal) |
//! | [`AssetTaxCost`] | mod-assets | mod-vat (the compensating liabilities of п. 199.1 ПКУ of a purchase of assets: a part of their initial cost, НП(С)БО 7 п. 8) |
//! | [`AssetTaxes`] | mod-assets | mod-closing (the tax differences of depreciation, the deferred tax, the appendix АМ by tax group) |
//! | [`VatReturn`] | mod-vat | mod-closing (the report «Декларація з ПДВ», the figures of a closed month) |
//! | [`IssuedTaxInvoices`] | mod-vat | mod-retail (the tax invoices of type 11 in the journal of the Z-reports) |
//! | [`PurchaseTaxInvoices`] | mod-vat | mod-trade (`trade.supplier_return`: the warnings on an adjustment to an old tax invoice, п. 192.1 абз. 2 ПКУ), mod-cash (the same on a refund of a prepayment, `SUPPLIER_REFUND`); mod-trade and mod-inventory through [`crate::accounting::vat::compensated`] (the goods whose input VAT was compensated at the purchase: an exempt sale, a transfer to a charity charge no liabilities of п. 198.5 ПКУ again) |
//! | [`WagePayments`] | mod-payroll | mod-cash (the period of the PDFO, the military levy and the ESV in the purpose of a tax payment) |
//! | [`PersonIncome`] | mod-finance (the document «Нарахування дивідендів»); the core (purchases of movable property from natural persons, [`crate::movable_sale::income`], ознака 105) | mod-payroll (annex 4ДФ, ознаки 109, 105; the rule `payroll.reports_match_ledger`) |
//! | [`DividendPayments`] | mod-finance | mod-closing (the tax on withdrawn capital «на підставі» a payment of dividends, its base before the taxes withheld; the rule `closing.dividends_paid_capital_tax`) |
//! | [`Staffing`] | mod-payroll | mod-fop (single tax employees), mod-statements (the average headcount, the category; the workers of a month for № 1-підприємництво) |
//! | [`BalanceSheetTotals`] (the closing, [`crate::accounting::closing::hooks`]) | mod-statements | the core step `final_checks` |
//! | [`IncomeStatementTotals`] | mod-statements | mod-closing (the profit tax: the result before tax, the income of the year) |
//! | [`CashFlowMethod`] | mod-statements | mod-closing (whether the statements filed with the profit tax return use form 3 or 3-н) |
//! | [`ProfitTaxReturn`] | mod-closing | mod-statements (a check of the statements package) |
//! | [`ProductMaterials`] | mod-production (the material articles of the planned cost) | mod-vat (columns 6–9 of table 2 of Д4: materials bought for exempt supplies, or bought with the credit and issued into an exempt product, used in the month their products are supplied exempt) |
//! | [`OverheadDistributor`] | mod-production | mod-closing (the step `closing.overhead_allocation` does nothing when the production module distributes 91 itself) |
//! | [`WipCount`] | mod-closing («Інвентаризація незавершених послуг»), mod-production («Інвентаризація незавершеного виробництва») | mod-closing (the step `closing.services_cost`: what a count keeps on 23 takes priority) |
//! | [`VatLiabilityExplainer`] | mod-consignment; mod-vat (only the kind that a registered adjustment closes in a database from 0.15.0) | mod-vat (the rule of the balance of 643: the VAT on goods held by a commission agent), the core (`vat::balance_kind`: the typical kind of a contract, the kinds of the entries in a database from 0.15.0) |
//! | [`ReverseChargeStatus`] | mod-vat (the «На підставі» menu of the type 14 tax invoice) | mod-trade (the warning on a purchase of services from a nonresident: whether to draw up a type 14 tax invoice on it) |
//! | [`VatPostingRoles`] | mod-vat (type 14 tax invoices, decreasing adjustments, line 15) | the core (`vat::role::RoleReader`: the VAT return reconciliation and the 643 / 644 controls in mod-vat) |
//! | [`PreStartSource`] (the frame of a year, [`crate::accounting::year_frame`]) | mod-fop, mod-payroll (their introductory documents for the months before the books start) | the core `YearFrame::pre_start` (annual forms: mod-statements, regforms) |
//! | [`PriorYear`] (the frame of a year) | mod-statements | the core `year_frame::prior_year::figure` (the enterprise category, the profit tax, the Дія Сіті reports) |
//! | [`CategoryOfYear`] (the frame of a year) | mod-statements | the core `year_frame::category::of_year` (the vacation reserve, the deferred tax, a micro enterprise's depreciation, the statements) |
//! | [`NaturalLossNorms`] | mod-inventory (the catalog «Норма природного убутку») | mod-retail (the natural loss of a shop write-off, the turnover between two counts) |

pub mod accountable_deadlines;
pub mod asset_disposals;
pub mod asset_tax_cost;
pub mod asset_taxes;
pub mod asset_usage;
pub mod assigned_advances;
pub mod budget_payments;
pub mod cash_flow_method;
pub mod debt_settlement;
pub mod import_vat;
pub mod income_statement;
pub mod invoice_payments;
pub mod leased_assets;
pub mod natural_loss;
pub mod overhead;
pub mod person_income;
pub mod product_materials;
pub mod profit_tax_return;
pub mod reverse_charge;
pub mod staffing;
pub mod tax_invoices;
pub mod vat_liability;
pub mod vat_return;
pub mod vat_roles;
pub mod wage_payments;
pub mod wip_count;

pub use accountable_deadlines::{AccountableDeadlines, AdvanceDeadline};
pub use asset_disposals::{AssetDisposalRequest, AssetDisposals, DisposedAsset};
pub use asset_tax_cost::{AcquiredAsset, AssetTaxCost, CapitalizedTax, TaxPart};
pub use asset_taxes::{
    AssetTaxBase, AssetTaxes, DepreciationDifferences, RevaluationDifferences, ReversalExcess,
    TaxGroupFigures,
};
pub use asset_usage::{AssetState, AssetUsage, EntrepreneurAsset, EntrepreneurGroup};
pub use assigned_advances::{
    ASSIGNMENT_ATTR, AdvanceCredit, AssignedAdvanceCharge, AssignedAdvances,
};
pub use budget_payments::{
    BudgetPayee, COMMUNITY_FIELD, TaxPayee, TaxPaymentBank, TaxPaymentOp, TaxPaymentView,
};
pub use cash_flow_method::CashFlowMethod;
pub use debt_settlement::{
    CurrentPortion, DebtSettlement, FinanceOperation, PartNatures, Settlement, SettlementLeg,
    SettlementRequest,
};
pub use import_vat::{ImportVat, ImportVatMove};
pub use income_statement::{IncomeStatementTotals, IncomeTotals};
pub use invoice_payments::InvoicePayments;
pub use leased_assets::LeasedAssets;
pub use natural_loss::{LossBase, LossNorm, NaturalLossNorms};
pub use overhead::OverheadDistributor;
pub use person_income::{
    DividendDecisionRow, DividendPayment, DividendPaymentBank, DividendPaymentCash,
    DividendPaymentOp, DividendPaymentView, DividendPayments, DividendProfit, PersonIncome,
    PersonIncomeRow, ProfitPeriod,
};
pub use product_materials::ProductMaterials;
pub use profit_tax_return::{ProfitTaxReturn, ProfitTaxReturnLines, year_to_date};
pub use reverse_charge::ReverseChargeStatus;
pub use staffing::{
    AbsenceKind, EmployerContribution, HrEvent, LongAbsence, MonthHeadcount, Staffing, WorkerKind,
    WorkerMonth,
};
pub use tax_invoices::{
    CompensatingTiming, IssuedTaxInvoice, IssuedTaxInvoices, PurchaseCredit, PurchaseTaxInvoices,
};
pub use vat_liability::{Explained643, VatLiabilityExplainer};
pub use vat_return::{VatReturn, VatReturnFigures, VatReturnLine};
pub use vat_roles::VatPostingRoles;
pub use wage_payments::WagePayments;
pub use wip_count::{
    CostObjectKey, CountedWip, KeyRef, WipCount, WipWriteOff, cost_object_key, counted_object_key,
    revenue_object_key,
};
// The ports of the stock service and of the closing live with them; here for the table above.
pub use crate::accounting::closing::hooks::{BalanceSheetTotals, BalanceTotals};
pub use crate::accounting::stock::{CostingProvider, RetailPricing};
pub use crate::accounting::tax_profile::DatedTaxStatus;
pub use crate::accounting::year_frame::{CategoryOfYear, PreStartSource, PriorYear};

use crate::app::{CoreBuilder, Many, One, Optional, Point};
use crate::platform::manifest::PointRef;

/// A port of the accounting core is an extension point whose item is its trait:
/// `port!(dyn DebtSettlement, Optional, "debt_settlement")`.
macro_rules! port {
    (dyn $port:path, $arity:ty, $name:literal) => {
        impl Point for dyn $port {
            type Item = dyn $port;
            type Arity = $arity;
            const NAME: &'static str = $name;

            // The provider's object runs as the provider, whoever calls the port.
            fn scoped(
                item: std::sync::Arc<dyn $port>,
                scope: crate::platform::acting::ModuleScope,
            ) -> std::sync::Arc<dyn $port> {
                std::sync::Arc::new(scope.wrap(item))
            }
        }

        // A provider contributes its service as it is (`m.contribute::<dyn DebtSettlement>(S)`).
        impl<T: $port + 'static> crate::platform::app::Accepts<T> for dyn $port {
            fn item(value: T) -> std::sync::Arc<dyn $port> {
                std::sync::Arc::new(value)
            }
        }
    };
}

// The arity of each port («Класифікація 22 портів»): `One` is a service that a consumer `requires`
// (`build` fails without it); `Optional` means that without a provider the concept is absent and
// the consumer has a defined behaviour; `Many` means the consumer sums the contributions (none
// means nothing). `ImportVat`, `VatLiabilityExplainer` and `PersonIncome` are `Many`.
// `IncomeStatementTotals` is `One`: mod-closing `requires` it and reads it with `service`.
// surface: extension point DebtSettlement: the settlement of a debt, which the debts module owns
port!(dyn DebtSettlement, Optional, "debt_settlement");
// surface: extension point BudgetPayee: the payee of a payment of a tax the module settles itself
// (`tax` is the item of the payment's `tax` catalog)
port!(dyn BudgetPayee, Optional, "budget_payee");
// surface: extension point CostingProvider: the provider of the costing protocol
// (`app.provide::<dyn CostingProvider>(…)`, one module of the application)
port!(dyn CostingProvider, One, "costing_provider");
// surface: extension point RetailPricing: the port for shops at sale prices
port!(dyn RetailPricing, Optional, "retail_pricing");
// surface: extension point AssetUsage: the usage of an organization's fixed assets
port!(dyn AssetUsage, Optional, "asset_usage");
// surface: extension point LeasedAssets: the objects under a finance lease (mod-finance provides,
// mod-fop reads for the depreciation of an entrepreneur); module-to-module edges are forbidden
port!(dyn LeasedAssets, Optional, "leased_assets");
// surface: extension point ImportVat: the VAT an organization paid at customs
port!(dyn ImportVat, Many, "import_vat");
// surface: the assignments of the right to the goods of an advance belong to mod-trade, and the
// registration of the supplier's tax invoice to mod-vat: after an assignment in the locked period
// the registration charges its liabilities of п. 198.5 ПКУ (the analogue of `vat::locked_pending`);
// module-to-module edges are forbidden
port!(dyn AssignedAdvances, Optional, "assigned_advances");
// surface: the taxes that join the initial cost of an asset after its receipt: mod-vat computes the
// liabilities of п. 199.1 ПКУ, the cost belongs to mod-assets; module-to-module edges are forbidden
port!(dyn AssetTaxCost, Optional, "asset_tax_cost");
// surface: extension point AssetTaxes: the tax amounts of an organization's non-current assets
port!(dyn AssetTaxes, Optional, "asset_taxes");
// The disposal of a fixed asset by another module's document: mod-finance `requires` it (for the
// return of the object of a finance lease).
// surface: two ports of the core, AssetDisposals (returning a finance-leased object is a disposal
// made by the fixed assets module; mod-finance requires it; module-to-module edges are forbidden)
// and AccountableDeadlines (the term of mod-cash's advance report, for the reserve on 372)
port!(dyn AssetDisposals, One, "asset_disposals");
// surface: two ports of the core, AssetDisposals (returning a finance-leased object is a disposal
// made by the fixed assets module; mod-finance requires it; module-to-module edges are forbidden)
// and AccountableDeadlines (the term of mod-cash's advance report, for the reserve on 372)
port!(dyn AccountableDeadlines, Optional, "accountable_deadlines");
// surface: the payments referring to an invoice for payment (mod-cash provides, mod-trade reads for
// «Рахунки покупцям без оплати»); module-to-module edges are forbidden
port!(dyn InvoicePayments, Optional, "invoice_payments");
// surface: extension point VatReturn: an organization's VAT return
port!(dyn VatReturn, Optional, "vat_return_figures");
// surface: extension point IssuedTaxInvoices: an organization's tax invoices
port!(dyn IssuedTaxInvoices, Optional, "issued_tax_invoices");
// surface: extension point PurchaseTaxInvoices: the supplier's tax invoices registered on a
// purchase, as the VAT module assesses them for a return of its goods
port!(dyn PurchaseTaxInvoices, Optional, "purchase_tax_invoices");
// surface: extension point WagePayments: the payroll's wage payments
port!(dyn WagePayments, Optional, "wage_payments");
// surface: extension point PersonIncome: «Доходи фізичних осіб» outside the payroll
port!(dyn PersonIncome, Many, "person_income");
// surface: extension point DividendPayments: dividend payments
port!(dyn DividendPayments, Optional, "dividend_payments");
// surface: extension point Staffing: an organization's personnel records
port!(dyn Staffing, Optional, "staffing");
// surface: extension point BalanceSheetTotals: the port of the financial statements that the step
// `final_checks` uses
port!(dyn BalanceSheetTotals, Optional, "balance_sheet_totals");
// surface: extension point FiledStatements: the port of the filed financial statements
port!(
    dyn crate::accounting::closing::hooks::FiledStatements,
    Optional,
    "filed_statements"
);
// surface: extension point IncomeStatementTotals: an organization's income statement
port!(dyn IncomeStatementTotals, One, "income_statement_totals");
// surface: extension point ProfitTaxReturn: an organization's profit tax return
port!(dyn ProfitTaxReturn, Optional, "profit_tax_return");
// surface: extension point OverheadDistributor: distributes the overhead of 91 through its own
// closing steps
port!(dyn OverheadDistributor, Optional, "overhead_distributor");
// The work-in-progress counts, which the closing step `closing.services_cost` sums.
// surface: port WipCount: the work-in-progress counts of services (mod-closing) and of production
// (mod-production), summed by the step closing.services_cost; module-to-module edges are forbidden
port!(dyn WipCount, Many, "wip_count");
// surface: port ProductMaterials of mod-production: the material articles of the planned cost of
// products supplied exempt, read by mod-vat for columns 6-9 of Д4 (temporary); module-to-module
// edges are forbidden
port!(dyn ProductMaterials, Optional, "product_materials");
// surface: extension point VatLiabilityExplainer: the debit balance of 643 that a module explains
port!(dyn VatLiabilityExplainer, Many, "vat_liability_explainer");
// surface: the roles of the VAT entries that the tax documents of mod-vat declare (type 14,
// adjustments, line 15), for the return reconciliation and the controls of 643 / 644
port!(dyn VatPostingRoles, Many, "vat_posting_roles");
// surface: the warning on a purchase of nonresident services (mod-trade) takes the same rejection
// of a type 14 tax invoice that mod-vat's «На підставі» menu gives, so there is one answer;
// module-to-module edges are forbidden
port!(dyn ReverseChargeStatus, Optional, "reverse_charge_status");
// surface: extension point CashFlowMethod: the cash flow statement method of the annual financial
// statements
port!(dyn CashFlowMethod, Optional, "cash_flow_method");
// The norms of natural loss: mod-retail `requires` them (its write-off reads the norms of a count).
// surface: extension point NaturalLossNorms: the enterprise's norms of natural loss
port!(dyn NaturalLossNorms, One, "natural_loss_norms");
// The frame of a year: the modules' data «до початку обліку» (with none, only the core document)
// and the figures of the previous year (with no provider they are unknown, never a zero).
// surface: port for the data «до початку обліку» of a year whose books started after 1 January:
// mod-fop / mod-payroll contribute their introductory documents, and the core YearFrame::pre_start
// reads them for the forms of the year; module-to-module edges are forbidden
port!(dyn PreStartSource, Many, "pre_start_source");
// surface: port for the previous year's figures with their source (LEDGER / COMPARATIVES /
// ENTERED): mod-statements provides it, and consumers get the witness PriorYearFigure only through
// year_frame::prior_year::figure
port!(dyn PriorYear, Optional, "prior_year");
// The category of the enterprise and its set of statements for a year.
// surface: the category of the enterprise and the set of statements for a year: one provider
// (mod-statements) serves the vacation reserve, the deferred tax, the depreciation and the
// statements instead of the undated card
port!(dyn CategoryOfYear, Optional, "category_of_year");

/// The points the core itself reads, for every module of the application. Their reader is the core,
/// not a module, so no manifest declares them (`uses` in every manifest would say nothing), and a
/// table of the points lists «ядро» among their readers. A point that a module reads through a
/// helper of the core (`inventory.stock_card`, `input_rows`, `ClosingHooks::inputs`, …) counts as
/// the module's reading, and its manifest declares it (xtask `ports`, `HELPERS`). Listed in the
/// order of [`declare`] and of the points of the platform.
pub fn read_by_core() -> Vec<PointRef> {
    use crate::platform::app::{
        BuildChecks, ChartPatches, ChoicePredicateLabels, ChoicePredicates, DemoMethods,
        NormFamilies, PrintMethods,
    };
    vec![
        // The build: the registries the core resolves from the contributions.
        PointRef::of::<BuildChecks>(),
        PointRef::of::<ChoicePredicates>(),
        PointRef::of::<ChoicePredicateLabels>(),
        PointRef::of::<ChartPatches>(),
        PointRef::of::<NormFamilies>(),
        PointRef::of::<crate::platform::explain::rules::CalcRules>(),
        // The commands of the print forms and of the demo data (`App::demo_seeder`).
        PointRef::of::<PrintMethods>(),
        PointRef::of::<DemoMethods>(),
        // The modules of a demo template (`App::demo_modules`).
        PointRef::of::<crate::platform::demo::DemoMembers>(),
        // The working days of a base date (`BaseDate`).
        PointRef::of::<dyn crate::WorkCalendar>(),
        // The estimate and the batch of the shared code of the stock (`service_if_any`).
        PointRef::of::<dyn CostingProvider>(),
        // the closing step `final_checks`
        PointRef::of::<dyn BalanceSheetTotals>(),
        // The year closed by its filed statements.
        PointRef::of::<dyn crate::accounting::closing::hooks::FiledStatements>(),
        // The posting pipeline: the costing requests of every valued register.
        PointRef::of::<crate::accounting::stock::valued::ValuedRegisters>(),
        // The calculator «Частка ТЗВ вибулих запасів»: the documents that type costs to batches.
        PointRef::of::<crate::accounting::stock::batch_split::BatchCosts>(),
        // The tabs of «Введення залишків».
        PointRef::of::<crate::accounting::docs::opening_contributor::OpeningContributors>(),
        // the values of `contract.kind`
        PointRef::of::<crate::accounting::settlements::kinds::ContractKinds>(),
        // Contract terms derived from the modules' fields.
        PointRef::of::<crate::accounting::catalogs::ContractTermSources>(),
        // Month and year closing: inputs, snapshots and checks.
        PointRef::of::<crate::accounting::closing::hooks::ClosingInputs>(),
        PointRef::of::<crate::accounting::closing::hooks::ClosingSnapshots>(),
        PointRef::of::<crate::accounting::closing::hooks::YearCloseChecks>(),
        // `policy.set`
        PointRef::of::<crate::accounting::policy::PolicyChecks>(),
        // `YearFrame::pre_start`, `year_frame::prior_year::figure`, `year_frame::category::of_year`
        PointRef::of::<dyn PreStartSource>(),
        PointRef::of::<dyn PriorYear>(),
        PointRef::of::<dyn CategoryOfYear>(),
    ]
}

/// The points of the accounting core, declared by its module first thing: the
/// ports in the order of the table above, then the registries the modules contribute to.
pub(crate) fn declare(app: &mut CoreBuilder<'_>) {
    let mut c = app.app().core();
    c.point::<dyn DebtSettlement>()
        .point::<dyn BudgetPayee>()
        .point::<dyn CostingProvider>()
        .point::<dyn RetailPricing>()
        .point::<dyn AssetUsage>()
        .point::<dyn LeasedAssets>()
        .point::<dyn ImportVat>()
        .point::<dyn AssignedAdvances>()
        .point::<dyn AssetTaxCost>()
        .point::<dyn AssetTaxes>()
        .point::<dyn AssetDisposals>()
        .point::<dyn AccountableDeadlines>()
        .point::<dyn InvoicePayments>()
        .point::<dyn VatReturn>()
        .point::<dyn IssuedTaxInvoices>()
        .point::<dyn PurchaseTaxInvoices>()
        .point::<dyn WagePayments>()
        .point::<dyn PersonIncome>()
        .point::<dyn DividendPayments>()
        .point::<dyn Staffing>()
        .point::<dyn BalanceSheetTotals>()
        .point::<dyn crate::accounting::closing::hooks::FiledStatements>()
        .point::<dyn IncomeStatementTotals>()
        .point::<dyn ProfitTaxReturn>()
        .point::<dyn OverheadDistributor>()
        .point::<dyn WipCount>()
        .point::<dyn ProductMaterials>()
        .point::<dyn VatLiabilityExplainer>()
        .point::<dyn VatPostingRoles>()
        .point::<dyn ReverseChargeStatus>()
        .point::<dyn CashFlowMethod>()
        .point::<dyn NaturalLossNorms>()
        .point::<dyn PreStartSource>()
        .point::<dyn PriorYear>()
        .point::<dyn CategoryOfYear>()
        .point::<crate::accounting::stock::valued::ValuedRegisters>()
        .point::<crate::accounting::stock::batch_split::BatchCosts>()
        .point::<crate::accounting::stock::card::StockCard>()
        .point::<crate::accounting::vat::daily_invoice::DailyInvoiceGroups>()
        .point::<crate::accounting::vat::supply::SupplyLinesOf>()
        .point::<crate::accounting::vat::input::VatInputRows>()
        .point::<crate::accounting::vat::conditional::ConditionalSupplyRows>()
        .point::<crate::accounting::docs::opening_contributor::OpeningContributors>()
        .point::<crate::accounting::settlements::kinds::ContractKinds>()
        .point::<crate::accounting::catalogs::ContractTermSources>()
        .point::<crate::accounting::cash::orders::CashOrderSeries>()
        .point::<crate::accounting::closing::hooks::ClosingInputs>()
        .point::<crate::accounting::closing::hooks::ClosingSnapshots>()
        .point::<crate::accounting::closing::hooks::YearCloseChecks>()
        .point::<crate::accounting::policy::PolicyChecks>();
    crate::accounting::closing::hooks::register(app);
}
