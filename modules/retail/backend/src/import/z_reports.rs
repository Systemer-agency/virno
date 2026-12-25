//! Import of Z-reports exported by a PRRO service.
//!
//! The input is a JSON array of reports:
//!
//! ```json
//! {"prroFiscalNumber":"4000123456","zFiscalNumber":"Z-1234","shiftNumber":17,
//!  "openedAt":"2026-11-10T08:00:00","closedAt":"2026-11-10T21:05:00",
//!  "payments":{"cash":"7200.00","card":"4800.00","other":"0.00"},
//!  "returns":{"cash":"0.00","card":"0.00","other":"0.00"},
//!  "taxes":[{"rate":"20","salesGross":"12000.00","salesVat":"2000.00","returnsGross":"0","returnsVat":"0"}],
//!  "goods":[{"sku":"A-1","name":"Товар А","qty":"70","amount":"7000.00","rate":"20"}],
//!  "returnsGoods":[], "serviceIn":"0.00", "serviceOut":"0.00"}
//! ```
//!
//! The rounding of the cash in the checks — `"rounding"` of `payments` and of `returns`, signed (the
//! field `RNDSUM` of the Z-report of a ПРРО: received less due); `cash` is the sum after it, the
//! rows and the tax groups — before it.
//!
//! A return row has `saleDate` (the date of the sale receipt), `saleReceipt` and `paymentForm`
//! (`CASH` / `CARD` / `OTHER`; the lower case of an older export is accepted). The date of the
//! document is the date of `closedAt` (or `date`).
//!
//! A shift that crosses midnight gives its totals by the days of its receipts
//! (`"days":[{"date":"2026-10-31","payments":{…},"returns":{…}}, …]`) and the receipt day of each
//! row (`checkDate` of `goods` / `returnsGoods`; if blank, the date of the report).

use engine::notice::{Notice, Notices};
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::catalogs::RetailStore;
use crate::rules::notices::RetailNotice;
use engine::kinds::Item;
use engine::typed::{Kind, Ref, TypedRow};
use kernel::GrossAmount;

use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::documents::fields::StoreField;
use crate::documents::retail_sales_report::{
    DayLine, Payments, ReturnLine, TaxLine, ZLineBase, ZReportHeader, ZReportTables, duplicates,
    lines_total, reserve_cash_order,
};
use crate::model::catalogs::Store;
use crate::model::nonpayer::ensure_contract;

/// The figures of a Z-report as its document holds them. The preview of a file before the import is
/// a dry run of the import (`dryRun: true`), so the client parses and sums nothing itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RetailZReportFigures")]
pub struct ZReportFigures {
    /// The shift number; absent if the file did not give it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shift_number: Option<i64>,
    /// The sales by the forms of payment: cash, card, other.
    pub cash: Amount,
    pub card: Amount,
    pub other: Amount,
    /// The sales across all payment forms (`cash + card + other`).
    pub sales: Amount,
    /// The returns across all payment forms.
    pub returns: Amount,
    /// The number of sale and return rows.
    pub goods: usize,
    pub return_goods: usize,
    /// Σ «Сума з ПДВ» over the sale rows; the first check of a Z-report compares it with `sales`
    /// ([`lines_total`]).
    pub goods_total: Amount,
    /// Σ «Сума з ПДВ» over the return rows.
    pub return_goods_total: Amount,
}

impl ZReportFigures {
    /// The figures of the Z-report document `doc`.
    pub fn of(doc: &Document) -> Result<ZReportFigures> {
        let pay = Payments::of(doc)?;
        let t = ZReportTables::F;
        let sales = doc.table_draft(t.sales).strict()?;
        let returns = doc.table_draft(t.returns).strict()?;
        Ok(ZReportFigures {
            shift_number: doc.header.read(ZReportHeader::F.shift_number)?,
            cash: pay.sales_cash,
            card: pay.sales_card,
            other: pay.sales_other,
            sales: pay.sales(),
            returns: pay.returns(),
            goods: sales.len(),
            return_goods: returns.len(),
            goods_total: lines_total(sales.iter().map(|r| r.base.amount)).amount(),
            return_goods_total: lines_total(returns.iter().map(|r| r.base.amount)).amount(),
        })
    }
}

