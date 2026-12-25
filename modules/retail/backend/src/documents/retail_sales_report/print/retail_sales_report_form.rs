//! «Звіт про роздрібні продажі» (`retail.sales_report_form`) of `retail.sales_report`: the store's
//! own form with the details of the fiscal report (sales and returns, totals by forms of payment
//! and by VAT rates).

use engine::prelude::*;
use engine::vat::VatRate;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::documents::retail_sales_report::{
    LineKind, Payments, ZLine, ZReportHeader, compute, day_payments, is_split, tax_groups,
};
use crate::model::catalogs::Store;
use crate::print::common::{
    DOC_TEMPLATE, Form, amount_cell, document, info, item_text, section, source, store_mvo,
    store_text,
};
use engine::typed::FieldSet;

/// Code of «Звіт про роздрібні продажі».
pub const SALES_REPORT_FORM: &str = "retail.sales_report_form";

/// «Звіт про роздрібні продажі».
pub struct SalesReportForm;

/// The part of a Z-report a table shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Sales,
    Returns,
}

/// The table of sales or returns. The rate prints as its value's label («Без ПДВ — продавець не є
/// платником ПДВ», not the code). «Облікова вартість» and «Відхилення (знижки)» are columns for a
/// store at sale prices (the goods' sale price against the check amount). A store at cost has no
/// sale price for its goods, and a service has none anywhere, so their cells are blank instead of
/// showing the whole amount as a discount.
fn lines_table(ctx: &PrintCtx<'_>, lines: &[&ZLine], part: Part, store: &Store) -> Result<Table> {
    let returns = part == Part::Returns;
    let at_sale_prices = store.at_sale_prices;
    let mut cols = vec![
        Col::center("№"),
        Col::text("Товар", 2),
        Col::center("УКТЗЕД"),
        Col::number("Кількість"),
        Col::number("Сума з ПДВ"),
        Col::center("Ставка"),
        Col::number("ПДВ"),
    ];
    if at_sale_prices {
        cols.push(Col::number("Облікова вартість"));
    }
    if returns {
        cols.push(Col::center("Дата продажу"));
    } else if at_sale_prices {
        cols.push(Col::number("Відхилення (знижки)"));
    }
    let mut t = Table::new(cols);
    t.numbers = true;
    let (mut amount, mut vat, mut sale) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for (i, l) in lines.iter().enumerate() {
        let item = item_text(ctx, l.item)?;
        let name = if l.item.is_none() && !l.name.is_empty() {
            l.name.clone()
        } else {
            item.name
        };
        amount += l.amount.amount();
        vat += l.vat;
        sale += l.sale;
        let mut row = vec![
            (i + 1).to_string(),
            name,
            l.uktzed.clone(),
            format::qty_or_blank(l.qty),
            format::amount(l.amount.amount()),
            l.rate.label().to_string(),
            amount_cell(l.vat),
        ];
        if at_sale_prices {
            row.push(amount_cell(l.sale));
        }
        if returns {
            // saturate: a return without the sale date prints blank
            row.push(l.sale_date.map(format::date).unwrap_or_default());
        } else if at_sale_prices {
            row.push(if l.service {
                String::new()
            } else {
                amount_cell(l.sale - l.amount.amount())
            });
        }
        t.row(row);
    }
    let mut total = vec![
        String::new(),
        "Разом".into(),
        String::new(),
        String::new(),
        format::amount(amount),
        String::new(),
        amount_cell(vat),
    ];
    if at_sale_prices {
        total.push(amount_cell(sale));
    }
    if returns || at_sale_prices {
        total.push(String::new());
    }
    t.bold_row(total);
    t.fit_width(data::LANDSCAPE_WIDTH_MM);
    Ok(t)
}

