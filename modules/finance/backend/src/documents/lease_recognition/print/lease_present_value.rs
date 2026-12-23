//! «Розрахунок теперішньої вартості орендних платежів» (`finance.lease_present_value`) is the
//! default print form of «Отримання в оренду» (`finance.lease_recognition`; НП(С)БО 14 розд. II
//! п. 1), with the mandatory details of ст. 9 Закону № 996-XIV: the title, number and date, the
//! organization, the contract, the payments with their discount factors and present values, the
//! recognized amount (the lesser of the fair value and the present value), also in words, and the
//! signatures. For an operating lease it prints the value of the object on the off-balance account
//! 01.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::lease_recognition::{RECOGNITION, RecognitionHeader, Recognized};
use crate::model::contract;
use crate::model::fin_kind::FinKind;
use crate::print::common::{contract_info, num, signatures};
use crate::queries::lease_measure::lease_measure;

/// The data of the template `lease_present_value.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LeaseData<'a> {
    frame: Value,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    info: Vec<(String, String)>,
    rows: Value,
    totals: Vec<(String, String)>,
    words: String,
    words_label: &'a str,
    note: String,
    signatures: Value,
}

/// Code of the form.
pub const LEASE_PV_PRINT: &str = "finance.lease_present_value";

const LEASE_TEMPLATE: &str = include_str!("../../../../templates/lease_present_value.typ");

pub struct LeasePresentValue;

/// The lessee's initial direct costs on 152 of the contract's object: the debits of 152 by the
/// object from the start of the recognition year up to `to` (or the recognition date, if later),
/// except the recognition itself (against the liability account).
pub fn initial_direct_costs(
    read: &dyn PostingReads,
    doc: &Document,
    c: &contract::FinContract,
    to: Date,
) -> Result<Amount> {
    let Some(asset) = c.terms.asset else {
        return Ok(Amount::ZERO);
    };
    let assets_in = engine::acc::FIXED_ASSET_ACQUISITION.code();
    if read.account(assets_in)?.is_none() {
        return Ok(Amount::ZERO);
    }
    let from = kernel::dates::first_day_of_year(doc.date);
    let to = to.max(doc.date);
    let mut q = CorrQuery::new(assets_in, from, to);
    q.sub_filter[0] = Some(asset.id().to_string());
    Ok(read
        .corr_turnovers_by_subconto(&doc.org, &q)?
        .iter()
        .filter(|r| !r.corr.starts_with(c.terms.account.as_str()))
        .map(|r| r.dr)
        .sum())
}