/// The totals of the reports in a file by payment form ([`ImportResult::totals`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RetailZReportFileTotals")]
pub struct FileTotals {
    /// The number of reports in the file (created and skipped).
    pub reports: usize,
    pub cash: Amount,
    pub card: Amount,
    pub other: Amount,
    pub sales: Amount,
    pub returns: Amount,
}

impl FileTotals {
    fn add(&mut self, f: &ZReportFigures) {
        self.reports += 1;
        self.cash += f.cash;
        self.card += f.card;
        self.other += f.other;
        self.sales += f.sales;
        self.returns += f.returns;
    }
}

/// A created document.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RetailImportedZReport")]
pub struct Imported {
    /// The position of the report in the file, from 0.
    pub index: usize,
    pub id: Id,
    pub number: String,
    pub date: Date,
    pub prro_fiscal_number: String,
    pub z_fiscal_number: String,
    /// `POSTED` or `DRAFT`.
    pub status: String,
    /// Why the report stayed a draft (unrecognized goods, a refused posting): the notices of the
    /// catalogue `retail`.
    #[serde(default, skip_serializing_if = "Notices::is_empty")]
    pub problems: Notices,
    #[serde(flatten)]
    pub figures: ZReportFigures,
}

/// A report that was not imported.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RetailSkippedZReport")]
pub struct Skipped {
    pub index: usize,
    /// The date of the report (that of the document that already holds it, which is the same
    /// report).
    pub date: Date,
    pub prro_fiscal_number: String,
    pub z_fiscal_number: String,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    /// The figures of the report as stored in the document that already holds it (the same fiscal
    /// numbers mean the same report).
    #[serde(flatten)]
    pub figures: ZReportFigures,
}

/// Result of `retail.zReport.import`. With `dryRun: true` it is a preview of the file before the
/// import, with the same reports, problems and figures that the import gives.
#[derive(Debug, Clone, Default, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "RetailZReportImport")]
pub struct ImportResult {
    pub created: Vec<Imported>,
    pub skipped: Vec<Skipped>,
    /// The totals of the file, covering every report in it, created or skipped.
    pub totals: FileTotals,
}

engine::receipt! {
    /// A report saved by the import: the document and why it stayed a draft (a notice per
    /// problem; the posting errors are computed inside the call).
    pub struct CreatedZReport {
        pub id: Id,
        pub problems: engine::usecase::Notices,
    }
}

engine::receipt! {
    /// A report not imported: its index in the array and the document that already has it.
    pub struct SkippedZReport {
        pub index: usize,
        pub doc: Id,
    }
}

engine::receipt! {
    /// The receipt of `retail.zReport.import`; the answer ([`ZReportsImported::result`])
    /// reads the documents.
    pub struct ZReportsImported {
        pub created: Vec<CreatedZReport>,
        pub skipped: Vec<SkippedZReport>,
    }
}