impl PrintForm for SalesReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(SALES_REPORT_FORM, "Звіт про роздрібні продажі")
            .document(RETAIL_SALES_REPORT)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let title = "Звіт про роздрібні продажі";
        let doc = document(input, title)?;
        let store = crate::print::common::store_of(ctx, doc)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let lines = compute(ctx, doc, Some(&store), payer)?;
        let sales: Vec<&ZLine> = lines.iter().filter(|l| l.kind == LineKind::Sale).collect();
        let returns: Vec<&ZLine> = lines.iter().filter(|l| l.kind != LineKind::Sale).collect();
        let mut sections = Vec::new();
        let t = lines_table(ctx, &sales, Part::Sales, &store)?;
        sections.push(section(Some("Продажі"), &t, vec![]));
        if !returns.is_empty() {
            let t = lines_table(ctx, &returns, Part::Returns, &store)?;
            sections.push(section(Some("Повернення"), &t, vec![]));
        }
        let pay = Payments::of(doc)?;
        let mut forms = Table::new(vec![
            Col::text("Форма оплати", 2),
            Col::number("Продажі"),
            Col::number("Повернення"),
            Col::number("Разом"),
        ]);
        for (label, s, r) in [
            ("Готівка", pay.sales_cash, pay.returns_cash),
            ("Платіжна картка", pay.sales_card, pay.returns_card),
            ("Інша форма оплати", pay.sales_other, pay.returns_other),
        ] {
            forms.row(vec![
                label.into(),
                format::amount(s),
                format::amount(r),
                format::amount(s - r),
            ]);
        }
        forms.bold_row(vec![
            "Разом".into(),
            format::amount(pay.sales()),
            format::amount(pay.returns()),
            format::amount(pay.sales() - pay.returns()),
        ]);
        if !pay.sales_rounding.is_zero() || !pay.returns_rounding.is_zero() {
            // Постанова НБУ № 25 п. 5: the sums before and after the rounding
            let due = pay.sales() - pay.sales_rounding;
            let returned = pay.returns() - pay.returns_rounding;
            for (label, s, r) in [
                (
                    "у тому числі заокруглення готівки",
                    pay.sales_rounding,
                    pay.returns_rounding,
                ),
                ("Сума чеків до заокруглення", due, returned),
            ] {
                forms.row(vec![
                    label.into(),
                    format::amount(s),
                    format::amount(r),
                    format::amount(s - r),
                ]);
            }
        }
        forms.fit_width(data::LANDSCAPE_WIDTH_MM);
        sections.push(section(Some("Підсумки за формами оплати"), &forms, vec![]));
        // A shift across the end of a day, booked by the days of its checks.
        if is_split(doc) {
            let mut days = Table::new(vec![
                Col::center("День чеків"),
                Col::number("Продажі: готівка"),
                Col::number("Продажі: картка"),
                Col::number("Продажі: інша форма"),
                Col::number("Повернення"),
                Col::number("Разом"),
                Col::number("ПДВ"),
            ]);
            for (day, p) in day_payments(doc)? {
                let vat: Amount = lines
                    .iter()
                    .filter(|l| l.day == day)
                    .map(|l| {
                        if l.kind == LineKind::Sale {
                            l.vat
                        } else {
                            -l.vat
                        }
                    })
                    .sum();
                days.row(vec![
                    format::date(day),
                    format::amount(p.sales_cash),
                    format::amount(p.sales_card),
                    format::amount(p.sales_other),
                    format::amount(p.returns()),
                    format::amount(p.sales() - p.returns()),
                    amount_cell(vat),
                ]);
            }
            days.fit_width(data::LANDSCAPE_WIDTH_MM);
            sections.push(
                section(Some("Розбивка за днями чеків"), &days, vec![]).note(
                    "Виручка, ПДВ і вибуття товарів відображено датою чеків — податкові зобов'язання виникають у день продажу (п. 187.1 «б» ПКУ), ПН за щоденними підсумками складається на кожен день",
                ),
            );
        }
        if payer {
            let groups = tax_groups(doc)?;
            let mut taxes = Table::new(vec![
                Col::text("Ставка ПДВ", 2),
                Col::number("Продажі з ПДВ"),
                Col::number("ПДВ продажів"),
                Col::number("Повернення з ПДВ"),
                Col::number("ПДВ повернень"),
            ]);
            let mut rates: Vec<VatRate> = lines.iter().map(|l| l.rate).collect();
            rates.sort();
            rates.dedup();
            for rate in rates {
                let s: Vec<&ZLine> = lines.iter().filter(|l| l.rate == rate).collect();
                let sg: Amount = s
                    .iter()
                    .filter(|l| l.kind == LineKind::Sale)
                    .map(|l| l.amount.amount())
                    .sum();
                let sv: Amount = s
                    .iter()
                    .filter(|l| l.kind == LineKind::Sale)
                    .map(|l| l.vat)
                    .sum();
                let rg: Amount = s
                    .iter()
                    .filter(|l| l.kind != LineKind::Sale)
                    .map(|l| l.amount.amount())
                    .sum();
                let rv: Amount = s
                    .iter()
                    .filter(|l| l.kind != LineKind::Sale)
                    .map(|l| l.vat)
                    .sum();
                taxes.row(vec![
                    rate.label().to_string(),
                    format::amount(sg),
                    amount_cell(sv),
                    amount_cell(rg),
                    amount_cell(rv),
                ]);
            }
            taxes.fit_width(data::LANDSCAPE_WIDTH_MM);
            let note = if groups.is_empty() {
                "ПДВ розраховано від суми за ставкою (у Z-звіті не вказано фіскальних підсумків за податковими групами)"
            } else {
                "ПДВ — фіскальні підсумки Z-звіту за податковими групами, розподілені між рядками пропорційно сумі"
            };
            sections.push(section(Some("Підсумки за ставками ПДВ"), &taxes, vec![]).note(note));
        }
        let mvo = store_mvo(ctx, &store, doc.date)?;
        let h = ZReportHeader::read_draft(&doc.header).strict()?;
        let opened = h
            .shift_opened_at
            .clone()
            // saturate: a blank field of a draft prints blank
            .unwrap_or_default()
            .replace('T', " ");
        let closed = h
            .shift_closed_at
            .clone()
            // saturate: a blank field of a draft prints blank
            .unwrap_or_default()
            .replace('T', " ");
        let mut form = Form::new(data::document_frame(ctx, doc, title), org.clone(), title);
        form.number = Some(doc.number.clone());
        form.date = Some(format::date_long(doc.date));
        form.info = info(&[
            ("Магазин", store_text(&store)),
            (
                "Фіскальний номер ПРРО",
                // saturate: a draft without a fiscal number prints blank
                h.prro_fiscal_number.clone().unwrap_or_default(),
            ),
            (
                "Фіскальний номер Z-звіту",
                // saturate: a draft without a fiscal number prints blank
                h.z_fiscal_number.clone().unwrap_or_default(),
            ),
            (
                "Зміна",
                // saturate: a draft without the shift prints blank
                h.shift_number.map(|n| n.to_string()).unwrap_or_default(),
            ),
            (
                "Зміну відкрито / закрито",
                if opened.is_empty() && closed.is_empty() {
                    String::new()
                } else {
                    format!("{opened} — {closed}")
                },
            ),
            (
                "Службове внесення / видача",
                format!(
                    "{} / {}",
                    // saturate: a blank service deposit prints zero, as the Z-report prints it
                    format::amount(h.service_in.unwrap_or_default()),
                    // saturate: a blank service payout prints zero, as the Z-report prints it
                    format::amount(h.service_out.unwrap_or_default())
                ),
            ),
        ]);
        form.sections = sections;
        form.words = Some(words::words_uah(pay.sales() - pay.returns()));
        form.words_label = Some("Виручка за мінусом повернень".into());
        form.signatures = vec![
            data::signatory_signature("Матеріально відповідальна особа (касир)", mvo.as_ref()),
            data::signature(
                "Перевірив",
                "Бухгалтер",
                &engine::kernel::SignatoryName::BLANK,
            ),
        ];
        source(
            DOC_TEMPLATE,
            &form.landscape(),
            data::document_file_name(title, doc),
        )
    }
}
