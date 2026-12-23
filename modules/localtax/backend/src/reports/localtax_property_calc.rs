//! «Розрахунок податку на нерухоме майно» `localtax.property_calc`: the property tax by object
//! for a year — the rows of the annexes of J0302108 with the quarterly advance payments
//! (ПКУ ст. 266).

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};
use kernel::Percent;

use super::{
    CommunityYearParams, Figure, MONTHS, NAME, OBJECT, months_of, place, quarter_cols, quarter_key,
};
use crate::queries::property::property_rows;

pub const PROPERTY: &str = "localtax.property_calc";

const REGISTRY: ColumnKey<String> = ColumnKey::flow("registryNumber");
const CLASS: ColumnKey<String> = ColumnKey::flow("objectType");
const AREA: ColumnKey<Figure> = ColumnKey::flow("area");
const RATE: ColumnKey<Percent> = ColumnKey::flow("rate");
const ANNUAL: ColumnKey<Amount> = ColumnKey::flow("annual");
const RELIEF: ColumnKey<Amount> = ColumnKey::flow("relief");
const DUE: ColumnKey<Amount> = ColumnKey::flow("due");

pub struct PropertyCalc;

impl Report for PropertyCalc {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(PROPERTY, "Розрахунок податку на нерухоме майно")
            .params(CommunityYearParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = CommunityYearParams::from_params(params)?;
        let org = p.base.org();
        let year = p.base.year()?;
        let (rows, problems) = property_rows(ctx, &org, year, p.community)?;
        let mut cols = vec![
            NAME.column("Об'єкт"),
            REGISTRY.column("Реєстраційний номер"),
            CLASS.column("Клас НК 018:2023"),
            AREA.column("Площа декларанта, м²"),
            MONTHS.column("Місяців"),
            RATE.column("Ставка, % мінзарплати"),
            ANNUAL.column("Річна сума"),
            RELIEF.column("Пільга"),
            DUE.column("До сплати"),
        ];
        quarter_cols(&mut cols);
        let mut r = ReportResult::new(
            "Розрахунок податку на нерухоме майно",
            format!("{year} рік; ПКУ ст. 266, форма J0302108"),
            cols,
        );
        r.notices(problems);
        let (mut due, mut q) = (Amount::ZERO, [Amount::ZERO; 4]);
        for y in &rows {
            let mut row = ReportRow::new(0)
                .put(&OBJECT, &y.estate.id.id().to_string())
                .put(&NAME, &y.estate.name)
                .put(&REGISTRY, &y.estate.registry_number)
                .put(&CLASS, &y.estate.class)
                .put(&AREA, &Figure(y.area.value()))
                .put(&MONTHS, &months_of(&y.quarter_months))
                .put(&RATE, &y.rate)
                .put(&ANNUAL, &y.annual)
                .put(
                    &RELIEF,
                    // saturate: no relief means zero
                    &y.relief.as_ref().map_or(Amount::ZERO, |r| r.amount),
                )
                .put(&DUE, &y.due);
            for (i, (sum, v)) in q.iter_mut().zip(y.quarters).enumerate() {
                row = row.put(&quarter_key(i + 1), &v);
                *sum += v;
            }
            due += y.due;
            r.rows.push(row);
        }
        r.totals.put(DUE.key(), due);
        for (i, v) in q.iter().enumerate() {
            r.totals.put(quarter_key(i + 1).key(), *v);
        }
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [place(20)]
}
