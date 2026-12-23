//! `localtax.rate_present` (Т11 `NormPresent`): the community council's rate is set for every month
//! in which an object is taxed. The land tax needs it by the purpose of the plot and the kind of
//! the right (a lease with its own rate or annual rent needs none), the tax on real estate by the
//! class of the object.
//!
//! **Basis.** ПКУ ст. 12 (п. 12.3: сільські, селищні, міські ради в межах своїх повноважень
//! приймають рішення про встановлення місцевих податків — ставки); п. 284.1 (ставки земельного
//! податку встановлюють ради), пп. 266.5.1 (ставки податку на нерухоме майно встановлюють ради)
//! **(unverified** the points**)**. Without a decision of the council the tax of the object cannot
//! be computed: the step does not accrue it and the closing stops.
//!
//! **Needs** ([`needs`]): for every closed month of the area (and the month a running closing
//! closes, `engine::closing::closing_months_in`), the objects taxed in that month, one need per
//! object and year. The yearly calculation takes the rate of every month of the year, with one line
//! of the return per rate. **Presence** ([`rate_defined`]): the yearly calculation of the object
//! finds a rate of the community for each of its months; the reason names the first month without
//! one. An object whose НГО cannot be found is left to the notice of the step
//! (`localtax.ngo_missing`): without the НГО it is unknown which rate the plot needs (that of plots
//! with or without the НГО).

use std::collections::BTreeSet;

use engine::invariants::{Absent, Demand, Demands, NormPresent, Presence};
use engine::prelude::*;
use engine::typed::{Kind, Ref};
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde::{Deserialize, Serialize};

use crate::domain::{land, property};
use crate::model::catalogs::TerritorialCommunity;
use crate::model::objects::{self, Community, Estate, Plot, RightKind};
use crate::queries;

/// Code of the rule.
pub const CODE: &str = "localtax.rate_present";

/// The kind of the object of a need (`details.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
enum ObjectKind {
    Land,
    Property,
}

/// The key of a need: the object and the year.
#[derive(Serialize)]
struct NeedKey {
    object: Id,
    year: i32,
}

/// The details of a need (what [`rate_defined`] and [`finish`] read back).
#[derive(Serialize, Deserialize)]
struct NeedDetails {
    kind: ObjectKind,
    object: Id,
    community: Id,
    year: i32,
    cause: String,
}

impl NeedDetails {
    fn of(d: &Demand) -> Option<Self> {
        // saturate: the details of a demand of another shape are not this rule's
        serde_json::from_value(d.details.clone()).ok()
    }
}

/// A leased plot with its own rate or annual rent needs no council rate.
fn own_lease_rate(plot: &Plot) -> bool {
    plot.right == RightKind::Lease && (plot.lease_rate.is_some() || plot.lease_annual.is_some())
}

fn need(
    kind: ObjectKind,
    id: Id,
    name: &str,
    community: Ref<TerritorialCommunity>,
    year: i32,
    at: Date,
) -> Demand {
    let cause = match kind {
        ObjectKind::Land => format!("Ділянка «{name}»"),
        ObjectKind::Property => format!("Об'єкт нерухомості «{name}»"),
    };
    Demand::new(id.to_string(), at)
        .label(name)
        .key(json_of(&NeedKey { object: id, year }))
        .details(json_of(&NeedDetails {
            kind,
            object: id,
            community: community.id(),
            year,
            cause,
        }))
}

