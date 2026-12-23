//! «Товарний звіт» `retail.goods_report_form` of the report `retail.goods_report`: the store's
//! report on the movement of goods at sale prices with the documents attached (its typical form
//! is not approved, unverified).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use crate::model::catalogs::Store;
use crate::print::common::{
    Form, REPORT_TEMPLATE, Section, amount_text, cell, info, report_input, source, store_mvo,
    store_text,
};
use crate::reports::retail_goods_report::{AMOUNT, DATE, DOCUMENT, MARKUP, PARTNER};
use crate::reports::{GOODS_REPORT, OneStorePeriodParams};
use engine::typed::ReportParams;
use print::data::PersonLine;

fn date_text(row: &ReportRow, key: &str) -> String {
    match row
        .cells
        .get(key)
        .and_then(Value::as_str)
        // saturate: a cell that is not a date prints blank
        .and_then(|s| s.parse::<Date>().ok())
    {
        Some(d) => format::date(d),
        None => String::new(),
    }
}

/// Code of the form «Товарний звіт».
pub const GOODS_REPORT_FORM: &str = "retail.goods_report_form";

/// «Товарний звіт» of a store for a period.
pub struct GoodsReportForm;

impl PrintForm for GoodsReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(GOODS_REPORT_FORM, "Товарний звіт").report(GOODS_REPORT)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Товарний звіт";
        let (params, result) = report_input(input, title)?;
        let p = OneStorePeriodParams::from_params(params)?;
        let (org_id, from, to) = (p.period.org(), p.period.from, p.period.to);
        let org = ctx.organization(&org_id, to)?;
        let store = Store::load(ctx, &org_id, &p.store, OneStorePeriodParams::F.store.name())?;
        let mut t = Table::new(vec![
            Col::center("Дата"),
            Col::text("Документ", 2),
            Col::text("Від кого отримано / кому відпущено", 2),
            Col::number("Сума в цінах продажу"),
            Col::number("У т. ч. торгова націнка"),
        ]);
        t.numbers = true;
        let mut docs = 0usize;
        for row in result.all_rows() {
            let bold = row.style != RowStyle::Normal;
            if row.level > 0 {
                docs += 1;
            }
            let cells = vec![
                date_text(row, DATE.key()),
                cell(row, DOCUMENT.key()),
                cell(row, PARTNER.key()),
                amount_text(row, AMOUNT.key()),
                amount_text(row, MARKUP.key()),
            ];
            if bold {
                t.bold_row(cells);
            } else {
                t.row(cells);
            }
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, to)?;
        let mut form = Form::new(
            data::report_frame(title, &format::date_range(from, to), false),
            org.clone(),
            title,
        );
        form.subtitle = Some(format!("за {}", format::date_range(from, to)));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
        ]);
        form.sections = vec![Section::table(&t)];
        form.closing_statement = Some(format!(
            "Додаток: документів — {docs}. Звіт з документами прийняв і перевірив бухгалтер."
        ));
        form.signatures = vec![
            data::signatory_signature("Матеріально відповідальна особа", mvo.as_ref()),
            data::signature(
                "Звіт прийняв і перевірив",
                "Бухгалтер",
                &engine::kernel::SignatoryName::BLANK,
            ),
        ];
        source(
            REPORT_TEMPLATE,
            &form,
            format!(
                "Товарний звіт {} {}",
                store.name,
                format::date_range(from, to)
            ),
        )
    }
}
