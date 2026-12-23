//! «Бухгалтерська довідка» `retail.markup_note` of the report `retail.markup_calc`: the calculation
//! of the average trade markup percentage (П(С)БО 9 «Запаси», п. 22). It is the primary document
//! that the closing entries of the markup are based on (a бухгалтерська довідка records the
//! calculation with the mandatory details of ст. 9 Закону № 996-XIV and Положення № 88, п. 2.3).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use crate::print::common::{
    Form, REPORT_TEMPLATE, Section, amount_text, cell, info, report_input, source,
};
use crate::reports::retail_markup_calc::{
    COST, MARKUP_END, MARKUP_IN, MARKUP_OTHER, MARKUP_START, NAME, RATE, REALIZED, STOCK_END,
    STOCK_IN, STOCK_OTHER, STOCK_START, WRITTEN_OFF,
};
use crate::reports::{MARKUP_CALC, StoreMonthParams};
use engine::typed::ReportParams;

/// Code of the form «Бухгалтерська довідка» with the markup calculation.
pub const MARKUP_NOTE: &str = "retail.markup_note";

/// «Бухгалтерська довідка: розрахунок середнього відсотка торгової націнки».
pub struct MarkupNote;

impl PrintForm for MarkupNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            MARKUP_NOTE,
            "Бухгалтерська довідка: розрахунок середнього відсотка торгової націнки",
        )
        .report(MARKUP_CALC)
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Бухгалтерська довідка";
        let (params, result) = report_input(input, title)?;
        let p = StoreMonthParams::from_params(params)?;
        let period = p.period;
        let org = ctx.organization(&p.org.id(), period.last_day())?;
        let keys = [
            (STOCK_START.key(), "Т поч"),
            (MARKUP_START.key(), "ТН поч"),
            (STOCK_IN.key(), "Т надх"),
            (MARKUP_IN.key(), "ТН надх"),
            (STOCK_OTHER.key(), "Т інше вибуття"),
            (MARKUP_OTHER.key(), "ТН інше вибуття"),
            (REALIZED.key(), "Т реалізації"),
            (STOCK_END.key(), "Т кін"),
        ];
        let mut cols = vec![Col::text("Магазин (товар)", 2)];
        cols.extend(keys.iter().map(|(_, l)| Col::number(l)));
        cols.extend([
            Col::number("K, %"),
            Col::number("ТН реалізації"),
            Col::number("Собівартість реалізованих"),
            Col::number("ТН кін"),
        ]);
        let mut t = Table::new(cols);
        t.numbers = true;
        for row in result.all_rows() {
            let mut cells = vec![cell(row, NAME.key())];
            cells.extend(keys.iter().map(|(k, _)| amount_text(row, k)));
            cells.push(cell(row, RATE.key()));
            cells.push(amount_text(row, WRITTEN_OFF.key()));
            cells.push(amount_text(row, COST.key()));
            cells.push(amount_text(row, MARKUP_END.key()));
            if row.style == RowStyle::Group {
                t.bold_row(cells);
            } else {
                t.row(cells);
            }
        }
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mut form = Form::new(
            data::report_frame(title, &format::period(period), true),
            org.clone(),
            title,
        )
        .landscape();
        form.subtitle = Some(format!(
            "розрахунок середнього відсотка торгової націнки за {}",
            format::period(period)
        ));
        form.info = info(&[(
            "Підстава",
            "НП(С)БО 9 «Запаси», п. 22 (наказ Мінфіну від 20.10.1999 № 246)".to_string(),
        )]);
        let (markup, goods) = (engine::acc::TRADE_MARKUP, engine::acc::GOODS_IN_RETAIL);
        form.statement = Some(format!(
            "Середній відсоток торгової націнки K = ТН / (Т кін + Т реалізації), де ТН = ТН поч + ТН надх − ТН інше вибуття (кредитове сальдо {markup} до списання), \
                          Т кін — продажна вартість залишку (дебетове сальдо {goods}), Т реалізації — продажна вартість реалізованих товарів. \
                          Торгова націнка на реалізовані товари ТН реалізації = Т реалізації × K; її сторно списує крок закриття місяця «Розрахунок і списання торгової націнки» (проводки — у журналі закриття місяця). \
                          Собівартість реалізованих товарів = Т реалізації − ТН реалізації."
        ));
        form.sections = vec![Section::table(&t)];
        form.signatures = vec![
            data::signature("Склав", "Бухгалтер", &engine::kernel::SignatoryName::BLANK),
            data::signature("Перевірив", "Головний бухгалтер", &org.accountant_name),
        ];
        source(
            REPORT_TEMPLATE,
            &form,
            format!(
                "Бухгалтерська довідка — торгова націнка {}",
                format::period(period)
            ),
        )
    }
}
