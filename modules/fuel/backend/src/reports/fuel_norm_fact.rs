//! «Витрата палива: норма і факт» (`fuel.norm_fact`): by vehicle or by driver, with the cost
//! written off and the deviation from the norm; the drill-down opens the journal of waybills.

use std::collections::BTreeMap;

use engine::accounting::reports::PeriodParams;
use engine::accounting::reports::params::read;
use engine::core_catalogs::Vehicle;
use engine::kinds::Employee;
use engine::people::EMPLOYED_ON;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{
    FieldEnum, FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, TypedRow,
};
use kernel::{Exact, Percent, Rounding};
use rust_decimal_macros::dec;

use super::fuel_waybill_journal::{self as journal, flow};
use super::{PostedWaybill, name_of, qty, waybills};
use crate::documents::waybill;
use crate::domain::norms::{Km, Tkm};

/// How the rows are grouped (`groupBy`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum GroupBy {
    #[default]
    #[value(code = "VEHICLE", label = "За транспортними засобами")]
    Vehicle,
    #[value(code = "DRIVER", label = "За водіями")]
    Driver,
}

/// The parameters: the period, the grouping, a vehicle and a driver.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct NormFactParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Групувати", default_value(json!(GroupBy::Vehicle.code())))]
    pub group_by: Option<GroupBy>,
    #[field(label = "Транспортний засіб")]
    pub vehicle: Option<Ref<Vehicle>>,
    #[field(
        label = "Водій",
        choice(EMPLOYED_ON.by_field(PeriodParams::F.to.name()).soft())
    )]
    pub driver: Option<Ref<Employee>>,
}

/// A row of the report after the column of the group (a vehicle or a driver).
#[derive(TypedReportRow, Debug, Clone, PartialEq)]
pub struct NormFactRow {
    #[column(label = "Пробіг, км")]
    pub km: Km,
    #[column(label = "Ткм")]
    pub tkm: Tkm,
    #[column(label = "За нормою, л")]
    pub norm_qty: Option<Qty>,
    #[column(label = "Фактично, л")]
    pub actual_qty: Option<Qty>,
    #[column(label = "Перевитрата, л")]
    pub over_norm_qty: Option<Qty>,
    #[column(label = "Економія, л")]
    pub economy_qty: Option<Qty>,
    /// (actual − norm) / norm, %, to 0,01.
    #[column(label = "Відхилення, %")]
    pub deviation_pct: Percent,
    #[column(label = "Списано, грн")]
    pub actual_amount: Option<Amount>,
    #[column(label = "Понад норму, грн")]
    pub over_norm_amount: Option<Amount>,
}

/// Totals of a group of waybills.
#[derive(Debug, Default, Clone)]
struct Sums {
    km: Km,
    tkm: Tkm,
    norm: Qty,
    actual: Qty,
    over: Qty,
    economy: Qty,
    amount: Amount,
    over_amount: Amount,
}

impl Sums {
    fn add(&mut self, ctx: &ReadCtx<'_>, w: &PostedWaybill) -> Result<()> {
        let h = &w.header;
        // saturate: a blank mileage counts as none
        self.km += h.mileage.unwrap_or_default().normalized();
        // saturate: blank transport work counts as none
        self.tkm += h.tkm.unwrap_or_default().normalized();
        self.norm += qty(h.norm_qty);
        self.actual += qty(h.actual_qty);
        self.over += qty(h.over_norm_qty);
        self.economy += qty(h.economy_qty);
        let a = waybill::amounts(ctx, &w.doc)?;
        self.amount += a.total();
        self.over_amount += a.over;
        Ok(())
    }

    /// The deviation of the actual consumption from the norm in %, to 0,01 (zero without a norm),
    /// rounded by the rule of the program, half away from zero (`kernel::Rounding`; the hundredths
    /// of `Rounding::Kopeck`): 0,025 % → 0,03 % (scenario
    /// `fuel/norm-fact-deviation-rounding-half-away`).
    fn deviation(&self) -> Percent {
        let Some(ratio) = Exact::from(self.actual - self.norm).checked_div(Exact::from(self.norm))
        else {
            return Percent::ZERO;
        };
        if !self.norm.is_positive() {
            return Percent::ZERO;
        }
        let percent = ratio * Exact::new(dec!(100));
        Percent::new(Rounding::Kopeck.apply(percent.decimal()).normalize())
    }
}

