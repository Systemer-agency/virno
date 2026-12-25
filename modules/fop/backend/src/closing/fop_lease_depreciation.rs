//! The step `fop.lease_depreciation` «ФОП на загальній системі: амортизація об'єкта фінансового
//! лізингу»: the expense of the month in the book of income and expenses (`fop.expense`), when the
//! entrepreneur chose in the policy to depreciate the object before the ownership passes
//! ([`FinanceLeaseDepreciationStart`]). It makes no entries: the depreciation of the accounts is
//! the step of the fixed assets module. It runs before the ЄСВ за себе and the ПДФО, whose base it
//! reduces (п. 177.2 ПКУ).
//!
//! By the answer of an accounting expert the right to depreciate is conditional, so
//! every month with an amount carries the warning.

use engine::assets::FixedAsset;
use engine::core_catalogs::{Vehicle, VehicleData, VehicleType};
use engine::format;
use engine::notice::Notice;
use engine::ports::{AssetUsage, EntrepreneurAsset, EntrepreneurGroup, LeasedAssets};
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};
use kernel::Months;

use crate::domain::lease_depreciation::month_amount;
use crate::model::policy::{FinanceLeaseDepreciationStart, FopPolicy};
use crate::model::rates;
use crate::model::status::Timeline;
use crate::queries::general::general_in;
use crate::registers::EXPENSE;
use crate::registers::fop_expense::{ExpenseKind, ExpenseRecord};
use crate::rules::notices::FopNotice;

pub struct LeaseDepreciationStep;

impl ClosingStep for LeaseDepreciationStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.lease_depreciation"
    }
    fn label(&self) -> &str {
        "ФОП на загальній системі: амортизація об'єкта фінансового лізингу"
    }
    fn applies(&self) -> Option<Visibility> {
        Some(crate::model::visibility::for_fop())
    }
    fn after(&self) -> &[&str] {
        &["fop.staff_check"]
    }
    fn before(&self) -> &[&str] {
        &["fop.esv_self", "fop.general_pdfo"]
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn registers(&self) -> &[&str] {
        const { &[EXPENSE] }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        if FopPolicy::of(&ctx, org, period.last_day())?.finance_lease_depreciation_start
            != FinanceLeaseDepreciationStart::FromCommissioning
        {
            return Ok(StepOutcome::skipped());
        }
        let t = Timeline::load(&ctx, org)?;
        if !general_in(&t, period) {
            return Ok(StepOutcome::skipped());
        }
        let (Some(leases), Some(assets)) =
            (ctx.port::<dyn LeasedAssets>(), ctx.port::<dyn AssetUsage>())
        else {
            return Ok(StepOutcome::skipped());
        };
        let cars = passenger_cars(&ctx, org)?;
        let mut out = StepOutcome::default();
        let mut named = Vec::new();
        let mut total = Amount::ZERO;
        for asset in leases.under_finance_lease(&ctx, org, period.last_day())? {
            // пп. 177.4.6 ПКУ: a passenger car is not depreciated
            if cars.contains(&asset) {
                continue;
            }
            // In use when the month starts: the month of the disposal is the last one.
            let at = MomentBound::start_of_day(period.first_day());
            let Some(object) = assets.entrepreneur_asset(&ctx, org, asset, at)? else {
                continue;
            };
            let start = Period::of(object.commissioned_on);
            // An object put into use on the single tax: the rule is an open question of the method.
            if !general_in(&t, start) {
                continue;
            }
            let Some(term) = term(&ctx, &object, period)? else {
                continue;
            };
            let amount = month_amount(object.cost, term, start, period);
            if !amount.is_positive() {
                continue;
            }
            out.movements.movement(
                ExpenseRecord {
                    kind: ExpenseKind::Depreciation,
                    counterparty: None,
                    employee: None,
                    tax: None,
                    amount,
                    gross: Amount::ZERO,
                    vat: Amount::ZERO,
                    asset: Some(asset),
                }
                .receipt(),
            );
            total += amount;
            named.push(format!(
                "«{}» — {} грн",
                ctx.catalog_item_of(FixedAsset::CODE, &asset.id())?.name,
                format::amount(amount)
            ));
        }
        if named.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        out.diagnostics.push(
            Notice::new(
                FopNotice::LeaseDepreciationUnconfirmed,
                format!(
                    "{}: у витрати ФОП включено амортизацію об'єкта фінансового лізингу {} грн ({}). Право амортизувати об'єкт фінансового лізингу до переходу права власності Податковий кодекс прямо не встановлює; радимо отримати індивідуальну податкову консультацію (ст. 52 ПКУ)",
                    period.label_ua(),
                    format::amount(total),
                    named.join(", ")
                ),
            )
            .into(),
        );
        Ok(out)
    }
}

/// The term of the depreciation: the one of the card, not shorter than the minimum of the group on
/// the day the object was put into use (пп. 177.4.9 ПКУ); `None`: before the table was in force.
fn term(ctx: &ReadCtx<'_>, object: &EntrepreneurAsset, period: Period) -> Result<Option<Months>> {
    let norm = match object.group {
        EntrepreneurGroup::LandImprovement => rates::FOP_MIN_TERM_LAND_IMPROVEMENT,
        EntrepreneurGroup::Building => rates::FOP_MIN_TERM_BUILDING,
        EntrepreneurGroup::Equipment => rates::FOP_MIN_TERM_EQUIPMENT,
        EntrepreneurGroup::Intangible => rates::FOP_MIN_TERM_INTANGIBLE,
    };
    Ok(norm
        .on(ctx, period.first_day())?
        .map(|years| object.life.max_of(Months::of_years(years))))
}

/// The fixed assets the cards of the passenger cars name.
fn passenger_cars(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<Ref<FixedAsset>>> {
    let mut out = Vec::new();
    for item in ctx.catalog_items(Vehicle::CODE, Some(org))? {
        if item.deletion_mark || item.is_group {
            continue;
        }
        let card = item.data_draft::<VehicleData>().strict()?;
        if card.vehicle_type == Some(VehicleType::Car)
            && let Some(asset) = card.asset
        {
            out.push(asset);
        }
    }
    Ok(out)
}