impl PrintForm for LeasePresentValue {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            LEASE_PV_PRINT,
            "Розрахунок теперішньої вартості орендних платежів",
        )
        .document(RECOGNITION)
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "розрахунок друкується з документа «Отримання в оренду»",
            ));
        };
        let title = "Розрахунок теперішньої вартості орендних платежів";
        let org = ctx.organization(&doc.org, doc.date)?;
        let read = ctx.read();
        let h = RecognitionHeader::read_draft(&doc.header).strict()?;
        let c = match h.contract {
            Some(r) => contract::load(&read, &r.id())?,
            None => None,
        };
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let recognized = h.amount.unwrap_or_default();
        let mut info: Vec<(String, String)> = Vec::new();
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Дата платежу"),
            num("Платіж"),
            num("Коефіцієнт дисконтування"),
            num("Теперішня вартість"),
        ]);
        let mut totals: Vec<(String, String)> = Vec::new();
        // For a finance lease, the amount of the document is in the currency of the contract (it is
        // converted into Дт 152 Кт 531). For an operating one it is in hryvnias: the card's
        // «Вартість об'єкта за договором (рахунок 01)», posted to 01 as it is (НП(С)БО 14 розд. II
        // п. 4).
        let mut in_words = words::words_uah(recognized);
        let mut words_label = "Вартість об'єкта на рахунку 01";
        let mut note = String::new();
        if let Some(c) = &c {
            info = contract_info(ctx, c);
            if let Recognized::Finance(amount) = Recognized::of(c, recognized) {
                in_words = words::words(amount);
                words_label = "Визнано активом і зобов'язанням";
                let m = lease_measure(&c.terms)?;
                for p in &m.payments {
                    t.row(vec![
                        p.n.to_string(),
                        format::date(p.date),
                        format::amount(p.payment),
                        format::decimal(p.factor.decimal(), 6, 6),
                        format::amount(p.present_value),
                    ]);
                }
                t.bold_row(vec![
                    String::new(),
                    "Разом".into(),
                    format::amount(m.minimum_payments),
                    String::new(),
                    format::amount(m.present_value),
                ]);
                totals.push((
                    "Мінімальні орендні платежі".into(),
                    format::amount(m.minimum_payments),
                ));
                totals.push(("Теперішня вартість".into(), format::amount(m.present_value)));
                if let Some(fv) = m.fair_value {
                    totals.push(("Справедлива вартість об'єкта".into(), format::amount(fv)));
                }
                totals.push(("Визнано (менша з двох)".into(), format::amount(recognized)));
                // НП(С)БО 14 розд. II п. 1 абз. 2 (ред. наказу № 468, з 07.02.2023): the lessee's
                // initial direct costs raise the value of the asset. «Надходження необоротних
                // активів» books them on 152 of the object, and they are commissioned together with
                // it.
                let direct = initial_direct_costs(&read, doc, c, read.today())?;
                if direct.is_positive() {
                    totals.push((
                        "Первісні прямі витрати орендаря (рахунок 152 за об'єктом)".into(),
                        format::amount(direct),
                    ));
                    totals.push((
                        "Вартість активу (визнано + прямі витрати)".into(),
                        format::amount(recognized + direct),
                    ));
                }
                totals.push((
                    "Фінансові витрати за весь строк".into(),
                    format::amount(m.minimum_payments - recognized),
                ));
                info.push((
                    "Ставка дисконтування".into(),
                    format!(
                        "{} % річних ({} % на місяць)",
                        format::decimal(m.rate.value(), 0, 4),
                        format::decimal(m.monthly_rate.value(), 0, 6)
                    ),
                ));
                // The recognition entry of the document (Дт 152 Кт 531), from its entries.
                let recognition = Correspondence::document_selected(ctx, doc, |e| {
                    e.cr == engine::acc::FINANCE_LEASE_LIABILITIES.code()
                })?;
                note = "НП(С)БО 14 «Оренда», розд. II п. 1: об'єкт фінансової оренди й зобов'язання визнаються за найменшою з оцінок — справедливою вартістю активу або теперішньою вартістю суми мінімальних орендних платежів; ставка дисконтування — ставка орендодавця, якщо її неможливо визначити, — ставка можливого запозичення орендаря.".to_string();
                if !recognition.is_empty() {
                    note = format!("{note} Проводка: {}.", recognition.codes());
                }
            } else {
                totals.push((
                    "Вартість об'єкта за договором (рахунок 01)".into(),
                    format::amount(recognized),
                ));
                note = "Об'єкт операційної оренди обліковується на позабалансовому рахунку 01 «Орендовані необоротні активи» за вартістю, вказаною в договорі.".into();
            }
        }
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let rows = if c
            .as_ref()
            .is_some_and(|c| c.kind == FinKind::LeaseInFinance)
        {
            t.to_json()
        } else {
            Value::Null
        };
        let data = LeaseData {
            frame: data::document_frame(ctx, doc, title),
            title,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            info,
            rows,
            totals,
            words: in_words,
            words_label,
            note,
            signatures: signatures(&org),
        };
        Ok(PrintSource::new(
            LEASE_TEMPLATE,
            serde_json::to_value(&data)?,
            data::document_file_name(title, doc),
        ))
    }
}
