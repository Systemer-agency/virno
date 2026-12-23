//! Land payment of a legal entity: the land tax of an owner (permanent user, owner of a share) and
//! the rent for state and communal land (ст. 269–289 ПКУ).
//!
//! For one plot and one year the calculation gives the lines of section I (II) of the declaration
//! J0602008 and the twelve months of section III, which are also the monthly accruals of the
//! closing step:
//!
//! ```text
//! НГО_Y = ngoByYear[Y] ?? round2(ngoPerUnit × Π Кі(y), y = ngoYear+1 … Y) (ст. 289)
//! повна річна = round2(площа × НГО_Y × ставка / 100)                              (к. 17 / к. 18)
//! частка місяця = 1, для оренди перший/останній місяць — round4(дні / днів місяця) (примітка 12)
//! річна сума рядка = round2(повна річна / 12 × (к.7 + к.8))
//! пільга = round2(повна річна / 12 × Σ часток місяців пільги × % / 100)          (к. 22)
//! місяць = round2(повна річна / 12 × частка × (1 − % пільги)), останній — залишок року
//! ```
//!
//! A line of the declaration has one rate: a plot whose rate changed during the year (a decision of
//! the council, пп. 69.34 підрозд. 10 розд. XX ПКУ) takes one line per rate. The owner pays from
//! the month the right arose until the beginning of the month it ended (абз. п. 286.5 ПКУ: «новим
//! власником — починаючи з місяця, в якому він набув право власності»); the lessee — from the day
//! of the state registration of the lease (п. 287.1 ПКУ: «з дня виникнення … права користування»).
//!
//! Pure arithmetic: the parameters stored in the database (Кі, the coefficient of МПЗ) are passed
//! in as arguments, and `queries::land` reads them.

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use kernel::{Exact, Month, Percent, Rounding, Year};

use super::units::{exact_div, int, round_dp};
use crate::model::objects::{Community, LandKind, Plot, Relief, RightKind};

/// Where the НГО of the year comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NgoSource {
    /// НГО of the valuation indexed by the cumulative Кі (ст. 289 ПКУ).
    Index,
    /// НГО from the extract for the year (`ngoByYear`).
    Extract,
    /// The plot has no НГО: НГО of a hectare of arable land of the region (ст. 277 ПКУ).
    Arable,
}

impl NgoSource {
    pub fn code(self) -> &'static str {
        match self {
            NgoSource::Index => "index",
            NgoSource::Extract => "extract",
            NgoSource::Arable => "arable",
        }
    }
}

/// НГО of a unit of area for a year, грн, rounded to the kopeck (the unit is that of the plot: м²
/// or га, [`area_for`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ngo {
    pub per_unit: Exact,
    pub source: NgoSource,
}

/// Why a plot cannot be calculated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// No rate of the council on the first day of a month.
    RateMissing {
        community: String,
        purpose: String,
        date: NaiveDate,
    },
    /// Neither the НГО of the plot nor of arable land.
    NgoMissing,
    /// No Кі for a year of the indexation chain.
    IndexMissing { year: i32 },
    /// No Кі for a year inside the series: the law set two coefficients that year
    /// ([`crate::model::norms::NGO_INDEX_TWO_VALUES`]).
    IndexGap { year: i32 },
}

impl Problem {
    pub fn message(&self, plot: &Plot) -> String {
        match self {
            Problem::RateMissing {
                community,
                purpose,
                date,
            } => format!(
                "У громаді «{community}» немає ставки земельного податку для цільового призначення {purpose} на {} (п. 284.1 ПКУ). Додайте рішення ради в довідник «Територіальні громади»",
                kernel::format_date_ua(*date)
            ),
            Problem::NgoMissing => format!(
                "Для ділянки «{}» не вказано нормативну грошову оцінку: ні НГО одиниці площі з витягу, ні НГО ріллі по області (ст. 271, 277 ПКУ)",
                plot.name
            ),
            Problem::IndexMissing { year } => format!(
                "Для ділянки «{}» немає коефіцієнта індексації НГО на {year} рік (норма «Коефіцієнт індексації нормативної грошової оцінки землі», ст. 289 ПКУ). Додайте її версію в «Нормах законодавства» або НГО з витягу на рік у картці ділянки",
                plot.name
            ),
            Problem::IndexGap { year } => format!(
                "Для ділянки «{}» немає коефіцієнта індексації НГО на {year} рік. {}",
                plot.name,
                crate::model::norms::NGO_INDEX_TWO_VALUES
            ),
        }
    }
}

