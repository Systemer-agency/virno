//! Field metadata shared by several trade documents: the functions with which the structures of
//! [`super::model`] refine their fields (`meta = …`, `ctor = …`), for the item of a goods or
//! service row, the contract bound to the counterparty, the base document of a return and its
//! items, and the warehouse and bank account of a sale.

use engine::core_catalogs::{
    CUSTOMER_SIDE, PURCHASE_CONTRACTS, SALE_CONTRACTS, STOCK_ITEM_KINDS, SUPPLIER_SIDE, VAT_RATES,
    contract_ref,
};
use engine::prelude::*;

use super::common::Side;

/// The choices of a row's item: only services (`services`) or every stock kind.
fn item_choice(item: FieldMeta, services: bool) -> FieldMeta {
    if services {
        item.choice(
            ChoiceParam::values("kind", &["SERVICE"])
                .message("«{value}» — товар; перенесіть його на вкладку «Товари»"),
        )
    } else {
        item.choice(
            ChoiceParam::values("kind", STOCK_ITEM_KINDS)
                .message("«{value}» — послуга; перенесіть її на вкладку «Послуги»"),
        )
    }
}

/// The item of a row of goods ([`crate::documents::model::GoodsRow`]): every stock kind.
pub(crate) fn goods_item(item: FieldMeta) -> FieldMeta {
    item_choice(item, false)
}

/// The item of a row of services ([`crate::documents::model::ServiceRow`]): services only.
pub(crate) fn service_item(item: FieldMeta) -> FieldMeta {
    item_choice(item, true)
}

/// The options for the rate of a supply by a VAT payer, for the customs declaration and the
/// additional costs ([`VAT_RATES`], without «Без ПДВ — продавець не є платником ПДВ»).
pub(crate) fn supply_rates(mut f: FieldMeta) -> FieldMeta {
    f.enum_values = FieldMeta::enumeration(&f.name, &f.label, VAT_RATES).enum_values;
    f
}

/// Contract kinds of a trade side.
pub(crate) fn side_kinds(side: Side) -> &'static [&'static str] {
    match side {
        Side::Customer => SALE_CONTRACTS,
        Side::Supplier => PURCHASE_CONTRACTS,
    }
}

/// Contract field `name` bound to the counterparty field `cp_field` and to the contract kinds of
/// `side`. The texts are those of `common::load_deal`, so a wrong contract is reported once, at the
/// `contract` field. A contract is an agreement of its parties (ЦКУ ст. 626), so a contract of
/// another counterparty cannot be chosen.
pub(crate) fn deal_contract(name: &str, label: &str, cp_field: &str, side: Side) -> FieldMeta {
    let mut f = contract_ref(name, label, cp_field, side_kinds(side)).required();
    // Organization first, as `common::load_deal` checks it and as the chips read
    // («Організація · Контрагент · Вид»).
    f.choice.insert(
        0,
        ChoiceParam::context("$org", ChoiceContextKey::Org).message(
            "Договір «{value}» укладено іншою організацією. Оберіть договір цієї організації.",
        ),
    );
    for p in &mut f.choice {
        if p.param == "counterparty" {
            p.message = Some(
                "Договір «{value}» укладено з іншим контрагентом. Оберіть договір контрагента «{expected}»."
                    .to_string(),
            );
        }
    }
    f
}

/// The contract of one side of an offset: [`deal_contract`] with every kind that serves the side of
/// settlements, the kinds of the modules too (`engine::settlements::load_deal` checks the same). A
/// commission agent owes the proceeds under its own kind of contract, and an offset settles them.
pub(crate) fn settled_contract(name: &str, label: &str, cp_field: &str, side: Side) -> FieldMeta {
    let mut f = deal_contract(name, label, cp_field, side);
    let kind = <engine::core_catalogs::ContractData as engine::typed::FieldSet>::F.kind;
    f.choice.retain(|c| c.param != kind.name());
    f.choice(ChoiceParam::values(
        kind.name(),
        match side {
            Side::Customer => CUSTOMER_SIDE,
            Side::Supplier => SUPPLIER_SIDE,
        },
    ))
}

/// The contract of one party in a document that replaces a party to an obligation
/// (`trade.debt_transfer`, `trade.claim_assignment`, `trade.succession`). It is a contract of the
/// counterparty `cp_field` and of the organization (the conditions of [`deal_contract`]) whose kind
/// serves the side of settlements that the field `by` names (`by_kind` maps a value of `by` to
/// contract kinds; `build` completes the side markers `CUSTOMER_SIDE` / `SUPPLIER_SIDE`). A value
/// of `by` without kinds (other settlements, 377 / 685) allows any kind. Posting checks the same
/// (`engine::settlements::load_deal`).
pub(crate) fn party_contract(
    name: &str,
    label: &str,
    cp_field: &str,
    by: &str,
    by_kind: &[(&str, &[&str])],
) -> FieldMeta {
    let mut f = deal_contract(name, label, cp_field, Side::Customer);
    let kind = <engine::core_catalogs::ContractData as engine::typed::FieldSet>::F.kind;
    // The kinds by the side of the document, not those of a sale.
    f.choice.retain(|c| c.param != kind.name());
    f.required = false;
    f.choice(ChoiceParam::map(kind.name(), by, by_kind).message(
        "Договір «{value}» має вид «{actual}», що не підходить стороні розрахунків цього документа",
    ))
}

