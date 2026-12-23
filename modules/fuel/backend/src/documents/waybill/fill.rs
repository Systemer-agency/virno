//! The defaults of a waybill from the vehicle card (`fill`) and the form command «Заповнити»
//! (`fuel.waybill.fill`).

use engine::analytics::DraftAddress;
use engine::core_catalogs::IncomeItem;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use super::CONDITIONAL_FIELD;
use super::calc::compute;
use super::meta::{OverNormReason, RefuelLine, RouteLine, T, WaybillHeader};
use crate::domain::norms::SegmentKind;
use crate::model::FUEL_EXPENSE;
use crate::model::accounts::DEFAULT_EXPENSE_ACCOUNT;
use crate::model::catalogs::FuelVehicle;
use crate::model::policy::FuelPolicy;

/// The codes of the rules for the derived fields of a waybill.
pub(crate) mod rules {
    /// «Дата повернення»: the day of the waybill.
    pub const RETURN_DATE: &str = "fuel.waybillReturnDate";
    /// «Водій»: the driver of the vehicle card.
    pub const DRIVER: &str = "fuel.vehicleDriver";
    /// «Пальне» of a refuel row: the fuel of the vehicle card.
    pub const REFUEL_FUEL: &str = "fuel.refuelFuel";
    /// «Нараховувати ПЗ з ПДВ»: by the reason of the over-norm and the policy.
    pub const CONDITIONAL_SUPPLY: &str = "fuel.conditionalSupply";
    /// «Стаття доходів (відшкодування)»: «Відшкодування збитків» of a culpable driver.
    pub const RECOVERY_INCOME_ITEM: &str = "fuel.recoveryIncomeItem";
    /// «Одометр при виїзді»: the odometer on return of the previous waybill of the vehicle.
    pub const ODOMETER_OUT: &str = "fuel.odometerOut";
    /// «Рахунок витрат»: the cost address of the vehicle card.
    pub const EXPENSE: &str = "fuel.waybillExpense";
}

/// The vehicle card chosen in the scope (`None` if nothing is chosen or it is not a vehicle).
fn scope_vehicle(
    ctx: &dyn engine::BoundedReads,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<FuelVehicle>> {
    match scope.id(WaybillHeader::F.vehicle.name()) {
        Some(id) => FuelVehicle::load(ctx, &id),
        None => Ok(None),
    }
}

/// A value of a field as the header keeps it (the field names the type of the value).
fn stored<T: engine::typed::FieldValue>(
    _field: engine::typed::FieldId<T, impl Sized>,
    value: T,
) -> Value {
    engine::typed::FieldValue::write_value(&value)
}

/// The derived «Дата повернення»: the day of the waybill, until the accountant enters
/// the day the vehicle returned.
pub(crate) fn derive_return_date(
    _ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    Ok(scope.date.map(|d| stored(WaybillHeader::F.date_to, d)))
}

/// The derived «Водій»: the driver of the vehicle card, until another one is chosen.
pub(crate) fn derive_driver(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    Ok(scope_vehicle(ctx, scope)?
        .and_then(|v| v.fuel_data.driver)
        .map(|d| stored(WaybillHeader::F.driver, d)))
}

/// The derived «Пальне» of a refuel row: the fuel of the vehicle card, until another
/// one is chosen.
pub(crate) fn derive_refuel_fuel(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    Ok(scope_vehicle(ctx, scope)?
        .and_then(|v| v.fuel)
        .map(|fuel| stored(RefuelLine::F.item, fuel)))
}

/// The derived «Нараховувати ПЗ з ПДВ»: a justified over-norm (an order of the head) is not a
/// conditional supply, so no; otherwise the option of the policy for a VAT payer (п. 198.5 «г» ПКУ:
/// the position of the ДПС) and no for a non-payer, until the accountant decides himself.
pub(crate) fn derive_conditional_supply(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(None);
    };
    // saturate: a blank or malformed reason in a draft counts as none; the check of the field
    // reports a malformed one
    let reason = scope
        .header
        .read(WaybillHeader::F.over_norm_reason)
        // saturate(input): a blank or malformed reason in a draft counts as none; the check of the
        // field reports a malformed one
        .ok()
        .flatten();
    let on = reason != Some(OverNormReason::Justified)
        && ctx.is_vat_payer(&org, date)?
        && FuelPolicy::of(ctx, &org, date)?.over_norm_vat;
    Ok(Some(Value::Bool(on)))
}

