//! Field metadata of the fuel module: «Адреса витрат» of the waybill — the expense account of the
//! fuel and its analytics (П(С)БО 16, пп. 11–20); the vehicle card declares its own address in the
//! core (`engine::core_catalogs::VehicleData::expense`), and the fuel extension fills its expense
//! item.

use engine::core_catalogs::{Division, ItemData, ItemKind};
use engine::kinds::{ExpenseItem, Item};
use engine::prelude::*;

use crate::model::accounts::EXPENSE_ACCOUNTS;

pub(crate) fn not_group(text: &str) -> ChoiceParam {
    ChoiceParam::value("$isGroup", json!(false)).message(text)
}

/// «Адреса витрат» of the fuel of a waybill: the account (a leaf among 23, 91, 92, 93), the item of
/// expenses (required), the division (23 and 91), the product (23: not a group, not a service);
/// which parts are shown and required follows the analytics of the account in the chart.
pub fn expense_address(f: FieldMeta) -> FieldMeta {
    f.address_account(|a| {
        a.hint("За призначенням ТЗ (НП(С)БО 16): 23 — виробництво, 91 — загальновиробничі, 92 — адміністративні, 93 — збут")
            .choice(ChoiceParam::value(engine::meta::LEAF_PARAM, json!(true)))
            .choice(
                ChoiceParam::values("$account", EXPENSE_ACCOUNTS)
                    .message("Рахунок витрат «{value}» не підходить: оберіть 23, 91, 92 або 93"),
            )
    })
    .address_part::<ExpenseItem>("Стаття витрат", |p| {
        p.required()
            .choice(not_group("«{value}» — група статей витрат, оберіть статтю"))
    })
    .address_part::<Division>("Підрозділ", |p| p.hint("Лише для рахунків 23 і 91"))
    .address_part::<Item>("Продукція", |p| {
        p.hint("Лише для рахунку 23: продукція, на собівартість якої віднесено пальне")
            .choice(not_group("«{value}» — група номенклатури; оберіть продукцію"))
            .choice(
                ChoiceParam::values(ItemData::F.kind.name(), &[ItemKind::Service.code()])
                    .negate()
                    .message("«{value}» — послуга; оберіть продукцію"),
            )
    })
}
