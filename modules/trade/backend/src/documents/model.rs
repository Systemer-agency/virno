//! The structures that trade documents share: the «Ціни» block with the currency of the contract
//! ([`PricesFields`]), the amounts of a goods or service row ([`LineFields`]), the table rows
//! ([`GoodsRow`], [`SaleGoodsRow`], [`ServiceRow`]) and the totals ([`TradeTotals`]). The headers
//! of the documents are in their folders (`<document>/model.rs`).
//!
//! **The currency.** Every trade document is in the currency of its contract (the field `contract`
//! of its header, a reference to the catalog `contract`): the amounts of its rows and totals are
//! [`CurAmount`] with `currency_of` that field, and the JSON value is a plain number. `App::build`
//! checks that every document with these rows has the field `contract` in its header. The hryvnia
//! figures of a foreign-currency document are the `…Uah` totals: the debt (`totalUah`), the VAT
//! base and the VAT in hryvnias (`baseUah`, `vatUah`, the figures of the VAT events and of the tax
//! invoice).
//!
//! The metadata of each field is generated from its declaration, and the snapshot `meta.sha256`
//! pins it byte for byte. The shared choice links are the functions of [`super::fields`]
//! (`meta = …`), so each is written in one place.

use engine::analytics::Analytics;
use engine::kinds::{Currency as CurrencyItem, Item};
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{DocFields, DocTotals, FieldEnum, Ref};
use engine::vat::VatRate;
use kernel::values::unit_codes::UnitCodes;
use kernel::{CurAmount, Currency};

use super::fields;
use super::sales_invoice::model::SalesInvoiceHeader;

/// How the prices of the rows relate to VAT (`vatMode`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatMode {
    /// Prices include VAT.
    #[value(code = "INCLUDED", label = "Ціни включають ПДВ")]
    Included,
    /// VAT is charged on top of prices.
    #[value(code = "EXCLUDED", label = "ПДВ зверху ціни")]
    Excluded,
    /// No VAT (non-payer or VAT-free operation).
    #[value(code = "NONE", label = "Без ПДВ")]
    None,
}

/// The «Ціни» fields of a document that `common::recalc_tables` recalculates, with the hidden VAT
/// status of the organization (`orgVatPayer`). The mode is a derived field
/// (`common::vat::derive_vat_mode`): it follows the seller, the contract and the export until the
/// accountant changes it by hand (`manualFields`). An organization that is not a VAT payer has no
/// choice, it is always «Без ПДВ» (ПКУ ст. 180, 183), so the field is not shown to it; documents
/// saved before the flag have it blank and show the field. Then the currency of a document in the
/// foreign currency of its contract (`common::put_currency`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PricesFields {
    #[field(
        label = "Ціни",
        hint = "Без договору — «Ціни включають ПДВ»; після вибору договору — як у договорі",
        visible_when(Condition::field_in(Self::F.org_vat_payer, &["", "true"])),
        derived(super::common::vat::VAT_MODE_RULE, &["counterparty", "contract"])
    )]
    pub vat_mode: Option<VatMode>,
    /// Whether the document's organization is a VAT payer (`recalc_tables`).
    #[field(label = "Організація — платник ПДВ", read_only, hidden)]
    pub org_vat_payer: bool,
    /// The contract's mode that the document took (`common::VAT_MODE_CONTRACT`).
    #[field(label = "Ціни договору на час вибору", read_only, hidden)]
    pub vat_mode_contract: Option<VatMode>,
    /// A document in the contract's foreign currency (`common::put_currency`).
    #[field(
        label = "Валюта договору",
        read_only,
        computed,
        hint = "Береться з договору в іноземній валюті",
        visible_when(Condition::field_in(Self::F.foreign_currency, &["true"]))
    )]
    pub currency: Option<Ref<CurrencyItem>>,
    #[field(
        label = "Курс НБУ на дату документа",
        read_only,
        hint = "Курс НБУ валюти договору на дату документа",
        visible_when(Condition::field_in(Self::F.foreign_currency, &["true"]))
    )]
    pub currency_rate: Option<Rate>,
    /// The document is in the foreign currency of its contract: shows the read-only «Валюта
    /// договору» and «Курс НБУ».
    #[field(label = "Документ у валюті договору", read_only, hidden)]
    pub foreign_currency: bool,
    /// The code of the contract currency (`USD`), for the totals line.
    #[field(label = "Код валюти договору", read_only, hidden)]
    pub currency_code: Option<Currency>,
}

