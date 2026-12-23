//! Print forms of the accounting registers: «Регістр обліку (наказ № 356)» for the
//! journals and statements (`register_356`, `journal_order`) and «Головна книга» (book form of
//! `general_ledger`, a page per account).
//!
//! Norms: Методичні рекомендації по застосуванню регістрів бухгалтерського обліку, наказ МФУ від
//! 29.12.2000 № 356 — п. 4 (регістри складаються щомісяця і підписуються виконавцем і головним
//! бухгалтером), п. 10–12 (Головна книга, сторінка на рахунок), п. 16 (формат А3), п. 19–22
//! (Журнал 1 з відомостями 1.1–1.3). Обов'язкові реквізити регістрів (п. 3 абз. 2 у ред. наказу
//! МФУ від 21.07.2021 № 408): назва форми, найменування підприємства, період, одиниця виміру,
//! посади, прізвища і підписи осіб, які склали регістр; суми — у гривнях і копійках (п. 3 абз. 3);
//! власні регістри підприємства мають ті самі обов'язкові реквізити (п. 17 абз. 2).

use engine::prelude::*;
use engine::report::journal::register_period;
use serde::Serialize;

use crate::data::{self, Frame, Signature, Table};
use crate::generic::{ReportTable, report_table_on};

/// Code of «Регістр обліку (наказ № 356)».
pub const ACCOUNTING_REGISTER_356: &str = "accounting_register_356";
/// Code of «Головна книга» (book).
pub const GENERAL_LEDGER_BOOK: &str = "general_ledger_book";

const REGISTER_TYP: &str = include_str!("../typ/register356.typ");

/// «Журнал 3, розділ I» → «ЖУРНАЛ 3, розділ I»: the first word in capitals, as on the forms.
fn form_title(title: &str) -> String {
    match title.split_once(' ') {
        Some((first, rest)) => format!("{} {rest}", first.to_uppercase()),
        None => title.to_uppercase(),
    }
}

/// The part of a register subtitle after the organization and the period (the accounts and the
/// norm), printed under the title.
fn subtitle_note(subtitle: &str) -> String {
    subtitle
        .split_once("; ")
        .map(|(_, rest)| rest.to_string())
        // saturate: a subtitle without a note part has an empty note
        .unwrap_or_default()
}

/// The unit of measure of a register (наказ МФУ № 356, п. 3 абз. 2, 3 у ред. наказу № 408).
pub const UNIT_LINE: &str = "Одиниця виміру: грн (суми)";

fn org_and_period(ctx: &PrintCtx<'_>, params: &Value) -> Result<(Option<Party>, Date, Date)> {
    // saturate: params that are not an object read as an empty object, and the required fields are then reported as missing
    let obj = params.as_object().cloned().unwrap_or_default();
    let from = obj.req_date("from", "Початок періоду")?;
    let to = obj.req_date("to", "Кінець періоду")?;
    let org = match obj.get_id("org")? {
        Some(id) => match ctx.catalog_item_opt(&id)? {
            Some(item) if item.catalog_type == "organization" => Some(ctx.organization(&id, to)?),
            _ => None,
        },
        None => None,
    };
    Ok((org, from, to))
}

/// The data of `register356.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RegisterData {
    frame: Frame,
    org: Option<Party>,
    title: String,
    period: String,
    unit: &'static str,
    note: String,
    sections: Vec<Section>,
    /// Set for the general ledger book: a page per account.
    #[serde(skip_serializing_if = "Option::is_none")]
    page_breaks: Option<bool>,
    closing: Vec<&'static str>,
    signatures: [Signature; 2],
}

#[derive(Serialize)]
struct Section {
    title: Option<String>,
    table: Table,
    empty: bool,
}

/// Builds a register section with its table fitted to the page; `landscape` means the official form
/// is landscape.
fn section(title: Option<String>, result: &ReportResult, landscape: bool) -> (Section, bool, bool) {
    let ReportTable {
        table,
        landscape,
        a3,
    } = report_table_on(result, landscape);
    (
        Section {
            title,
            table,
            empty: result.rows.is_empty(),
        },
        landscape,
        a3,
    )
}

fn signatures(org: &Option<Party>) -> [Signature; 2] {
    let accountant = org
        .as_ref()
        .map(|o| o.accountant_name.clone())
        // saturate: a register without an organization prints an empty name for the chief
        // accountant
        .unwrap_or_default();
    [
        Signature::new("Виконавець", "", &kernel::SignatoryName::BLANK),
        Signature::new("Головний бухгалтер", "", &accountant),
    ]
}

/// «Регістр обліку (наказ № 356)»: the register with the organization, the title in capitals,
/// the month, the two-tier table, the signatures of the executor and the chief accountant; a
/// journal ends with «ЖУРНАЛ ЗАКІНЧЕНО» and the date of the transfer to the general ledger.
/// Журнал 1 is printed together with its statements 1.1–1.3 (п. 19–20).
pub struct AccountingRegister356;