/// The derived «Стаття доходів (відшкодування)»: the over-norm charged to a culpable
/// driver is recovered as «Відшкодування збитків», until the accountant chooses another item.
pub(crate) fn derive_recovery_income_item(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let f = WaybillHeader::F;
    // saturate(input): a blank or malformed reason in a draft counts as none; the check of the
    // field reports a malformed one
    let reason = scope.header.read(f.over_norm_reason).ok().flatten();
    if reason != Some(OverNormReason::Driver) || scope.id(f.culpable_person.name()).is_none() {
        return Ok(None);
    }
    Ok(IncomeItem::LOSS_RECOVERY
        .find(ctx)?
        .map(|it| stored(f.recovery_income_item, it)))
}

/// The derived «Одометр при виїзді»: the odometer on return of the previous waybill of the vehicle
/// (or the odometer of the card at the start of accounting), until the accountant enters another
/// one; a later change of the previous waybill carries through.
pub(crate) fn derive_odometer_out(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(None);
    };
    let mut view = Document::new(scope.form, org, date);
    if let Some(id) = scope.id {
        view.id = id;
    }
    view.header = scope.header.clone();
    Ok(compute(ctx, &view)?
        .odometer_prev
        .map(|(o, _)| stored(WaybillHeader::F.odometer_out, o.normalized())))
}

/// The derived «Рахунок витрат» ([`rules::EXPENSE`]): the cost address of the vehicle card (its
/// account, 92 by default, and its values; the item of expenses of the card, otherwise
/// «Паливно-мастильні матеріали» on 92) until the accountant changes the address.
pub(crate) fn derive_expense(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(vehicle) = scope_vehicle(ctx, scope)? else {
        return Ok(None);
    };
    let f = WaybillHeader::F;
    let card_address = vehicle.card.expense.as_ref();
    let mut r = Row::new();
    // saturate: a card without its cost address gives 92, the default of the module
    let account = card_address.map_or(DEFAULT_EXPENSE_ACCOUNT.code(), |a| a.account.code());
    r.set_address_account(f.expense, Some(account));
    let card_analytics: Vec<_> = card_address
        .iter()
        .flat_map(|a| a.analytics.iter())
        .collect();
    for (kind, value) in &card_analytics {
        r.set_address_value(f.expense, kind.as_str(), Some(**value));
    }
    // Uses the item «ПММ» on 92 when the card names no item of its own.
    let card_item = card_analytics
        .iter()
        .any(|(kind, _)| kind.as_str() == ExpenseItem::CODE);
    let fuel_item = match (card_item, account == DEFAULT_EXPENSE_ACCOUNT.code()) {
        (false, true) => FUEL_EXPENSE.find(ctx)?,
        (true, _) | (false, false) => None,
    };
    if let Some(it) = fuel_item {
        r.set_address_value(f.expense, ExpenseItem::CODE, Some(it.id()));
    }
    // The analytics the accountant added (a division) stay with the address of the vehicle.
    Ok(r.into_iter().next().map(|(_, v)| {
        engine::meta::derived::with_added_analytics(v, scope.value(f.expense), &[ExpenseItem::CODE])
    }))
}

/// The defaults of a waybill: the server owns the derived fields (the cost address, the driver, the
/// return date, the fuel of refuel rows, the VAT flag, the income item of a recovery; see
/// [`rules`]), and a justified over-norm is not a conditional supply.
pub fn fill_defaults(_ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let f = WaybillHeader::F;
    let reason = doc.header.read(f.over_norm_reason)?;
    // A justified over-norm is not a conditional supply, even over a flag set by hand before the
    // reason (the derived flag is `false` already).
    if reason == Some(OverNormReason::Justified)
        && engine::meta::derived::is_manual(&doc.header, CONDITIONAL_FIELD)
    {
        doc.header.put(CONDITIONAL_FIELD, false);
    }
    Ok(())
}

/// The command «Заповнити»: defaults from the vehicle card, the odometer on departure from the
/// previous waybill (or the start of accounting), one city segment for the whole mileage when
/// the route is empty.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
    let f = WaybillHeader::F;
    // The odometer on departure is derived from the previous waybill ([`derive_odometer_out`]).
    fill_defaults(ctx, doc)?;
    if doc.rows(T.routes.name()).is_empty()
        && let (Some(o), Some(i)) = (
            doc.header.read(f.odometer_out)?,
            doc.header.read(f.odometer_in)?,
        )
        && i > o
    {
        let mut row = Row::new();
        row.write(RouteLine::F.kind, SegmentKind::City);
        row.write(RouteLine::F.km, o.distance_to(i).normalized());
        doc.rows_mut(T.routes.name()).push(row);
    }
    Ok(())
}