impl ZReportsImported {
    /// The response of the import (`RetailZReportImport`): the documents as stored in the database,
    /// with the fiscal numbers from their headers. A skipped report has the numbers of the document
    /// that already holds it, which is how it was found.
    pub fn result(&self, ctx: &dyn InteractiveReads) -> Result<ImportResult> {
        let h = ZReportHeader::F;
        let numbers = |doc: &Document| -> Result<(String, String)> {
            // saturate: the ПРРО number is optional on the report (neither the file nor the card of
            // the store may give it); the response returns a blank one as ""
            let prro = doc.header.read(h.prro_fiscal_number)?.unwrap_or_default();
            // The import refuses a report without its fiscal number, and a duplicate is found by
            // it.
            let Some(z) = doc.header.read(h.z_fiscal_number)? else {
                return Err(Error::internal(format!(
                    "Z-звіт {} без фіскального номера",
                    doc.number
                )));
            };
            Ok((prro, z))
        };
        let mut out = ImportResult::default();
        // Every report in the file is created or skipped, in file order (a report that the import
        // cannot read rejects the whole call), so the created ones take the positions that the
        // skipped ones leave.
        let skipped: std::collections::BTreeSet<usize> =
            self.skipped.iter().map(|s| s.index).collect();
        let mut next = 0usize;
        // The document of a report of this file, by its position: a repeat of it in the file is
        // named so, not «уже імпортовано».
        let mut of_file: std::collections::BTreeMap<Id, usize> = Default::default();
        for c in &self.created {
            let doc = ctx.document(&c.id)?;
            let (prro, z) = numbers(&doc)?;
            let figures = ZReportFigures::of(&doc)?;
            out.totals.add(&figures);
            while skipped.contains(&next) {
                next += 1;
            }
            let index = next;
            next += 1;
            of_file.insert(c.id, index);
            out.created.push(Imported {
                index,
                id: doc.id,
                number: doc.number.clone(),
                date: doc.date,
                prro_fiscal_number: prro,
                z_fiscal_number: z,
                status: doc.status.code().to_string(),
                problems: c.problems.notices().clone(),
                figures,
            });
        }
        for s in &self.skipped {
            let doc = ctx.document(&s.doc)?;
            let (prro, z) = numbers(&doc)?;
            let figures = ZReportFigures::of(&doc)?;
            out.totals.add(&figures);
            out.skipped.push(Skipped {
                index: s.index,
                date: doc.date,
                prro_fiscal_number: prro,
                z_fiscal_number: z,
                reason: match of_file.get(&doc.id) {
                    Some(first) => format!("повторює Z-звіт № {} цього файлу", first + 1),
                    None => format!(
                        "уже імпортовано: {}",
                        ctx.document_title(&doc.id)?
                            .unwrap_or_else(|| doc.number.clone())
                    ),
                },
                doc_id: Some(doc.id),
                figures,
            });
        }
        Ok(out)
    }
}

