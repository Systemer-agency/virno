//! «Накладна на внутрішнє переміщення (повернення з магазину)» `retail.return_waybill` of
//! `retail.transfer_out`.

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_TRANSFER_OUT;
use crate::documents::retail_transfer_out::out_lines;
use crate::documents::retail_transfer_out::{Target, TransferOutHeader};
use crate::model::catalogs::Store;
use crate::model::policy::RetailPolicy;
use crate::print::common::{
    DOC_TEMPLATE, Form, document, info, item_text, section, source, store_mvo, store_of, store_text,
};
use engine::core_catalogs::WarehouseData;
use engine::kinds::Warehouse;
use engine::typed::{FieldSet, Kind};

/// Code of «Накладна на внутрішнє переміщення (повернення з магазину)».
pub const RETURN_WAYBILL: &str = "retail.return_waybill";

/// «Накладна на внутрішнє переміщення (повернення з магазину)» (`retail.transfer_out`).
pub struct ReturnWaybill;

impl PrintForm for ReturnWaybill {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            RETURN_WAYBILL,
            "Накладна на внутрішнє переміщення (повернення з магазину)",
        )
        .document(RETAIL_TRANSFER_OUT)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Накладна на внутрішнє переміщення";
        let doc = document(input, title)?;
        let store = store_of(ctx, doc)?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let mut form = Form::document(ctx, doc, title)?;
        let h = TransferOutHeader::read_draft(&doc.header).strict()?;
        let to = match h.warehouse_to {
            Some(w) => ctx.catalog_item(&w.id())?,
            None => CatalogItem::new(Warehouse::CODE, ""),
        };
        let to_store = match (h.warehouse_to, h.target) {
            (Some(w), Some(Target::Store)) => Store::by_warehouse(ctx, w)?,
            _ => None,
        };
        let lines = out_lines(ctx, doc, &store, &policy, to_store.as_ref())?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Товар", 2),
            Col::center("Од."),
            Col::number("Кількість"),
            Col::number("Сума в цінах продажу"),
            Col::number("Торгова націнка"),
            Col::number("Собівартість"),
        ]);
        t.numbers = true;
        let (mut s, mut m, mut c) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for (i, l) in lines.iter().enumerate() {
            let item = item_text(ctx, Some(l.item))?;
            s += l.sale;
            m += l.markup;
            c += l.cost;
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.unit,
                format::qty(l.qty),
                format::amount(l.sale),
                format::amount(l.markup),
                format::amount(l.cost),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            format::amount(s),
            format::amount(m),
            format::amount(c),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let receiver = match &to_store {
            Some(ts) => store_mvo(ctx, ts, doc.date)?,
            None => engine::people::signatory_of(
                ctx,
                to.data_draft::<WarehouseData>().strict()?.responsible,
                doc.date,
            )?,
        };
        form.subtitle = Some("повернення товарів з магазину".into());
        form.info = info(&[
            ("Відправник", format!("магазин {}", store_text(&store))),
            (
                "Отримувач",
                match &to_store {
                    Some(ts) => format!("магазин {}", store_text(ts)),
                    None => format!("склад «{}»", to.name),
                },
            ),
        ]);
        form.sections = vec![section(None, &t, vec![])];
        form.words = Some(words::words_uah(c));
        form.words_label = Some("Усього за собівартістю".into());
        form.signatures = vec![
            data::signatory_signature("Відпустив (матеріально відповідальна особа)", mvo.as_ref()),
            data::signatory_signature("Прийняв", receiver.as_ref()),
        ];
        source(
            DOC_TEMPLATE,
            &form,
            data::document_file_name("Накладна на повернення з магазину", doc),
        )
    }
}
