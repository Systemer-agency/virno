//! «Розрахунок транспортного податку» `localtax.transport_calc`: the transport tax by car for a
//! year — the rows of J0303604 with the quarterly advance payments (ПКУ ст. 267).

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};

use super::{
    CommunityYearParams, MONTHS, NAME, OBJECT, months_of, place, quarter_cols, quarter_key,
};
use crate::queries::transport::transport_rows;

pub const TRANSPORT: &str = "localtax.transport_calc";

const VIN: ColumnKey<String> = ColumnKey::flow("vin");
const BRAND: ColumnKey<String> = ColumnKey::flow("brand");
const MODEL: ColumnKey<String> = ColumnKey::flow("model");
const MANUFACTURED: ColumnKey<String> = ColumnKey::flow("manufactured");
const ANNUAL: ColumnKey<Amount> = ColumnKey::flow("annual");

pub struct TransportCalc;

impl Report for TransportCalc {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(TRANSPORT, "Розрахунок транспортного податку")
            .params(CommunityYearParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = CommunityYearParams::from_params(params)?;
        let org = p.base.org();
        let year = p.base.year()?;
        let (rows, notices) = transport_rows(ctx, &org, year, p.community)?;
        let mut cols = vec![
            NAME.column("Автомобіль"),
            VIN.column("VIN"),
            BRAND.column("Марка"),
            MODEL.column("Модель"),
            MANUFACTURED.column("Виготовлено"),
            MONTHS.column("Місяців"),
            ANNUAL.column("Податок за рік"),
        ];
        quarter_cols(&mut cols);
        let mut r = ReportResult::new(
            "Розрахунок транспортного податку",
            format!("{year} рік; ПКУ ст. 267, форма J0303604"),
            cols,
        );
        r.notices(notices);
        let (mut total, mut q) = (Amount::ZERO, [Amount::ZERO; 4]);
        for y in &rows {
            let mut row = ReportRow::new(0)
                .put(&OBJECT, &y.car.id.id().to_string())
                .put(&NAME, &y.car.name)
                .put(&VIN, &y.car.vin)
                .put(&BRAND, &y.car.brand)
                .put(&MODEL, &y.car.model)
                .put(&MANUFACTURED, &y.car.manufactured.label_ua())
                .put(&MONTHS, &months_of(&y.quarter_months))
                .put(&ANNUAL, &y.annual);
            for (i, (sum, v)) in q.iter_mut().zip(y.quarters).enumerate() {
                row = row.put(&quarter_key(i + 1), &v);
                *sum += v;
            }
            total += y.annual;
            r.rows.push(row);
        }
        r.totals.put(ANNUAL.key(), total);
        for (i, v) in q.iter().enumerate() {
            r.totals.put(quarter_key(i + 1).key(), *v);
        }
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [place(30)]
}
