//! «Інвентаризаційний опис товарів у цінах продажу» (`retail.inventory_list`) of `retail.inventory`
//! (Положення про інвентаризацію активів та зобов'язань, наказ Мінфіну від 02.09.2014 № 879; a
//! store kept at sale prices is counted at sale prices). No standard form of the inventory list of
//! goods at sale prices is approved (unverified), so the list is the store's own form with the
//! details that the Положення requires.

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;
use print::words::{self, Gender};

use crate::documents::codes::RETAIL_INVENTORY;
use crate::documents::retail_inventory::count_rows;
use crate::documents::retail_inventory::{InventoryHeader, InventoryTables};
use crate::print::common::{
    DOC_TEMPLATE, Form, Summary, approval, document, info, item_text, line, section, source,
    store_mvo, store_text,
};
use engine::typed::FieldSet;
use print::data::PersonLine;

fn order_text(doc: &Document) -> Result<String> {
    let h = InventoryHeader::read_draft(&doc.header).strict()?;
    // saturate: a draft without the order number prints blank
    let n = h.order_number.unwrap_or_default();
    let d = h.order_date;
    if n.trim().is_empty() && d.is_none() {
        return Ok(String::new());
    }
    Ok(format!(
        "наказом (розпорядженням) № {} від {}",
        if n.trim().is_empty() {
            "______".into()
        } else {
            n
        },
        d.map(format::date)
            .unwrap_or_else(|| "«____» ____________ 20____ р.".into())
    ))
}

/// Code of «Інвентаризаційний опис товарів у цінах продажу».
pub const INVENTORY_LIST: &str = "retail.inventory_list";

/// «Інвентаризаційний опис товарів у цінах продажу» (`retail.inventory`).
pub struct InventoryList;

impl PrintForm for InventoryList {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            INVENTORY_LIST,
            "Інвентаризаційний опис товарів у цінах продажу",
        )
        .document(RETAIL_INVENTORY)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Інвентаризаційний опис товарно-матеріальних цінностей";
        let doc = document(input, title)?;
        let store = crate::print::common::store_of(ctx, doc)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::text("Найменування", 2),
            Col::center("Номенкл. номер"),
            Col::center("Од."),
            Col::number("Ціна"),
            Col::number("Фактично: кількість"),
            Col::number("Фактично: сума"),
            Col::number("За обліком: кількість"),
            Col::number("За обліком: сума"),
        ]);
        t.numbers = true;
        let rows = count_rows(ctx, doc, &store)?;
        let (mut qty_a, mut sale_a, mut sale_b) = (Qty::ZERO, Amount::ZERO, Amount::ZERO);
        for (i, r) in rows.iter().enumerate() {
            let item = item_text(ctx, r.item)?;
            // saturate: a row not counted yet prints its book value (no difference)
            let actual = r.sale_actual.unwrap_or(r.sale_book);
            // saturate: a row not counted yet adds no actual quantity
            qty_a += r.qty_actual.unwrap_or_default();
            sale_a += actual;
            sale_b += r.sale_book;
            t.row(vec![
                (i + 1).to_string(),
                item.name,
                item.code,
                item.unit,
                if store.item_accounting {
                    format::price(r.price)
                } else {
                    String::new()
                },
                // saturate: a row not counted yet prints a blank actual quantity
                r.qty_actual.map(format::qty).unwrap_or_default(),
                format::amount(actual),
                if store.item_accounting {
                    format::qty(r.qty_book)
                } else {
                    String::new()
                },
                format::amount(r.sale_book),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            if store.item_accounting {
                format::qty(qty_a)
            } else {
                String::new()
            },
            format::amount(sale_a),
            String::new(),
            format::amount(sale_b),
        ]);
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let commission = doc.table(InventoryTables::F.commission)?;
        let members = print::commission::members_of(ctx, &commission, doc.date)?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(data::signatory_signature(
            "Матеріально відповідальна особа",
            mvo.as_ref(),
        ));
        let mut form = Form::new(data::document_frame(ctx, doc, title), org.clone(), title);
        form.approval = Some(approval(&org));
        form.subtitle = Some("товари в магазині (у цінах продажу)".into());
        form.number = Some(doc.number.clone());
        form.date = Some(format::date_long(doc.date));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Матеріально відповідальна особа",
                PersonLine::of(mvo.as_ref()).to_string(),
            ),
            ("Підстава", order_text(doc)?),
            ("Дата початку інвентаризації", format::date(doc.date)),
        ]);
        form.statement = Some(format!(
            "РОЗПИСКА. До початку інвентаризації всі видаткові та прибуткові документи на товари здано в бухгалтерію, \
             і всі товари, що надійшли під мою відповідальність, оприбутковано, а ті, що вибули, — списано. \
             {}.",
            print::commission::opening(&members, mvo.as_ref(), &order_text(doc)?)
        ));
        form.sections = vec![section(None, &t, vec![])];
        form.summaries = Some(vec![Summary::new(
            "Підсумки опису",
            vec![
                line("Порядкових номерів", count_with_words(rows.len())?),
                line(
                    "Фактично на суму",
                    format!(
                        "{} грн ({})",
                        format::amount(sale_a),
                        words::words_uah(sale_a)
                    ),
                ),
            ],
        )]);
        form.closing_statement = Some("Усі товари, пойменовані в цьому інвентаризаційному описі, комісією перевірено в натурі в моїй присутності та внесено в опис, у зв'язку з чим претензій до інвентаризаційної комісії не маю. Товари, перелічені в описі, перебувають на моєму відповідальному зберіганні.".into());
        form.signatures = signatures;
        source(
            DOC_TEMPLATE,
            &form.landscape(),
            data::document_file_name("Інвентаризаційний опис", doc),
        )
    }
}

/// `3 (три)`: a count of lines in figures and words.
fn count_with_words(n: usize) -> Result<String> {
    Ok(format!(
        "{} ({})",
        format::int(i64::try_from(n).map_err(Error::internal)?),
        words::number_in_words(
            u64::try_from(n).map_err(Error::internal)?,
            Gender::Masculine
        )
    ))
}