/// The relief of a line of section I (к. 18–22).
#[derive(Debug, Clone, PartialEq)]
pub struct LineRelief {
    pub code: String,
    pub percent: Percent,
    /// First day of the first month of the relief in the line (примітка 21).
    pub from: NaiveDate,
    /// Last day of its last month.
    pub to: NaiveDate,
    pub amount: Amount,
}

/// A line of section I (land tax) or II (rent) of J0602008.
#[derive(Debug, Clone, PartialEq)]
pub struct LandLine {
    /// Rate, % НГО (к. 16 / к. 17).
    pub rate: Percent,
    /// Sum of the shares of incomplete months (к. 7 / к. 8), 4 digits; zero means none.
    pub partial: Exact,
    /// Full months (к. 8 / к. 9).
    pub full: u32,
    /// The annual payment of the whole year at this rate (before the share of months).
    pub annual_full: Amount,
    /// Annual sum of the line (к. 17 / к. 18).
    pub annual: Amount,
    pub relief: Option<LineRelief>,
    /// To pay (к. 23 / к. 18).
    pub to_pay: Amount,
    /// Months of the line (1–12) with their shares.
    pub months: Vec<(Month, Exact)>,
}

/// One plot for one year.
#[derive(Debug, Clone)]
pub struct PlotYear {
    pub plot: Plot,
    pub kind: LandKind,
    pub year: i32,
    pub ngo: Ngo,
    /// Area in the unit of the НГО (м² for an НГО per м², га otherwise).
    pub area: Exact,
    pub lines: Vec<LandLine>,
    /// Section III: the payment of each month (the monthly accrual of the closing step).
    pub months: [Amount; 12],
    /// The year payment: Σ к. 23 (к. 18) of the lines.
    pub total: Amount,
}

/// A share of a month: 4 digits (примітка 12 до форми J0602008).
fn round4(e: Exact) -> Exact {
    round_dp(e, 4)
}

/// An НГО of a unit of area: to the kopeck (the extract gives it in hryvnias with kopecks).
fn round2(e: Exact) -> Exact {
    round_dp(e, 2)
}

/// A whole month held.
fn whole_month() -> Exact {
    int(1)
}

/// The months of a year: the monthly part of an annual payment is a twelfth.
fn months_of_year() -> Exact {
    int(12)
}

fn period(year: Year, month: Month) -> Period {
    Period::from_parts(year, month)
}

/// НГО of a unit of area of the plot for `year` (ст. 289 ПКУ): the extract for the year, or the
/// valuation indexed by Кі of every year after the year of valuation (the coefficient
/// «застосовується кумулятивно залежно від дати проведення нормативної грошової оцінки», п. 289.2
/// ПКУ; the rule for the years is (unverified): НГО of year N is indexed by Кі of the years N+1 …
/// Y). `index(y)` gives the Кі applied in the year `y` (`None` if the database has none).
pub fn ngo(
    plot: &Plot,
    year: Year,
    mut index: impl FnMut(Year) -> Result<Option<Exact>>,
) -> Result<std::result::Result<Ngo, Problem>> {
    if let Some((_, v)) = plot.ngo_by_year.iter().find(|(y, _)| *y == year) {
        return Ok(Ok(Ngo {
            per_unit: round2(v.value()),
            source: NgoSource::Extract,
        }));
    }
    if let Some(base) = plot.ngo_per_unit {
        let mut v = base.value();
        // Apply Кі of every year after the year of the valuation, up to `year`.
        // saturate: a plot without the year of its valuation counts as valued in `year` itself, so
        // no Кі applies
        let mut y = plot.ngo_year.unwrap_or(year);
        while y < year {
            let Some(next) = y.next() else {
                break;
            };
            y = next;
            match index(y)? {
                Some(k) => v = v * k,
                None => return Ok(Err(Problem::IndexMissing { year: y.get() })),
            }
        }
        return Ok(Ok(Ngo {
            per_unit: round2(v),
            source: NgoSource::Index,
        }));
    }
    if let Some(arable) = plot.arable_ngo {
        return Ok(Ok(Ngo {
            per_unit: round2(arable.value()),
            source: NgoSource::Arable,
        }));
    }
    Ok(Err(Problem::NgoMissing))
}