fn text(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

/// A number field: absent → zero; malformed → an error with the path.
fn number<T: std::str::FromStr<Err = kernel::KernelError> + Default>(
    v: &Value,
    key: &str,
    path: &str,
    errors: &mut Vec<FieldError>,
) -> T {
    let s = text(v, key);
    if s.is_empty() {
        return T::default();
    }
    match s.parse::<T>() {
        Ok(x) => x,
        Err(e) => {
            errors.push(FieldError::new(
                format!("{path}.{key}"),
                format!("Поле «{key}»: {e}"),
            ));
            T::default()
        }
    }
}

fn find_item(ctx: &ReadCtx<'_>, sku: &str, name: &str) -> Result<Option<Id>> {
    if !sku.is_empty()
        && let Some(it) = ctx.catalog_by_code(Item::CODE, sku)?
        && !it.is_group
    {
        return Ok(Some(it.id));
    }
    if name.is_empty() {
        return Ok(None);
    }
    let wanted = name.to_lowercase();
    let mut found = None;
    for it in ctx.catalog_items(Item::CODE, None)? {
        if !it.is_group && !it.deletion_mark && it.name.trim().to_lowercase() == wanted {
            if found.is_some() {
                // Ambiguous name: leave it to the accountant.
                return Ok(None);
            }
            found = Some(it.id);
        }
    }
    Ok(found)
}

/// A code of an enumeration as the service gave it: an unknown one is refused by the save of
/// the document with the text of the enumeration (the import does not guess).
fn put_code(row: &mut Row, field: &str, code: String) {
    row.insert(field.to_string(), Value::String(code));
}

fn rows(
    ctx: &ReadCtx<'_>,
    list: Option<&Value>,
    path: &str,
    returns: bool,
    errors: &mut Vec<FieldError>,
    unknown: &mut Vec<String>,
) -> Result<Vec<Row>> {
    let mut out = Vec::new();
    for (i, g) in list
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let p = format!("{path}[{i}]");
        let (sku, name) = (text(g, "sku"), text(g, "name"));
        let (f, rf) = (ZLineBase::F, ReturnLine::F);
        let mut row = Row::new();
        match find_item(ctx, &sku, &name)? {
            Some(id) => row.write(f.item, Ref::new(id)),
            None => unknown.push(if sku.is_empty() {
                name.clone()
            } else {
                format!("{name} (код {sku})")
            }),
        }
        row.write(f.name, name.clone());
        row.write(f.qty, number::<Qty>(g, "qty", &p, errors));
        row.write(
            f.amount,
            GrossAmount::from_amount(number::<Amount>(g, "amount", &p, errors)),
        );
        let rate = text(g, "rate");
        if !rate.is_empty() {
            put_code(&mut row, f.vat_rate.name(), rate);
        }
        // The receipt date of a row, for a shift that crosses midnight.
        let check = text(g, "checkDate");
        if !check.is_empty() {
            // saturate: a value that does not parse counts as blank
            match check.get(..10).and_then(|s| s.parse::<Date>().ok()) {
                Some(date) => row.write(f.check_date, date),
                None => errors.push(FieldError::new(
                    format!("{p}.checkDate"),
                    "Некоректна дата чеків (РРРР-ММ-ДД)",
                )),
            }
        }
        if returns {
            let d = text(g, "saleDate");
            // saturate: text that is not a date leaves the sale date blank; the row check asks for
            // it
            match d.get(..10).and_then(|s| s.parse::<Date>().ok()) {
                Some(date) => row.write(rf.sale_date, date),
                None => errors.push(FieldError::new(
                    format!("{p}.saleDate"),
                    "Дату продажу не заповнено або вона некоректна (РРРР-ММ-ДД)",
                )),
            }
            row.write(rf.sale_receipt, text(g, "saleReceipt"));
            let form = text(g, "paymentForm");
            put_code(
                &mut row,
                rf.payment_form.name(),
                if form.is_empty() {
                    crate::documents::retail_sales_report::Pay::Cash
                        .code()
                        .into()
                } else {
                    form.to_uppercase()
                },
            );
        }
        out.push(row);
    }
    Ok(out)
}

