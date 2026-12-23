//! «Авансовий звіт» as a structure: the header [`AdvanceReportHeader`] (the accountable person, the
//! trip and its per diem), the expense table [`ExpenseLine`] and the totals
//! [`AdvanceReportTotals`]. The form metadata is generated from them (the snapshot `meta` pins it).

use engine::analytics::CostAddress;
use engine::core_catalogs::{ItemData, PURCHASE_CONTRACTS, STOCK_ITEM_KINDS};
use engine::kinds::{Contract, Counterparty, Currency, Employee, Item, Warehouse};
use engine::prelude::*;
use engine::typed::{DocFields, DocTables, DocTotals, FieldEnum, Ref};
use kernel::{CurAmount, Days, WorkingDays};

engine::document_kind!(
    /// «Авансовий звіт».
    pub AdvanceReportKind = "cash.advance_report"
);
engine::typed_document!(
    AdvanceReportKind => header = AdvanceReportHeader,
    tables = AdvanceReportTables,
    totals = AdvanceReportTotals
);

/// The kind of the trip: within Ukraine or abroad (the norm of the per diem, пп. 170.9.1 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum TripKind {
    #[value(code = "DOMESTIC", label = "У межах України")]
    Domestic,
    #[value(code = "ABROAD", label = "За кордон")]
    Abroad,
}

/// The document that gives the tax credit for a row's VAT (п. 198.6, 201.11 ПКУ): the supplier's
/// tax invoice (the credit waits for it, Дт 644), or a document of п. 201.11 that is a basis for
/// the credit without a tax invoice (Дт 641): a ticket, a hotel bill, a bill for communications or
/// metered services (пп. «а»), or a cash receipt of up to 200 грн a day without VAT (пп. «б»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum VatCreditDocument {
    #[value(code = "TAX_INVOICE", label = "Податкова накладна постачальника")]
    TaxInvoice,
    #[value(
        code = "TRANSPORT_TICKET",
        label = "Транспортний квиток (пп. «а» п. 201.11 ПКУ)"
    )]
    TransportTicket,
    #[value(
        code = "HOTEL_BILL",
        label = "Готельний рахунок (пп. «а» п. 201.11 ПКУ)"
    )]
    HotelBill,
    #[value(
        code = "UTILITY_BILL",
        label = "Рахунок за послуги зв'язку чи за показниками приладів обліку (пп. «а» п. 201.11 ПКУ)"
    )]
    UtilityBill,
    #[value(code = "CASH_RECEIPT", label = "Касовий чек (пп. «б» п. 201.11 ПКУ)")]
    CashReceipt,
}

impl VatCreditDocument {
    /// Whether the document itself is the basis of the tax credit (п. 201.11 ПКУ): every kind
    /// except the tax invoice, though a cash receipt only within the daily limit.
    pub fn without_invoice(self) -> bool {
        match self {
            VatCreditDocument::TaxInvoice => false,
            VatCreditDocument::TransportTicket
            | VatCreditDocument::HotelBill
            | VatCreditDocument::UtilityBill
            | VatCreditDocument::CashReceipt => true,
        }
    }
}