/// Area in the unit the НГО is given for.
pub fn area_for(plot: &Plot, ngo: &Ngo) -> Exact {
    let per_ha = ngo.source == NgoSource::Arable || plot.ngo_per_ha;
    let a = plot.area;
    if per_ha {
        a.ha.or(a.sqm.map(|s| s.to_ha()))
            // saturate: a plot without an area has none
            .unwrap_or_default()
            .value()
    } else {
        a.sqm
            .or(a.ha.map(|h| h.to_sqm()))
            // saturate: a plot without an area has none
            .unwrap_or_default()
            .value()
    }
}

/// Share of the month the plot is held: owners are counted by whole months (from the month the
/// right arose to the month it ended, exclusive — п. 286.5 ПКУ), and lessees by days (п. 287.1 ПКУ,
/// примітка 12 до форми: «кількість днів володіння або користування у місяці / загальна кількість
/// днів у місяці», 4 знаки).
pub fn held_share(plot: &Plot, p: Period) -> Exact {
    let start = plot.right_date;
    if p < Period::of(start) {
        return Exact::ZERO;
    }
    if plot.right != RightKind::Lease {
        return match plot.right_end {
            Some(e) if Period::of(e) <= p => Exact::ZERO,
            _ => whole_month(),
        };
    }
    let end = plot.lease_end.into_iter().chain(plot.right_end).min();
    if let Some(e) = end
        && Period::of(e) < p
    {
        return Exact::ZERO;
    }
    let first = start.max(p.first_day());
    // saturate: a right without its end lasts the whole period
    let last = end.map_or(p.last_day(), |e| e.min(p.last_day()));
    if last < first {
        return Exact::ZERO;
    }
    let days = (last - first).num_days() + 1;
    if days >= i64::from(p.days()) {
        whole_month()
    } else {
        round4(exact_div(int(days), int(i64::from(p.days()))))
    }
}

/// The months of `year` the plot is held, with their shares ([`held_share`]); empty if the plot is
/// not held in the year.
pub fn held_months(plot: &Plot, year: Year) -> Vec<(Month, Exact)> {
    Month::all()
        .map(|m| (m, held_share(plot, period(year, m))))
        .filter(|(_, s)| !s.is_zero())
        .collect()
}

/// The months of `year` in which a relief starts and ends (both inclusive): from the month after
/// the right arose and until the month it was lost, inclusive (п. 284.2 ПКУ: «звільняється від
/// сплати податку починаючи з місяця, що настає за місяцем, у якому виникло це право. У разі втрати
/// права … податок сплачується починаючи з місяця, що настає за місяцем, у якому втрачено це
/// право»). A right held on 1 January applies from January.
pub fn relief_months(r: &Relief, year: Year) -> Option<(Month, Month)> {
    let jan1 = year.first_day();
    let first = if r.from <= jan1 {
        Month::JANUARY
    } else if r.from.year() > year.get() {
        return None;
    } else {
        // The month after the right arose; after December it falls in the next year, so there is
        // none in `year`.
        let next = Period::of(r.from).next();
        if next.year_of() != year {
            return None;
        }
        next.month_of()
    };
    let last = match r.to {
        None => Month::DECEMBER,
        Some(t) if t.year() > year.get() => Month::DECEMBER,
        Some(t) if t < jan1 => return None,
        Some(t) => Month::of(t),
    };
    (first <= last).then_some((first, last))
}

