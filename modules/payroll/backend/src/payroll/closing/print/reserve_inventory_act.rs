//! «Акт інвентаризації забезпечення виплат відпусток», a print form of the December «Закриття
//! місяця» document. It shows, by employee, the calculation of the reserve needed on 31.12 and
//! compares it with the balance of 471; this is the basis of the correction posted by the closing
//! step `payroll.vacation_reserve`.
//!
//! The data come from the table that the step stored with the closing (`Diagnostic::table`, code
//! [`INVENTORY_TABLE`]) and are not recalculated on the day of printing: the act shows what was
//! posted. A month without the inventory (not December, or reopened) has nothing to print and says
//! so.
//!
//! Norms: Положення про інвентаризацію № 879 (z1365-14), розд. III п. 8.1, 8.2: the year-end
//! vacation provision with ESV is set «за розрахунком, який базується на кількості днів
//! невикористаної працівниками підприємства щорічної відпустки та середньоденній оплаті праці
//! працівників»; п. 8.6: the act includes the provision «разом із відповідними розрахунками, а
//! також відповідні суми за даними бухгалтерського обліку»; розд. II п. 14–19: the commission draws
//! up the act and all its members sign it, with a mark that the calculations were checked; розд. IV
//! п. 1–3: the results are recorded on the basis of the commission's protocol approved by the head.
//! No standard form of this act is approved (наказ Мінфіну № 572 has none for provisions), so the
//! form keeps the mandatory details of ст. 9 ч. 2 Закону № 996-XIV: the title, the date, the
//! enterprise, the content and the amount of the operation, the positions and names of the
//! responsible persons, their signatures.

use engine::closing::document::{MONTH_CLOSING, MonthClosingHeader};
use engine::closing::journal;
use engine::prelude::*;
use engine::typed::TypedRow;
use print::data::{self, Col, Table};
use print::{format, words};

use crate::payroll::closing::payroll_vacation_reserve::{
    INVENTORY_TABLE, RESERVE_ACCOUNT, STEP_CODE,
};

/// Code of the form.
pub const RESERVE_INVENTORY_ACT: &str = "payroll.vacation_reserve_inventory_act";

const TITLE: &str = "Акт інвентаризації забезпечення виплат відпусток";

const TEMPLATE: &str = include_str!("../../../../templates/vacation_reserve_inventory_act.typ");

/// «Акт інвентаризації забезпечення виплат відпусток».
pub struct ReserveInventoryAct;

/// The inventory table stored with the closing of the document's month.
fn stored_table(ctx: &PrintCtx<'_>, doc: &Document, period: Period) -> Result<DiagnosticTable> {
    let steps = journal(ctx, &doc.org, period, period)?
        .into_iter()
        .find(|j| j.doc_id == Some(doc.id))
        .map(|j| j.steps)
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default();
    steps
        .iter()
        .filter(|s| s.code == STEP_CODE)
        .flat_map(|s| s.diagnostics.iter())
        .find_map(|d| d.table.clone().filter(|t| t.code == INVENTORY_TABLE))
        .ok_or_else(|| {
            Error::business(format!(
                "У закритті {} немає інвентаризації забезпечення виплат відпусток: її проводить закриття грудня (Положення № 879 розд. III п. 8.2), коли в обліковій політиці увімкнено забезпечення виплат відпусток і місяць закрито",
                period.label_ua()
            ))
        })
}

/// A cell of the stored table in the column `key`.
fn cell<'t>(t: &'t DiagnosticTable, row: &'t [Option<String>], key: &str) -> &'t str {
    t.columns
        .iter()
        .position(|c| c.key == key)
        .and_then(|i| row.get(i))
        .and_then(|c| c.as_deref())
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or("")
}