/// A flow cell of an amount: zero is left blank.
fn flow_amount(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

/// «Витрата палива: норма і факт».
pub struct NormFact;

impl Report for NormFact {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("fuel.norm_fact", "Витрата палива: норма і факт")
            .params(NormFactParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: NormFactParams = read(params)?;
        let (from, to) = p.period.range()?;
        let org = p.period.org();
        let docs = waybills(ctx, org, (from, to), p.vehicle, p.driver)?;
        // saturate: a blank grouping means the default of the field
        let by = p.group_by.unwrap_or_default();
        let pf = NormFactParams::F;
        // The column of the group is keyed as the parameter it filters by (the drill-down).
        let (key, label, subtitle) = match by {
            GroupBy::Driver => (
                ColumnKey::<String>::flow(pf.driver.name()),
                "Водій",
                "за водіями",
            ),
            GroupBy::Vehicle => (
                ColumnKey::<String>::flow(pf.vehicle.name()),
                "Транспортний засіб",
                "за транспортними засобами",
            ),
        };
        let mut columns = vec![key.column(label)];
        columns.extend(NormFactRow::columns());
        let mut r = ReportResult::new(
            "Витрата палива: норма і факт",
            format!("{}, {subtitle}", period_subtitle(from, to)),
            columns,
        );
        let mut groups: BTreeMap<(String, String), Sums> = BTreeMap::new();
        for w in &docs {
            let id = match by {
                GroupBy::Driver => w.header.driver.map(|d| d.id()),
                GroupBy::Vehicle => w.header.vehicle.map(|v| v.id()),
            };
            let name = name_of(ctx, id)?;
            groups
                .entry((
                    engine::catalog::uk_sort_key(&name),
                    // saturate: a group without a key is shown blank
                    id.map(|i| i.to_string()).unwrap_or_default(),
                ))
                .or_default()
                .add(ctx, w)?;
        }
        let f = NormFactRow::F;
        let (mut km, mut amount, mut over) = (Km::ZERO, Amount::ZERO, Amount::ZERO);
        for ((_, id), s) in groups {
            let name = name_of(
                ctx,
                engine::stored_id(Some(&id), "вимір регістра пального")?,
            )?;
            let mut filter = Row::new();
            filter.insert(key.key().to_string(), Value::String(id.clone()));
            let drill = Drill::report(
                journal::CODE,
                engine::report::std_params(&org, from, to, Value::Object(filter)),
            );
            let line = NormFactRow {
                km: s.km.normalized(),
                tkm: s.tkm.normalized(),
                norm_qty: flow(s.norm),
                actual_qty: flow(s.actual),
                over_norm_qty: flow(s.over),
                economy_qty: flow(s.economy),
                deviation_pct: s.deviation(),
                actual_amount: flow_amount(s.amount),
                over_norm_amount: flow_amount(s.over_amount),
            };
            let mut row = ReportRow::new(0).put(&key, &name);
            row.cells.extend(line.cells());
            r.rows.push(row.drill_cells(
                &[key.key(), f.actual_qty.name(), f.actual_amount.name()],
                &drill,
            ));
            km += s.km;
            amount += s.amount;
            over += s.over_amount;
        }
        r.totals.write(f.km, km.normalized());
        r.totals.write(f.actual_amount, amount);
        r.totals.write(f.over_norm_amount, over);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// (40,01 − 40) / 40 × 100 = 0,025 % → 0,03 %: half away from zero, not to the even (0,02).
    #[test]
    fn the_deviation_rounds_half_away_from_zero() {
        let s = Sums {
            norm: "40".parse().unwrap(),
            actual: "40.01".parse().unwrap(),
            ..Default::default()
        };
        assert_eq!(s.deviation(), Percent::new(dec!(0.03)));
        assert_eq!(Sums::default().deviation(), Percent::ZERO);
    }
}