/// The relief of the month and the row it comes from.
fn relief_of(plot: &Plot, year: Year, month: Month) -> Option<&Relief> {
    plot.reliefs
        .iter()
        .find(|r| relief_months(r, year).is_some_and(|(a, b)| (a..=b).contains(&month)))
}

/// The rate of the month: the council's land tax rate on the first day of the month, or the
/// rate of the lease contract.
fn month_rate(
    plot: &Plot,
    community: &Community,
    area: Exact,
    ngo: &Ngo,
    p: Period,
) -> std::result::Result<(Percent, Amount), Problem> {
    if plot.right == RightKind::Lease {
        if let Some(r) = plot.lease_rate {
            return Ok((r, (area * ngo.per_unit * r).round(Rounding::Kopeck)));
        }
        if let Some(a) = plot.lease_annual {
            let base = area * ngo.per_unit;
            let rate = if base.is_zero() {
                Percent::ZERO
            } else {
                // The rate of the line is the annual rent of the contract as a percentage of the
                // НГО.
                Percent::new(round4(exact_div(a.exact() * int(100), base)).decimal())
            };
            return Ok((rate, a));
        }
    }
    match community.land_rate(
        &plot.purpose,
        plot.right,
        ngo.source != NgoSource::Arable,
        p.first_day(),
    ) {
        Some(r) => Ok((
            r.rate,
            (area * ngo.per_unit * r.rate).round(Rounding::Kopeck),
        )),
        None => Err(Problem::RateMissing {
            community: community.name.clone(),
            purpose: plot.purpose.clone(),
            date: p.first_day(),
        }),
    }
}

/// The plot for `year`, held in the months `shares` ([`held_months`], not empty) with the НГО
/// of the year.
pub fn plot_year(
    plot: &Plot,
    community: &Community,
    year: Year,
    shares: &[(Month, Exact)],
    ngo: Ngo,
) -> std::result::Result<PlotYear, Problem> {
    let area = area_for(plot, &ngo);
    // Lines by rate, in the order of their first month.
    let mut lines: Vec<LandLine> = Vec::new();
    let mut month_line: Vec<(Month, Exact, usize)> = Vec::new();
    for (m, share) in shares {
        let (rate, annual_full) = month_rate(plot, community, area, &ngo, period(year, *m))?;
        let idx = match lines.iter().position(|l| l.rate == rate) {
            Some(i) => i,
            None => {
                lines.push(LandLine {
                    rate,
                    partial: Exact::ZERO,
                    full: 0,
                    annual_full,
                    annual: Amount::ZERO,
                    relief: None,
                    to_pay: Amount::ZERO,
                    months: Vec::new(),
                });
                lines.len() - 1
            }
        };
        let l = &mut lines[idx];
        if *share == whole_month() {
            l.full += 1;
        } else {
            l.partial += *share;
        }
        l.months.push((*m, *share));
        month_line.push((*m, *share, idx));
    }
    let is_rent = plot.kind() == LandKind::Rent;
    for l in &mut lines {
        let monthly = exact_div(l.annual_full.exact(), months_of_year());
        l.annual = (monthly * (l.partial + int(i64::from(l.full)))).round(Rounding::Kopeck);
        // Reliefs of the land tax (к. 18–22); the rent has none in the form.
        if !is_rent {
            let mut weight = Exact::ZERO;
            let mut first: Option<(Month, &Relief)> = None;
            let mut last_month = None;
            for (m, share) in &l.months {
                if let Some(r) = relief_of(plot, year, *m) {
                    weight += *share * r.percent;
                    if first.is_none() {
                        first = Some((*m, r));
                    }
                    last_month = Some(*m);
                }
            }
            if let (Some((fm, r)), Some(last_month)) = (first, last_month) {
                l.relief = Some(LineRelief {
                    code: r.code.clone(),
                    percent: r.percent,
                    from: period(year, fm).first_day(),
                    to: period(year, last_month).last_day(),
                    amount: (monthly * weight).round(Rounding::Kopeck),
                });
            }
        }
        // saturate: no relief means nothing is deducted
        l.to_pay = l.annual - l.relief.as_ref().map_or(Amount::ZERO, |r| r.amount);
    }
    let total = lines.iter().fold(Amount::ZERO, |a, l| a + l.to_pay);
    let mut months = [Amount::ZERO; 12];
    for (m, share, idx) in &month_line {
        let l = &lines[*idx];
        let pct = if is_rent {
            Percent::ZERO
        } else {
            // saturate: no relief means a zero percentage
            relief_of(plot, year, *m).map_or(Percent::ZERO, |r| r.percent)
        };
        // The part of the month that the relief leaves to pay: 100 % − the relief.
        let to_pay = Percent::new(Percent::HUNDRED.value() - pct.value());
        months[usize::from(m.index0())] +=
            (exact_div(l.annual_full.exact(), months_of_year()) * *share * to_pay)
                .round(Rounding::Kopeck);
    }
    // The last month with a payment takes the remainder: Σ months = річна сума (примітка 24).
    if let Some(last) = months.iter().rposition(|a| !a.is_zero()) {
        let others = months
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != last)
            .fold(Amount::ZERO, |a, (_, v)| a + *v);
        months[last] = total - others;
    }
    Ok(PlotYear {
        plot: plot.clone(),
        kind: plot.kind(),
        year: year.get(),
        ngo,
        area,
        lines,
        months,
        total,
    })
}