/// «Банківський рахунок організації» of a sale document: the account the buyer pays to, printed in
/// the payment details. It is a current account of the organization in the currency of `contract`,
/// open on the date, and it is derived from the contract (the core rule,
/// `engine::cash::receiving`).
pub(crate) fn org_bank_account_field() -> FieldMeta {
    engine::cash::receiving::receiving_account_field(
        engine::cash::receiving::RECEIVING_ACCOUNT_RULE,
    )
}

/// «Банківський рахунок організації» of an adjustment of a sale: that of the sale, else the
/// default of the core rule ([`ADJUSTMENT_RECEIVING_ACCOUNT`]).
pub(crate) fn adjustment_bank_account_field() -> FieldMeta {
    engine::cash::receiving::receiving_account_field(ADJUSTMENT_RECEIVING_ACCOUNT)
        .derived(ADJUSTMENT_RECEIVING_ACCOUNT, &["sale", "contract", "date"])
}

/// The rule of the bank account of an adjustment of a sale: the account of the sale it
/// adjusts, else the default of the contract (`engine::cash::receiving::RECEIVING_ACCOUNT_RULE`).
pub(crate) const ADJUSTMENT_RECEIVING_ACCOUNT: &str = "trade.adjustmentReceivingAccount";

/// The base document of a return (`customer_return.sale`, `supplier_return.receipt`): a posted
/// document of the same counterparty, dated no later than the return, preferably under the same
/// contract. The texts are those of `common::check_base`.
pub(crate) fn return_base(f: FieldMeta, base_label: &str) -> FieldMeta {
    base_document(f, base_label, "Повернення", "повернення", "контрагентом")
}

/// Base receipt of a price adjustment (`purchase_adjustment.receipt`): the choices of
/// [`return_base`] with the texts of an adjustment.
pub(crate) fn adjustment_base(f: FieldMeta) -> FieldMeta {
    base_document(
        f,
        "надходження",
        "Коригування",
        "коригування",
        "постачальником",
    )
}

/// The choices of a base document: posted, of the same counterparty, under the same contract (a
/// soft condition) and not later than the document (`subject` / `what` are «Повернення» /
/// «повернення»).
fn base_document(
    f: FieldMeta,
    base_label: &str,
    subject: &str,
    what: &str,
    party: &str,
) -> FieldMeta {
    f.choice(
        ChoiceParam::values("$status", &["POSTED"]).message(&format!(
            "{{value}} не проведено. Проведіть документ {base_label} або очистьте поле."
        )),
    )
    .choice(
        ChoiceParam::field("counterparty", "counterparty").message(&format!(
            "{subject} має бути за тим самим {party}, що й {{value}}"
        )),
    )
    .choice(
        ChoiceParam::field("contract", "contract")
            .soft()
            .message(&format!(
                "{subject} має бути за тим самим договором, що й {{value}}"
            )),
    )
    .choice(
        ChoiceParam::context("$dateBefore", ChoiceContextKey::Date)
            .message(&base_later_message(what, base_label)),
    )
}

/// The message for a document (`what`: «повернення», «коригування») dated earlier than its base
/// document: the choice message of the base field (`{value}` is the base document, `{expected}` the
/// date of the document). The engine reports the same text on the same field (the
/// `.base_date(…).field(…)` of the type), so posting gives one message for this cause.
pub(crate) fn base_later_message(what: &str, base_label: &str) -> String {
    format!(
        "Документ «{{value}}» пізніший за дату {what} {{expected}}. Оберіть документ {base_label} \
         не пізніше {{expected}} або змініть дату {what}."
    )
}

/// The item of a return's goods row: the items of the base document `base_field` (a soft condition:
/// the module checks the quantities left to return).
pub(crate) fn returned_item(item: FieldMeta, base_field: &str) -> FieldMeta {
    goods_item(item).choice(
        ChoiceParam::field("@itemsOfDoc", base_field)
            .soft()
            .message("«{value}» немає в документі-підставі повернення"),
    )
}

/// Warehouse of a sale: wholesale by default (soft). Selling from a shop at sale prices is
/// refused by the module (`retail::refused`), a shop at cost prices may sell.
pub(crate) fn sale_warehouse(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values("kind", &["WHOLESALE"]).soft().message(
        "Склад «{value}» — роздрібний (магазин); реалізацію зазвичай оформлюють з оптового складу",
    ))
}
