//! The land payment and МПЗ of an organization's plots from the database: the parameters (Кі, the
//! МПЗ coefficient) and the community rates for the arithmetic of [`crate::domain::land`]. The
//! closing step, the reports, the J0602008 return, the calendar and the use cases read them.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::{Exact, Year};

use super::communities::Communities;
use crate::domain::land::{self, MpzRow, Ngo, PlotYear, Problem};
use crate::model::catalogs::TerritorialCommunity;
use crate::model::norms;
use crate::model::objects::{self, Community, LandKind, Plot};
use crate::rules::notices::LocaltaxNotice;

/// The НГО of a unit of the plot's area for `year`, indexed by Кі from the database (ст. 289 ПКУ).
/// A year in the indexation chain that has no Кі inside the series is a year of two coefficients
/// ([`norms::NGO_INDEX_TWO_VALUES`]), so the plot needs the НГО from an extract.
pub fn ngo(
    ctx: &dyn PostingReads,
    plot: &Plot,
    year: Year,
) -> Result<std::result::Result<Ngo, Problem>> {
    Ok(match land::ngo(plot, year, |y| norms::ngo_index(ctx, y))? {
        Err(Problem::IndexMissing { year: missing }) => {
            let y = Year::new(missing).map_err(|e| Error::internal(e.to_string()))?;
            Err(if norms::ngo_index_gap(ctx, y)? {
                Problem::IndexGap { year: missing }
            } else {
                Problem::IndexMissing { year: missing }
            })
        }
        other => other,
    })
}

/// The plot for `year`: `Ok(None)` when it is not held in the year or is not taxed.
pub fn plot_year(
    ctx: &dyn PostingReads,
    plot: &Plot,
    community: &Community,
    year: Year,
) -> Result<std::result::Result<Option<PlotYear>, Problem>> {
    if plot.exempt() {
        return Ok(Ok(None));
    }
    let shares = land::held_months(plot, year);
    if shares.is_empty() {
        return Ok(Ok(None));
    }
    let ngo = match ngo(ctx, plot, year)? {
        Ok(n) => n,
        Err(p) => return Ok(Err(p)),
    };
    Ok(land::plot_year(plot, community, year, &shares, ngo).map(Some))
}

/// МПЗ of an agricultural plot for a year (ст. 38-1 ПКУ) with the coefficient `k` of the year:
/// `Ok(None)` for a plot that is not agricultural or not held in the year.
pub fn mpz(
    ctx: &ReadCtx<'_>,
    plot: &Plot,
    community: &Community,
    year: Year,
    k: Exact,
) -> Result<std::result::Result<Option<MpzRow>, Problem>> {
    if !plot.is_agricultural() {
        return Ok(Ok(None));
    }
    let months = land::mpz_months(plot, year);
    if months == 0 {
        return Ok(Ok(None));
    }
    let n = match ngo(ctx, plot, year)? {
        Ok(n) => n,
        Err(p) => return Ok(Err(p)),
    };
    let area = land::area_for(plot, &n);
    let jan1 = year.first_day();
    let land_tax = match plot_year(ctx, plot, community, year)? {
        Ok(Some(y)) => y.total,
        Ok(None) => Amount::ZERO,
        Err(p) => return Ok(Err(p)),
    };
    let row = land::mpz_row(plot, &n, area, k, months, land_tax);
    // п. 74 підрозд. 10 розд. XX ПКУ: from 2024 not lower than 700 / 1 400 грн з 1 га, except a
    // plot on a territory of possible hostilities (абз. 2)
    if plot.possible_hostilities {
        return Ok(Ok(Some(row)));
    }
    let area = match (plot.area.ha, plot.area.sqm) {
        (Some(ha), _) => ha,
        (None, Some(sqm)) => sqm.to_ha(),
        // A plot without its area has no МПЗ of the formula either (the card requires one).
        (None, None) => return Ok(Ok(Some(row))),
    };
    let area_ha = area.value();
    let arable_ha = match plot.arable_area {
        Some(a) => a.value(),
        // No arable land entered: the share is zero.
        None => Exact::default(),
    };
    let arable = match norms::MPZ_ARABLE_SHARE.on(ctx, jan1)? {
        Some(share) => land::mostly_arable(arable_ha, area_ha, share),
        None => false,
    };
    let per_ha = if arable {
        norms::MPZ_MIN_PER_HA_ARABLE.on(ctx, jan1)?
    } else {
        norms::MPZ_MIN_PER_HA.on(ctx, jan1)?
    };
    Ok(Ok(Some(match per_ha {
        Some(per_ha) => land::with_minimum(row, land::mpz_minimum(per_ha, area_ha, months)),
        None => row,
    })))
}