/// Imports the reports of `text` (a JSON array) into a store.
pub fn import_z_reports(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    store_id: &Ref<RetailStore>,
    text_json: &str,
    post: bool,
) -> Result<ZReportsImported> {
    let store = Store::load(
        &ctx.read(),
        org,
        store_id,
        crate::documents::common::store_field_name(),
    )?;
    let parsed: Value = serde_json::from_str(text_json)
        .map_err(|e| Error::field("json", format!("Дані Z-звітів не є коректним JSON: {e}")))?;
    let reports: Vec<Value> = match parsed {
        Value::Array(a) => a,
        Value::Object(_) => vec![parsed],
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {
            return Err(Error::field("json", "Очікується масив Z-звітів"));
        }
    };
    ensure_contract(ctx, org)?;
    let mut result = ZReportsImported {
        created: Vec::new(),
        skipped: Vec::new(),
    };
    let mut errors = Vec::new();
    let mut prepared = Vec::new();
    for (i, r) in reports.iter().enumerate() {
        let p = format!("json[{i}]");
        let prro = {
            let v = text(r, "prroFiscalNumber");
            if v.is_empty() { store.prro.clone() } else { v }
        };
        let z = text(r, "zFiscalNumber");
        if z.is_empty() {
            errors.push(FieldError::new(
                format!("{p}.zFiscalNumber"),
                "Не заповнено фіскальний номер Z-звіту",
            ));
        }
        let closed = text(r, "closedAt");
        let date = closed
            .get(..10)
            // saturate: a text that is not a date: the date of the record is tried right below
            .and_then(|s| s.parse::<Date>().ok())
            .or_else(|| {
                text(r, "date")
                    .get(..10)
                    // saturate: a text that is not a date: the Z-report is dated by the import (the caller)
                    .and_then(|s| s.parse::<Date>().ok())
            });
        if date.is_none() {
            errors.push(FieldError::new(
                format!("{p}.closedAt"),
                "Не заповнено дату закриття зміни (closedAt, РРРР-ММ-ДДTгг:хх:сс)",
            ));
        }
        // The keys of the service (`payments`, `returns`, …) are its model, read here only.
        let empty = Value::Object(Default::default());
        // saturate: if the service gives no payments, there are none (see the comment above)
        let pay = r.get("payments").unwrap_or(&empty);
        // saturate: if the service gives no returns, there are none
        let ret = r.get("returns").unwrap_or(&empty);
        let h = ZReportHeader::F;
        let mut header = Row::new();
        header.write(StoreField::F.store, store.id);
        header.write(h.prro_fiscal_number, prro.clone());
        header.write(h.z_fiscal_number, z.clone());
        if let Some(n) = r.get("shiftNumber").and_then(|v| {
            v.as_i64()
                // saturate: a shift number that is neither a number nor a numeric text is left blank, to fill in by hand
                .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        }) {
            header.write(h.shift_number, n);
        }
        header.write(h.shift_opened_at, text(r, "openedAt"));
        header.write(h.shift_closed_at, closed.clone());
        for (key, src, field, parent) in [
            (h.sales_cash, pay, "cash", "payments"),
            (h.sales_card, pay, "card", "payments"),
            (h.sales_other, pay, "other", "payments"),
            (h.returns_cash, ret, "cash", "returns"),
            (h.returns_card, ret, "card", "returns"),
            (h.returns_other, ret, "other", "returns"),
        ] {
            header.write(
                key,
                number::<Amount>(src, field, &format!("{p}.{parent}"), &mut errors),
            );
        }
        for (key, src, parent) in [
            (h.sales_rounding, pay, "payments"),
            (h.returns_rounding, ret, "returns"),
        ] {
            let rounding = number::<Amount>(src, "rounding", &format!("{p}.{parent}"), &mut errors);
            if !rounding.is_zero() {
                header.write(key, rounding);
            }
        }
        header.write(
            h.service_in,
            number::<Amount>(r, "serviceIn", &p, &mut errors),
        );
        header.write(
            h.service_out,
            number::<Amount>(r, "serviceOut", &p, &mut errors),
        );
        if let Some(n) = r.get("offlineReceipts").and_then(Value::as_i64) {
            header.write(h.offline_receipts, n);
        }
        let mut taxes = Vec::new();
        for (k, t) in r
            .get("taxes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let tp = format!("{p}.taxes[{k}]");
            let tf = TaxLine::F;
            let mut row = Row::new();
            put_code(&mut row, tf.rate.name(), text(t, "rate"));
            let mut amount = |key: &str| number::<Amount>(t, key, &tp, &mut errors);
            let (sg, sv, rg, rv) = (
                amount("salesGross"),
                amount("salesVat"),
                amount("returnsGross"),
                amount("returnsVat"),
            );
            row.write(tf.sales_gross, GrossAmount::from_amount(sg));
            row.write(tf.sales_vat, sv);
            row.write(tf.returns_gross, GrossAmount::from_amount(rg));
            row.write(tf.returns_vat, rv);
            taxes.push(row);
        }
        // Reads the totals of a shift that crosses midnight, broken down by receipt date.
        let mut days = Vec::new();
        for (k, d) in r
            .get("days")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            let dp = format!("{p}.days[{k}]");
            let df = DayLine::F;
            let mut row = Row::new();
            match text(d, "date")
                .get(..10)
                // saturate: a value that does not parse counts as blank
                .and_then(|s| s.parse::<Date>().ok())
            {
                Some(date) => row.write(df.date, date),
                None => errors.push(FieldError::new(
                    format!("{dp}.date"),
                    "День чеків не заповнено або він некоректний (РРРР-ММ-ДД)",
                )),
            }
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let dpay = d.get("payments").unwrap_or(&empty);
            // saturate: a blank value reads as its default; the document invariants reject fields
            // that must not be blank
            let dret = d.get("returns").unwrap_or(&empty);
            for (key, src, field, parent) in [
                (df.sales_cash, dpay, "cash", "payments"),
                (df.sales_card, dpay, "card", "payments"),
                (df.sales_other, dpay, "other", "payments"),
                (df.returns_cash, dret, "cash", "returns"),
                (df.returns_card, dret, "card", "returns"),
                (df.returns_other, dret, "other", "returns"),
            ] {
                row.write(
                    key,
                    number::<Amount>(src, field, &format!("{dp}.{parent}"), &mut errors),
                );
            }
            for (key, src, parent) in [
                (df.sales_rounding, dpay, "payments"),
                (df.returns_rounding, dret, "returns"),
            ] {
                let rounding =
                    number::<Amount>(src, "rounding", &format!("{dp}.{parent}"), &mut errors);
                if !rounding.is_zero() {
                    row.write(key, rounding);
                }
            }
            days.push(row);
        }
        let mut unknown = Vec::new();
        let read = ctx.read();
        let goods = rows(
            &read,
            r.get("goods"),
            &format!("{p}.goods"),
            false,
            &mut errors,
            &mut unknown,
        )?;
        let returns = rows(
            &read,
            r.get("returnsGoods"),
            &format!("{p}.returnsGoods"),
            true,
            &mut errors,
            &mut unknown,
        )?;
        // A report without a date has its error above, and `Error::check` stops the import.
        if let Some(date) = date {
            prepared.push((
                i, prro, z, date, header, taxes, goods, returns, days, unknown,
            ));
        }
    }
    Error::check(errors)?;

    for (i, prro, z, date, header, taxes, goods, returns, days, unknown) in prepared {
        let mut doc = ctx.new_document_on(RETAIL_SALES_REPORT, org, None, Some(date))?;
        if let Some(existing) = duplicates(&ctx.read(), &doc, &prro, &z)?.first() {
            result.skipped.push(SkippedZReport {
                index: i,
                doc: existing.id,
            });
            continue;
        }
        for (k, v) in header {
            doc.header.insert(k, v);
        }
        let t = ZReportTables::F;
        doc.tables.insert(t.taxes.name().into(), taxes);
        doc.tables.insert(t.sales.name().into(), goods);
        doc.tables.insert(t.returns.name().into(), returns);
        if !days.is_empty() {
            doc.tables.insert(t.check_days.name().into(), days);
        }
        let field = format!("json[{i}]");
        let mut problems = Vec::new();
        if !unknown.is_empty() && store.item_accounting {
            problems.push(Notice::new(
                RetailNotice::ZReportGoodsUnrecognized,
                format!("Не розпізнано товари: {}", unknown.join(", ")),
            ));
            doc.comment = format!("На розгляд: не розпізнано товари — {}", unknown.join(", "));
        }
        // The number of the cash order of the proceeds (the continuous numbering of the cash book).
        if crate::documents::retail_sales_report::numbering_available(&ctx.read()) {
            reserve_cash_order(ctx, &mut doc)?;
        }
        let try_post = post && problems.is_empty();
        let saved = if try_post {
            match ctx.savepoint(|c| c.save_document(doc.clone(), true)) {
                Ok(d) => d,
                Err(e) if matches!(e.code(), 1001 | 1003 | 1006) => {
                    problems.push(Notice::new(RetailNotice::ZReportNotPosted, e.to_string()));
                    doc.comment = format!("На розгляд: {e}");
                    ctx.save_document(doc, false)?
                }
                Err(e) => return Err(e),
            }
        } else {
            ctx.save_document(doc, false)?
        };
        result.created.push(CreatedZReport {
            id: saved.id,
            problems: problems.into_iter().map(|n| n.at(field.clone())).collect(),
        });
    }
    Ok(result)
}
