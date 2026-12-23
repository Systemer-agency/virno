//! Metadata of «Надходження товарів і послуг»: the header, the goods (with the sale prices of a
//! shop at sale prices) and the services with their expense account, item, division and product.

use engine::kinds::{Division, ExpenseItem, Item};
use engine::meta::ADDRESS_ACCOUNT;
use engine::prelude::*;

use super::SERVICE_ACCOUNTS;
use super::model::{PurchaseReceiptHeader, PurchaseReceiptTables};
use crate::documents::codes::PURCHASE_RECEIPT;
use crate::documents::model::TradeTotals;

pub(super) fn meta() -> DocumentTypeMeta {
    DocumentTypeMeta::of(
        PURCHASE_RECEIPT,
        "Надходження товарів і послуг",
        "Надходження товарів і послуг",
    )
    .total_labels(&crate::documents::model::TradeTotals::LABELS)
    // A shop at sale prices moves its own register through the `RetailPricing` port; the retail
    // module declares that register (`MOVES` of its extension).
    .moves(&["stock", "settlements", "vat_events", "trade.services"])
    .capability(Cap::Supply(engine::settlements::Side::Supplier))
    .capability(Cap::VatFirstEvent(engine::settlements::Side::Supplier))
    .capability(Cap::VatSide(engine::caps::VatSide::SUPPLIER))
    // Its warehouse may be a shop at sale prices (`shop_receipt`, the port `RetailPricing`).
    .capability(Cap::StoreReceipt)
    // The purchase of the field «Документ надходження» of the incoming tax invoice (vat).
    .capability(Cap::GoodsReceipt)
    // A natural person may sell the goods (a car to a dealer): the buyer then withholds the
    // seller's ПДФО and military levy (п. 173.3 ПКУ; the core reads the purchase for the 4ДФ,
    // ознака 105).
    .capability(Cap::PersonPropertyPurchase)
    .number_prefix("НТ-")
    .header_of::<PurchaseReceiptHeader>()
    // Semantic groups; the supplier, the contract and the warehouse are the receipt itself.
    // Taxes of the document: the prices with or without VAT, and the taxes of a natural-person
    // seller (п. 173.3 ПКУ).
    .facet(
        "Податки",
        &[
            "vatMode",
            "sellerIncome",
            "sellerPdfoRate",
            "sellerPdfo",
            "sellerMilitaryLevy",
            "sellerNet",
        ],
    )
    .facet("Розрахунки", &["currency", "currencyRate", "dueDate"])
    .facet("Підстава", &["supplierNumber", "supplierDate"])
    .facet(
        "Продавець — фізична особа",
        &[
            "personProperty",
            "saleOrder",
            "vehicleRegisteredOn",
            "inherited",
            "marketValue",
        ],
    )
    .tables_of::<PurchaseReceiptTables>()
    .totals_of::<TradeTotals>()
}

/// «Адреса витрат» of a service row: the expense account is 23, 91, 92, 93 or a sub-account of 94,
/// and a leaf; if blank, the rule sets it. Then the expense item of the account (a soft check: the
/// items of the account and the general ones on 92, «субконто за рахунком»; an item of another
/// account is a warning), the division (23 and 91) and the product (23: not a service).
pub(super) fn service_address(f: FieldMeta) -> FieldMeta {
    // The item of expenses and the division give the account while the accountant keeps it: the
    // division of a row on 92 is the input of the rule.
    f.account_by_rule().address_account(|a| {
        a.hint("23, 91, 92, 93 або 94x; порожнє — за правилом: відповідність витрат (стаття + підрозділ), рахунок підрозділу, рахунок статті")
            .choice(
                ChoiceParam::values("$account", SERVICE_ACCOUNTS)
                    .message("Рахунок витрат має бути 23, 91, 92, 93 або субрахунком 94"),
            )
            .choice(
                ChoiceParam::value("$leaf", json!(true))
                    .message("Рахунок {value} має субрахунки — оберіть субрахунок"),
            )
    })
    .address_part::<ExpenseItem>("Стаття витрат", |p| {
        p.required().choice(
            ChoiceParam::map("account", ADDRESS_ACCOUNT, ITEMS_OF_ACCOUNT)
                .soft()
                .message(
                    "Стаття витрат «{value}» належить до рахунку {actual}, а в рядку — рахунок витрат, для якого вона не призначена (допустимі статті рахунків {expected})",
                ),
        )
    })
    .address_part::<Division>("Підрозділ", |p| {
        p.hint("Підрозділ, на який віднесено витрати (аналітика рахунків 23 і 91)")
    })
    .address_part::<Item>("Продукція", |p| {
        p.hint("Продукція, на собівартість якої віднесено послуги (аналітика рахунку 23)")
            .choice(ChoiceParam::values("kind", &["SERVICE"]).negate().message(
                "«{value}» — послуга; оберіть продукцію, на собівартість якої віднесено послугу",
            ))
    })
}

/// The accounts of the expense items that a service row on an expense account accepts (used by
/// `service_address`): its own account and the general items on 92; for a sub-account of 94, its
/// own items. An account not listed (a sub-account the user added) lifts the condition.
const ITEMS_OF_ACCOUNT: &[(&str, &[&str])] = &[
    ("23", &["23", "92"]),
    ("91", &["91", "92"]),
    ("92", &["92"]),
    ("93", &["93", "92"]),
    ("940", &["940"]),
    ("941", &["941"]),
    ("942", &["942"]),
    ("943", &["943"]),
    ("944", &["944"]),
    ("945", &["945"]),
    ("946", &["946"]),
    ("947", &["947"]),
    ("948", &["948"]),
    ("949", &["949"]),
];
