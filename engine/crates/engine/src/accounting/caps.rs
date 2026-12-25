//! Capabilities of document types (and of the few catalog types another module refers to) in terms
//! of Ukrainian accounting (`engine::caps`): the meanings the core's modules need from other
//! modules' documents. The module that owns a type declares what it is
//! (`DocumentTypeMeta::capability(Cap::Supply(Side::Customer))`); a consumer asks the application
//! (`ctx.app().documents_with(Cap::RetailDailyReport)`, `document_has`,
//! `DocumentTypeMeta::based_on_capability`, `AppBuilder::document_moves`,
//! `FieldMeta::document_ref_with`) and never spells out another module's type code.
//!
//! A capability is a platform [`Capability`] with an `UPPER_SNAKE` code
//! (`meta.documentTypes[].capabilities`). The set is minimal: a variant exists because some module
//! reads another module's documents by that meaning. A capability says nothing about the document's
//! fields beyond what its doc comment names.

use crate::cash::HolderKind;
use crate::platform::app::{App, CoreBuilder};
use crate::platform::meta::capabilities::Capability;
use crate::settlements::Side;

/// What a document type is in accounting terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    /// The posting writes the VAT first event (`vat_events`): the earlier of the supply of goods or
    /// services and the payment for them. `Side::Customer` is the seller's first event, the date of
    /// its tax liabilities and of its tax invoice (п. 187.1, 201.1 ПКУ): a sale or a customer's
    /// payment; a tax invoice is entered «на підставі» it. `Side::Supplier` is the buyer's first
    /// event (п. 198.2 ПКУ): a purchase or a payment to a supplier; for a nonresident's services
    /// supplied in Ukraine, the recipient itself draws up the tax invoice of type 14 on it
    /// (п. 208.2 ПКУ; Порядок № 1307, п. 8).
    VatFirstEvent(Side),
    /// A primary document of a supply of goods or services (ст. 9 Закону № 996-XIV):
    /// `Side::Customer` is a sale (видаткова накладна, акт наданих послуг), which a customer pays;
    /// `Side::Supplier` is a purchase (прибуткова накладна, акт отриманих послуг), which is paid to
    /// the supplier, who draws up its tax invoice (п. 201.1 ПКУ).
    Supply(Side),
    /// A return of goods supplied earlier (ст. 9 Закону № 996-XIV): it changes the base of the
    /// supply, and a calculation of adjustment follows (п. 192.1 ПКУ). `Side::Supplier` is a return
    /// to the supplier: the source of a received decreasing adjustment of the tax credit.
    SupplyReturn(Side),
    /// A change of the price of goods supplied earlier, agreed after the supply (НП(С)БО 9 п. 9: a
    /// supplier's discount; п. 192.1 ПКУ: a calculation of adjustment follows). `Side::Supplier` is
    /// the adjustment of a receipt, the source of a received price adjustment of the tax credit
    /// (not a return: line 15 of the VAT return does not take it).
    SupplyPriceChange(Side),
    /// A calculation of adjustment of the tax liabilities (`Side::Customer`, the seller's
    /// розрахунок коригування, додаток 2 до ПН) or of the tax credit (`Side::Supplier`) after a
    /// change of the base of a supply (п. 192.1 ПКУ; Порядок № 1307). Its header names the
    /// `contract`, the `kind` of the change (`INCREASE` / `DECREASE`) and the `sourceDocument`
    /// of the change (blank for one drawn up by hand).
    VatAdjustment(Side),
    /// An invoice for payment issued to a customer (рахунок на оплату): an offer to pay, not a
    /// primary document of a supply; a money receipt names the invoice it pays.
    InvoiceForPayment,
    /// A money receipt with a settlement operation (from a customer, a loan, a refund …):
    /// `HolderKind::Bank` is a credit of a bank account by a payment instruction (Інструкція про
    /// безготівкові розрахунки, постанова НБУ від 29.07.2022 № 163 (unverified));
    /// `HolderKind::Cash` is a receipt cash order (ПКО, Положення про ведення касових операцій у
    /// національній валюті, постанова НБУ від 29.12.2017 № 148). Not a purchase or sale of currency
    /// ([`Cap::CurrencyExchange`]).
    MoneyReceipt(HolderKind),
    /// A money payment with a settlement operation (to a supplier, salary, taxes, fees …): a debit
    /// of a bank account (постанова НБУ № 163 (unverified)) or an expense cash order (ВКО,
    /// постанова НБУ № 148).
    MoneyPayment(HolderKind),
    /// A purchase or a sale of foreign currency (Закон «Про валюту і валютні операції»
    /// № 2473-VIII): an exchange of money, neither income nor expense of a single tax payer
    /// (п. 292.1, 292.11 ПКУ).
    CurrencyExchange,
    /// An offset of mutual claims (ст. 601 ЦКУ): a settlement in a non-money form, which a
    /// single tax payer may not use for goods, works and services (п. 291.6 ПКУ).
    DebtOffset,
    /// A report of a commission agent about the goods of the organization it sold (ЦКУ ст. 1022): its
    /// posting books the proceeds as a debt of the agent (`settlements`, the side of a customer) and
    /// takes the withheld fee off it. The whole proceeds are the income of the principal on the
    /// single tax (пп. 1 п. 292.1 ПКУ).
    AgentSale,
    /// A replacement of a party to an obligation (ЦКУ гл. 47: відступлення права вимоги
    /// ст. 512–519, переведення боргу ст. 520–523; правонаступництво ст. 104, 512 ч. 1 п. 2): the
    /// posting moves a `settlements` balance from one counterparty and contract to another; the
    /// obligation stays the same, only its party changes. For the VAT first event (п. 187.1, 198.2
    /// ПКУ), such a movement is neither a shipment nor a payment: the balance carries its first
    /// event along to the new party ([`crate::vat::cover::nettings`], `NettingKind::Transfer`), and
    /// the tax documents of the supply stay with its original buyer (пп. «д» п. 201.1 ПКУ). A
    /// single tax payer settles for goods, works and services only in money (п. 291.6 ПКУ): for it,
    /// a replacement by an agreement ([`ChangeBasis::Agreement`]) is a settlement in a non-money
    /// form (ЗІР 107.01.02 № 40391), while a succession by law ([`ChangeBasis::Succession`])
    /// settles nothing.
    PartyChange(ChangeBasis),
    /// A customs declaration for the import of goods (Митний кодекс України): VAT paid at customs
    /// is tax credit on the date of the payment (п. 187.8, 198.2 ПКУ); an import has no supplier's
    /// tax invoice.
    CustomsImport,
    /// A cash register's daily report (Z-report, the fiscal report receipt under Закон «Про
    /// застосування реєстраторів розрахункових операцій…» № 265/95-ВР): a day's retail sales, for
    /// which one tax invoice of type 11 is drawn up on the daily totals (п. 201.4 ПКУ; Порядок
    /// № 1307, п. 12).
    RetailDailyReport,
    /// A disposal (sale, liquidation, transfer) of non-current assets: the base of its supply is
    /// not lower than the balance (residual) value at the start of the month (п. 188.1 ПКУ), so the
    /// minimum base of a tax invoice of type 15 is compared with that value, not with the purchase
    /// price. A capability of the seller: only the core makes its [`Seller`], in the verb that also
    /// declares the type's supply lines (`TypedDocDecl::<K: SupplyLines>::supply_lines`), so a
    /// disposal type without them does not compile.
    AssetDisposal(Seller),
    /// The opening balances of fixed and intangible assets (введення залишків: the card data, the
    /// cost, the depreciation and the tax base at the start of accounting), the target of a fixed
    /// asset migration from another program.
    AssetOpening,
    /// A purchase of non-current assets (придбання (будівництво, спорудження, створення)
    /// необоротних активів, П(С)БО 7, 8; рахунок 15 «Капітальні інвестиції» Інструкції № 291): the
    /// supplier's tax invoice registered on it is marked «+» in the column «ознака здійснення
    /// операцій з придбання необоротних активів» of Д1 to the VAT return (table 2.1 графа 5, table
    /// 2.2 графа 3.2, the footnotes of the form, наказ Мінфіну № 21 у ред. № 400) and counts in
    /// their totals «придбання … необоротних активів».
    AssetAcquisition,
    /// An accountable person's advance report (звіт про використання коштів, наданих на відрядження
    /// або під звіт, наказ Мінфіну від 28.09.2015 № 841): per diem above the tax-free norm
    /// (`excessPerDiem`) is an additional benefit taxed through payroll (пп. 164.2.11, 170.9.1
    /// ПКУ).
    AdvanceReport,
    /// A payout of wages (ст. 24 Закону «Про оплату праці»): money paid to the employees by
    /// bank or from the cash desk.
    SalaryPayout,
    /// A document that is the basis of an incoming tax invoice although its rows are not a
    /// purchase: a VAT payer supplied the services it names (the commission agent's fee in «Звіт
    /// комісіонера», the processor's services in «Надходження з переробки»; пп. 14.1.185, п. 198.1,
    /// 198.6 ПКУ). The module of the type provides the input VAT rows (`engine::vat::input`); the
    /// header names the `counterparty` and the `contract`.
    VatInput,
    /// Who sells the lines of the document. `Side::Customer`: the organization sells (a sale, a
    /// customer return, an adjustment of a sale, an invoice for payment: the base of a supply to a
    /// customer, п. 187.1, 192.1 ПКУ, so an export of goods bears the zero rate, пп. 195.1.1 ПКУ; a
    /// sale of assets, consignment goods, a retail Z-report). `Side::Supplier`: the counterparty
    /// sells, and its VAT is a tax credit (a purchase, a return to the supplier, a receipt of
    /// assets, a processor's services), which only a registered tax invoice of a VAT payer gives
    /// (п. 198.6 ПКУ), so the VAT of a supplier who is not a VAT payer is not singled out. The rate
    /// of the lines follows the status of the seller on the date (`crate::vat::apply_line_rates`:
    /// `NON_PAYER` while it is not a VAT payer). Not for money documents: a payment is the first
    /// event, not the base ([`Cap::VatFirstEvent`]). The customer side is a capability of the
    /// seller: only the core makes it ([`VatSide`]).
    VatSide(VatSide),
    /// Documents of the type are numbered continuously within the organization and the year by the
    /// engine's sequence for the type (`ПКО-000017`: the prefix and 6 digits; a number another
    /// module reserves from it, [`crate::cash::reserve_order_number`], counts). This covers cash
    /// orders, registered in the journal КО-3 and recorded in the cash book under their numbers
    /// (Положення НБУ № 148 п. 33 розд. III, п. 39 розд. IV (unverified)), and tax invoices, whose
    /// numbering order the payer sets and whose sequential number is not repeated (п. 6 Порядку
    /// № 1307 (unverified)). The rule `engine.document_numbering_continuous` reports a gap or a
    /// duplicate number.
    ContinuousNumbering,
    /// The participants' decision to pay dividends (Закон № 2275-VIII ст. 26 ч. 1: «за рішенням
    /// загальних зборів … пропорційно розміру часток»), posted Дт 443 Кт 671 by participant (the
    /// counterparty in the subconto of 671, Інструкція № 291), with an individual's ПДФО and
    /// military levy withheld Дт 671 Кт 641 / 642 (пп. 170.5.4 ПКУ). A money payment is entered «на
    /// підставі» it: the credit balance of 671 by participant is what remains to be paid.
    DividendsAccrual,
    /// A purchase whose goods may be received directly into a shop at sale prices: its warehouse
    /// may be a shop of the `engine::stock::RetailPricing` provider (рахунок 282 «Товари в
    /// торгівлі» at sale prices, the markup on 285, Інструкція № 291), and the provider moves the
    /// shop's stock for it. The rule of shop stock (`retail.stock_matches_ledger`) names such a
    /// document as a legitimate operation for it. Narrower than
    /// [`Cap::Supply(Side::Supplier)`](Cap::Supply): a receipt of non-current assets is a purchase
    /// too, but never into a shop.
    StoreReceipt,
    /// A purchase of goods and services by the supplier's primary document (прибуткова накладна,
    /// акт отриманих послуг; ст. 9 Закону № 996-XIV): the purchase that the registration of the
    /// supplier's tax invoice names in its field «Документ надходження» and is filled from
    /// (п. 198.6, 201.1 ПКУ). Narrower than [`Cap::Supply(Side::Supplier)`](Cap::Supply): a receipt
    /// of non-current assets is a purchase too, but its tax invoice is registered «на підставі» it,
    /// not through the field. A reference by a capability names one type
    /// (`FieldMeta::document_ref_with`, `CapRef<C>`: two types with it are error D05 of `build`),
    /// so only one type of the application declares it.
    GoodsReceipt,
    /// A sale of goods by the seller's primary document (видаткова накладна; ст. 9 Закону
    /// № 996-XIV): the sale that a free transfer of bonus goods to the buyer names, so that its
    /// bonus row joins the tax invoice of that sale (Порядок № 1307 п. 15; п. 201.7 ПКУ). Narrower
    /// than [`Cap::Supply(Side::Customer)`](Cap::Supply): only one type of the application declares
    /// it (a reference by a capability names one type, D05).
    GoodsSale,
    /// A capability of a **catalog type**, not of a document type: the enterprise's catalog of
    /// natural loss norms (наказ Мінторгу СРСР від 02.04.1987 № 88; Положення № 879, розд. IV
    /// п. 4), which the port [`NaturalLossNorms`](crate::ports::NaturalLossNorms) reads. A module
    /// that writes off natural loss without owning the catalog (a shop write-off) refers to its
    /// cards by this capability (`CatalogTypeMeta::capability`, `CapRef<refs::NaturalLossNorm>`);
    /// only one catalog type of the application declares it (`mod-inventory`).
    NaturalLossNorms,
    /// A purchase whose supplier may be a natural person selling movable property (a passenger car,
    /// a motorcycle, a moped, another vehicle, other property; ПКУ ст. 173): the buyer is the tax
    /// agent and withholds the seller's ПДФО and military levy (п. 173.3). Its header flattens
    /// [`crate::movable_sale::PersonSaleFields`] and posts the withholding with
    /// [`crate::movable_sale::entries`]; the core reads these purchases for the 4ДФ (ознака 105)
    /// and the rule `engine.person_sale_tax_withheld`.
    PersonPropertyPurchase,
    /// A tax invoice (податкова накладна, п. 201.1 ПКУ; Порядок заповнення № 1307):
    /// `Side::Customer` is one the organization draws up and registers in ЄРПН itself, as the
    /// seller (п. 201.1, 201.10 ПКУ), on a supply below the minimum base (тип причини 15, п. 188.1)
    /// or as the recipient of a nonresident's services (тип 14, п. 208.2); `Side::Supplier` is the
    /// supplier's tax invoice that the organization records, the basis of its tax credit (п. 198.6
    /// ПКУ). A notice whose action is to draw one up or record one leads to it
    /// (`Fix::document_with`).
    TaxInvoice(Side),
    /// The opening data of the single tax (вступні дані єдиного податку): the income of the year
    /// before the first day of accounting in the program and the tax of the last return filed,
    /// which the income book and the single tax return add to the documents of the program (ПКУ
    /// ст. 294, 296 (unverified)); the target of migrating a single tax payer from another program.
    SingleTaxOpening,
    /// What the «на підставі» base of a document that moves a party's settlements (`settlements`,
    /// `vat_events`) says about the deal it settles. [`BasisDeal::Sets`]: the document settles the
    /// deal of its base (a payment of an invoice or of a sale, a sale on the basis of an invoice, a
    /// sales return). [`BasisDeal::Fills`]: the base only fills in the details, and the document
    /// settles the balance of its contract (a debt offset, a transfer of a debt, an assignment of a
    /// claim, a commission agent's report on the basis of a transfer). Every type that moves those
    /// registers and has a «на підставі» source declares one of the two (the check of `build`,
    /// `settlements::invoice::basis_deal_check`): what a base means is the type's decision, not a
    /// list in the settlements rule.
    Basis(BasisDeal),
}

