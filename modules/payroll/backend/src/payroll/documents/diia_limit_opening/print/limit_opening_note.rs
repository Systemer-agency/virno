//! `payroll.diia_limit_opening_note`: «Довідка: дохід спеціалістів Дія Сіті до початку обліку» for
//! the document `payroll.diia_limit_opening`.
//!
//! There is no standard form, so it is a statement of the accounting department with the mandatory
//! details of a document (ст. 9 Закону № 996-XIV): the specialists and their income taxed at 5 %
//! from 1 January to the start of accounting, for the annual limit (ПКУ пп. 170.14¹.3).

use engine::prelude::*;
use engine::typed::Kind;

use print::format;

use crate::payroll::documents::diia_limit_opening::{DiiaLimitOpening, ROWS};
use crate::payroll::print::common::OrderData;
use crate::print::common::expect_document;

/// The basis under the total.
const NOTE: &str = "ПКУ пп. 170.14¹.3: ставка 5 % застосовується до доходу спеціаліста, що не перевищує еквівалент 240 тисяч євро за календарний рік за курсом НБУ на 1 січня; дохід, оподаткований за ставкою 18 % у порядку пп. 170.14¹.4–170.14¹.6, до цього розміру не включається. Суми — дохід, нарахований організацією з 1 січня до початку обліку в програмі (додаток 4ДФ, ознаки 101 і 102 з податком 5 %).";

const TITLE: &str = "Довідка: дохід спеціалістів Дія Сіті до початку обліку";

/// Form `payroll.diia_limit_opening_note`.
pub struct LimitOpeningNote;

impl PrintForm for LimitOpeningNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new("payroll.diia_limit_opening_note", TITLE)
            .document(DiiaLimitOpening::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, TITLE)?;
        let mut d = OrderData::new(TITLE, false);
        d.head = false;
        d.subtitle = format!(
            "з 01.01.{} до початку обліку в програмі ({})",
            chrono::Datelike::year(&doc.date),
            format::date(doc.date)
        );
        let mut total = Amount::ZERO;
        for r in doc.table_draft(ROWS).strict()? {
            let name = match r.employee {
                Some(e) => match ctx.catalog_item_opt(&e.id())? {
                    Some(item) => item.name,
                    None => String::new(),
                },
                None => String::new(),
            };
            let amount = match r.amount {
                Some(a) => a,
                None => Amount::ZERO,
            };
            total += amount;
            d.line(&name, format::amount(amount), None);
        }
        d.line(
            "Разом дохід за ставкою ПДФО 5 %, грн",
            format::amount(total),
            Some(NOTE),
        );
        d.build(ctx, doc)
    }
}