/// The header of «Авансовий звіт».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AdvanceReportHeader {
    // The main person: the accountable person (Положення НБУ № 148, the advance report).
    #[field(label = "Підзвітна особа", party(role = ACCOUNTABLE_PERSON))]
    pub employee: Ref<Employee>,
    #[field(label = "Призначення авансу (мета відрядження)", ctor = text)]
    pub purpose: Option<String>,
    #[field(label = "Відрядження", default_value(json!(TripKind::Domestic.code())))]
    pub trip_kind: Option<TripKind>,
    #[field(label = "Відрядження з", facet = "Строки")]
    pub trip_from: Option<Date>,
    #[field(label = "Відрядження по", facet = "Строки")]
    pub trip_to: Option<Date>,
    // В7: the terms of a report of a trip ended before 01.04.2023 (ПКУ пп. 170.9.3 «а», «б» в
    // ред. Закону № 71-VIII); the form shows them only for such a trip (`view`)
    #[field(
        label = "Готівку отримано з платіжної картки",
        hint = "Відрядження, завершене до 01.04.2023: звіт і повернення залишку — до кінця третього банківського дня після відрядження (пп. 170.9.3 «а» ПКУ в ред. до 01.04.2023)",
        facet = "Строки"
    )]
    pub cash_from_card: bool,
    #[field(
        label = "Строк продовжено до, банківських днів",
        hint = "Відрядження, завершене до 01.04.2023, з безготівковими оплатами карткою: роботодавець за поважних причин міг продовжити строк звіту до 20 банківських днів (пп. 170.9.3 «б» ПКУ в ред. до 01.04.2023)",
        facet = "Строки"
    )]
    pub deadline_extended_days: Option<WorkingDays>,
    #[field(
        label = "Днів добових",
        hint = "Типово — за датами відрядження, обидва дні включно",
        facet = "Строки",
        derived("cash.perDiemDays", &["tripFrom", "tripTo"])
    )]
    pub per_diem_days: Option<Days>,
    #[field(
        label = "Добові за день, грн",
        hint = "За кордон — розраховується: добові у валюті × курс НБУ",
        facet = "Сума"
    )]
    pub per_diem_rate: Option<Amount>,
    #[field(
        label = "Валюта добових",
        hint = "Для відрядження за кордон; типово — євро",
        facet = "Розрахунки",
        derived("cash.perDiemCurrency", &["tripKind"])
    )]
    pub per_diem_currency: Option<Ref<Currency>>,
    #[field(
        label = "Добові за день у валюті",
        facet = "Розрахунки",
        currency_of(Self::F.per_diem_currency)
    )]
    pub per_diem_rate_cur: Option<CurAmount>,
    #[field(
        label = "Дата курсу НБУ",
        hint = "Курс для суми добових в обліку; порожньо — дата початку відрядження. Норму 80 євро й перевищення рахують за курсом кожного дня відрядження",
        facet = "Розрахунки"
    )]
    pub per_diem_rate_date: Option<Date>,
    #[field(
        label = "Курс НБУ валюти добових",
        read_only,
        hint = "Курс НБУ валюти добових на дату курсу",
        facet = "Розрахунки"
    )]
    pub per_diem_fx_rate: Option<Rate>,
    #[field(
        label = "Норма добових за кордоном, євро за день",
        read_only,
        hint = "Береться з норми законодавства на дату курсу: 80 євро за кожен день відрядження за кордон (пп. 170.9.1 ПКУ)",
        facet = "Сума",
        currency_of = kernel::Currency::EUR
    )]
    pub per_diem_norm_cur: Option<CurAmount>,
    #[field(
        label = "Норма добових за всі дні, грн",
        read_only,
        hint = "Неоподатковувана норма за всі дні: в Україні 0,1 мінімальної зарплати на 1 січня × днів; за кордон — сума меж днів, 80 євро за курсом НБУ кожного дня відрядження (пп. 170.9.1 ПКУ)",
        facet = "Сума"
    )]
    pub per_diem_norm: Option<Amount>,
    #[field(
        label = "Добові, всього",
        read_only,
        hint = "Рахується: добові за день × днів добових",
        facet = "Сума"
    )]
    pub per_diem_amount: Option<Amount>,
    #[field(
        label = "Перевищення норми добових",
        read_only,
        hint = "Рахується за днями: добові дня понад норму дня; за кордон добові у валюті й 80 євро перераховуються за курсом НБУ кожного дня (пп. 170.9.1 ПКУ). Надміру витрачені кошти на відрядження (пп. 164.2.11 ПКУ) враховуються під час нарахування зарплати (ПДФО і військовий збір)",
        facet = "Сума"
    )]
    pub excess_per_diem: Option<Amount>,
    /// «Адреса витрат» of the per diem: the account (92 by default) and the item of
    /// expenses («Добові» by default) with the types of the organization on the account.
    #[field(
        label = "Рахунок витрат на добові",
        default_value(engine::meta::address_default("92")),
        meta = super::meta::per_diem_address,
        facet = "Облік"
    )]
    pub per_diem_expense: Option<CostAddress>,
}