fn money(text: &str) -> String {
    text.parse::<Amount>()
        .map(format::amount)
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

fn exact(text: &str) -> String {
    text.parse::<Decimal>()
        .map(|d| format::decimal(d, 2, 6))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

fn rate(text: &str) -> String {
    text.parse::<Decimal>()
        .map(|d| format!("{} %", format::decimal(d * Decimal::ONE_HUNDRED, 0, 2)))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

fn days(text: &str) -> String {
    text.parse::<Decimal>()
        .map(|d| format::decimal(d, 0, 2))
        // saturate: print: a missing or unreadable value prints as a blank cell (the document was
        // checked when posted)
        .unwrap_or_default()
}

/// Form data.
pub fn act_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<Value> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let period = doc
        .header
        .read(MonthClosingHeader::F.period)?
        .unwrap_or_else(|| Period::of(doc.date));
    let stored = stored_table(ctx, doc, period)?;
    let on = period.last_day();

    let mut t = Table::new(vec![
        Col::center("№"),
        Col::text("Працівник, табельний номер", 5),
        Col::center("Рахунок витрат"),
        Col::number("Основна, дн."),
        Col::number("Додаткові, дн."),
        Col::number("На дітей, дн."),
        Col::number("Разом, дн."),
        Col::text("Робочі роки (залишок днів)", 7),
        Col::text("Розрахунковий період", 4),
        Col::number("Заробіток, грн"),
        Col::number("Календ. дні"),
        Col::number("Середньоденна, грн"),
        Col::number("Оплата днів, грн"),
        Col::number("ЄСВ, %"),
        Col::number("ЄСВ, грн"),
        Col::number("Забезпечення, грн"),
    ])
    .size(70);
    for (i, row) in stored.rows.iter().enumerate() {
        let c = |k: &str| cell(&stored, row, k);
        t.row(vec![
            (i + 1).to_string(),
            format!("{} ({})", c("employee"), c("tabNumber")),
            c("account").to_string(),
            days(c("annual")),
            days(c("additional")),
            days(c("children")),
            days(c("days")),
            c("years").to_string(),
            c("period").to_string(),
            money(c("earnings")),
            days(c("calendarDays")),
            exact(c("daily")),
            money(c("pay")),
            rate(c("esvRate")),
            money(c("esv")),
            money(c("need")),
        ]);
    }
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    let total = |k: &str| stored.totals.get(k).map(String::as_str).unwrap_or("");
    t.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        String::new(),
        days(total("annual")),
        days(total("additional")),
        days(total("children")),
        days(total("days")),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        money(total("pay")),
        String::new(),
        money(total("esv")),
        money(total("need")),
    ]);
    t.fit_width(data::LANDSCAPE_WIDTH_MM);
    // saturate: print: a missing or unreadable value prints as a blank cell (the document was
    // checked when posted)
    let need: Amount = total("need").parse().unwrap_or(Amount::ZERO);

    // The comparison with the ledger (п. 8.6): the correction the step posted on 31.12.
    let entries: Vec<StoredGlEntry> = if doc.status == DocStatus::Posted {
        ctx.recorder_entries(&doc.id)?
            .into_iter()
            .filter(|e| e.source == STEP_CODE && e.entry.content.starts_with("Інвентаризація"))
            .collect()
    } else {
        Vec::new()
    };
    let correction: Amount = entries.iter().map(|e| e.entry.amount).sum();
    let balance = need - correction;
    let mut posted = Table::new(vec![
        Col::text("Дебет", 2),
        Col::text("Кредит", 2),
        Col::number("Сума, грн"),
        Col::text("Зміст операції", 5),
    ]);
    for e in &entries {
        posted.row(vec![
            e.entry.dr.to_string(),
            e.entry.cr.to_string(),
            format::amount(e.entry.amount),
            e.entry.content.clone(),
        ]);
    }
    posted.fit_width(data::LANDSCAPE_WIDTH_MM);

    let mut frame = data::document_frame(ctx, doc, TITLE);
    frame["landscape"] = json!(true);
    Ok(json!({
        "frame": frame,
        "title": TITLE,
        "number": doc.number,
        "date": format::date_long(on),
        "subtitle": format!("станом на {}", format::date(on)),
        "org": org,
        "approve": {"position": data::head_position(&org), "name": org.director_name.clone()},
        "info": [
            ["Об'єкт інвентаризації", format!("субрахунок {RESERVE_ACCOUNT} «Забезпечення виплат відпусток» (з відрахуваннями на загальнообов'язкове державне соціальне страхування)")],
            ["Підстава", "наказ (розпорядження) про проведення інвентаризації від «____» ______________ 20____ р. № ________".to_string()],
            ["Метод розрахунку", "невикористані дні щорічних відпусток (основної і додаткових) × середньоденна заробітна плата (Порядок № 100, без округлення) × (1 + ставка ЄСВ); сума забезпечення працівника округлюється до копійки (Положення № 879, розд. III п. 8.2)".to_string()],
        ],
        "table": t.to_json(),
        "need": format::amount(need),
        "balance": format::amount(balance),
        "correction": format::amount(correction.abs()),
        "correctionLabel": if correction.is_negative() {
            "Надлишок забезпечення, що сторнується"
        } else {
            "Сума донарахування забезпечення"
        },
        "posted": if entries.is_empty() { Value::Null } else { posted.to_json() },
        "needWords": words::words_uah(need),
        "commission": [
            data::signature("Голова комісії", "", &engine::kernel::SignatoryName::BLANK),
            data::signature("Член комісії", "", &engine::kernel::SignatoryName::BLANK),
            data::signature("Член комісії", "", &engine::kernel::SignatoryName::BLANK),
        ],
        "checked": [
            data::signature("Розрахунки перевірив", "Головний бухгалтер", &org.accountant_name),
        ],
        "protocol": "Результати інвентаризації відображаються в обліку на підставі протоколу інвентаризаційної комісії № ________ від «____» ______________ 20____ р., затвердженого керівником (Положення № 879, розд. IV п. 1–3).",
    }))
}

impl PrintForm for ReserveInventoryAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(RESERVE_INVENTORY_ACT, TITLE)
            .document(MONTH_CLOSING)
            .landscape()
    }

    /// Applies only to a closing whose step stored the inventory (December with the reserve on):
    /// for the other months the form is not offered (`print.form.list {document}`) and is rejected
    /// (1004).
    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        let Some(period) = doc.header.read(MonthClosingHeader::F.period)? else {
            return Ok(false);
        };
        Ok(period.month() == 12 && stored_table(ctx, doc, period).is_ok())
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "акт інвентаризації забезпечення друкується з документа «Закриття місяця»",
            ));
        };
        let data = act_data(ctx, doc)?;
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(TITLE, doc),
        ))
    }
}
