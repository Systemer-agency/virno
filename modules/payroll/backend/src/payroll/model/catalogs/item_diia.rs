//! «Дія Сіті: вид діяльності» on a new item of a resident.
//!
//! The share of the qualified income (at least 90 %, п. 4 ч. 1 ст. 5 Закону № 1667-IX) is counted
//! by the kind of activity of the subject of a sale ([`ACTIVITY_FIELD`] of the item,
//! `payroll::queries::diia::qualified`). An item created from a sale line (Ins in the cell
//! «Номенклатура») shows only the main fields. The kind would then stay hidden behind «Усі
//! реквізити», and the report for Мінцифри would count the revenue as not qualified (0 %) without a
//! word in the document. So in a database with a resident organization the field comes with a
//! reason (`fieldStates.hint`), which makes the quick card show it, and an item saved without it
//! gets a warning. The field is not required: a purchased material is never the subject of a sale,
//! and «Не кваліфікований» is a value.

use chrono::NaiveDate;
use engine::extension::{Checks, States};
use engine::field_states::FieldState;
use engine::prelude::*;

use crate::payroll::queries::diia::qualified::{ACTIVITY_FIELD, DiiaActivityOfItem};

/// The first organization in the database that is a Дія Сіті resident on `date`.
fn resident(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Option<CatalogItem>> {
    for org in ctx.organizations()? {
        if ctx.tax_regime(&org.id, date)?.is_resident() {
            return Ok(Some(org));
        }
    }
    Ok(None)
}

/// The reason under the field (and in the quick card).
fn reason(org: &str) -> String {
    format!(
        "«{org}» — резидент Дія Сіті: дохід від реалізації цієї номенклатури входить у кваліфікований лише з видом діяльності ч. 4 ст. 5 Закону № 1667-IX (частка — не менше 90 %, п. 4 ч. 1 ст. 5). Для доходу поза цими видами оберіть «Не кваліфікований»"
    )
}

fn blank(item: &CatalogItem) -> bool {
    !item.is_group && item.data.is_blank(ACTIVITY_FIELD)
}

/// Adds the reason under a blank field of an item when the database has a resident; the quick card
/// shows it (`states` of the extension `crate::payroll::extensions::item`).
pub(crate) fn field_states(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
    out: &mut States<DiiaActivityOfItem>,
) -> Result<()> {
    if !blank(item) {
        return Ok(());
    }
    if let Some(org) = resident(ctx, ctx.app().today())? {
        out.state(
            ACTIVITY_FIELD,
            FieldState::default().with_hint(reason(&org.name)),
        );
    }
    Ok(())
}

/// Warns about a saved item without a kind of activity when the database has a resident.
pub(crate) fn warnings(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
    out: &mut Checks<DiiaActivityOfItem>,
) -> Result<()> {
    if !blank(item) || ctx.catalog_item_opt(&item.id)?.is_none() {
        return Ok(());
    }
    if let Some(org) = resident(ctx, ctx.app().today())? {
        out.notice(engine::notice::Notice::on(
            crate::payroll::rules::notices::PayrollCardNotice::ItemDiiaActivityMissing,
            FieldError::new(
            format!("data.{ACTIVITY_FIELD}"),
            format!(
                "Не вказано «Дія Сіті: вид діяльності»: дохід від реалізації «{}» звіт для Мінцифри вважатиме не кваліфікованим. {}",
                item.name,
                reason(&org.name)
            ),
        )));
    }
    Ok(())
}