/// The token of a capability of the seller ([`Cap::AssetDisposal`], [`VatSide::CUSTOMER`]): only
/// the core makes it, in the verb that declares the capability together with the type's supply
/// lines (`TypedDocDecl::<K: SupplyLines>::supply_lines`; for the invoice for payment, which
/// supplies nothing, `TypedDocDecl::seller_invoice_for_payment`). A type's metadata
/// (`DocumentTypeMeta::capability`) cannot name such a capability: a seller that writes the events
/// of VAT without its supply lines does not compile.
///
/// ```compile_fail
/// use engine::caps::{Cap, Seller};
/// let _ = Cap::AssetDisposal(Seller(()));
/// ```
///
/// ```compile_fail
/// use engine::caps::{Cap, VatSide};
/// let _ = Cap::VatSide(VatSide::CUSTOMER);
/// ```
///
/// The purchase side is declared the usual way:
///
/// ```
/// use engine::caps::{Cap, VatSide};
/// let _ = Cap::VatSide(VatSide::SUPPLIER);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Seller(pub(crate) ());

/// The VAT side of a document type ([`Cap::VatSide`]): [`VatSide::SUPPLIER`] means the counterparty
/// sells (any module may declare it); only the core makes the customer side, where the organization
/// sells ([`Seller`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VatSide(pub(crate) Side);

