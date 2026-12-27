//! What the module contributes to «Потребує уваги» on the page of «Роздріб»: the signal «Від'ємні
//! залишки в магазинах».
//!
//! It works like «Від'ємні залишки» of «Склад» (Ск-1, `mod-inventory`), but for the goods of the
//! stores at sale prices (`retail.stock`, 282): the positions with a negative quantity or sale
//! value today ([`crate::queries::stock::negative_positions`], the same rule as the filter «Лише
//! від'ємні залишки» of «Залишки в магазинах», which the tile opens). The register reads the same
//! policy flag `allowNegativeStock`; without it the count is always zero, so the signal is shown
//! only to an organization where some version of the policy allows negative stock (the derived
//! profile flag `negativeStockAllowed`). A store at cost (281) keeps its goods in `stock`, and
//! «Склад» counts them.
//!
//! The tone is `WARNING` for a balance that is negative in the current month, and `ERROR` if it was
//! also negative at the end of the previous month: such a balance stops the closing of retail and
//! distorts the average percentage of the trade markup of the month (НП(С)БО 9 п. 22, with the
//! month as the bound; Закон № 996-XIV gives no term of a month). No amount is shown, because the
//! sale value of a negative balance is not the valuation of a shortage. The signal only reads.

use engine::Visibility;
use engine::access::Perm;
use engine::closing::Severity;
use engine::core_catalogs::ItemData;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::SectionRef;
use engine::typed::TypedRow;
use serde_json::json;

use crate::model::MODULE;
use crate::model::catalogs::retail_store::Store;
use crate::queries::stock::{NegativePosition, negative_positions};
use crate::reports::retail_stock_balance::STOCK_BALANCE;

/// The code of the signal.
pub const NEGATIVE_STOCK: &str = "retail.negative_stock";

/// The name of the amount-only goods of a store without item accounting, as «Залишки в
/// магазинах» names them.
const AMOUNT_ONLY: &str = "Товари (сумовий облік)";

/// «Від'ємні залишки в магазинах».
struct NegativeStock;

impl SignalSource for NegativeStock {
    fn meta(&self) -> SignalMeta {
        const SUBJECTS: &[Perm] = &[Perm::report(STOCK_BALANCE)];
        SignalMeta::new(
            NEGATIVE_STOCK,
            "Від'ємні залишки в магазинах",
            "Товари в магазинах, що обліковуються за цінами продажу (282), з від'ємною кількістю \
             чи продажною вартістю на сьогодні — облікова політика дозволяє від'ємні залишки. \
             Продано чи списано більше, ніж передано в магазин. Якщо залишок був від'ємним і на \
             кінець минулого місяця, той місяць уже минув з від'ємним залишком в обліку: він \
             спотворює середній відсоток торговельної націнки місяця (НП(С)БО 9 п. 22) і \
             зупиняє закриття роздробу",
            SUBJECTS,
        )
        .task("Виправити від'ємні залишки в магазинах")
        .place(SectionRef::own(MODULE), 30)
        .visible(Visibility::all([
            Visibility::flag(engine::ProfileFlag::HasRetail),
            Visibility::flag(engine::ProfileFlag::NegativeStockAllowed),
        ]))
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let stores = Store::of_org(&read, &scope.org)?;
        let names = read.names();
        let store_of = |p: &NegativePosition| {
            stores
                .iter()
                .find(|s| s.warehouse == p.warehouse)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| names.get(&p.warehouse.to_string()))
        };
        let item_of = |p: &NegativePosition| match p.item {
            Some(i) => names.get(&i.to_string()),
            None => AMOUNT_ONLY.to_string(),
        };
        let mut now = negative_positions(&read, &scope.org, scope.today)?;
        now.sort_by_cached_key(|p| {
            (
                engine::catalog::uk_sort_key(&item_of(p)),
                engine::catalog::uk_sort_key(&store_of(p)),
            )
        });
        // The end of the month before today: the position negative then too has passed a month.
        let month_end = Period::of(scope.today).prev().last_day();
        let then = negative_positions(&read, &scope.org, month_end)?;
        let carried = now
            .iter()
            .filter(|p| then.iter().any(|t| t.key() == p.key()))
            .count();
        // saturate: a count beyond u32 is shown as its maximum
        let count = u32::try_from(now.len()).unwrap_or(u32::MAX);
        let text = match now.first() {
            None => String::new(),
            Some(first) => {
                let mut t = format!("«{}» у магазині «{}»", item_of(first), store_of(first));
                // The quantity of a store with item accounting; the amount-only goods have none.
                if first.item.is_some() && first.balance.qty.is_negative() {
                    t.push_str(&format!(
                        ": {} {}",
                        print::format::qty(first.balance.qty),
                        unit_of(&read, first)?
                    ));
                }
                if now.len() > 1 {
                    t.push_str(&format!(" та ще {}", now.len() - 1));
                }
                if carried > 0 {
                    t.push_str(&format!(
                        "; від'ємних і на {} — {carried}",
                        kernel::format_date_ua(month_end)
                    ));
                }
                t
            }
        };
        let severity = if carried > 0 {
            Severity::Error
        } else {
            Severity::Warning
        };
        Ok(SignalValue::new(
            count,
            text,
            severity,
            Target::Report {
                code: STOCK_BALANCE.to_string(),
                params: Some(
                    [
                        ("date".to_string(), json!(scope.today)),
                        ("negativeOnly".to_string(), json!(true)),
                    ]
                    .into(),
                ),
                run: true,
            },
        ))
    }
}

/// The unit of the item of a position («кг»; «од.» if it has none).
fn unit_of(ctx: &ReadCtx<'_>, p: &NegativePosition) -> Result<String> {
    if let Some(item) = p.item
        && let Some(it) = ctx.catalog_item_opt(&item.id())?
        && let Some(unit) = it.data.read(ItemData::F.unit)?
    {
        let name = ctx.repr(&unit.id().to_string())?;
        if !name.trim().is_empty() {
            return Ok(name);
        }
    }
    Ok("од.".to_string())
}

/// Registers the signal.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(NegativeStock);
}
