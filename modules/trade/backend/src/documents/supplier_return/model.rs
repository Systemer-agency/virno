//! «Повернення товарів постачальнику» as a structure: the header [`SupplierReturnHeader`] (the
//! receipt it is based on), the rows of goods ([`SupplierReturnGoodsRow`]) and the totals of a
//! trade document ([`TradeTotals`]).

use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::links::Returns;
use engine::meta::Condition;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, Link, Ref};

use crate::documents::fields;
use crate::documents::model::{LineFields, PricesFields, TradeTotals};
use crate::documents::purchase_receipt::{PurchaseReceipt, PurchaseReceiptHeader};

engine::document_kind!(
    /// «Повернення товарів постачальнику».
    pub SupplierReturn = "trade.supplier_return"
);
engine::typed_document!(SupplierReturn => header = SupplierReturnHeader, tables = SupplierReturnTables, totals = TradeTotals);

/// The hint of «Оплату повернутого товару зараховано в аванс» of a return to the supplier.
const CREDIT_HINT: &str = "Кошти, сплачені постачальнику за повернений товар, не повертаються, а зараховуються в оплату наступних поставок за договором: постачальник складає РК до ПН поставки датою повернення і ПН на аванс тією ж датою (п. 187.1 «а», 192.1 ПКУ), обидва документи реєструються як вхідні. Без позначки переплата — борг постачальника: ПН на наступну поставку — на всю суму";

/// The header of «Повернення товарів постачальнику».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SupplierReturnHeader {
    /// The supplier of the receipt: the deal party.
    #[field(
        label = "Постачальник",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        fill_from(Self::F.receipt, PurchaseReceiptHeader::F.counterparty),
        party(role = SUPPLIER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Supplier),
        meta = engine::settlements::main_contract::unsettled_field,
        fill_from(Self::F.receipt, PurchaseReceiptHeader::F.contract)
    )]
    pub contract: Ref<Contract>,
    #[field(
        label = "Склад",
        derived(crate::documents::common::returns::WAREHOUSE_RULE, &["receipt"])
    )]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Надходження",
        meta = |f| fields::return_base(f, "надходження"),
        hint = "Документ надходження, за яким повертаються товари"
    )]
    pub receipt: Option<Link<Returns, PurchaseReceipt>>,
    #[field(flatten)]
    pub prices: PricesFields,
    #[field(label = "Причина повернення")]
    pub reason: Option<String>,
    /// «Оплату повернутого товару зараховано в аванс», shown to a VAT payer only.
    #[field(
        label = "Оплату повернутого товару зараховано в аванс",
        hint = CREDIT_HINT,
        visible_when(Condition::field_in(PricesFields::F.org_vat_payer, &["", "true"]))
    )]
    pub credit_as_advance: bool,
}

/// A row of goods of a return to the supplier: an item of the receipt and its amounts.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SupplierReturnGoodsRow {
    #[field(label = "Номенклатура", meta = |f| fields::returned_item(f, SupplierReturnHeader::F.receipt.name()))]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
}

/// The tables of «Повернення товарів постачальнику».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SupplierReturnTables {
    #[table(label = "Товари")]
    pub goods: Vec<SupplierReturnGoodsRow>,
}