impl VatSide {
    /// The counterparty sells: its VAT is a tax credit.
    pub const SUPPLIER: VatSide = VatSide(Side::Supplier);
    /// The organization sells: declared only with the lines of the supply ([`Seller`]).
    pub(crate) const CUSTOMER: VatSide = VatSide(Side::Customer);

    /// The side.
    pub fn side(self) -> Side {
        self.0
    }
}

/// What the «на підставі» base says about the deal a document settles ([`Cap::Basis`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasisDeal {
    /// The document settles the deal of its base: the invoice for payment that the base is or was
    /// entered on (`settlements::invoice_key`), otherwise the deal without an invoice.
    Sets,
    /// The base only fills in the details of the document: the document settles the balance of its
    /// contract, regardless of which deals made it.
    Fills,
}

/// Why the party of an obligation changes ([`Cap::PartyChange`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeBasis {
    /// By an agreement: відступлення права вимоги (ЦКУ ст. 512 ч. 1 п. 1, ст. 513), переведення
    /// боргу (ст. 520, 521).
    Agreement,
    /// By law: правонаступництво on a reorganization (ЦКУ ст. 104 ч. 1, ст. 512 ч. 1 п. 2).
    Succession,
}

impl Cap {
    /// Both replacements of a party of an obligation ([`Cap::PartyChange`]).
    pub const PARTY_CHANGES: [Cap; 2] = [
        Cap::PartyChange(ChangeBasis::Agreement),
        Cap::PartyChange(ChangeBasis::Succession),
    ];

