//! «Розрахунок плати за землю» `localtax.land_calc`: the land payment of the organization by
//! plot for a year — the lines of section I/II and the months of section III of J0602008
//! (ПКУ ст. 269–289).

use engine::acc;
use engine::accounting::reports::AccountCard;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};
use kernel::Percent;

use super::{CommunityYearParams, Figure, NAME, OBJECT, place};
use crate::domain::land::NgoSource;
use crate::model::objects::LandKind;
use crate::queries::land::land_rows;

pub const LAND: &str = "localtax.land_calc";

/// The parameters: the organization, the year, the community and the payment kind.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct LandCalcParams {
    #[field(flatten)]
    pub base: CommunityYearParams,
    #[field(label = "Вид плати")]
    pub kind: Option<LandKind>,
}

const MONTHS: [&str; 12] = [
    "Січень",
    "Лютий",
    "Березень",
    "Квітень",
    "Травень",
    "Червень",
    "Липень",
    "Серпень",
    "Вересень",
    "Жовтень",
    "Листопад",
    "Грудень",
];

const CADASTRAL: ColumnKey<String> = ColumnKey::flow("cadastralNumber");
const PURPOSE: ColumnKey<String> = ColumnKey::flow("purpose");
const KIND: ColumnKey<String> = ColumnKey::flow("kind");
const AREA: ColumnKey<Figure> = ColumnKey::flow("area");
const NGO: ColumnKey<Figure> = ColumnKey::flow("ngo");
const NGO_SOURCE: ColumnKey<String> = ColumnKey::flow("ngoSource");
/// The label of the НГО source (no column).
const NGO_SOURCE_LABEL: ColumnKey<String> = ColumnKey::flow("ngoSourceLabel");
const RATE: ColumnKey<Percent> = ColumnKey::flow("rate");
const RELIEF: ColumnKey<Amount> = ColumnKey::flow("relief");
const ANNUAL: ColumnKey<Amount> = ColumnKey::flow("annual");

/// The column of section III for month `m` (1–12).
fn month_key(m: usize) -> ColumnKey<Amount> {
    ColumnKey::dynamic(format!("m{m}"))
}

fn ngo_source_label(s: NgoSource) -> &'static str {
    match s {
        NgoSource::Index => "НГО з індексацією",
        NgoSource::Extract => "НГО з витягу на рік",
        NgoSource::Arable => "НГО ріллі по області",
    }
}

pub struct LandCalc;

impl Report for LandCalc {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(LAND, "Розрахунок плати за землю").params(LandCalcParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = LandCalcParams::from_params(params)?;
        let org = p.base.base.org();
        let year = p.base.base.year()?;
        let (rows, problems) = land_rows(ctx, &org, year, p.base.community, p.kind)?;
        let mut cols = vec![
            NAME.column("Ділянка"),
            CADASTRAL.column("Кадастровий номер"),
            PURPOSE.column("КВЦПЗ"),
            KIND.column("Вид плати"),
            AREA.column("Площа"),
            NGO.column("НГО одиниці площі"),
            NGO_SOURCE.column("Джерело НГО"),
            RATE.column("Ставка, %"),
            RELIEF.column("Пільга"),
            ANNUAL.column("До сплати за рік"),
        ];
        for (i, m) in MONTHS.iter().enumerate() {
            cols.push(month_key(i + 1).column(m).group("Розділ III: за місяцями"));
        }
        let mut r = ReportResult::new(
            "Розрахунок плати за землю",
            format!("{year} рік; ПКУ ст. 269–289, форма J0602008"),
            cols,
        );
        r.notices(problems);
        let mut total = Amount::ZERO;
        let mut relief_total = Amount::ZERO;
        let mut months = [Amount::ZERO; 12];
        for y in &rows {
            let relief = y
                .lines
                .iter()
                .filter_map(|l| l.relief.as_ref())
                .fold(Amount::ZERO, |a, r| a + r.amount);
            let mut row = ReportRow::new(0)
                .put(&OBJECT, &y.plot.id.id().to_string())
                .put(&NAME, &y.plot.name)
                .put(&CADASTRAL, &y.plot.cadastral)
                .put(&PURPOSE, &y.plot.purpose)
                .put(&KIND, &y.kind.tax().label().to_string())
                .put(&AREA, &Figure(y.plot.area_as_entered()))
                .put(&NGO, &Figure(y.ngo.per_unit))
                .put(&NGO_SOURCE, &y.ngo.source.code().to_string())
                .put(
                    &NGO_SOURCE_LABEL,
                    &ngo_source_label(y.ngo.source).to_string(),
                )
                .put(
                    &RATE,
                    // saturate: a year without lines has no rate
                    &y.lines.first().map(|l| l.rate).unwrap_or(Percent::ZERO),
                )
                .put(&RELIEF, &relief)
                .put(&ANNUAL, &y.total);
            for (i, m) in y.months.iter().enumerate() {
                row = row.put(&month_key(i + 1), m);
                months[i] += *m;
            }
            row = row.drill(
                NAME.key(),
                Drill::report(
                    AccountCard::CODE,
                    json!({"org": org, "from": format!("{year}-01-01"), "to": format!("{year}-12-31"), "account": acc::TAXES.code()}),
                ),
            );
            total += y.total;
            relief_total += relief;
            r.rows.push(row);
        }
        r.totals.put(ANNUAL.key(), total);
        r.totals.put(RELIEF.key(), relief_total);
        for (i, m) in months.iter().enumerate() {
            r.totals.put(month_key(i + 1).key(), *m);
        }
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [place(10)]
}