/// The fields of a trade table row that follow its item: the quantity, the price, the amounts in
/// the currency of the contract and the rate. Tab skips the VAT rate and the computed amounts:
/// «Номенклатура → Кількість → Ціна → наступний рядок». The VAT columns are hidden for an
/// organization that is not a VAT payer, because it charges no VAT (ПКУ ст. 180, 183) and its lines
/// are always «Без ПДВ» (the header `orgVatPayer`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct LineFields {
    #[field(label = "Кількість")]
    pub qty: Qty,
    /// The price in the contract currency; a sale takes the selling price of the item until the
    /// accountant changes it (derived, `common::rows::derive_item_price`).
    #[field(
        label = "Ціна",
        derived(super::common::rows::ITEM_PRICE_RULE, &["item"])
    )]
    pub price: Price,
    /// `price × qty`: with VAT or without it by the mode of the document (`VatMode`).
    #[field(
        label = "Сума",
        default,
        read_only,
        skip_on_tab,
        currency_of = SalesInvoiceHeader::F.contract
    )]
    pub amount: CurAmount,
    #[field(
        label = "Ставка ПДВ",
        hint = "Береться з картки номенклатури, статусу продавця й договору; змінену вручну програма не перезаписує — очистіть поле, щоб повернути типову",
        skip_on_tab,
        visible_when(Condition::field_in(PricesFields::F.org_vat_payer, &["", "true"])),
        derived(engine::vat::LINE_RATE_RULE, &["item", "counterparty", "contract", "vatMode"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(
        label = "ПДВ",
        default,
        read_only,
        skip_on_tab,
        visible_when(Condition::field_in(PricesFields::F.org_vat_payer, &["", "true"])),
        currency_of = SalesInvoiceHeader::F.contract
    )]
    pub vat: CurAmount,
    #[field(
        label = "Усього з ПДВ",
        default,
        read_only,
        skip_on_tab,
        visible_when(Condition::field_in(PricesFields::F.org_vat_payer, &["", "true"])),
        currency_of = SalesInvoiceHeader::F.contract
    )]
    pub total: CurAmount,
}

/// A row of goods: an item of a stock kind and its amounts (`customer_invoice.goods`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct GoodsRow {
    #[field(label = "Номенклатура", meta = fields::goods_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
}

/// A goods row of a sale, which also has the row's exemption from the minimum VAT base.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SaleGoodsRow {
    #[field(label = "Номенклатура", meta = fields::goods_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    #[field(
        label = "Виняток з мінімальної бази ПДВ",
        ctor = enumeration(engine::vat::min_base::EXEMPT_REASONS),
        hint = "Порожнє — база ПДВ не нижча за ціну придбання (п. 188.1 ПКУ): на різницю нараховуються податкові зобов'язання"
    )]
    pub min_base_exempt: Option<String>,
    /// The VIN codes or IMEI of the row's units (пп. «е» п. 201.1 ПКУ), which the tax invoice of
    /// the sale takes. Shown while the goods of a row need them (`unitCodesShown` of the header,
    /// `sales_invoice::unit_codes`).
    #[field(
        label = "VIN / IMEI",
        hint = "VIN-код кожного транспортного засобу (17 знаків) або IMEI кожного телефона (15 цифр) — через кому; кілька IMEI одного телефона — через «/». Потрапляють у податкову накладну (пп. «е» п. 201.1 ПКУ)",
        visible_when(Condition::field_in(SalesInvoiceHeader::F.unit_codes_shown, &["true"]))
    )]
    pub unit_codes: Option<UnitCodes>,
    /// The accountant confirms the codes of the row that have neither the format of a VIN nor
    /// of an IMEI: the law names the code, not its format.
    #[field(
        label = "Нестандартні коди підтверджено",
        hint = "Позначте, якщо VIN-код чи IMEI справді не має стандартного формату: старий чи саморобний транспортний засіб, телефон з нестандартним IMEI",
        visible_when(Condition::field_in(SalesInvoiceHeader::F.unit_codes_shown, &["true"]))
    )]
    pub unit_codes_confirmed: bool,
    /// The «Аналітика» block of the row: values of the analytic types that override those of the
    /// header. The core puts them on the revenue and the cost of sales of the row. The row is not
    /// split: the goods have one quantity and one batch.
    #[field(label = "Аналітика")]
    pub analytics: Option<Analytics>,
}