    /// The four money documents: receipts and payments of bank accounts and cash desks.
    pub const MONEY: [Cap; 4] = [
        Cap::MoneyReceipt(HolderKind::Bank),
        Cap::MoneyReceipt(HolderKind::Cash),
        Cap::MoneyPayment(HolderKind::Bank),
        Cap::MoneyPayment(HolderKind::Cash),
    ];

    /// The money receipts of both holders.
    pub const MONEY_RECEIPTS: [Cap; 2] = [
        Cap::MoneyReceipt(HolderKind::Bank),
        Cap::MoneyReceipt(HolderKind::Cash),
    ];

    /// The money payments of both holders.
    pub const MONEY_PAYMENTS: [Cap; 2] = [
        Cap::MoneyPayment(HolderKind::Bank),
        Cap::MoneyPayment(HolderKind::Cash),
    ];

    /// The code of the capability (`meta.documentTypes[].capabilities`).
    pub const fn code(self) -> &'static str {
        match self {
            Cap::VatFirstEvent(Side::Customer) => "VAT_FIRST_EVENT_CUSTOMER",
            Cap::VatFirstEvent(Side::Supplier) => "VAT_FIRST_EVENT_SUPPLIER",
            Cap::Supply(Side::Customer) => "SUPPLY_CUSTOMER",
            Cap::Supply(Side::Supplier) => "SUPPLY_SUPPLIER",
            Cap::SupplyReturn(Side::Customer) => "SUPPLY_RETURN_CUSTOMER",
            Cap::SupplyReturn(Side::Supplier) => "SUPPLY_RETURN_SUPPLIER",
            Cap::SupplyPriceChange(Side::Customer) => "SUPPLY_PRICE_CHANGE_CUSTOMER",
            Cap::SupplyPriceChange(Side::Supplier) => "SUPPLY_PRICE_CHANGE_SUPPLIER",
            Cap::VatAdjustment(Side::Customer) => "VAT_ADJUSTMENT_CUSTOMER",
            Cap::VatAdjustment(Side::Supplier) => "VAT_ADJUSTMENT_SUPPLIER",
            Cap::InvoiceForPayment => "INVOICE_FOR_PAYMENT",
            Cap::MoneyReceipt(HolderKind::Bank) => "MONEY_RECEIPT_BANK",
            Cap::MoneyReceipt(HolderKind::Cash) => "MONEY_RECEIPT_CASH",
            Cap::MoneyPayment(HolderKind::Bank) => "MONEY_PAYMENT_BANK",
            Cap::MoneyPayment(HolderKind::Cash) => "MONEY_PAYMENT_CASH",
            Cap::CurrencyExchange => "CURRENCY_EXCHANGE",
            Cap::DebtOffset => "DEBT_OFFSET",
            Cap::AgentSale => "AGENT_SALE",
            Cap::PartyChange(ChangeBasis::Agreement) => "PARTY_CHANGE_AGREEMENT",
            Cap::PartyChange(ChangeBasis::Succession) => "PARTY_CHANGE_SUCCESSION",
            Cap::CustomsImport => "CUSTOMS_IMPORT",
            Cap::RetailDailyReport => "RETAIL_DAILY_REPORT",
            Cap::AssetDisposal(_) => "ASSET_DISPOSAL",
            Cap::AssetOpening => "ASSET_OPENING",
            Cap::AssetAcquisition => "ASSET_ACQUISITION",
            Cap::AdvanceReport => "ADVANCE_REPORT",
            Cap::SalaryPayout => "SALARY_PAYOUT",
            Cap::VatInput => "VAT_INPUT",
            Cap::VatSide(VatSide(Side::Customer)) => "VAT_SIDE_CUSTOMER",
            Cap::VatSide(VatSide(Side::Supplier)) => "VAT_SIDE_SUPPLIER",
            Cap::ContinuousNumbering => "CONTINUOUS_NUMBERING",
            Cap::DividendsAccrual => "DIVIDENDS_ACCRUAL",
            Cap::StoreReceipt => "STORE_RECEIPT",
            Cap::GoodsReceipt => "GOODS_RECEIPT",
            Cap::GoodsSale => "GOODS_SALE",
            Cap::NaturalLossNorms => "NATURAL_LOSS_NORMS",
            Cap::PersonPropertyPurchase => "PERSON_PROPERTY_PURCHASE",
            Cap::TaxInvoice(Side::Customer) => "TAX_INVOICE_CUSTOMER",
            Cap::TaxInvoice(Side::Supplier) => "TAX_INVOICE_SUPPLIER",
            Cap::SingleTaxOpening => "SINGLE_TAX_OPENING",
            Cap::Basis(BasisDeal::Sets) => "BASIS_SETS_DEAL",
            Cap::Basis(BasisDeal::Fills) => "BASIS_FILLS_DEAL",
        }
    }

    /// The platform capability.
    pub const fn capability(self) -> Capability {
        Capability::new(self.code())
    }
}

