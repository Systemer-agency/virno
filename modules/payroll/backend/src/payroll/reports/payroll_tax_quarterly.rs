//! Report `payroll.tax_quarterly` «Податковий розрахунок за місяцями кварталу (ФОП-роботодавець,
//! F0500111)»: the values of the tax calculation by month of a quarter from the data of J0500111,
//! the same monthly data as the XML F0500111 ([`crate::payroll::regforms::f0500111`]).

use std::collections::BTreeSet;

use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{period_subtitle, std_params};

use engine::typed::{FieldSet, ReportRow, ReportRowValues};

use crate::domain::count::Tally;
use crate::payroll::reports::common::no_params;

/// `payroll.tax_quarterly`, «Податковий розрахунок за квартал з розбивкою за місяцями»: the tax
/// calculation for a ФОП employer (Закон № 4536-IX: quarterly F0500111). For every month of the
/// period it shows individuals with income, accrued income, PDFO and military levy accrued and
/// withheld on payment, the ESV base within the maximum, the addition up to the minimum wage and
/// the ESV, from the same data as J0500111 and the XML of the quarterly form F0500111
/// («Регламентована звітність»).
pub struct PayrollTaxQuarterly;

/// The columns of the report (`QuarterTaxRow::columns()`); the cells are written by the builders of a row
/// with the keys `C.<column>`.
#[derive(ReportRow, Debug, Clone, Default, PartialEq)]
pub struct QuarterTaxRow {
    #[column(label = "Місяць")]
    pub month: Option<String>,
    #[column(label = "Осіб з доходом")]
    pub persons: Option<i64>,
    #[column(label = "Нараховано доходу")]
    pub income: Option<Amount>,
    #[column(label = "Виплачено доходу")]
    pub paid: Option<Amount>,
    #[column(label = "ПДФО нараховано")]
    pub pdfo: Option<Amount>,
    #[column(label = "ПДФО утримано при виплаті")]
    pub pdfo_paid: Option<Amount>,
    #[column(label = "ВЗ нараховано")]
    pub military_levy: Option<Amount>,
    #[column(label = "База ЄСВ у межах максимальної")]
    pub esv_base: Option<Amount>,
    #[column(label = "Різниця до МЗП")]
    pub esv_min_add: Option<Amount>,
    #[column(label = "ЄСВ")]
    pub esv: Option<Amount>,
}

/// The identifiers of the columns.
const C: QuarterTaxRowFields = QuarterTaxRow::F;

/// The amount columns of a month, in the order of the values of the month.
const AMOUNT_COLUMNS: [&str; 8] = [
    C.income.name(),
    C.paid.name(),
    C.pdfo.name(),
    C.pdfo_paid.name(),
    C.military_levy.name(),
    C.esv_base.name(),
    C.esv_min_add.name(),
    C.esv.name(),
];

impl Report for PayrollTaxQuarterly {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "payroll.tax_quarterly",
            "Податковий розрахунок за місяцями кварталу (ФОП-роботодавець, F0500111)",
        )
        .params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PeriodParams = engine::accounting::reports::params::read(params)?;
        let org = p.org();
        let (from, to) = p.range()?;
        let mut result = ReportResult::new(
            "Податковий розрахунок за місяцями кварталу",
            period_subtitle(from, to),
            QuarterTaxRow::columns(),
        );
        let mut tot = [Amount::ZERO; 8];
        for m in Period::of(from).through(Period::of(to)) {
            let calc = crate::payroll::regforms::tax_calc::tax_calc(ctx, &org, m)?;
            let persons: BTreeSet<&str> = calc.df.iter().map(|r| r.rnokpp.as_str()).collect();
            let vals = [
                calc.df.iter().map(|r| r.accrued).sum::<Amount>(),
                calc.df.iter().map(|r| r.paid).sum(),
                calc.df.iter().map(|r| r.pdfo_accrued).sum(),
                calc.df.iter().map(|r| r.pdfo_paid).sum(),
                calc.df.iter().map(|r| r.ml_accrued).sum(),
                // КТН 3 rows decrease the base and the ESV.
                calc.d1.iter().map(|r| r.signed_within()).sum(),
                calc.d1.iter().map(|r| r.signed_min_add()).sum(),
                calc.d1.iter().map(|r| r.signed_esv()).sum(),
            ];
            for (i, v) in vals.iter().enumerate() {
                tot[i] += *v;
            }
            let keys = AMOUNT_COLUMNS;
            let mut row = ReportRow::new(0)
                .cell(C.month.name(), m.label_ua())
                .cell(C.persons.name(), persons.iter().tally())
                .drill(
                    C.income.name(),
                    Drill::report(
                        "payroll.tax_report",
                        std_params(&org, m.first_day(), m.last_day(), no_params()),
                    ),
                );
            for (k, v) in keys.iter().zip(vals) {
                row = row.amount(k, v);
            }
            result.rows.push(row);
        }
        for (k, v) in AMOUNT_COLUMNS.iter().zip(tot) {
            result.totals.put(k, v);
        }
        Ok(result)
    }
}
