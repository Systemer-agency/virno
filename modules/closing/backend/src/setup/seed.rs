//! The seeders of the module: the catalog items the closing steps rely on (the exchange
//! differences, the profit tax, the reserve for doubtful debts); the norms of the legislation are
//! [`crate::model::norms`].

use engine::acc;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, IncomeItem, IncomeItemData, TaxData};
use engine::fx::revaluation::{GAIN_NON_OPERATING_ITEM, LOSS_NON_OPERATING_ITEM};
use engine::kinds::{ExpenseItem, Tax};
use engine::prelude::*;
use engine::typed::{Account, Body, FieldSet, Kind};

use crate::closing::{DOUBTFUL_EXPENSE_ITEM, DOUBTFUL_INCOME_ITEM};

/// Builds the JSON of a card's data: the structure written over an empty row.
fn card<D: FieldSet>(d: D) -> Value {
    Body::of(&d).into()
}

/// An expense item of other operating expenses on `account`.
fn expense(account: Account) -> Value {
    card(ExpenseItemData {
        account: Some(account),
        kind: Some(ExpenseKind::Other),
        cost_element: None,
    })
}

/// An income item on `account`.
fn income(account: Account) -> Value {
    card(IncomeItemData {
        account: Some(account),
    })
}

/// Catalog items the closing steps rely on; an item seeded before (some by the engine) is kept.
pub(crate) fn seed_catalog_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for (catalog_type, code, name, data) in required() {
        engine::seeding::ensure_catalog_item(ctx, catalog_type, code, name, data)?;
    }
    Ok(())
}

/// The predefined items of the module ([`seed_catalog_items`]): `(catalog, code)`.
pub(crate) fn predefined() -> impl Iterator<Item = (&'static str, &'static str)> {
    required()
        .into_iter()
        .map(|(catalog, code, _, _)| (catalog, code))
}

/// `(catalog, code, name, data)` of the items the closing steps rely on.
fn required() -> [(&'static str, &'static str, &'static str, Value); 7] {
    [
        (
            IncomeItem::CODE,
            IncomeItem::FX_GAIN.code(),
            "Дохід від курсових різниць",
            income(acc::OPERATING_EXCHANGE_GAINS.account()),
        ),
        (
            ExpenseItem::CODE,
            ExpenseItem::FX_LOSS.code(),
            "Втрати від курсових різниць",
            expense(acc::OPERATING_EXCHANGE_LOSSES.account()),
        ),
        (
            IncomeItem::CODE,
            GAIN_NON_OPERATING_ITEM,
            "Дохід від неопераційної курсової різниці",
            income(acc::NON_OPERATING_EXCHANGE_GAINS.account()),
        ),
        (
            ExpenseItem::CODE,
            LOSS_NON_OPERATING_ITEM,
            "Втрати від неопераційних курсових різниць",
            expense(acc::NON_OPERATING_EXCHANGE_LOSSES.account()),
        ),
        (
            Tax::CODE,
            Tax::PROFIT_TAX.code(),
            "Податок на прибуток",
            card(TaxData {
                account: acc::TAXES.account(),
                budget_code: Some("11021000".to_string()),
                payee_name: None,
                payee_code: None,
                payee_iban: None,
            }),
        ),
        (
            ExpenseItem::CODE,
            DOUBTFUL_EXPENSE_ITEM,
            "Резерв сумнівних боргів",
            expense(acc::BAD_DEBTS.account()),
        ),
        (
            IncomeItem::CODE,
            DOUBTFUL_INCOME_ITEM,
            "Зменшення резерву сумнівних боргів",
            income(acc::OTHER_OPERATING_INCOME_ITEMS.account()),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::TestApp;

    #[test]
    fn seeder_is_idempotent_and_items_exist() {
        let mut t = TestApp::builder()
            .module(crate::ports::income_statement::stub::Statements)
            .module(crate::ClosingModule)
            .build();
        let before = t.ok("catalog.list", json!({"type": "tax"}))["total"].clone();
        t.write(seed_catalog_items);
        let after = t.ok("catalog.list", json!({"type": "tax"}))["total"].clone();
        assert_eq!(before, after);
        for (ty, code) in [
            ("income_item", "fx_gain"),
            ("expense_item", "fx_loss"),
            ("income_item", GAIN_NON_OPERATING_ITEM),
            ("expense_item", LOSS_NON_OPERATING_ITEM),
            ("tax", "profit_tax"),
        ] {
            t.by_code(ty, code);
        }
    }
}
