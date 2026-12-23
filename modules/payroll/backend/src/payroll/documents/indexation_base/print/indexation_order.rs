//! `payroll.indexation_order`: «Наказ про встановлення базового місяця індексації» for the document
//! `payroll.indexation_base`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;

use crate::payroll::documents::indexation_base::ROWS;
use print::data::{self, Align, Col, Table};
use print::format;

use crate::hr::Employee;
use crate::payroll::print::common::OrderData;
use crate::print::common::expect_document;

/// Form `payroll.indexation_order`.
pub struct IndexationOrder;

impl PrintForm for IndexationOrder {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "payroll.indexation_order",
            "Наказ про встановлення базового місяця індексації",
        )
        .document(crate::payroll::documents::indexation_base::INDEXATION_DOC)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Наказ про встановлення базового місяця індексації")?;
        let mut d = OrderData::new("Наказ про встановлення базового місяця індексації", true);
        d.subject = "про встановлення базового місяця для обчислення індексу споживчих цін".into();
        let mut t = Table::new(vec![
            Col::text("Працівник", 1),
            Col::fixed("Базовий місяць", 30, Align::Center),
            Col::fixed("Фіксована величина, грн", 34, Align::Right),
        ]);
        for r in doc.table_draft(ROWS).strict()? {
            let name = match r.employee {
                Some(e) => Employee::load(ctx, &e.id())?.name,
                None => String::new(),
            };
            t.row(vec![
                name,
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                r.base_month.map(format::period).unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                format::amount(r.fixed_amount.unwrap_or_default()),
            ]);
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        d.sections.push(json!({
            "table": t.to_json(),
            "note": "Порядок проведення індексації грошових доходів населення (постанова КМУ від 17.07.2003 № 1078), п. 4, 5: індекс споживчих цін обчислюється наростаючим підсумком з місяця, наступного за базовим.",
        }));
        d.build(ctx, doc)
    }
}