/// Why a service is provided free of charge: it decides the expense account of the liabilities of
/// its minimum base (НП(С)БО 16 п. 19, 20).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FreeServicePurpose {
    /// A service to a buyer to promote sales (a promotion, marketing): selling expenses, 93.
    #[value(
        code = "SALES_PROMOTION",
        label = "Стимулювання збуту (витрати на збут)"
    )]
    SalesPromotion,
    /// Any other free service: other operating expenses, 949.
    #[value(
        code = "OTHER",
        label = "Інше безоплатне надання (інші операційні витрати)"
    )]
    Other,
}

/// A service row of a sale: [`ServiceRow`] with the mark of a service provided free of charge. A
/// row at the price 0,00 is posted only with this mark: there is no revenue, and the liabilities
/// are on a base not lower than the purchase price of the service (пп. «б» пп. 14.1.13,
/// пп. 14.1.203, п. 188.1 ПКУ; ЦКУ ст. 904: a contract for a free service is lawful).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SaleServiceRow {
    #[field(label = "Номенклатура", meta = fields::service_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    #[field(no_meta)]
    pub min_base_exempt: Option<String>,
    #[field(
        label = "Безоплатно",
        hint = "Послугу надано без оплати (ціна 0,00): доходу немає, податкові зобов'язання з ПДВ з бази, не нижчої за ціну придбання послуги (п. 188.1 ПКУ), — на витрати підприємства"
    )]
    pub free_of_charge: bool,
    /// The purpose of a free service, which sets the account of the liabilities of its minimum
    /// base.
    #[field(
        label = "Призначення",
        default_value(json!(FreeServicePurpose::SalesPromotion.code())),
        visible_when(Condition::field_in(SaleServiceRow::F.free_of_charge, &["true"])),
        hint = "Безоплатна послуга покупцю для стимулювання збуту — податкові зобов'язання на рахунок 93; інше безоплатне надання — на 949"
    )]
    pub free_purpose: Option<FreeServicePurpose>,
    /// The «Аналітика» block of the row with «Розподілити рядок», which splits a revenue row
    /// between the stages of a contract (situation Ґ: the prices of the stages) or between the
    /// values of a dimension (В: weights, percents). The platform splits the revenue and the
    /// liability of the row, never the receivable (Дт 361).
    #[field(label = "Аналітика", split)]
    pub analytics: Option<Analytics>,
}

/// A service row: an item of the kind «послуга» and its amounts. Services have no column for the
/// exemption from the minimum base (the value is kept, because the posting reads it).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ServiceRow {
    #[field(label = "Номенклатура", meta = fields::service_item)]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    #[field(no_meta)]
    pub min_base_exempt: Option<String>,
}

/// The totals of a trade document (`common::recalc_tables`), none of them shown under the form: the
/// amounts of the rows in the currency of the contract and, for a foreign-currency document, the
/// hryvnias: the debt at the NBU rate of the document date, the VAT base and the VAT (the base in
/// hryvnias, its VAT by rate; the figures of the VAT events,
/// `engine.vat_events_match_document_totals`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct TradeTotals {
    #[field(no_meta, default, currency_of = SalesInvoiceHeader::F.contract)]
    pub amount: CurAmount,
    #[field(no_meta, default, currency_of = SalesInvoiceHeader::F.contract)]
    pub vat: CurAmount,
    #[field(no_meta, default, currency_of = SalesInvoiceHeader::F.contract)]
    pub total: CurAmount,
    /// The total at the NBU rate of the document date.
    #[field(no_meta)]
    pub total_uah: Option<Amount>,
    /// The VAT base in hryvnias (графа 10 of the tax invoice, the base of the VAT events).
    #[field(no_meta)]
    pub base_uah: Option<Amount>,
    /// The VAT in hryvnias on the base in hryvnias (the VAT of the events).
    #[field(no_meta)]
    pub vat_uah: Option<Amount>,
}

impl TradeTotals {
    /// The labels of the totals (`meta.documentTypes[].totalLabels`): the amount without VAT, the
    /// VAT and the total, in the contract currency, and their hryvnias.
    pub const LABELS: [(&'static str, &'static str); 6] = [
        engine::meta::total_labels::AMOUNT,
        engine::meta::total_labels::VAT,
        engine::meta::total_labels::TOTAL,
        ("totalUah", "Усього, грн"),
        ("baseUah", "База ПДВ, грн"),
        ("vatUah", "ПДВ, грн"),
    ];
}