impl From<Cap> for Capability {
    fn from(cap: Cap) -> Self {
        cap.capability()
    }
}

/// The platform capabilities of `caps` (for `App::documents_with_any`, `document_has_any`).
pub fn capabilities(caps: &[Cap]) -> Vec<Capability> {
    caps.iter().map(|c| c.capability()).collect()
}

/// Whether the document type is a money receipt or payment ([`Cap::MONEY`]).
pub fn is_money_document(app: &App, doc_type: &str) -> bool {
    app.document_has_any(doc_type, &capabilities(&Cap::MONEY))
}

/// Whether the document type is a money receipt of a bank account or a cash desk.
pub fn is_money_receipt(app: &App, doc_type: &str) -> bool {
    app.document_has_any(doc_type, &capabilities(&Cap::MONEY_RECEIPTS))
}

/// Whether the document type is a money payment of a bank account or a cash desk.
pub fn is_money_payment(app: &App, doc_type: &str) -> bool {
    app.document_has_any(doc_type, &capabilities(&Cap::MONEY_PAYMENTS))
}

/// The marker types of the capabilities: a reference to another module's document by its meaning,
/// such as `CapRef<refs::SupplyCustomer>` («Документ реалізації» of a money receipt), never a
/// reference to another module's type; and a «на підставі» base read through a view of the core
/// (`ByCap<refs::SupplySupplierDeal>`).
///
/// A marker pairs a capability with its view. The marker named after the capability alone
/// (`SupplySupplier`) reads only the document ([`NoFields`](crate::typed::NoFields)); a marker with
/// a view is named after both: `…Deal` for [`DealView`], `…Paid` for [`PaidDealView`], `…Doc` for
/// [`MoneyDocView`], `…Holder` for [`BankHolderView`] / [`CashHolderView`]. The markers of
/// [`Cap::InvoiceForPayment`] are in `engine::kinds`.
pub mod refs {
    use super::{Cap, HolderKind, Side};
    use crate::accounting::cash::{
        BankHolderView, CashHolderView, DealView, MoneyDocView, PaidDealView,
    };

