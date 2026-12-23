//! `payroll.gph_act`: «Акт приймання-передачі виконаних робіт (наданих послуг)» for the document
//! `payroll.gph_act`.
//!
//! There is no standard form, so it carries the mandatory details of a primary document (ст. 9
//! Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};

use crate::payroll::documents::gph_act::{ESV_ROWS, GphActHeader, WORKS};
use crate::payroll::model::catalogs::gph_contract::{GphContractData, GphContractKind};
use print::data::{self, Align, Col, Table};
use print::{format, words};

use crate::hr::Employee;
use crate::print::common::{expect_document, hryvnias, source};

const ACT_TYP: &str = include_str!("../../../../../templates/gph_act.typ");

/// Form `payroll.gph_act`.
pub struct GphActForm;

impl PrintForm for GphActForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            "payroll.gph_act",
            "Акт приймання-передачі виконаних робіт (наданих послуг)",
        )
        .document(crate::payroll::documents::gph_act::GPH_ACT)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, "Акт приймання-передачі виконаних робіт")?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let f = GphActHeader::F;
        let h = GphActHeader::read_draft(&doc.header).strict()?;
        let contract = match h.contract {
            Some(c) => ctx.catalog_item_opt(&c.id())?,
            None => None,
        };
        let contract_data = match &contract {
            Some(c) => Some(c.data_draft::<GphContractData>().strict()?),
            None => None,
        };
        // Prints an act under a gig contract of a Дія Сіті resident (Закон № 1667-IX; реквізити —
        // ст. 9 Закону № 996-XIV): the parties are the resident and the gig specialist, and the
        // withholdings use the rate of the act (5 % from the month after acquiring the status,
        // пп. 170.14¹.2 ПКУ).
        let gig = contract_data
            .as_ref()
            .is_some_and(|c| c.kind == Some(GphContractKind::Gig));
        let title = if gig {
            "Акт приймання-передачі виконаних робіт (наданих послуг) за гіг-контрактом"
        } else {
            "Акт приймання-передачі виконаних робіт (наданих послуг)"
        };
        // The rate of an act saved before the field: 18 % (п. 167.1 ПКУ).
        let pdfo_rate = h
            .pdfo_rate_percent
            .map_or_else(|| "18".to_string(), |p| p.value().normalize().to_string());
        let pdfo_norm = if h.diia_preferential.is_some_and(|b| b) {
            "ПКУ п. 167.2, пп. 170.14¹.2 — спеціаліст резидента Дія Сіті"
        } else {
            "ПКУ п. 167.1"
        };
        let esv_text = if doc
            .table_draft(ESV_ROWS)
            .strict()?
            .iter()
            .any(|r| r.note.is_some())
        {
            "Єдиний внесок — мінімальний страховий внесок (нараховується резидентом, ч. 14¹ ст. 8 Закону № 2464-VI)"
        } else {
            "Єдиний внесок, 22 % (нараховується замовником, Закон № 2464-VI)"
        };
        let emp = Employee::load(ctx, &doc.header.read_req(f.employee)?.id())?;
        let info = crate::hr::PersonInfo::of(ctx, &emp)?;
        let contractor = json!({
            "fullName": emp.name,
            "code": info.rnokpp,
            "codeLabel": "РНОКПП",
            "iban": emp.iban,
        });
        let mut t = Table::new(vec![
            Col::fixed("№", 8, Align::Center),
            Col::text("Найменування робіт (послуг)", 1),
            Col::fixed("Од.", 14, Align::Center),
            Col::fixed("Кількість", 20, Align::Right),
            Col::fixed("Ціна, грн", 24, Align::Right),
            Col::fixed("Сума, грн", 26, Align::Right),
        ]);
        let mut total = Amount::ZERO;
        for (i, r) in doc.table_draft(WORKS).strict()?.into_iter().enumerate() {
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            let amount = r.amount.unwrap_or_default();
            total += amount;
            t.row(vec![
                (i + 1).to_string(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                r.name.unwrap_or_default(),
                // saturate: print: a missing or unreadable value prints as a blank cell (the document
                // was checked when posted)
                r.unit.unwrap_or_default(),
                r.qty
                    .map(|q| format::decimal(q.decimal(), 0, 3))
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .unwrap_or_default(),
                r.price
                    .map(|p| format::decimal(p.decimal(), 2, 4))
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    .unwrap_or_default(),
                format::amount(amount),
            ]);
        }
        t.bold_row(vec![
            String::new(),
            "Разом".into(),
            String::new(),
            String::new(),
            String::new(),
            format::amount(total),
        ]);
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let contract_text = contract_data
            .map(|c| {
                format!(
                    "№ {} від {}: {}",
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    c.number.unwrap_or_default(),
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    c.date.map(format::date).unwrap_or_default(),
                    // saturate: print: a missing or unreadable value prints as a blank cell (the document
                    // was checked when posted)
                    c.subject.unwrap_or_default()
                )
            })
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            .unwrap_or_default();
        let period = format!(
            "з {} по {}",
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            h.period_from.map(format::date).unwrap_or_default(),
            // saturate: print: a missing or unreadable value prints as a blank cell (the document
            // was checked when posted)
            h.period_to.map(format::date).unwrap_or_default()
        );
        // saturate: print: a missing or unreadable value prints as a blank cell (the document
        // was checked when posted)
        let amount = |v: Option<Amount>| hryvnias(v.unwrap_or_default());
        let data = json!({
            "frame": data::document_frame(ctx, doc, title),
            "title": title,
            "subtitle": if gig {
                "до гіг-контракту (Закон № 1667-IX «Про стимулювання розвитку цифрової економіки в Україні»)"
            } else {
                "до цивільно-правового договору"
            },
            "customerLabel": if gig { "Резидент Дія Сіті (замовник)" } else { "Замовник" },
            "contractorLabel": if gig { "Гіг-спеціаліст (виконавець)" } else { "Виконавець" },
            "number": doc.number,
            "date": format::date(doc.date),
            "customer": org,
            "contractor": contractor,
            "contract": contract_text,
            "period": period,
            "place": "",
            "works": t.to_json(),
            "words": words::words_uah(total),
            "withholdings": [
                [format!("Податок на доходи фізичних осіб, {pdfo_rate} % ({pdfo_norm})"), amount(h.pdfo)],
                ["Військовий збір, 5 % (п. 16¹ підрозд. 10 розд. XX ПКУ)", amount(h.military_levy)],
                ["До виплати виконавцю", amount(h.to_pay)],
                [esv_text, amount(h.esv)],
            ],
            "withholdingsNote": if gig {
                "ПДФО і військовий збір утримує резидент Дія Сіті як податковий агент з нарахованої винагороди (пп. 168.1.1, 170.14¹.1 ПКУ) і перераховує до бюджету під час її виплати (пп. 168.1.2), а якщо її не виплачено — у місячний строк (пп. 168.1.5 ПКУ)."
            } else {
                "ПДФО і військовий збір утримує замовник як податковий агент з нарахованої винагороди (пп. 168.1.1 ПКУ) і перераховує до бюджету під час її виплати (пп. 168.1.2), а якщо її не виплачено — у місячний строк (пп. 168.1.5 ПКУ)."
            },
            "signatures": [
                data::signature(if gig { "Від резидента Дія Сіті" } else { "Від Замовника" }, "Керівник", &org.director_name),
                data::signature(if gig { "Гіг-спеціаліст" } else { "Виконавець" }, "", &engine::kernel::SignatoryName::of(&emp.name)),
            ],
        });
        Ok(source(ACT_TYP, data, data::document_file_name(title, doc)))
    }
}
