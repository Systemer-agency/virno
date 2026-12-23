//! «Калькуляція фактичної собівартості продукції» is the default form of the report
//! `production.cost_sheet`: the report's table and the signatures «Склав (бухгалтер)» and
//! «Перевірив (головний бухгалтер)», in landscape.

use engine::prelude::*;
use print::data;

use crate::print::common::ReportNote;
use crate::reports::production_cost_sheet::{
    ACTUAL, ALLOCATED, CLOSE_WIP, COSTS, CostSheetParams, DEVIATION, DEVIATION_PCT, NAME, OPEN_WIP,
    PLANNED_UNIT, QTY, REDUCTIONS, UNIT_COST,
};
use crate::reports::{COST_SHEET, read_params};

pub const COST_CALCULATION: &str = "production.cost_calculation";
const TEMPLATE: &str = include_str!("../../../../templates/report_note.typ");

pub struct CostCalculation;

impl PrintForm for CostCalculation {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            COST_CALCULATION,
            "Калькуляція фактичної собівартості продукції",
        )
        .report(COST_SHEET)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal("калькуляція друкується зі звіту"));
        };
        let p: CostSheetParams = read_params(params)?;
        let org = ctx.organization(&p.month.org.id(), ctx.today())?;
        // The date of composition is a mandatory detail of a primary document (Закон № 996-XIV
        // ст. 9 ч. 2; Положення № 88 п. 2.4). It is the last day of the month, the date of the
        // closing entries that the note substantiates.
        let date = p.month.period.last_day();
        let keys = [
            NAME.key(),
            OPEN_WIP.key(),
            COSTS.key(),
            ALLOCATED.key(),
            REDUCTIONS.key(),
            CLOSE_WIP.key(),
            ACTUAL.key(),
            QTY.key(),
            UNIT_COST.key(),
            PLANNED_UNIT.key(),
            DEVIATION.key(),
            DEVIATION_PCT.key(),
        ];
        let note = ReportNote::of(
            result,
            &result.title,
            date,
            &org,
            &keys,
            "Фактична собівартість випуску = НЗВ на початок + витрати місяця ± розподілено на продукти − зменшення − НЗВ на кінець (НП(С)БО 16 п. 11; НП(С)БО 9 п. 21). «Розподілено на продукти» — прямі витрати підрозділу без продукту, розподілені закриттям місяця за базою підрозділу: у підсумку підрозділу дорівнює нулю",
        );
        data::source(
            TEMPLATE,
            &note,
            format!("{} {}", result.title, result.subtitle),
        )
    }
}
