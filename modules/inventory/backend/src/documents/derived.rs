//! Derived fields of the module's documents (`engine::meta::derived`): the income and expense items
//! the documents take from the predefined items of the chart, and the conditional supply mark of a
//! VAT payer. They are derived until the accountant changes them by hand. The platform derives them
//! (`doc.new`, `doc.recalculate`, `doc.save`), so the recalculation of each document type does not
//! have to fill them «when blank».

use engine::ModuleBuilder;
use engine::core_catalogs::{IncomeItem, Predefined};
use engine::meta::derived::{DeriveFn, DeriveScope};
use engine::prelude::*;
use engine::typed::Kind;

use super::stock_writeoff::{StockWriteoffTables, WriteoffReason};
use crate::model::items;

/// «Стаття доходів» of «Безоплатне отримання запасів»: «Безоплатно отримані запаси» (Кт 718).
pub const FREE_RECEIPT_INCOME_ITEM: &str = "inventory.freeReceiptIncomeItem";
/// «Стаття доходів» of «Оприбуткування лишків»: «Оприбуткування лишків» (Кт 719).
pub const SURPLUS_INCOME_ITEM: &str = "inventory.surplusIncomeItem";
/// «Стаття витрат (уцінка)» of «Уцінка запасів»: «Втрати від знецінення запасів» (946).
pub const WRITEDOWN_EXPENSE_ITEM: &str = "inventory.writedownExpenseItem";
/// «Стаття доходів (відновлення)» of «Уцінка запасів»: the restoration of the value (НП(С)БО 9
/// п. 28).
pub const WRITEDOWN_INCOME_ITEM: &str = "inventory.writedownIncomeItem";
/// «Стаття доходів (відшкодування)» of «Списання товарів» with a culpable person: the recovered
/// losses (Кт 716).
pub const RECOVERY_INCOME_ITEM: &str = "inventory.recoveryIncomeItem";
/// The conditional supply mark of «Залік пересортиці»: on for a VAT payer on the date (п. 198.5 «г»
/// ПКУ).
pub const REGRADING_CONDITIONAL_SUPPLY: &str = "inventory.regradingConditionalSupply";
/// The conditional supply mark of «Списання товарів»: once the goods are entered, it takes the mark
/// of the reason for a VAT payer on the date (п. 198.5 «г» ПКУ).
pub const WRITEOFF_CONDITIONAL_SUPPLY: &str = "inventory.writeoffConditionalSupply";

/// The rule of a field that takes a predefined item of the chart.
fn predefined<K: Kind + 'static>(item: Predefined<K>) -> DeriveFn {
    engine::meta::derived::or_undecided(move |ctx, _| {
        Ok(item.find(ctx)?.map(|r| Value::String(r.id().to_string())))
    })
}

/// Whether the organization of the form is a VAT payer on its date (`None` without them).
fn vat_payer(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<bool>> {
    match (s.org, s.date) {
        (Some(org), Some(date)) => Ok(Some(ctx.is_vat_payer(&org, date)?)),
        _ => Ok(None),
    }
}

/// The conditional supply mark of a write-off ([`WRITEOFF_CONDITIONAL_SUPPLY`]). It is off for a
/// reason that is not a conditional supply. For a reason that is, a VAT payer gets the mark of the
/// reason once the goods are entered (a write-off without rows leaves the mark as it is).
fn writeoff_mark(ctx: &dyn engine::BoundedReads, s: &DeriveScope<'_>) -> Result<Option<Value>> {
    let reason = s
        .get("reason")
        .and_then(Value::as_str)
        .and_then(WriteoffReason::parse);
    if !WriteoffReason::conditional_supply(reason) {
        return Ok(Some(Value::Bool(false)));
    }
    let goods = s
        .rows(StockWriteoffTables::F.goods)
        .is_some_and(|rows| !rows.is_empty());
    if !goods {
        return Ok(None);
    }
    Ok(vat_payer(ctx, s)?
        .map(|payer| Value::Bool(WriteoffReason::marked_by_default(reason) && payer)))
}

/// Registers the derivation rules of the module's documents.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(FREE_RECEIPT_INCOME_ITEM, predefined(items::FREE_RECEIPT));
    m.derive_rule(SURPLUS_INCOME_ITEM, predefined(IncomeItem::SURPLUS));
    m.derive_rule(
        WRITEDOWN_EXPENSE_ITEM,
        predefined(items::INVENTORY_WRITEDOWN),
    );
    m.derive_rule(WRITEDOWN_INCOME_ITEM, predefined(items::NRV_RESTORATION));
    // Applies only with a culpable person: a write-off that nobody repays has no income.
    m.derive_rule(
        RECOVERY_INCOME_ITEM,
        engine::meta::derived::or_gone(|ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            if s.get("culpablePerson").is_none() {
                return Ok(None);
            }
            Ok(super::stock_writeoff::RECOVERY_INCOME_ITEM
                .find(ctx)?
                .map(|r| Value::String(r.id().to_string())))
        }),
    );
    m.derive_rule(
        REGRADING_CONDITIONAL_SUPPLY,
        engine::meta::derived::or_gone(|ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            Ok(vat_payer(ctx, s)?.map(Value::Bool))
        }),
    );
    m.derive_rule(
        super::stock_writeoff::ROW_ADDRESS,
        engine::meta::derived::or_gone(super::stock_writeoff::derive_row_address),
    );
    // A row address given without an account (only a division) is completed from the write-off
    // reason.
    m.derive_force(
        super::stock_writeoff::ROW_ADDRESS,
        engine::meta::derived::complete_address(
            engine::meta::derived::or_gone(super::stock_writeoff::derive_row_address),
            &[engine::kinds::ExpenseItem::CODE],
        ),
    );
    m.derive_rule(
        WRITEOFF_CONDITIONAL_SUPPLY,
        engine::meta::derived::or_undecided(|ctx: &engine::ReadCtx<'_>, s: &DeriveScope<'_>| {
            writeoff_mark(ctx, s)
        }),
    );
}