/// A row of the table «Витрати».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExpenseLine {
    #[field(label = "Зміст витрати")]
    pub description: String,
    #[field(label = "Номер документа")]
    pub doc_number: Option<String>,
    #[field(label = "Дата документа")]
    pub doc_date: Option<Date>,
    /// «Адреса витрат» of the row: the account the accountable person's expense goes to (an
    /// expense, stock or supplier settlement account) and the item of expenses, with the
    /// organization's types on the account. The item, warehouse, supplier and contract of the row
    /// fill the slots of a stock or settlement account.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default("92")),
        meta = super::meta::expense_address
    )]
    pub expense: CostAddress,
    #[field(
        label = "Номенклатура",
        hint = "Для придбаних товарів і матеріалів",
        meta = |f: FieldMeta| f.choice(
            ChoiceParam::values(ItemData::F.kind.name(), STOCK_ITEM_KINDS)
                .soft()
                .message("«{value}» — послуга: на склад оприбутковують лише товари й матеріали"),
        )
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Склад")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(label = "Кількість")]
    pub qty: Option<Qty>,
    #[field(
        label = "Постачальник",
        // The party of the row's own deal: the supplier the accountable person paid.
        party(role = SUPPLIER, settles),
        ctor = engine::core_catalogs::counterparty_ref("contract")
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(
        label = "Договір",
        ctor = engine::core_catalogs::contract_ref("counterparty", PURCHASE_CONTRACTS)
    )]
    pub contract: Option<Ref<Contract>>,
    #[field(label = "Сума з ПДВ")]
    pub amount: Amount,
    #[field(label = "ПДВ (податковий кредит)")]
    pub vat_amount: Option<Amount>,
    #[field(
        label = "Документ для податкового кредиту",
        default_value(json!(VatCreditDocument::TaxInvoice.code())),
        hint = "Квиток, готельний рахунок, рахунок за зв'язок чи за приладами обліку з сумою ПДВ і податковим номером продавця, касовий чек до 200 грн за день без ПДВ — податковий кредит без податкової накладної (п. 201.11 ПКУ), Дт 641; податкова накладна — Дт 644 до її реєстрації"
    )]
    pub vat_document: Option<VatCreditDocument>,
    // V6 (limits 0.17.0): the receipt bears «фіскальний номер» (пп. «б» п. 201.11 ПКУ); the
    // register of п. 201.11-1 shows it (`vat.register_credit_documents`)
    #[field(
        label = "Фіскальний номер РРО (ПРРО)",
        hint = "Для касового чека (пп. «б» п. 201.11 ПКУ): фіскальний номер з чека, потрапляє в реєстр документів п. 201.11-1 ПКУ"
    )]
    pub fiscal_number: Option<String>,
    #[field(
        label = "Оплачено карткою",
        hint = "Безготівкова оплата не входить у граничну суму розрахунків готівкою за день"
    )]
    pub by_card: bool,
}

/// The table parts of «Авансовий звіт».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct AdvanceReportTables {
    #[table(label = "Витрати")]
    pub expenses: Vec<ExpenseLine>,
}

/// The report totals in hryvnias (`recalc`; no metadata, so the form shows them by their keys).
/// `Option` keeps the stored format: a zero is written as `"0.00"`, not as a missing key.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct AdvanceReportTotals {
    #[field(no_meta)]
    pub expenses: Option<Amount>,
    #[field(no_meta)]
    pub vat: Option<Amount>,
    #[field(no_meta)]
    pub per_diem: Option<Amount>,
    #[field(no_meta)]
    pub excess_per_diem: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
    /// The accountable person's balance before the report (issued − reported).
    #[field(no_meta)]
    pub issued: Option<Amount>,
    /// What the person returns (`issued − total`, not below zero).
    #[field(no_meta)]
    pub remainder: Option<Amount>,
    /// What the enterprise reimburses (`total − issued`, not below zero).
    #[field(no_meta)]
    pub overspent: Option<Amount>,
}