/// A structure of the rule as JSON (ids, numbers and strings: it does not fail).
fn json_of<T: Serialize>(v: &T) -> Value {
    // saturate: a structure of ids, dates and texts always serializes
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The objects taxed in the closed months of the area, one need per object and year.
pub fn needs(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<Demand>> {
    let months = engine::closing::closing_months_in(ctx, org, area)?;
    if months.is_empty() {
        return Ok(Vec::new());
    }
    let read = &ctx.read;
    let plots = objects::plots(read, org)?;
    let estates = objects::estates(read, org)?;
    let mut seen: BTreeSet<(Id, i32)> = BTreeSet::new();
    let mut out = Vec::new();
    for (period, _) in months {
        let year = period.year();
        for plot in &plots {
            if plot.exempt() || own_lease_rate(plot) || land::held_share(plot, period).is_zero() {
                continue;
            }
            if seen.insert((plot.id.id(), year)) {
                out.push(need(
                    ObjectKind::Land,
                    plot.id.id(),
                    &plot.name,
                    plot.community,
                    year,
                    period.last_day(),
                ));
            }
        }
        // Before 2015 the program does not compute the property tax: no rate needed.
        let property = crate::model::norms::property_in_force(read, period.year_of())?;
        for estate in &estates {
            let owned = Period::of(estate.owned_from) <= period
                && estate.owned_to.is_none_or(|t| period < Period::of(t));
            if estate.exempt || !owned || !property {
                continue;
            }
            if seen.insert((estate.id.id(), year)) {
                out.push(need(
                    ObjectKind::Property,
                    estate.id.id(),
                    &estate.name,
                    estate.community,
                    year,
                    period.last_day(),
                ));
            }
        }
    }
    Ok(out)
}

/// Whether the community has a rate for every month in which the object is taxed in the need's
/// year: `None` if it does, `Some(the text of the first month without one)` if not.
pub fn rate_defined(ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
    let Some(details) = NeedDetails::of(d) else {
        return Ok(None);
    };
    // A need's year is the year of a closed month (`needs`).
    let year = kernel::Year::new(details.year).map_err(|e| Error::internal(e.to_string()))?;
    let Some(item) = ctx.catalog_item_opt(&details.object)? else {
        return Ok(None);
    };
    match details.kind {
        ObjectKind::Land => {
            let plot = Plot::from_item(&item)?;
            let community = Community::load(ctx, &plot.community.id())?;
            // The НГО decides which rates apply (with or without the НГО); without it the step
            // reports the plot itself.
            let Ok(ngo) = queries::land::ngo(ctx, &plot, year)? else {
                return Ok(None);
            };
            let shares = land::held_months(&plot, year);
            if shares.is_empty() {
                return Ok(None);
            }
            Ok(
                match land::plot_year(&plot, &community, year, &shares, ngo) {
                    Err(p @ land::Problem::RateMissing { .. }) => Some(p.message(&plot)),
                    // The НГО problems are the diagnostic of the step.
                    Err(
                        land::Problem::NgoMissing
                        | land::Problem::IndexMissing { .. }
                        | land::Problem::IndexGap { .. },
                    )
                    | Ok(_) => None,
                },
            )
        }
        ObjectKind::Property => {
            let estate = Estate::from_item(&item)?;
            let community = Community::load(ctx, &estate.community.id())?;
            Ok(match property::estate_basis(&estate, &community, year) {
                Some(Err(p)) => Some(p.message()),
                Some(Ok(_)) | None => None,
            })
        }
    }
}

fn message(a: &Absent<'_>) -> String {
    a.why.clone()
}

/// The cause names the object and the link opens the community (as the diagnostic of the step
/// did).
fn finish(f: Finding, a: &Absent<'_>) -> Finding {
    match NeedDetails::of(a.demand) {
        Some(d) => f.cause(d.cause).link(Link::Catalog {
            catalog_type: TerritorialCommunity::CODE.into(),
            id: d.community,
        }),
        None => f.cause(String::new()),
    }
}

/// See the module documentation.
pub const RATE_PRESENT: NormPresent = NormPresent::new(
    CODE,
    "Ставку місцевого податку громади встановлено на кожен місяць, за який об'єкт оподатковується",
    "ПКУ ст. 12 (ставки місцевих податків установлюють ради); п. 284.1 (земельний податок), пп. 266.5.1 (податок на нерухоме майно) (норму ще звіряємо)",
    Demands::State(needs),
    Presence::Custom(rate_defined),
)
.message(message)
.fix("Додайте рішення ради зі ставкою в довідник «Територіальні громади» і повторіть закриття")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::new("Податковий кодекс України", "ст. 12"))
        .also(Basis::new("Податковий кодекс України", "п. 284.1"))
        .also(Basis::new("Податковий кодекс України", "пп. 266.5.1"))
        .area("localtax")
        .level(Level::L3)
        .gate(Gate::Close)
        .outcome(Outcome::Business)
        .since("0.8.0")
        .cost(Cost::PerOrgPeriod)
        // A month's tax is accrued by its closing (the step `localtax.local_taxes`); the rate
        // itself is a council decision in the community catalog.
        .legal_paths(&[engine::closing::MONTH_CLOSING])
});
