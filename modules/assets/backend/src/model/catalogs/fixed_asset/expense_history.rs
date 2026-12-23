//! The history of the depreciation cost address that the card keeps (`expenseHistory`). A change of
//! «Рахунок витрат на амортизацію» (the account, the item of expenses, the division, the product,
//! the organization's types) of an asset with depreciation accrued applies from the first month not
//! depreciated yet: the months already depreciated keep the address they were depreciated by, even
//! when such a month is reclosed. The card of a fixed asset is not a primary document of a closed
//! month, and editing it is no correction of an error of that month (Закон № 996-XIV ст. 9 ч. 1;
//! Положення № 88 п. 4.1, 4.11). To correct the address of a closed month, the accountant reopens
//! the month and saves the card; the change then applies from the first reopened month.

use engine::analytics::CostAddress;
use engine::prelude::*;
use engine::typed::{DataTables, FieldSet, TypedRow};

use super::{AssetCard, EXPENSE_HISTORY_TABLE, ExpenseRow};
use crate::queries::plan_bases::last_accrual;

/// One entry of the history: the address in effect from `from` (from the start if `None`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressRevision {
    pub from: Option<Period>,
    pub expense: CostAddress,
}

impl AddressRevision {
    /// The row of `expenseHistory` (the original address keeps `validFrom: null`).
    fn to_row(&self) -> Row {
        let mut r = Row::new();
        if self.from.is_none() {
            r.insert(ExpenseRow::F.valid_from.name().into(), Value::Null);
        }
        ExpenseRow {
            valid_from: self.from.map(Period::first_day),
            expense: Some(self.expense.clone()),
        }
        .write(&mut r);
        r
    }

    /// Parses a row of `expenseHistory`; `None` for a row without an address.
    fn from_row(row: &Row) -> Result<Option<AddressRevision>> {
        let f = ExpenseRow::F;
        let from = row.read(f.valid_from)?.map(Period::of);
        Ok(row
            .read(f.expense)?
            .map(|expense| AddressRevision { from, expense }))
    }
}

/// Parses the address history in card data. The server writes it, so an unreadable row means a
/// damaged card: an error, never depreciation on another account.
pub fn parse_history(data: &Row) -> Result<Vec<AddressRevision>> {
    data.table_rows(EXPENSE_HISTORY_TABLE)
        .into_iter()
        .filter_map(|row| AddressRevision::from_row(row).transpose())
        .collect()
}

/// Keeps the history of the address when a card is saved (called by the `fill` of the extension
/// `crate::extensions::fixed_asset::DepreciationOfAsset`). The history always comes from the stored
/// card (the client cannot rewrite it). A new address of an asset with depreciation accrued is
/// recorded from the month after the last month depreciated, replacing the changes recorded from
/// that month on (they applied to months reopened since). An asset never depreciated keeps no
/// history: its address applies from the start.
pub fn track(ctx: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
    let stored = ctx
        .catalog_item_opt(&item.id)?
        .filter(|s| s.catalog_type == item.catalog_type);
    item.data
        .keep_table_of(stored.as_ref().map(|s| &s.data), EXPENSE_HISTORY_TABLE);
    let Some(stored) = stored else {
        return Ok(());
    };
    let (Some(org), Ok(old), Ok(new)) =
        (item.org, AssetCard::parse(&stored), AssetCard::parse(item))
    else {
        return Ok(());
    };
    if old.expense == new.expense {
        return Ok(());
    }
    let Some(last) = last_accrual(ctx, &org, &old)? else {
        // Nothing is depreciated (any more), so the address applies from the start.
        item.data.unset_table(EXPENSE_HISTORY_TABLE);
        return Ok(());
    };
    let from = Period::of(last).next();
    let mut rows = old.expense_history.clone();
    if rows.is_empty() {
        rows.push(AddressRevision {
            from: None,
            expense: old.expense.clone(),
        });
    }
    rows.retain(|r| r.from.is_none_or(|f| f < from));
    if rows.last().map(|r| &r.expense) != Some(&new.expense) {
        rows.push(AddressRevision {
            from: Some(from),
            expense: new.expense.clone(),
        });
    }
    if rows.len() == 1 {
        item.data.unset_table(EXPENSE_HISTORY_TABLE);
    } else {
        let table = rows.iter().map(AddressRevision::to_row).collect();
        item.data.set_table_rows(EXPENSE_HISTORY_TABLE, table);
    }
    Ok(())
}

/// The warning for a card whose last change of the address does not apply to a depreciated month:
/// the closed months keep the address they were depreciated by.
pub fn change_note(ctx: &dyn engine::BoundedReads, item: &CatalogItem) -> Result<Option<String>> {
    let Ok(card) = AssetCard::parse(item) else {
        return Ok(None);
    };
    let (Some(org), Some(from)) = (item.org, card.expense_history.last().and_then(|r| r.from))
    else {
        return Ok(None);
    };
    if last_accrual(ctx, &org, &card)?.is_some_and(|last| Period::of(last) >= from) {
        return Ok(None);
    }
    Ok(Some(format!(
        "Нова адреса витрат діє з місяця «{}»: амортизацію попередніх місяців уже нараховано за попередньою адресою, і перезакриття їх не змінює. Щоб виправити адресу закритого місяця, відкрийте його і запишіть картку знову",
        from.label_ua()
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The server writes the history, so an unreadable row means a damaged card, never depreciation
    /// on the account of another address.
    #[test]
    fn a_row_of_the_history_that_does_not_read_is_an_error() {
        let data = |rows: Value| -> Row {
            serde_json::from_value(json!({EXPENSE_HISTORY_TABLE.name(): rows})).unwrap()
        };
        assert_eq!(parse_history(&data(json!([]))).unwrap(), Vec::new());
        let damaged = data(json!([{"validFrom": "колись", "expense": null}]));
        assert!(parse_history(&damaged).is_err());
    }
}
