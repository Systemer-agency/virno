//! The printed copy of «Річний перерахунок частки ПДВ (п. 199.4 ПКУ)»: an accountant's statement
//! (ст. 9 Закону № 996-XIV: the document's name and date, the enterprise, the content and measures
//! of the operation, the positions and signatures of the responsible persons) with the year's share
//! (table 1 of Д5) and the recalculation by consolidated tax invoices (table 2 of Д5). The return
//! carries the same figures in annex Д5 (J0215726).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use engine::typed::FieldSet;
use kernel::VatCreditCoef;

use super::{RECALC_ROWS, SHARE_RECALC, ShareRecalcHeader};

pub const SHARE_RECALC_FORM: &str = "vat.share_recalculation";

const TEMPLATE: &str = include_str!("../../../../templates/vat_share_recalculation.typ");

pub struct ShareRecalculationForm;

fn percent(s: &str) -> String {
    match s.trim().parse::<Decimal>() {
        Ok(d) => format::decimal(d, 2, 2),
        // saturate: a share that is not a number prints blank
        Err(_) => String::new(),
    }
}

impl PrintForm for ShareRecalculationForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            SHARE_RECALC_FORM,
            "Бухгалтерська довідка: перерахунок частки ПДВ",
        )
        .document(SHARE_RECALC)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Річний перерахунок частки ПДВ» друкується з документа",
            ));
        };
        let title = "Бухгалтерська довідка";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = ShareRecalcHeader::read_draft(&doc.header).strict()?;
        // saturate: a draft without the year prints 0
        let year = h.year.map(|y| y.get()).unwrap_or(0);
        let share_text =
            // saturate: no share: blank
            |s: Option<VatCreditCoef>| percent(&s.map(|s| s.to_string()).unwrap_or_default());
        let mut t = Table::new(vec![
            Col::text("Зведена ПН (тип 08, код 2)", 4),
            Col::center("Ставка"),
            Col::number("ПДВ придбань"),
            Col::number("Частка, за якою нараховано, %"),
            Col::number("Нараховано ПЗ"),
            Col::number("ПЗ за фактичною часткою"),
            Col::number("Коригування обсягу"),
            Col::number("Коригування ПЗ"),
        ])
        .numbers();
        for r in doc.table(RECALC_ROWS)? {
            let invoice = match r.tax_invoice {
                Some(id) => ctx.repr(&id.id().to_string())?,
                None => String::new(),
            };
            t.row(vec![
                invoice,
                // saturate: a row without a rate prints blank
                format!("{} %", r.vat_rate.unwrap_or_default()),
                format::amount(r.purchase_vat),
                share_text(r.applied_share),
                format::amount(r.charged_vat),
                format::amount(r.recalc_vat),
                format::amount(r.base_delta),
                format::amount(r.vat_delta),
            ]);
        }
        let head = vec![
            json!(["Підприємство", org.full_name.clone()]),
            json!([org.code_label.clone(), org.code.clone()]),
            json!(["ІПН платника ПДВ", org.ipn.clone()]),
            json!([
                "Документ",
                format!("{} від {}", doc.number, format::date(doc.date))
            ]),
            json!([
                "Зміст операції",
                format!(
                    "Перерахунок частки використання товарів / послуг в оподатковуваних операціях за підсумками {year} року і коригування податкових зобов'язань за п. 199.1 ПКУ (п. 199.4, 199.5 ПКУ)"
                )
            ]),
        ];
        let share = vec![
            json!([
                "Загальний обсяг постачання (графа 4)",
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(h.total_volume.unwrap_or(Amount::ZERO))
            ]),
            json!([
                "Оподатковувані операції (графа 5)",
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(h.taxable_volume.unwrap_or(Amount::ZERO))
            ]),
            json!([
                "Частка в оподатковуваних операціях, % (графа 6)",
                share_text(h.actual_share)
            ]),
            json!([
                "Частка в неоподатковуваних операціях, % (графа 7)",
                share_text(h.untaxed_share)
            ]),
        ];
        let summary = vec![json!([
            "Разом коригування податкових зобов'язань (р. 4.1.1–4.3.1 декларації за грудень)",
            // saturate: a blank field of a draft prints as zero, as the form shows it
            format::amount(h.vat_delta.unwrap_or(Amount::ZERO))
        ])];
        let frame = data::document_frame(ctx, doc, title);
        let data = json!({
            "frame": frame,
            "title": format!("Бухгалтерська довідка № {} від {}: перерахунок частки ПДВ за {year} рік (п. 199.4 ПКУ)", doc.number, format::date(doc.date)),
            "head": head,
            "share": share,
            "rows": t.to_json(),
            "summary": summary,
            "signatures": print::generic::responsible_signatures(&org),
            "note": "Проводки: Дт 949 Кт 641 (ПДВ) на суму коригування; зменшення — червоним сторно. Розрахунки коригування до зведених ПН реєструються в ЄРПН; результат перерахунку — у рядках 4.1.1–4.3.1 і додатку 5 (Д5) декларації за останній період року (п. 199.5 ПКУ).",
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name("Перерахунок частки ПДВ", doc),
        ))
    }
}
