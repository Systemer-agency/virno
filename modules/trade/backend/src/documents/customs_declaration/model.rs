//! The data structure of «Митна декларація (імпорт)»: the header [`CustomsDeclarationHeader`] (the
//! number, the customs and its contract, the settlement account, the rate), the goods, each with
//! its receipt, customs value, duty, excise and VAT ([`CustomsGoodsRow`]), and the customs payments
//! ([`CustomsTotals`], hryvnias).

use engine::kinds::{Contract, Counterparty, Currency as CurrencyItem, Item, Warehouse};
use engine::links::Executes;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{Account, DocFields, DocTables, DocTotals, Link, Ref};
use engine::vat::VatRate;
use kernel::{CurAmount, Percent};

use super::DEFAULT_CUSTOMS_ACCOUNT;
use crate::documents::fields;
use crate::documents::purchase_receipt::PurchaseReceipt;

engine::document_kind!(
    /// «Митна декларація (імпорт)».
    pub CustomsDeclaration = "trade.customs_declaration"
);
engine::typed_document!(CustomsDeclaration => header = CustomsDeclarationHeader, tables = CustomsDeclarationTables, totals = CustomsTotals);

/// Taken from the receipt (read-only).
const FROM_RECEIPT: &str = "Береться з надходження товарів рядків";

/// The header of «Митна декларація (імпорт)».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomsDeclarationHeader {
    #[field(
        label = "Номер митної декларації",
        hint = "18 знаків з графи A декларації, наприклад 26UA1001500004151A (наказ Мінфіну № 651, розд. II гл. 4)"
    )]
    pub declaration_number: String,
    /// The customs: the party with which customs payments are settled (Митний кодекс ст. 544), that
    /// is, the deal party of the declaration (`counterparty`).
    #[field(
        key,
        label = "Митниця",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.contract.name()),
        party(role = CUSTOMS, settles)
    )]
    pub counterparty: Ref<Counterparty>,
    #[field(
        label = "Договір з митницею",
        ctor = fields::deal_contract(Self::F.counterparty.name(), Side::Supplier),
        meta = engine::settlements::main_contract::deal_field
    )]
    pub contract: Ref<Contract>,
    #[field(
        label = "Рахунок розрахунків з митницею",
        default_value(json!(DEFAULT_CUSTOMS_ACCOUNT)),
        meta = super::meta::customs_account,
        hint = "377 «Розрахунки з іншими дебіторами»: передоплата митних платежів (Інструкція № 291, субрах. 377)"
    )]
    pub customs_account: Option<Account>,
    #[field(label = "Склад", read_only, computed, hint = FROM_RECEIPT)]
    pub warehouse: Option<Ref<Warehouse>>,
    /// The currency of the receipt's contract, which is the currency of the invoice values.
    #[field(
        label = "Валюта договору",
        read_only,
        computed,
        hint = "Береться з договору надходження товарів"
    )]
    pub currency: Option<Ref<CurrencyItem>>,
    #[field(
        label = "Курс НБУ на дату декларації",
        read_only,
        hint = "Курс НБУ валюти договору на дату митної декларації: за ним перераховується митна вартість"
    )]
    pub rate: Option<Rate>,
}

/// A goods row of a declaration: the invoice value in the currency of the receipt's contract and
/// the customs payments in hryvnias (ПКУ п. 39¹.1, 190.1).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomsGoodsRow {
    /// The receipt of the goods of the row: the duty and the excise of the row
    /// join the cost of its batch. One declaration clears the goods of several receipts of one
    /// foreign contract (Положення № 450 п. 17, [`super::invariants`]).
    #[field(
        label = "Надходження товарів",
        meta = super::meta::posted_import_receipt,
        hint = "Надходження імпортних товарів рядка: до собівартості його партії належать мито й акциз. Одна декларація — надходження одного зовнішньоекономічного договору. Якщо не змінено вручну — надходження першого рядка",
        derived(super::ROW_RECEIPT, &["item"])
    )]
    pub receipt: Link<Executes, PurchaseReceipt>,
    #[field(label = "Номенклатура", meta = super::meta::goods_of_receipt)]
    pub item: Ref<Item>,
    /// The quantity this declaration clears: all that the receipt still has undeclared, or a part
    /// of it (a partial clearance). Together the declarations of a receipt declare at most what it
    /// brought ([`super::covers`]).
    #[field(
        label = "Кількість",
        hint = "Кількість товару, яку оформлює ця декларація. Якщо не змінено вручну — ще не оформлений залишок надходження; для часткового розмитнення вкажіть свою частину",
        derived(super::ROW_QTY, &["item", "receipt"])
    )]
    pub qty: Option<Qty>,
    #[field(
        label = "Фактурна вартість у валюті договору",
        currency_of = CustomsDeclarationHeader::F.currency
    )]
    pub invoice_value: CurAmount,
    #[field(
        label = "Витрати, що включаються до митної вартості, грн",
        default,
        hint = "Транспортування, страхування до місця ввезення"
    )]
    pub additions: Amount,
    #[field(label = "Митна вартість, грн", default, read_only)]
    pub customs_value: Amount,
    /// The ad valorem rate of the duty, in percent (Митний кодекс ст. 279).
    #[field(
        label = "Ставка мита, %",
        ctor = decimal,
        hint = "Порожнє — суму мита введіть вручну (специфічна ставка)"
    )]
    pub duty_rate: Option<Percent>,
    #[field(
        label = "Ввізне мито",
        default,
        hint = "Розраховується за ставкою мита; без ставки — введіть суму"
    )]
    pub duty: Amount,
    #[field(label = "Акцизний податок", default)]
    pub excise: Amount,
    /// The rates of a supply of a VAT payer (`engine::vat::VAT_RATES`).
    #[field(
        label = "Ставка ПДВ",
        meta = fields::supply_rates,
        hint = "Якщо не змінено вручну — ставка з картки номенклатури",
        derived(super::ROW_RATE, &["item"])
    )]
    pub vat_rate: Option<VatRate>,
    #[field(label = "База оподаткування ПДВ", default, read_only)]
    pub vat_base: Amount,
    #[field(label = "ПДВ", default, read_only)]
    pub vat: Amount,
}

/// The tables of «Митна декларація (імпорт)».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct CustomsDeclarationTables {
    #[table(label = "Товари")]
    pub goods: Vec<CustomsGoodsRow>,
}

/// The totals under the form (`fill`): the customs payments in hryvnias.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct CustomsTotals {
    #[field(label = "Митна вартість", default)]
    pub customs_value: Amount,
    #[field(label = "Мито", default)]
    pub duty: Amount,
    #[field(label = "Акциз", default)]
    pub excise: Amount,
    #[field(label = "База ПДВ", default)]
    pub vat_base: Amount,
    #[field(label = "ПДВ", default)]
    pub vat: Amount,
    #[field(label = "Митні платежі", default)]
    pub total: Amount,
}

/// The parameter of the command «Заповнити за надходженням» (`trade.customsDeclaration.fill`,
/// Alt+F): the receipt whose goods fill the rows. The receipt is a field of the rows, not
/// of the header, so the command asks for it in its dialog; the form proposes the receipt the
/// rows already name, else the receipt the declaration is entered «на підставі»
/// (`command_params`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CustomsFillParams {
    #[field(
        label = "Надходження товарів",
        meta = |f: FieldMeta| super::meta::posted_import_receipt(f).required(),
        hint = "Проведене надходження імпортних товарів: його товари, ще не оформлені іншими деклараціями, додаються до рядків інших надходжень того самого договору; решта рядків замінюється"
    )]
    pub receipt: Link<Executes, PurchaseReceipt>,
}