impl PrintForm for AccountingRegister356 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ACCOUNTING_REGISTER_356, "Регістр обліку (наказ № 356)")
            .report("register_356")
            .report("journal_order")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report {
            code,
            params,
            result,
        } = input
        else {
            return Err(Error::internal(format!(
                "друкована форма «{ACCOUNTING_REGISTER_356}» друкує лише звіти"
            )));
        };
        let (org, from, to) = org_and_period(ctx, params)?;
        let title = form_title(&result.title);
        // The official forms of the journals (Журнал 1–7, журнал-ордер) are landscape: a column per
        // corresponding account (наказ МФУ № 356, п. 17: форми журналів — додатки до рекомендацій).
        // Журнал 1 is printed with its statements on the same pages, so they are landscape too.
        let journal = result.title.starts_with("Журнал");
        let (main, mut landscape, mut a3) = section(None, result, journal);
        let mut sections = vec![main];
        // Журнал 1 with the statements 1.1–1.3 of the same period (розділи бланка)
        if code == "register_356" && params.get("form").and_then(Value::as_str) == Some("ZH1") {
            for form in ["V1_1", "V1_2", "V1_3"] {
                let mut p = params.clone();
                p["form"] = json!(form);
                let r = ctx.app().report("register_356")?.run(ctx, &p)?;
                if r.rows.is_empty() {
                    continue;
                }
                let (s, l, big) = section(Some(form_title(&r.title)), &r, journal);
                landscape |= l;
                a3 |= big;
                sections.push(s);
            }
        }
        let closing: Vec<&str> = if journal {
            vec![
                "ЖУРНАЛ ЗАКІНЧЕНО «____» ______________ 20____ р.",
                "У Головній книзі суми оборотів відображено «____» ______________ 20____ р.",
            ]
        } else {
            Vec::new()
        };
        let period = register_period(from, to);
        let file_name = format!("{} {}", result.title, period.trim_end_matches('.'));
        let signatures = signatures(&org);
        let data = RegisterData {
            frame: Frame::report(&result.title, &period, landscape).a3(a3),
            org,
            title,
            period,
            unit: UNIT_LINE,
            note: subtitle_note(&result.subtitle),
            sections,
            page_breaks: None,
            closing,
            signatures,
        };
        data::source(REGISTER_TYP, &data, file_name)
    }
}

/// Builds the print source of the enterprise's own register from a report, in the layout of
/// «Регістр обліку (наказ № 356)», with `note` (the norm the register is kept under) below the
/// title. Under наказ МФУ № 356, п. 17 абз. 2, own registers carry the mandatory details of the Law
/// and the recommendations: the title, the organization, the period, the unit of measure, and the
/// positions, names and signatures of the persons who drew them up (п. 3 абз. 2; ч. 4 ст. 9 Закону
/// № 996-XIV). It serves module forms whose reports this crate does not know
/// (`vat.register_credit_documents`, the register of п. 201.11-1 ПКУ).
pub fn own_register(
    ctx: &PrintCtx<'_>,
    params: &Value,
    result: &ReportResult,
    note: &str,
) -> Result<PrintSource> {
    let (org, from, to) = org_and_period(ctx, params)?;
    let (main, landscape, a3) = section(None, result, false);
    let period = register_period(from, to);
    let file_name = format!("{} {}", result.title, period.trim_end_matches('.'));
    let signatures = signatures(&org);
    let data = RegisterData {
        frame: Frame::report(&result.title, &period, landscape).a3(a3),
        org,
        title: form_title(&result.title),
        period,
        unit: UNIT_LINE,
        note: note.to_string(),
        sections: vec![main],
        page_breaks: None,
        closing: Vec::new(),
        signatures,
    };
    data::source(REGISTER_TYP, &data, file_name)
}

/// «Головна книга»: a page per synthetic account (п. 12). With an `account` parameter it prints
/// that account's page; without it, the pages of every balance-sheet account with a balance or
/// turnovers in the period, in chart order.
pub struct GeneralLedgerBook;

impl PrintForm for GeneralLedgerBook {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            GENERAL_LEDGER_BOOK,
            "Головна книга (по сторінці на рахунок)",
        )
        .report("general_ledger")
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal(format!(
                "друкована форма «{GENERAL_LEDGER_BOOK}» друкує лише звіти"
            )));
        };
        let (org, from, to) = org_and_period(ctx, params)?;
        let period = register_period(from, to);
        let mut pages: Vec<(String, ReportResult)> = Vec::new();
        if params
            .get("account")
            .and_then(Value::as_str)
            .is_some_and(|a| !a.is_empty())
        {
            pages.push((result.title.clone(), result.clone()));
        } else {
            for row in &result.rows {
                let Some(account) = row.cells.get("row").and_then(Value::as_str) else {
                    continue;
                };
                let mut p = params.clone();
                p["account"] = json!(account);
                let r = ctx.app().report("general_ledger")?.run(ctx, &p)?;
                pages.push((r.title.clone(), r));
            }
        }
        let mut landscape = false;
        let mut a3 = false;
        let mut sections = Vec::new();
        for (title, r) in &pages {
            // «Головна книга за рахунком 36 «…»» → «РАХУНОК 36 «…»»
            let caption = title
                .strip_prefix("Головна книга за рахунком ")
                .map(|rest| format!("РАХУНОК {rest} · {period}"))
                .unwrap_or_else(|| title.clone());
            let (s, l, big) = section(Some(caption), r, false);
            landscape |= l;
            a3 |= big;
            sections.push(s);
        }
        let file_name = format!("Головна книга {}", period.trim_end_matches('.'));
        let signatures = signatures(&org);
        let data = RegisterData {
            frame: Frame::report("Головна книга", &period, landscape).a3(a3),
            org,
            title: "ГОЛОВНА КНИГА".to_string(),
            period,
            unit: UNIT_LINE,
            note: "Наказ Мінфіну № 356, п. 10–12".to_string(),
            sections,
            page_breaks: Some(true),
            closing: Vec::new(),
            signatures,
        };
        data::source(REGISTER_TYP, &data, file_name)
    }
}
