//! Seeders of the module (run once per database; an existing element is kept): the catalog of the
//! correction coefficient kinds of the МР, the expense items of the fuel within and above the norm
//! with their element of operating costs, and the dated limits of the norm of transport work (МР
//! п. 1.3, from 17.11.2023).

use engine::acc::{self, ChartAccount};
use engine::app::Seed;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, Predefined};
use engine::kinds::{Division, ExpenseItem};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};

use crate::model::catalogs::fuel_coefficient_kind;
use crate::model::norms::HwLimit;
use crate::model::{FUEL_EXPENSE, OVER_NORM_EXPENSE};

/// A class 8 account an expense item names as its element of operating costs (`costElement`: 80–84,
/// the accounts of the chart with the subconto «стаття витрат», «підрозділ»). A seeded item of the
/// module always names it: if it were left blank, an expense posted with the item that bypasses the
/// stocks (Кт 372, 631) would go to 84 «Інші операційні витрати» (`engine::costs::cost_element`).
type ElementAccount = ChartAccount<(Option<ExpenseItem>, Option<Division>)>;

/// A seeded expense item of the module: its code, name, expense account, kind and element.
struct SeededItem {
    item: Predefined<ExpenseItem>,
    name: &'static str,
    account: acc::AnyAccount,
    kind: ExpenseKind,
    element: ElementAccount,
}

/// The expense items of the module.
///
/// * «Паливно-мастильні матеріали» — 803 «Витрати палива й енергії»: the fuel is a material cost
///   (НП(С)БО 16 «Витрати», п. 22: «вартість витрачених … палива й енергії»; Інструкція № 291,
///   субрахунок 803) — also when it is bought and expensed at once (an advance report on 92).
/// * «Перевитрата палива понад норми» — 84: the fuel above the norm is written off from 203 and so
///   goes to 803 by the resource anyway; the item keeps on 84 what is not fuel — the tax liability
///   of the conditional supply Дт 949 Кт 641 (п. 198.5 ПКУ) is one of the other operating expenses.
fn seeded() -> [SeededItem; 2] {
    [
        SeededItem {
            item: FUEL_EXPENSE,
            name: "Паливно-мастильні матеріали",
            account: acc::ADMINISTRATIVE_EXPENSES.any(),
            kind: ExpenseKind::Admin,
            element: acc::FUEL_AND_ENERGY_COSTS,
        },
        SeededItem {
            item: OVER_NORM_EXPENSE,
            name: "Перевитрата палива понад норми",
            account: acc::OTHER_OPERATING_EXPENSE_ITEMS.any(),
            kind: ExpenseKind::Other,
            element: acc::OTHER_OPERATING_COSTS,
        },
    ]
}

/// The data of a seeded expense item: the element is required.
fn expense_item(account: acc::AnyAccount, kind: ExpenseKind, element: ElementAccount) -> Value {
    let mut row = Row::new();
    ExpenseItemData {
        account: Some(account.account()),
        kind: Some(kind),
        cost_element: Some(element.account()),
    }
    .write(&mut row);
    Value::Object(row)
}

/// Registers the seeders in their order.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The kinds of the coefficients are found by their codes (the norms of the МР), so they are
    // predefined.
    m.predefined(
        fuel_coefficient_kind::CATALOG,
        crate::domain::coefficients::CoefficientCode::ALL
            .iter()
            .map(|c| engine::typed::FieldEnum::code(*c)),
    );
    m.seed(Seed::run(
        "fuel.coefficient_kinds_v1",
        fuel_coefficient_kind::seed,
    ));
    m.predefined(
        ExpenseItem::CODE,
        seeded().into_iter().map(|s| s.item.code()),
    );
    m.seed(Seed::run("fuel.expense_items_v1", |ctx| {
        for s in seeded() {
            engine::seeding::ensure_catalog_item(
                ctx,
                ExpenseItem::CODE,
                s.item.code(),
                s.name,
                expense_item(s.account, s.kind, s.element),
            )?;
        }
        Ok(())
    }));
    // The limits are norms of the module: declared, with their built-in versions (D11).
    m.norms(&HwLimit::DEFS);
    m.norms(&crate::model::norms::BOUND_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/fuel.yaml"));
}

#[cfg(test)]
mod tests {
    use engine::Chart;
    use engine::accounts::chart_291;

    use super::*;

    #[test]
    fn every_seeded_item_names_a_leaf_of_class_8() {
        let chart = Chart::from_accounts(chart_291());
        for s in seeded() {
            let e = s.element.code();
            assert!(
                ["80", "81", "82", "83", "84"]
                    .iter()
                    .any(|g| chart.is_under(e, g)),
                "{}: {e} is not an element of class 8",
                s.name
            );
            assert!(chart.is_leaf(e), "{}: {e} is not a leaf", s.name);
        }
        // The fuel is a material cost (НП(С)БО 16 п. 22), whatever account its expense entry
        // credits.
        let fuel = engine::costs::class8_account(&chart, "92", "372", Some("803"));
        assert_eq!(fuel.code(), "803");
        // The tax liability of the conditional supply on the item above the norm is no material.
        let vat = engine::costs::class8_account(&chart, "949", "641", Some("84"));
        assert_eq!(vat.code(), "84");
        // The fuel above the norm itself goes to 803 by the resource.
        assert_eq!(
            engine::costs::class8_account(&chart, "949", "203", Some("84")).code(),
            "803"
        );
    }
}
