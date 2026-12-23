//! The real estate tax on an organization's objects from the database: the minimum wage on 1
//! January and the surcharge of пп. 266.7.1-1 ПКУ for the arithmetic of
//! [`crate::domain::property`].

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::Year;

use super::communities::Communities;
use crate::domain::property::{self, EstateYear, Problem};
use crate::model::catalogs::TerritorialCommunity;
use crate::model::norms;
use crate::model::objects::{self, Community, Estate};
use crate::rules::notices::LocaltaxNotice;

/// One object for `year`: `Ok(None)` if it is exempt or not owned in the year, or the program does
/// not compute that year's tax (before 2015, [`norms::PROPERTY_BEFORE_2015`]: no accrual and no
/// calendar event).
pub fn estate_year(
    ctx: &dyn PostingReads,
    estate: &Estate,
    community: &Community,
    year: Year,
) -> Result<std::result::Result<Option<EstateYear>, Problem>> {
    if !norms::property_in_force(ctx, year)? {
        return Ok(Ok(None));
    }
    let basis = match property::estate_basis(estate, community, year) {
        None => return Ok(Ok(None)),
        Some(Err(p)) => return Ok(Err(p)),
        Some(Ok(b)) => b,
    };
    let min_wage = norms::min_wage_jan1(ctx, year)?;
    let jan1 = year.first_day();
    let surcharge = if estate.residential {
        let limit = if estate.house {
            norms::LUXURY_AREA_HOUSE
        } else {
            norms::LUXURY_AREA_APARTMENT
        }
        .on(ctx, jan1)?;
        let amount = norms::LUXURY_SURCHARGE.on(ctx, jan1)?;
        property::surcharge(estate.total_area, limit, amount)
    } else {
        Amount::ZERO
    };
    Ok(Ok(Some(property::estate_year(
        estate, year, basis, min_wage, surcharge,
    ))))
}

/// The organization's objects that `keep` accepts, for a year, with the problems of the objects
/// that cannot be calculated. A year whose tax the program does not compute (before 2015) has no
/// rows; if an object is owned in it, it has the problem [`norms::PROPERTY_BEFORE_2015`].
pub fn estate_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    keep: impl Fn(&Estate) -> bool,
) -> Result<(Vec<EstateYear>, Vec<Notice>)> {
    let mut cs = Communities::default();
    let mut out = Vec::new();
    let mut problems = Vec::new();
    let in_force = norms::property_in_force(ctx, year)?;
    for e in objects::estates(ctx, org)? {
        if !keep(&e) {
            continue;
        }
        if !in_force {
            let owned =
                e.owned_from <= year.last_day() && e.owned_to.is_none_or(|t| t > year.first_day());
            if owned && problems.is_empty() {
                problems.push(Notice::new(
                    LocaltaxNotice::PropertyNotComputed,
                    norms::PROPERTY_BEFORE_2015,
                ));
            }
            continue;
        }
        let c = cs.get(ctx, e.community)?.clone();
        match estate_year(ctx, &e, &c, year)? {
            Ok(Some(y)) => out.push(y),
            Ok(None) => {}
            Err(p @ Problem::RateMissing { .. }) => {
                problems.push(Notice::new(LocaltaxNotice::ObjectRateMissing, p.message()));
            }
        }
    }
    Ok((out, problems))
}

/// The objects that `keep` accepts, computed by the same rules as they stood when the return was
/// filed on `filed`: the counterfactual of a clarification (as in
/// [`super::land::land_months_as_filed`]). An object owned only from after `filed` is left out; an
/// ownership that ended after it still holds.
pub fn estates_as_filed(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    keep: impl Fn(&Estate) -> bool,
    filed: chrono::NaiveDate,
) -> Result<Vec<EstateYear>> {
    let mut cs = Communities::default();
    let mut out = Vec::new();
    if !norms::property_in_force(ctx, year)? {
        return Ok(out);
    }
    for mut e in objects::estates(ctx, org)? {
        if !keep(&e) || e.owned_from > filed {
            continue;
        }
        if e.owned_to.is_some_and(|t| t > filed) {
            e.owned_to = None;
        }
        let c = cs.get(ctx, e.community)?.clone();
        // The return itself reports an object that the program cannot compute now.
        if let Ok(Some(y)) = estate_year(ctx, &e, &c, year)? {
            out.push(y);
        }
    }
    Ok(out)
}

/// The property tax by object for a year, limited to one community if given.
pub fn property_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    community: Option<Ref<TerritorialCommunity>>,
) -> Result<(Vec<EstateYear>, Vec<Notice>)> {
    estate_rows(ctx, org, year, |e| {
        community.is_none_or(|c| c == e.community)
    })
}
