//! «Журнал обліку подорожніх листів» (`fuel.waybill_journal`): a row per posted waybill of the
//! period, with the drill-down to the waybill. `withoutAct` keeps only the waybills that no posted
//! write-off act lists yet (the signal «Подорожні листи без акта списання ПММ» of «Склад» opens the
//! journal this way).

use engine::accounting::reports::PeriodParams;
use engine::accounting::reports::params::read;
use engine::core_catalogs::Vehicle;
use engine::kinds::Employee;
use engine::people::EMPLOYED_ON;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{
    FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, TypedRow,
};

use super::{name_of, qty, waybills};
use crate::domain::norms::{Km, Odometer};
use crate::queries::waybills::in_writeoff_acts;

/// The code of the report (the drill-down of «Витрата палива: норма і факт»).
pub const CODE: &str = "fuel.waybill_journal";

/// The parameters: the period, a vehicle, a driver and «only without an act».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct WaybillJournalParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Транспортний засіб")]
    pub vehicle: Option<Ref<Vehicle>>,
    #[field(
        label = "Водій",
        choice(EMPLOYED_ON.by_field(PeriodParams::F.to.name()).soft())
    )]
    pub driver: Option<Ref<Employee>>,
    #[field(
        label = "Лише без акта списання ПММ",
        hint = "Подорожні листи, яких немає в жодному проведеному акті списання ПММ",
        default_value(json!(false))
    )]
    pub without_act: bool,
}

/// A row of the journal: a posted waybill.
#[derive(TypedReportRow, Debug, Clone, PartialEq)]
pub struct JournalRow {
    #[column(label = "Номер")]
    pub number: String,
    #[column(label = "Дата")]
    pub date: Date,
    #[column(label = "Транспортний засіб")]
    pub vehicle: String,
    #[column(label = "Водій")]
    pub driver: String,
    #[column(label = "Одометр при виїзді")]
    pub odometer_out: Odometer,
    #[column(label = "Одометр при поверненні")]
    pub odometer_in: Odometer,
    #[column(label = "Пробіг, км")]
    pub km: Km,
    // The fuel in the tank at departure and at return: states, shown at zero too.
    #[column(label = "Залишок при виїзді, л", state)]
    pub fuel_out: Qty,
    #[column(label = "Заправлено, л")]
    pub refuel_qty: Option<Qty>,
    #[column(label = "Залишок при поверненні, л", state)]
    pub fuel_in: Qty,
    #[column(label = "За нормою, л")]
    pub norm_qty: Option<Qty>,
    #[column(label = "Фактично, л")]
    pub actual_qty: Option<Qty>,
    #[column(label = "Перевитрата, л")]
    pub over_norm_qty: Option<Qty>,
    #[column(label = "Економія, л")]
    pub economy_qty: Option<Qty>,
}

/// A flow cell: a zero quantity is left blank.
pub(super) fn flow(q: Qty) -> Option<Qty> {
    (!q.is_zero()).then_some(q)
}

/// «Журнал обліку подорожніх листів».
pub struct WaybillJournal;

impl Report for WaybillJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CODE, "Журнал обліку подорожніх листів")
            .params(WaybillJournalParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: WaybillJournalParams = read(params)?;
        let (from, to) = p.period.range()?;
        let mut docs = waybills(ctx, p.period.org(), (from, to), p.vehicle, p.driver)?;
        if p.without_act {
            let covered = in_writeoff_acts(ctx, &p.period.org(), from)?;
            docs.retain(|w| !covered.contains(&w.doc.id));
        }
        let mut r = ReportResult::new(
            "Журнал обліку подорожніх листів",
            period_subtitle(from, to),
            JournalRow::columns(),
        );
        let f = JournalRow::F;
        let mut km_total = Km::ZERO;
        for w in &docs {
            let h = &w.header;
            // saturate: a blank mileage counts as none
            let km = h.mileage.unwrap_or_default().normalized();
            km_total += km;
            let row = JournalRow {
                number: w.doc.number.clone(),
                date: w.doc.date,
                vehicle: name_of(ctx, h.vehicle.map(|v| v.id()))?,
                driver: name_of(ctx, h.driver.map(|d| d.id()))?,
                // saturate: a blank odometer reading shows as zero
                odometer_out: h.odometer_out.unwrap_or_default().normalized(),
                // saturate: a blank odometer reading shows as zero
                odometer_in: h.odometer_in.unwrap_or_default().normalized(),
                km,
                fuel_out: qty(h.fuel_out),
                refuel_qty: flow(qty(h.refuel_qty)),
                fuel_in: qty(h.fuel_in),
                norm_qty: flow(qty(h.norm_qty)),
                actual_qty: flow(qty(h.actual_qty)),
                over_norm_qty: flow(qty(h.over_norm_qty)),
                economy_qty: flow(qty(h.economy_qty)),
            };
            r.rows.push(ReportRow::of(0, &row).drill_row(
                f.number.name(),
                &[f.date.name()],
                &Drill::document(w.doc.id),
            ));
        }
        r.totals.write(f.km, km_total);
        Ok(r)
    }
}
