//! «Акт про брак» is the default form of `production.defect_act` (Інструкція № 291, рахунок 24):
//! the product and the quantity, the kind of defect (final / fixable, within or above the norms),
//! the reason and the culpable person, the cost of the defect by costing articles, the materials
//! returned from the defect, and the amounts to recover and to claim. It carries the signatures of
//! the commission (three persons) and the shop head, and the director's «ЗАТВЕРДЖУЮ».
//!
//! An act posted without a planned cost is valued by the closing at the actual cost. Until then the
//! form says so instead of showing a zero cost and a negative «net loss» (Art. 9 of Law 996-XIV);
//! after the closing it prints the act's share of the valuation.

use engine::acc;
use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::DEFECT_ACT;
use crate::documents::defect_act::{
    DefectActHeader, DefectActTables, DefectKind, DefectSource, WASTE, closing_valuation,
    valued_by_closing,
};
use crate::print::common::{document, item_text, name, person_sign};

/// The «ЗАТВЕРДЖУЮ» block of the organization's head.
#[derive(Serialize)]
struct Approve {
    position: &'static str,
    name: engine::kernel::SignatoryName,
}

/// The data of the form (`templates/defect_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DefectActData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    approve: Approve,
    info: Vec<(&'a str, String)>,
    cost: Table,
    has_cost: bool,
    waste: Table,
    has_waste: bool,
    summary: Vec<(&'a str, String)>,
    words: Option<String>,
    note: String,
    signatures: Vec<Value>,
}

pub const DEFECT_ACT_FORM: &str = "production.defect_act_form";
const TITLE: &str = "Акт про брак";
const TEMPLATE: &str = include_str!("../../../../templates/defect_act.typ");

pub struct DefectActForm;

impl PrintForm for DefectActForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(DEFECT_ACT_FORM, TITLE)
            .document(DEFECT_ACT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = DefectActHeader::read_draft(&doc.header).strict()?;
        let rows = doc.table_draft(WASTE).strict()?;
        let product = item_text(ctx, h.product)?;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let qty = h.qty.unwrap_or(Qty::ZERO);
        // The cost of the defect by articles comes from the act's Дт 24 entries.
        let mut cost = Table::new(vec![
            Col::center("№"),
            Col::text("Стаття калькуляції", 2),
            Col::number("Сума, грн"),
        ]);
        let mut total = Amount::ZERO;
        let mut n = 0;
        for e in ctx.document_entries(doc)? {
            if !e.dr.starts_with(acc::PRODUCTION_DEFECTS.code()) {
                continue;
            }
            n += 1;
            let article = match (e.cr.starts_with(acc::PRODUCTION.code()), e.cr_subs.first()) {
                (true, Some(a)) if !a.is_empty() => a.clone(),
                _ => format!("Собівартість продукції (рахунок {} «{}»)", e.cr, e.cr_name),
            };
            total += e.amount;
            cost.row(vec![n.to_string(), article, format::amount(e.amount)]);
        }
        let at_closing = valued_by_closing(ctx, doc)?;
        let mut note = String::new();
        if at_closing {
            for (article, amount) in closing_valuation(ctx, doc)? {
                n += 1;
                let label = if article.is_empty() {
                    "Без статті".to_string()
                } else {
                    ctx.repr(&article)?
                };
                total += amount;
                cost.row(vec![n.to_string(), label, format::amount(amount)]);
            }
            note = if n > 0 {
                "Брак оцінено під час закриття місяця за фактичною собівартістю одиниці продукції (продукт не має планової собівартості)".into()
            } else {
                "Продукт не має планової собівартості: вартість браку визначається під час закриття місяця за фактичною собівартістю одиниці продукції".into()
            };
        }
        let pending = at_closing && n == 0;
        cost.bold_row(vec![
            String::new(),
            "Разом вартість браку".into(),
            format::amount(total),
        ]);
        cost.fit_width(data::PORTRAIT_WIDTH_MM);
        let mut waste = Table::new(vec![
            Col::center("№"),
            Col::text("Матеріали від браку", 2),
            Col::center("Од. вим."),
            Col::number("Кількість"),
            Col::number("Ціна можливого використання"),
            Col::number("Сума, грн"),
        ]);
        let mut waste_total = Amount::ZERO;
        for (i, row) in rows.iter().enumerate() {
            let it = item_text(ctx, row.item)?;
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let a = row.amount.unwrap_or(Amount::ZERO);
            waste_total += a;
            waste.row(vec![
                (i + 1).to_string(),
                it.name,
                it.unit,
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::qty(row.qty.unwrap_or(Qty::ZERO)),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::price(row.price.unwrap_or(Price::ZERO)),
                format::amount(a),
            ]);
        }
        waste.fit_width(data::PORTRAIT_WIDTH_MM);
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let recovery = h.recovery_amount.unwrap_or(Amount::ZERO);
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let claim = h.claim_amount.unwrap_or(Amount::ZERO);
        let net = total - waste_total - recovery - claim;
        let kind = match h.defect_kind {
            Some(DefectKind::Final) => "невиправний (остаточний)",
            Some(DefectKind::Fixable) | None => "виправний",
        };
        let norm = if h.within_norm == Some(true) {
            "у межах норм (технологічний) — втрати входять у собівартість продукції"
        } else {
            "понад норми — втрати списуються на собівартість реалізації (НП(С)БО 16 п. 11)"
        };
        let source = match h.source {
            Some(DefectSource::Warehouse) => "на складі готової продукції".to_string(),
            // The external defect: the claim of the buyer and the return.
            Some(DefectSource::Customer) => {
                let mut s = "покупцем (зовнішній брак)".to_string();
                if let Some(n) = h
                    .customer_claim_number
                    .as_deref()
                    .filter(|n| !n.trim().is_empty())
                {
                    s.push_str(&format!(", претензія № {}", n.trim()));
                    if let Some(d) = h.customer_claim_date {
                        s.push_str(&format!(" від {}", format::date(d)));
                    }
                }
                if let Some(ret) = doc.based_on
                    && let Some(title) = ctx.document_title(&ret)?
                {
                    s.push_str(&format!("; {title}"));
                }
                s
            }
            Some(DefectSource::Production) | None => "у виробництві".to_string(),
        };
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        let text = |v: &Option<String>| v.clone().unwrap_or_default();
        let members = print::commission::members_of(
            ctx,
            &doc.table(DefectActTables::F.commission)?,
            doc.date,
        )?;
        let mut signatures = print::commission::signatures(&members);
        signatures.push(
            person_sign(
                ctx,
                "Начальник цеху",
                "Начальник цеху",
                h.shop_head,
                doc.date,
            )?
            .to_json(),
        );
        let data = DefectActData {
            frame: Frame::document(ctx, doc, TITLE),
            title: TITLE,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            approve: Approve {
                position: data::head_position(&org),
                name: org.director_name.clone(),
            },
            info: vec![
                ("Підрозділ", name(ctx, h.division)?),
                (
                    "Продукт",
                    format!("{} (код {})", product.name, product.code),
                ),
                (
                    "Кількість бракованої продукції",
                    format!("{} {}", format::qty(qty), product.unit),
                ),
                ("Вид браку", kind.to_string()),
                ("Норма", norm.to_string()),
                ("Де виявлено", source),
                ("Причина браку", text(&h.reason)),
                ("Винна особа", name(ctx, h.culpable_person)?),
            ],
            cost,
            has_cost: n > 0,
            waste,
            has_waste: !rows.is_empty(),
            summary: vec![
                (
                    "Вартість браку",
                    if pending {
                        "визначається під час закриття місяця".to_string()
                    } else {
                        format::amount(total)
                    },
                ),
                ("Вартість матеріалів від браку", format::amount(waste_total)),
                (
                    "Підлягає утриманню з винної особи",
                    format::amount(recovery),
                ),
                ("Претензія постачальнику", format::amount(claim)),
                (
                    "Чисті втрати від браку",
                    if pending {
                        String::new()
                    } else {
                        format::amount(net)
                    },
                ),
            ],
            words: (!pending).then(|| words::words_uah(net)),
            note,
            signatures,
        };
        data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))
    }
}