/// МПЗ of an agricultural plot for a year (ст. 38-1 ПКУ): НГО × 0,05 × М / 12 with the НГО of
/// the plot, or НГО of a hectare of arable land × S × 0,05 × М / 12 without it; М — months of
/// ownership or use (пп. 38-1.1.1, 38-1.1.2, п. 38-1.4).
#[derive(Debug, Clone)]
pub struct MpzRow {
    pub plot: Plot,
    /// НГО of the plot (НГО of a unit × area).
    pub ngo: Amount,
    pub months: u32,
    pub mpz: Amount,
    /// The minimum of п. 74 підрозд. 10 розд. XX ПКУ, set when it is above the МПЗ of the formula
    /// and therefore is the МПЗ (`mpz`): грн з 1 га × S × М / 12.
    pub minimum: Option<Amount>,
    /// The land payment of the year for the plot.
    pub land_tax: Amount,
}

/// Whether a month counts in М of the minimum tax liability (п. 38-1.4 ПКУ): from the month the
/// right arose (inclusive) to the month it ended (exclusive). The right ends on «Право
/// припинено» (`rightEndDate`) or on the day after the last day of the lease («Договір оренди
/// діє по», `leaseEndDate`), whichever is earlier.
pub fn mpz_month(plot: &Plot, p: Period) -> bool {
    if p < Period::of(plot.right_date) {
        return false;
    }
    let lease_end = if plot.right == RightKind::Lease {
        plot.lease_end.and_then(|d| d.succ_opt())
    } else {
        None
    };
    match lease_end.into_iter().chain(plot.right_end).min() {
        Some(ended) => p < Period::of(ended),
        None => true,
    }
}

/// М: months of ownership or use (п. 38-1.4 ПКУ): the new owner or lessee counts «починаючи з
/// місяця, в якому він набув право»; the previous one counts «за період з 1 січня … до початку
/// місяця, в якому припинилося право», so the month the right ended does not count.
pub fn mpz_months(plot: &Plot, year: Year) -> u32 {
    Month::all()
        .map(|m| u32::from(mpz_month(plot, period(year, m))))
        .sum()
}

/// The МПЗ of the plot: НГО of the plot (`area` × НГО of a unit) × `k` × `months` / 12, with
/// the land payment of the year `land_tax` beside it.
pub fn mpz_row(
    plot: &Plot,
    ngo: &Ngo,
    area: Exact,
    k: Exact,
    months: u32,
    land_tax: Amount,
) -> MpzRow {
    let ngo_total = area * ngo.per_unit;
    let mpz =
        exact_div(ngo_total * k * int(i64::from(months)), months_of_year()).round(Rounding::Kopeck);
    MpzRow {
        plot: plot.clone(),
        ngo: ngo_total.round(Rounding::Kopeck),
        months,
        mpz,
        minimum: None,
        land_tax,
    }
}

