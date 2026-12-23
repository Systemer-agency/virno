//! «Повернення товарів від покупця» as a structure: the header [`CustomerReturnHeader`] (the sale
//! it is based on), the rows of goods with their cost ([`CustomerReturnGoodsRow`]) and the totals
//! of a trade document ([`TradeTotals`]).

use engine::kinds::{Contract, Counterparty, Item, Warehouse};
use engine::links::Returns;
use engine::meta::Condition;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{DocFields, DocTables, Link, Ref};

use crate::documents::fields;
use crate::documents::model::{LineFields, PricesFields, TradeTotals};
use crate::documents::sales_invoice::{SalesInvoice, SalesInvoiceHeader};

engine::document_kind!(
    /// «Повернення товарів від покупця».
    pub CustomerReturn = "trade.customer_return"
);
engine::typed_document!(CustomerReturn => header = CustomerReturnHeader, tables = CustomerReturnTables, totals = TradeTotals);

/// The hint of «Оплату повернутого товару зараховано в аванс» of a return from the buyer.
const CREDIT_HINT: &str = "Кошти, сплачені покупцем за повернений товар, не повертаються, а зараховуються в оплату наступних поставок за договором: крім РК до ПН поставки датою повернення програма складе ПН на аванс тією ж датою (п. 187.1 «а», 192.1 ПКУ). Без позначки переплата — борг перед покупцем: його повертають коштами або заліковують наступною поставкою, ПН на яку — на всю суму";

/// The header of «Повернення товарів від покупця».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomerReturnHeader {
    /// The buyer of the sale: the deal party.
    #[field(
        label = "Покупець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        fill_from(Self::F.sale, SalesInvoiceHeader::F.counterparty),
        party(role = BUYER, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Customer),
        meta = engine::settlements::main_contract::unsettled_field,
        fill_from(Self::F.sale, SalesInvoiceHeader::F.contract)
    )]
    pub contract: Ref<Contract>,
    #[field(
        label = "Склад",
        derived(crate::documents::common::returns::WAREHOUSE_RULE, &["sale"])
    )]
    pub warehouse: Ref<Warehouse>,
    #[field(
        label = "Реалізація",
        meta = |f| fields::return_base(f, "реалізації"),
        hint = "Документ реалізації, за яким повертаються товари"
    )]
    pub sale: Option<Link<Returns, SalesInvoice>>,
    #[field(flatten)]
    pub prices: PricesFields,
    #[field(label = "Причина повернення")]
    pub reason: Option<String>,
    /// «Оплату повернутого товару зараховано в аванс»: the money paid for the returned goods is
    /// credited as payment for future supplies, that is, an advance and the first event of п. 187.1
    /// «а» ПКУ ([`engine::vat::cover`]). Shown only to a VAT payer.
    #[field(
        label = "Оплату повернутого товару зараховано в аванс",
        hint = CREDIT_HINT,
        visible_when(Condition::field_in(PricesFields::F.org_vat_payer, &["", "true"]))
    )]
    pub credit_as_advance: bool,
}

/// A goods row of a return from a buyer: an item of the sale, its amounts and the cost at which it
/// comes back (in the hryvnias of the stock).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomerReturnGoodsRow {
    #[field(label = "Номенклатура", meta = |f| fields::returned_item(f, CustomerReturnHeader::F.sale.name()))]
    pub item: Ref<Item>,
    #[field(flatten)]
    pub line: LineFields,
    #[field(
        label = "Собівартість",
        hint = "Вводять лише іншу собівартість. Порожнє — товар повертається на склад за собівартістю реалізації (колонка «Собівартість за реалізацією»), а без неї — за середньою собівартістю на складі"
    )]
    pub cost: Option<Amount>,
    #[field(
        label = "Собівартість за реалізацією",
        read_only,
        computed,
        hint = "Частка собівартості, з якою реалізація списала цей товар: за нею товар повертається на склад (Дт 281 Кт 902), коли колонку «Собівартість» не заповнено. У проведеному документі — сума проводки, і виправлення реалізації заднім числом змінює її разом з проводкою; у чернетці — орієнтовно, на час збереження"
    )]
    pub sale_cost: Option<Amount>,
}

/// The tables of «Повернення товарів від покупця».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct CustomerReturnTables {
    #[table(label = "Товари")]
    pub goods: Vec<CustomerReturnGoodsRow>,
}
