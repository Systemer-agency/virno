//! The seeder `finance.items`: the expense items of the interest and of loan fees, the income item
//! of the interest received ([`crate::model::items`]).

use engine::acc;
use engine::core_catalogs::{ExpenseItemData, ExpenseKind, IncomeItem, IncomeItemData};
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};

use crate::model::items::{
    INTEREST_INCOME_ITEM, INTEREST_ITEM, LEASE_INTEREST_ITEM, LOAN_FEES_ITEM,
};

/// An item the module posts with: an expense item or an income item, its code, name and account.
enum Item {
    Expense(&'static str, &'static str, acc::AnyAccount),
    Income(&'static str, &'static str, acc::AnyAccount),
}

const ITEMS: &[Item] = &[
    Item::Expense(
        INTEREST_ITEM,
        "Відсотки за кредитами і позиками",
        acc::INTEREST_EXPENSE.any(),
    ),
    // Інструкція № 291, рахунок 95: the interest of a finance lease goes to 952.
    Item::Expense(
        LEASE_INTEREST_ITEM,
        "Відсотки за фінансовою орендою",
        acc::OTHER_FINANCIAL_EXPENSES.any(),
    ),
    Item::Expense(
        LOAN_FEES_ITEM,
        "Комісії за кредитами",
        acc::OTHER_FINANCIAL_EXPENSES.any(),
    ),
    Item::Income(
        INTEREST_INCOME_ITEM,
        "Відсотки одержані",
        acc::INTEREST_RECEIVED.any(),
    ),
];

/// Seeder `finance.items`: creates the items unless another module did.
pub fn seed(ctx: &mut WriteCtx<'_>) -> Result<()> {
    for item in ITEMS {
        let mut data = Row::new();
        let (ty, code, name) = match item {
            Item::Expense(code, name, account) => {
                ExpenseItemData {
                    account: Some(account.account()),
                    kind: Some(ExpenseKind::Other),
                    cost_element: None,
                }
                .write(&mut data);
                (ExpenseItem::CODE, code, name)
            }
            Item::Income(code, name, account) => {
                IncomeItemData {
                    account: Some(account.account()),
                }
                .write(&mut data);
                (IncomeItem::CODE, code, name)
            }
        };
        engine::seeding::ensure_catalog_item(ctx, ty, code, name, Value::Object(data))?;
    }
    Ok(())
}

/// The predefined items that [`seed`] creates (`ModuleBuilder::predefined`). The loan and interest
/// items are looked up by their codes, so the codes must not change.
pub fn predefined() -> Vec<(&'static str, &'static str)> {
    ITEMS
        .iter()
        .map(|item| match item {
            Item::Expense(code, ..) => (ExpenseItem::CODE, *code),
            Item::Income(code, ..) => (IncomeItem::CODE, *code),
        })
        .collect()
}

/// The descriptions of the ПДФО rates on dividends (`app.norm_defs`: a share, `0.05` is 5 %; a
/// parameter that no module declares is not written).
pub const DIVIDEND_RATE_DEFS: &[engine::norms::NormDef] = &[
    engine::norms::keys::def(
        crate::rules::dividends_taxed::PDFO_RATE_NORM,
        "Ставка ПДФО з дивідендів, нарахованих платником податку на прибуток (пп. 167.5.2 ПКУ)",
        engine::norms::NUMBER,
        None,
    ),
    engine::norms::keys::def(
        crate::rules::dividends_taxed::PDFO_RATE_NON_PAYER_NORM,
        "Ставка ПДФО з дивідендів, нарахованих неплатником податку на прибуток (пп. 167.5.4 ПКУ)",
        engine::norms::NUMBER,
        None,
    ),
];