/// The notice for a plot that cannot be calculated, with the same code as the closing gives: a
/// month without a council rate ([`LocaltaxNotice::ObjectRateMissing`]), or no НГО or no indexation
/// coefficient for it ([`LocaltaxNotice::NgoMissing`]).
pub fn problem_notice(p: &Problem, plot: &Plot) -> Notice {
    let code = match p {
        Problem::RateMissing { .. } => LocaltaxNotice::ObjectRateMissing,
        Problem::NgoMissing | Problem::IndexMissing { .. } | Problem::IndexGap { .. } => {
            LocaltaxNotice::NgoMissing
        }
    };
    Notice::new(code, p.message(plot))
}

/// The organization's land payment by plot for a year (the rows of section I/II of J0602008),
/// limited to one community and one kind of payment if given, with the problems of the plots that
/// cannot be calculated.
pub fn land_rows(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    community: Option<Ref<TerritorialCommunity>>,
    kind: Option<LandKind>,
) -> Result<(Vec<PlotYear>, Vec<Notice>)> {
    let mut cs = Communities::default();
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for plot in objects::plots(ctx, org)? {
        if community.is_some_and(|c| c != plot.community) || kind.is_some_and(|k| k != plot.kind())
        {
            continue;
        }
        let c = cs.get(ctx, plot.community)?.clone();
        match plot_year(ctx, &plot, &c, year)? {
            Ok(Some(y)) => out.push(y),
            Ok(None) => {}
            Err(p) => problems.push(problem_notice(&p, &plot)),
        }
    }
    Ok((out, problems))
}

/// Section III for the plots of `community` and `kind` (the months, Σ = the year), computed by the
/// same rules on the plots as they stood when the return was filed on `filed`. This is the
/// counterfactual of a clarification: the increase above it comes from the change of the objects
/// (рядок 5.1, п. 50.4 ПКУ), and the rest corrects an error (рядок 5.2). A plot whose right arose
/// after `filed` is left out; a right that ended after it still counts as held. The area, the НГО
/// and the rate are the card's current values: correcting them fixes an error and is not a change
/// of the object.
pub fn land_months_as_filed(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    community: Ref<TerritorialCommunity>,
    kind: LandKind,
    filed: chrono::NaiveDate,
) -> Result<[Amount; 12]> {
    let mut cs = Communities::default();
    let mut months = [Amount::ZERO; 12];
    for mut plot in objects::plots(ctx, org)? {
        if plot.community != community || plot.kind() != kind || plot.right_date > filed {
            continue;
        }
        if plot.right_end.is_some_and(|e| e > filed) {
            plot.right_end = None;
        }
        let c = cs.get(ctx, plot.community)?.clone();
        // The return itself reports a plot that the program cannot compute now.
        if let Ok(Some(y)) = plot_year(ctx, &plot, &c, year)? {
            for (m, v) in months.iter_mut().zip(y.months) {
                *m += v;
            }
        }
    }
    Ok(months)
}

/// The МПЗ of an organization's agricultural plots for a year (ст. 38-1 ПКУ). A year before the
/// first МПЗ year is refused: «першим роком, за який визначається мінімальне податкове
/// зобов'язання, є 2022 рік» (п. 64 підрозд. 10 розд. XX ПКУ, [`norms::MPZ_BEFORE_2022`]).
pub fn mpz_rows(ctx: &ReadCtx<'_>, org: &Id, year: Year) -> Result<(Vec<MpzRow>, Vec<Notice>)> {
    let Some(k) = norms::MPZ_COEFFICIENT.on(ctx, year.first_day())? else {
        return Err(Error::field("year", norms::MPZ_BEFORE_2022));
    };
    let mut cs = Communities::default();
    let mut out = Vec::new();
    let mut problems = Vec::new();
    for plot in objects::plots(ctx, org)? {
        let c = cs.get(ctx, plot.community)?.clone();
        match mpz(ctx, &plot, &c, year, k)? {
            Ok(Some(m)) => out.push(m),
            Ok(None) => {}
            Err(p) => problems.push(problem_notice(&p, &plot)),
        }
    }
    Ok((out, problems))
}
