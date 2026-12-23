//! «Бухгалтерська довідка-розрахунок розподілу загальновиробничих витрат» is the default form of
//! the report `production.overhead_allocation_sheet`: the primary document of the overhead closing
//! entries (ст. 9 Закону № 996-XIV; Положення № 88 п. 2.3), with the report's table and the
//! signatures «Склав (бухгалтер)», «Перевірив (головний бухгалтер)».

use engine::prelude::*;
use print::data;

use crate::print::common::ReportNote;
use crate::reports::overhead_allocation_sheet::{
    ALLOCATED, AMOUNT, BASE, BEHAVIOR, CAPACITY, NAME, OverheadSheetParams, UNALLOCATED,
};
use crate::reports::{OVERHEAD_SHEET, read_params};

pub const OVERHEAD_NOTE: &str = "production.overhead_note";
const TEMPLATE: &str = include_str!("../../../../templates/report_note.typ");

pub struct OverheadNote;

impl PrintForm for OverheadNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            OVERHEAD_NOTE,
            "Бухгалтерська довідка-розрахунок розподілу загальновиробничих витрат",
        )
        .report(OVERHEAD_SHEET)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal("довідка друкується зі звіту"));
        };
        let p: OverheadSheetParams = read_params(params)?;
        let org = ctx.organization(&p.month.org.id(), ctx.today())?;
        // The date of composition is a mandatory detail of a primary document (Закон № 996-XIV
        // ст. 9 ч. 2; Положення № 88 п. 2.4). It is the last day of the month, the date of the
        // closing entries that the note substantiates.
        let date = p.month.period.last_day();
        let keys = [
            NAME.key(),
            BEHAVIOR.key(),
            AMOUNT.key(),
            BASE.key(),
            ALLOCATED.key(),
            UNALLOCATED.key(),
            CAPACITY.key(),
        ];
        let title = "Бухгалтерська довідка-розрахунок розподілу загальновиробничих витрат";
        let note = ReportNote::of(
            result,
            title,
            date,
            &org,
            &keys,
            "Змінні загальновиробничі витрати розподілено повністю, постійні — в межах нормальної потужності; нерозподілені постійні ЗВВ включено до собівартості реалізації (НП(С)БО 16 п. 16)",
        );
        data::source(
            TEMPLATE,
            &note,
            format!("Довідка розподілу ЗВВ {}", result.subtitle),
        )
    }
}