/// Whether the arable land is at least `share` of the area of a plot (п. 74 підрозд. 10 розд. XX
/// ПКУ; графа 8 додатка МПЗ-З: (рілля власна + рілля орендована) / S × 100).
pub fn mostly_arable(arable_ha: Exact, area_ha: Exact, share: Percent) -> bool {
    !area_ha.is_zero()
        && arable_ha.decimal() * Percent::HUNDRED.value() >= area_ha.decimal() * share.value()
}

/// The minimum of МПЗ of a plot (п. 74 підрозд. 10 розд. XX ПКУ; графи 16, 17 додатка МПЗ-З до
/// декларації з податку на прибуток): `per_ha` × S (га) × М / 12, to the kopeck.
pub fn mpz_minimum(per_ha: Exact, area_ha: Exact, months: u32) -> Amount {
    exact_div(per_ha * area_ha * int(i64::from(months)), months_of_year()).round(Rounding::Kopeck)
}

/// The МПЗ of the formula raised to the minimum of п. 74 when it is lower (графа 18 is the largest
/// of columns 13, 14, 16, 17).
pub fn with_minimum(mut row: MpzRow, minimum: Amount) -> MpzRow {
    if minimum > row.mpz {
        row.mpz = minimum;
        row.minimum = Some(minimum);
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y2026() -> Year {
        Year::new(2026).unwrap()
    }
    use crate::domain::units::{SquareMeters, Valuation};
    use crate::model::expense::Expense;
    use crate::model::objects::{LandRate, PlotArea};
    use engine::typed::Ref;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn relief(from: &str, to: Option<&str>) -> Relief {
        Relief {
            from: d(from),
            to: to.map(d),
            code: String::new(),
            percent: Percent::new(dec!(50)),
            basis: String::new(),
        }
    }

    /// An owned plot of 1 000 м² in a settlement with its own НГО per м² for 2026.
    fn plot(ngo_per_sqm: Decimal, reliefs: Vec<Relief>) -> Plot {
        Plot {
            id: Ref::new(Id::new()),
            name: "Ділянка".into(),
            community: Ref::new(Id::new()),
            katottg: None,
            address: String::new(),
            cadastral: String::new(),
            purpose: "03.07".into(),
            right: RightKind::Ownership,
            right_document: String::new(),
            right_doc_number: String::new(),
            right_date: d("2020-03-10"),
            right_reg_number: String::new(),
            right_end: None,
            area: PlotArea {
                ha: None,
                sqm: Some(SquareMeters::new(Exact::new(dec!(1000)))),
            },
            ngo_per_ha: false,
            ngo_per_unit: Some(Valuation::new(Exact::new(ngo_per_sqm))),
            ngo_year: Some(Year::new(2026).unwrap()),
            arable_ngo: None,
            arable_area: None,
            possible_hostilities: false,
            ngo_by_year: Vec::new(),
            lease_contract_date: None,
            lease_contract_number: String::new(),
            lease_rate: None,
            lease_annual: None,
            lease_end: None,
            expense: Expense {
                account: engine::acc::ADMINISTRATIVE_EXPENSES.account(),
                analytics: engine::analytics::Analytics::default(),
            },
            reliefs,
            exemption: None,
            asset: None,
        }
    }

    /// A community with the land rate 1 % НГО for КВЦПЗ 03.07 from 2021.
    fn community() -> Community {
        Community {
            id: Ref::new(Id::new()),
            name: "Громада".into(),
            katottg: "UA80000000000093317".parse().unwrap(),
            tax_office: None,
            land_rates: vec![LandRate {
                valid_from: d("2021-01-01"),
                purpose: "03.07".into(),
                right_kind: None,
                with_ngo: true,
                rate: Percent::new(dec!(1)),
                decision: String::new(),
            }],
            property_rates: Vec::new(),
            budget_iban: String::new(),
        }
    }

    fn year_of(p: &Plot) -> PlotYear {
        let ngo = ngo(p, y2026(), |_| Ok(None)).unwrap().unwrap();
        plot_year(p, &community(), y2026(), &held_months(p, y2026()), ngo).unwrap()
    }

    #[test]
    fn relief_works_from_the_month_after_the_right_arose() {
        // п. 284.2: право виникло 15.04 → з травня; втрачено 10.10 → по жовтень включно
        assert_eq!(
            relief_months(&relief("2026-04-15", Some("2026-12-31")), y2026()),
            Some((Month::of(kernel::date!(2026, 5, 1)), Month::DECEMBER))
        );
        assert_eq!(
            relief_months(&relief("2025-06-01", Some("2026-10-10")), y2026()),
            Some((Month::JANUARY, Month::of(kernel::date!(2026, 10, 1))))
        );
        assert_eq!(relief_months(&relief("2026-12-10", None), y2026()), None);
        assert_eq!(
            relief_months(&relief("2024-01-01", Some("2025-12-31")), y2026()),
            None
        );
    }

    #[test]
    fn lease_share_of_an_incomplete_month_has_four_digits() {
        // 16 days of 31: 0,516129… → 0,5161 (примітка 12)
        let share = round4(exact_div(int(16), int(31)));
        assert_eq!(share, Exact::new(dec!(0.5161)));
        // 6 300,00 × 0,5161 = 3 251,43
        assert_eq!(
            (a("6300.00").exact() * share)
                .round(Rounding::Kopeck)
                .to_string(),
            "3251.43"
        );
    }

    #[test]
    fn the_last_month_of_the_year_takes_the_remainder() {
        // 1 000 м² × 500 грн × 1 % = 5 000,00 a year; a month is 5 000 / 12 = 416,666… → 416,67; 11
        // × 416,67 = 4 583,37; December is 5 000,00 − 4 583,37 = 416,63 (примітка 24).
        let y = year_of(&plot(dec!(500), Vec::new()));
        assert_eq!(y.lines.len(), 1);
        assert_eq!((y.lines[0].full, y.lines[0].partial), (12, Exact::ZERO));
        assert_eq!(y.lines[0].annual, a("5000.00"));
        assert_eq!(y.total, a("5000.00"));
        assert!(y.months[..11].iter().all(|m| *m == a("416.67")));
        assert_eq!(y.months[11], a("416.63"));
    }

    #[test]
    fn a_relief_lowers_the_months_from_the_month_after_the_right() {
        // 1 000 м² × 120 грн × 1 % = 1 200,00 a year, 100,00 a month; a 50 % relief from 15.04
        // applies from May (п. 284.2): 8 months × 100,00 × 50 % = 400,00 (к. 22), 800,00 to pay;
        // January–April 100,00 each, May–December 50,00 each.
        let y = year_of(&plot(dec!(120), vec![relief("2026-04-15", None)]));
        let r = y.lines[0].relief.as_ref().unwrap();
        assert_eq!((r.from, r.to), (d("2026-05-01"), d("2026-12-31")));
        assert_eq!(r.amount, a("400.00"));
        assert_eq!(y.lines[0].to_pay, a("800.00"));
        assert_eq!(y.total, a("800.00"));
        assert!(y.months[..4].iter().all(|m| *m == a("100.00")));
        assert!(y.months[4..].iter().all(|m| *m == a("50.00")));
    }

    #[test]
    fn ngo_is_indexed_by_every_year_after_the_valuation() {
        // НГО 2024 року 100,00 × Кі 2025 (1,12) × Кі 2026 (1,08) = 120,96 (ст. 289)
        let mut p = plot(dec!(100), Vec::new());
        p.ngo_year = Some(Year::new(2024).unwrap());
        let k = |y: Year| {
            Ok(Some(Exact::new(if y.get() == 2025 {
                dec!(1.12)
            } else {
                dec!(1.08)
            })))
        };
        let n = ngo(&p, y2026(), k).unwrap().unwrap();
        assert_eq!(n.per_unit, Exact::new(dec!(120.96)));
        assert_eq!(n.source, NgoSource::Index);
        assert_eq!(
            ngo(&p, y2026(), |_| Ok(None)).unwrap(),
            Err(Problem::IndexMissing { year: 2025 })
        );
    }
}
