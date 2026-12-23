//! «Мінімальне податкове зобов'язання (МПЗ)» `localtax.mpz`: the МПЗ of the organization's
//! agricultural plots for a year, with their land payment (ПКУ ст. 38-1, п. 141.9).

use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, ReportParams};

use super::{MONTHS, NAME, OBJECT, YearParams, place};
use crate::queries::land::mpz_rows;

pub const MPZ: &str = "localtax.mpz";

const CADASTRAL: ColumnKey<String> = ColumnKey::flow("cadastralNumber");
const PURPOSE: ColumnKey<String> = ColumnKey::flow("purpose");
const NGO: ColumnKey<Amount> = ColumnKey::flow("ngo");
const MPZ_COL: ColumnKey<Amount> = ColumnKey::flow("mpz");
const LAND_TAX: ColumnKey<Amount> = ColumnKey::flow("landTax");

pub struct MpzReport;

impl Report for MpzReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(MPZ, "Мінімальне податкове зобов'язання (МПЗ)")
            .params(YearParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = YearParams::from_params(params)?;
        let org = p.org();
        let year = p.year()?;
        let rows = mpz_rows(ctx, &org, year)?;
        let mut r = ReportResult::new(
            "Мінімальне податкове зобов'язання (МПЗ)",
            format!("{year} рік; ПКУ ст. 38-1, п. 141.9"),
            vec![
                NAME.column("Ділянка"),
                CADASTRAL.column("Кадастровий номер"),
                PURPOSE.column("КВЦПЗ"),
                NGO.column("НГО ділянки"),
                MONTHS.column("Місяців"),
                MPZ_COL.column("МПЗ"),
                LAND_TAX.column("Плата за землю"),
            ],
        );
        let (mut mpz, mut tax) = (Amount::ZERO, Amount::ZERO);
        for m in &rows.0 {
            r.rows.push(
                ReportRow::new(0)
                    .put(&OBJECT, &m.plot.id.id().to_string())
                    .put(&NAME, &m.plot.name)
                    .put(&CADASTRAL, &m.plot.cadastral)
                    .put(&PURPOSE, &m.plot.purpose)
                    .put(&NGO, &m.ngo)
                    .put(&MONTHS, &i64::from(m.months))
                    .put(&MPZ_COL, &m.mpz)
                    .put(&LAND_TAX, &m.land_tax),
            );
            mpz += m.mpz;
            tax += m.land_tax;
        }
        r.notices(rows.1);
        r.totals.put(MPZ_COL.key(), mpz);
        r.totals.put(LAND_TAX.key(), tax);
        Ok(r)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [place(50)]
}
