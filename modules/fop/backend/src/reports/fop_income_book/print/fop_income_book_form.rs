//! «Книга обліку доходів» `fop.income_book_form`, пп. 296.1.1 ПКУ (a free form; the columns of
//! наказ № 579): prints the report `fop.income_book` for any year.

use engine::prelude::*;
use engine::report::{Params, params_object};
use engine::typed::FieldSet;
use serde::Serialize;

use crate::reports::params::YearParams;

/// The data for the template of the book.
#[derive(Serialize)]
struct BookPrint<'a> {
    frame: Value,
    title: &'a str,
    subtitle: String,
    info: Vec<Value>,
    lines: Value,
    note: &'a str,
    signatures: Vec<Value>,
}
use print::data::{self, Col, Table};
use print::format;

use crate::print::common::payer;

const BOOK_TEMPLATE: &str = include_str!("../../../../templates/income_book.typ");

pub const INCOME_BOOK_FORM: &str = "fop.income_book_form";

/// Registers the form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.print_form(IncomeBookForm);
}

fn cell(row: &ReportRow, key: &str, amount: bool) -> String {
    match row.cells.get(key) {
        Some(Value::String(s)) if amount => s
            .parse::<Amount>()
            .map(format::amount_or_blank)
            .unwrap_or_else(|_| s.clone()),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(v) => v.to_string(),
    }
}

fn is_amount(key: &str) -> bool {
    matches!(key, "income" | "refund" | "excess" | "total" | "passive")
}

/// «Книга обліку доходів».
pub struct IncomeBookForm;

impl PrintForm for IncomeBookForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(INCOME_BOOK_FORM, "Книга обліку доходів")
            .report("fop.income_book")
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal(
                "«Книга обліку доходів» друкується зі звіту",
            ));
        };
        let p = params_object(params)?;
        let org = Params(&p).org()?;
        let year = YearParams::read_draft(&p)
            .strict()?
            .year
            .ok_or_else(|| Error::field("year", "Вкажіть рік"))?;
        // The last day of the book's year: a year that is not a year is an error of the params,
        // never replaced by a year of the program's choosing.
        let not_a_year = || Error::field("year", format!("Рік «{year}» не є роком"));
        let year_of = i32::try_from(year).map_err(|_| not_a_year())?;
        let date = kernel::Year::new(year_of)
            .map_err(|_| not_a_year())?
            .last_day();
        let (name, info) = payer(ctx, &org, date)?;
        let mut t = Table::new(vec![
            Col::short("Дата"),
            Col::number("Сума доходу, грн"),
            Col::number("Повернення коштів (передоплати), грн"),
            Col::number("Дохід за ставкою 15 %, грн"),
            Col::number("Усього дохід (2 + 3 + 4), грн"),
            Col::text("Первинні документи", 2),
            Col::text("Контрагент", 1),
            Col::number("Довідково: пасивні доходи, грн"),
        ])
        .numbers();
        let keys = [
            "date",
            "income",
            "refund",
            "excess",
            "total",
            "documents",
            "counterparty",
            "passive",
        ];
        for row in &result.rows {
            let cells: Vec<String> = keys.iter().map(|k| cell(row, k, is_amount(k))).collect();
            if row.style == RowStyle::Total {
                t.bold_row(cells);
            } else {
                t.row(cells);
            }
            for c in &row.children {
                t.level_row(
                    1,
                    false,
                    keys.iter().map(|k| cell(c, k, is_amount(k))).collect(),
                );
            }
        }
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let title = "Книга обліку доходів";
        let subtitle = format!("за {year} рік");
        let mut frame = data::report_frame(title, &subtitle, true);
        frame["landscape"] = json!(true);
        let data = serde_json::to_value(BookPrint {
            frame,
            title,
            subtitle,
            info,
            lines: t.to_json(),
            note: "Облік доходів ведеться в довільній формі шляхом помісячного відображення (п. 296.1 абз. 1 ПКУ); записи підтверджуються первинними документами. Пасивні доходи (п. 292.1 ПКУ) наведено довідково й до доходу не включено.",
            signatures: vec![data::signature("Фізична особа — підприємець", "", &name)],
        })?;
        Ok(PrintSource::new(
            BOOK_TEMPLATE,
            data,
            format!("Книга обліку доходів {year}"),
        ))
    }
}