    crate::cap_kind!(
        /// A document with [`Cap::VatFirstEvent(Side::Customer)`](super::Cap).
        pub VatFirstEventCustomer = Cap::VatFirstEvent(Side::Customer)
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatFirstEvent(Side::Supplier)`](super::Cap).
        pub VatFirstEventSupplier = Cap::VatFirstEvent(Side::Supplier)
    );
    crate::cap_kind!(
        /// A document with [`Cap::Supply(Side::Customer)`](super::Cap).
        pub SupplyCustomer = Cap::Supply(Side::Customer)
    );
    crate::cap_kind!(
        /// A document with [`Cap::Supply(Side::Supplier)`](super::Cap).
        pub SupplySupplier = Cap::Supply(Side::Supplier)
    );
    crate::cap_kind!(
        /// A document with [`Cap::SupplyReturn(Side::Customer)`](super::Cap).
        pub SupplyReturnCustomer = Cap::SupplyReturn(Side::Customer)
    );
    crate::cap_kind!(
        /// A document with [`Cap::SupplyReturn(Side::Supplier)`](super::Cap).
        pub SupplyReturnSupplier = Cap::SupplyReturn(Side::Supplier)
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatAdjustment(Side::Customer)`](super::Cap).
        pub VatAdjustmentCustomer = Cap::VatAdjustment(Side::Customer)
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatAdjustment(Side::Supplier)`](super::Cap).
        pub VatAdjustmentSupplier = Cap::VatAdjustment(Side::Supplier)
    );
    crate::cap_kind!(
        /// A document with [`Cap::MoneyReceipt(HolderKind::Bank)`](super::Cap).
        pub MoneyReceiptBank = Cap::MoneyReceipt(HolderKind::Bank)
    );
    crate::cap_kind!(
        /// A document with [`Cap::MoneyReceipt(HolderKind::Cash)`](super::Cap).
        pub MoneyReceiptCash = Cap::MoneyReceipt(HolderKind::Cash)
    );
    crate::cap_kind!(
        /// A document with [`Cap::MoneyPayment(HolderKind::Bank)`](super::Cap).
        pub MoneyPaymentBank = Cap::MoneyPayment(HolderKind::Bank)
    );
    crate::cap_kind!(
        /// A document with [`Cap::MoneyPayment(HolderKind::Cash)`](super::Cap).
        pub MoneyPaymentCash = Cap::MoneyPayment(HolderKind::Cash)
    );
    crate::cap_kind!(
        /// A document with [`Cap::CurrencyExchange`](super::Cap).
        pub CurrencyExchange = Cap::CurrencyExchange
    );
    crate::cap_kind!(
        /// A document with [`Cap::DebtOffset`](super::Cap).
        pub DebtOffset = Cap::DebtOffset
    );
    crate::cap_kind!(
        /// A document with [`Cap::AgentSale`](super::Cap).
        pub AgentSale = Cap::AgentSale
    );
    crate::cap_kind!(
        /// A document with [`Cap::PartyChange(ChangeBasis::Agreement)`](super::Cap).
        pub PartyChangeAgreement = Cap::PartyChange(super::ChangeBasis::Agreement)
    );
    crate::cap_kind!(
        /// A document with [`Cap::PartyChange(ChangeBasis::Succession)`](super::Cap).
        pub PartyChangeSuccession = Cap::PartyChange(super::ChangeBasis::Succession)
    );
    crate::cap_kind!(
        /// A document with [`Cap::CustomsImport`](super::Cap).
        pub CustomsImport = Cap::CustomsImport
    );
    crate::cap_kind!(
        /// A document with [`Cap::RetailDailyReport`](super::Cap).
        pub RetailDailyReport = Cap::RetailDailyReport
    );
    crate::cap_kind!(
        /// A document with [`Cap::AssetDisposal`](super::Cap).
        pub AssetDisposal = Cap::AssetDisposal(super::Seller(()))
    );
    crate::cap_kind!(
        /// A document with [`Cap::AssetOpening`](super::Cap).
        pub AssetOpening = Cap::AssetOpening
    );
    crate::cap_kind!(
        /// A document with [`Cap::AssetAcquisition`](super::Cap).
        pub AssetAcquisition = Cap::AssetAcquisition
    );
    crate::cap_kind!(
        /// A document with [`Cap::AdvanceReport`](super::Cap).
        pub AdvanceReport = Cap::AdvanceReport
    );
    crate::cap_kind!(
        /// A document with [`Cap::SalaryPayout`](super::Cap).
        pub SalaryPayout = Cap::SalaryPayout
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatInput`](super::Cap).
        pub VatInput = Cap::VatInput
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatSide(Side::Customer)`](super::Cap).
        pub VatSideCustomer = Cap::VatSide(super::VatSide::CUSTOMER)
    );
    crate::cap_kind!(
        /// A document with [`Cap::VatSide(Side::Supplier)`](super::Cap).
        pub VatSideSupplier = Cap::VatSide(super::VatSide::SUPPLIER)
    );
    crate::cap_kind!(
        /// A document with [`Cap::TaxInvoice(Side::Supplier)`](super::Cap): the supplier's tax
        /// invoice the organization records.
        pub SupplierTaxInvoice = Cap::TaxInvoice(Side::Supplier)
    );
    crate::cap_kind!(
        /// A document with [`Cap::ContinuousNumbering`](super::Cap).
        pub ContinuousNumbering = Cap::ContinuousNumbering
    );
    crate::cap_kind!(
        /// A document with [`Cap::DividendsAccrual`](super::Cap).
        pub DividendsAccrual = Cap::DividendsAccrual
    );
    crate::cap_kind!(
        /// A document with [`Cap::GoodsReceipt`](super::Cap): the purchase of the field
        /// «Документ надходження» of the incoming tax invoice.
        pub GoodsReceipt = Cap::GoodsReceipt
    );
    crate::cap_kind!(
        /// A document with [`Cap::GoodsSale`](super::Cap): the sale a free transfer of bonus
        /// goods belongs to.
        pub GoodsSale = Cap::GoodsSale
    );
    crate::cap_kind!(
        /// A document with [`Cap::StoreReceipt`](super::Cap): a purchase whose goods may be
        /// received directly into a shop at sale prices; the `engine::stock::RetailPricing`
        /// provider grants the shop's register to these documents.
        pub StoreReceipt = Cap::StoreReceipt
    );
    crate::cap_kind!(
        /// A card of the catalog with [`Cap::NaturalLossNorms`](super::Cap): a norm of natural
        /// loss (a catalog marker, it reads the item only).
        pub NaturalLossNorm = Cap::NaturalLossNorms, catalog
    );

    // ---- the markers with a view ----

    // The money documents: the amount and the deal ([`MoneyDocView`]), the holder
    // ([`BankHolderView`] / [`CashHolderView`], read by `engine::cash::money_doc`).
    crate::cap_kind!(
        /// A bank receipt through [`MoneyDocView`].
        pub MoneyReceiptBankDoc = Cap::MoneyReceipt(HolderKind::Bank), view = MoneyDocView
    );
    crate::cap_kind!(
        /// A bank receipt through its holder, [`BankHolderView`].
        pub MoneyReceiptBankHolder = Cap::MoneyReceipt(HolderKind::Bank), view = BankHolderView
    );
    crate::cap_kind!(
        /// A cash receipt through [`MoneyDocView`].
        pub MoneyReceiptCashDoc = Cap::MoneyReceipt(HolderKind::Cash), view = MoneyDocView
    );
    crate::cap_kind!(
        /// A cash receipt through its holder, [`CashHolderView`].
        pub MoneyReceiptCashHolder = Cap::MoneyReceipt(HolderKind::Cash), view = CashHolderView
    );
    crate::cap_kind!(
        /// A bank payment through [`MoneyDocView`].
        pub MoneyPaymentBankDoc = Cap::MoneyPayment(HolderKind::Bank), view = MoneyDocView
    );
    crate::cap_kind!(
        /// A bank payment through its holder, [`BankHolderView`].
        pub MoneyPaymentBankHolder = Cap::MoneyPayment(HolderKind::Bank), view = BankHolderView
    );
    crate::cap_kind!(
        /// A cash payment through [`MoneyDocView`].
        pub MoneyPaymentCashDoc = Cap::MoneyPayment(HolderKind::Cash), view = MoneyDocView
    );
    crate::cap_kind!(
        /// A cash payment through its holder, [`CashHolderView`].
        pub MoneyPaymentCashHolder = Cap::MoneyPayment(HolderKind::Cash), view = CashHolderView
    );

    // The deal a payment «на підставі» settles ([`PaidDealView`]); its bank account a type may
    // lack (only an invoice for payment names one).
    crate::cap_kind!(
        /// A sale, paid by the customer «на підставі» it, through [`PaidDealView`].
        pub SupplyCustomerPaid = Cap::Supply(Side::Customer), view = PaidDealView,
        optional = [bank_account]
    );
    crate::cap_kind!(
        /// A purchase, paid to the supplier «на підставі» it, through [`PaidDealView`].
        pub SupplySupplierPaid = Cap::Supply(Side::Supplier), view = PaidDealView,
        optional = [bank_account]
    );

    // The deal party and the contract ([`DealView`]).
    crate::cap_kind!(
        /// A purchase through [`DealView`] (the incoming tax invoice «на підставі» it).
        pub SupplySupplierDeal = Cap::Supply(Side::Supplier), view = DealView
    );
    crate::cap_kind!(
        /// A customer return read through [`DealView`].
        pub SupplyReturnCustomerDeal = Cap::SupplyReturn(Side::Customer), view = DealView
    );
    crate::cap_kind!(
        /// A return to the supplier through [`DealView`] (the received adjustment «на підставі»
        /// it).
        pub SupplyReturnSupplierDeal = Cap::SupplyReturn(Side::Supplier), view = DealView
    );
    crate::cap_kind!(
        /// A price change of a receipt read through [`DealView`] (the received price adjustment is
        /// entered «на підставі» it).
        pub SupplyPriceChangeSupplierDeal = Cap::SupplyPriceChange(Side::Supplier), view = DealView
    );
    crate::cap_kind!(
        /// The first event of VAT of the seller through [`DealView`].
        pub VatFirstEventCustomerDeal = Cap::VatFirstEvent(Side::Customer), view = DealView
    );
    crate::cap_kind!(
        /// The first event of VAT of the buyer through [`DealView`] (the tax invoice of type 14
        /// «на підставі» it).
        pub VatFirstEventSupplierDeal = Cap::VatFirstEvent(Side::Supplier), view = DealView
    );
    crate::cap_kind!(
        /// A document with the VAT of the input through [`DealView`] (the incoming tax invoice
        /// «на підставі» it).
        pub VatInputDeal = Cap::VatInput, view = DealView
    );
}

/// Registers the core markers that have a view: `App::build` checks that every document type with a
/// marker's capability has the fields of its view (`platform::declare::cap_view`). The order is
/// that of a type's errors: the money documents (each with its holder), the deal a payment settles,
/// the deal of the VAT.
pub(crate) fn register_views(app: &mut CoreBuilder<'_>) {
    use crate::kinds::InvoiceForPaymentPaid;
    use refs::*;
    app.cap_view::<MoneyReceiptBankDoc>()
        .cap_view::<MoneyReceiptBankHolder>()
        .cap_view::<MoneyReceiptCashDoc>()
        .cap_view::<MoneyReceiptCashHolder>()
        .cap_view::<MoneyPaymentBankDoc>()
        .cap_view::<MoneyPaymentBankHolder>()
        .cap_view::<MoneyPaymentCashDoc>()
        .cap_view::<MoneyPaymentCashHolder>()
        .cap_view::<InvoiceForPaymentPaid>()
        .cap_view::<SupplyCustomerPaid>()
        .cap_view::<SupplySupplierPaid>()
        .cap_view::<SupplySupplierDeal>()
        .cap_view::<SupplyReturnCustomerDeal>()
        .cap_view::<SupplyReturnSupplierDeal>()
        .cap_view::<SupplyPriceChangeSupplierDeal>()
        .cap_view::<VatFirstEventCustomerDeal>()
        .cap_view::<VatFirstEventSupplierDeal>()
        .cap_view::<VatInputDeal>();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_distinct_upper_snake() {
        let all = [
            Cap::VatFirstEvent(Side::Customer),
            Cap::VatFirstEvent(Side::Supplier),
            Cap::Supply(Side::Customer),
            Cap::Supply(Side::Supplier),
            Cap::SupplyReturn(Side::Customer),
            Cap::SupplyReturn(Side::Supplier),
            Cap::SupplyPriceChange(Side::Customer),
            Cap::SupplyPriceChange(Side::Supplier),
            Cap::VatAdjustment(Side::Customer),
            Cap::VatAdjustment(Side::Supplier),
            Cap::InvoiceForPayment,
            Cap::MoneyReceipt(HolderKind::Bank),
            Cap::MoneyReceipt(HolderKind::Cash),
            Cap::MoneyPayment(HolderKind::Bank),
            Cap::MoneyPayment(HolderKind::Cash),
            Cap::CurrencyExchange,
            Cap::DebtOffset,
            Cap::AgentSale,
            Cap::PartyChange(ChangeBasis::Agreement),
            Cap::PartyChange(ChangeBasis::Succession),
            Cap::CustomsImport,
            Cap::RetailDailyReport,
            Cap::AssetDisposal(Seller(())),
            Cap::AssetOpening,
            Cap::AssetAcquisition,
            Cap::AdvanceReport,
            Cap::SalaryPayout,
            Cap::VatInput,
            Cap::VatSide(VatSide::CUSTOMER),
            Cap::VatSide(VatSide::SUPPLIER),
            Cap::ContinuousNumbering,
            Cap::DividendsAccrual,
            Cap::StoreReceipt,
            Cap::GoodsReceipt,
            Cap::GoodsSale,
            Cap::NaturalLossNorms,
            Cap::PersonPropertyPurchase,
            Cap::TaxInvoice(Side::Customer),
            Cap::TaxInvoice(Side::Supplier),
            Cap::SingleTaxOpening,
            Cap::Basis(BasisDeal::Sets),
            Cap::Basis(BasisDeal::Fills),
        ];
        let mut seen = std::collections::HashSet::new();
        for c in all {
            let code = c.code();
            assert!(seen.insert(code), "{code} twice");
            assert!(
                code.chars().all(|ch| ch.is_ascii_uppercase() || ch == '_'),
                "{code} is UPPER_SNAKE"
            );
            assert_eq!(Capability::from(c).code(), code);
        }
    }
}
