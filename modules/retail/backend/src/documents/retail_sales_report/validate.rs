//! The checks of a Z-report. Errors (`validate`): payment totals, rows, the fiscal totals of tax
//! groups, a duplicate fiscal number. Warnings (`warnings`): shift length, cash order kind, fiscal
//! VAT, returns without a sale, service cash.

use chrono::NaiveDateTime;
use engine::cash::{CashDeskData, CashRecord, HolderKind, HolderRef};
use engine::core_catalogs::{ItemKind, VAT_RATES};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};
use engine::typed::{FieldSet, Kind};
use kernel::{Currency, GrossAmount};

use super::lines::{
    LineKind, Payments, compute, day_payments, is_split, sold_value, tax_groups, vat_of,
};
use super::meta::{
    DAYS_LABEL, DayLine, Pay, RETURNS_LABEL, RetailSalesReport, ReturnLine, SALES_LABEL, ZLineBase,
    ZReportHeader, ZReportTables,
};
use super::{CASH_ORDER_FIELD, RETAIL_SALES_REPORT};
use crate::documents::common::{
    bears_retail_excise, item_info, path, row_msg, store_for_recalc, store_for_validation,
};
use crate::model::policy::RetailPolicy;
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

fn parse_datetime(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    [
        "%Y-%m-%dT%H:%M:%S",
        "%Y-%m-%dT%H:%M",
        "%Y-%m-%d %H:%M:%S",
        "%Y-%m-%d %H:%M",
    ]
    .iter()
    // saturate: tries the formats in turn; a text none of them reads is no date-time (reported by the caller)
    .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
}

fn digits(s: &str, n: usize) -> bool {
    s.len() == n && s.chars().all(|c| c.is_ascii_digit())
}

/// Posted or draft Z-reports of the same PRRO with the same fiscal number (except `doc`).
pub fn duplicates(
    ctx: &dyn PostingReads,
    doc: &Document,
    prro: &str,
    z: &str,
) -> Result<Vec<Document>> {
    let mut f = DocFilter {
        org: Some(doc.org),
        types: Some(vec![RETAIL_SALES_REPORT.into()]),
        include_deleted: Some(false),
        ..Default::default()
    };
    let k = ZReportHeader::K;
    f.where_.push(k.prro_fiscal_number.eq(&prro.to_string()));
    f.where_.push(k.z_fiscal_number.eq(&z.to_string()));
    Ok(ctx
        .all_documents(&f)?
        .into_iter()
        .filter(|d| d.id != doc.id && !d.deletion_mark)
        .collect())
}

/// The words of a total compared with the rows when the cash of the checks was rounded.
fn before_rounding(rounding: Amount) -> &'static str {
    if rounding.is_zero() {
        ""
    } else {
        " до заокруглення"
    }
}

/// The invariants of «Звіт про роздрібні продажі» (Z-звіт; `engine::typed::DocInvariants`).
impl DocInvariants for RetailSalesReport {
    type Reading = DocDraft<RetailSalesReport>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let hf = ZReportHeader::F;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        let itemised = store
            .as_ref()
            .is_none_or(|s| s.item_accounting || !s.at_sale_prices);
        let pay = Payments::of(doc)?;
        for (field, v) in [
            (hf.sales_cash, pay.sales_cash),
            (hf.sales_card, pay.sales_card),
            (hf.sales_other, pay.sales_other),
            (hf.returns_cash, pay.returns_cash),
            (hf.returns_card, pay.returns_card),
            (hf.returns_other, pay.returns_other),
            // saturate: a blank service deposit is none, as the Z-report prints it
            (hf.service_in, h.service_in.unwrap_or_default()),
            // saturate: a blank service payout is none, as the Z-report prints it
            (hf.service_out, h.service_out.unwrap_or_default()),
        ] {
            if v.is_negative() {
                errors.push(FieldError::new(field.name(), "Сума не може бути від'ємною"));
            }
        }
        for (field, rounding, cash, what) in [
            (
                hf.sales_rounding,
                pay.sales_rounding,
                pay.sales_cash,
                "продажів",
            ),
            (
                hf.returns_rounding,
                pay.returns_rounding,
                pay.returns_cash,
                "повернень",
            ),
        ] {
            if !rounding.is_zero() && !cash.is_positive() {
                errors.push(FieldError::new(
                    field.name(),
                    format!(
                        "Заокруглюють лише готівку (Постанова НБУ № 25 п. 6), а {what} готівкою немає"
                    ),
                ));
            }
        }
        // saturate: a blank fiscal number fails the check right below as not ten digits
        let prro = h.prro_fiscal_number.clone().unwrap_or_default();
        if !prro.is_empty() && !digits(&prro, 10) {
            errors.push(FieldError::new(
                hf.prro_fiscal_number.name(),
                "Фіскальний номер ПРРО має містити 10 цифр",
            ));
        }
        // saturate: a blank fiscal number is checked right below
        let z = h.z_fiscal_number.clone().unwrap_or_default();
        if !prro.is_empty()
            && !z.is_empty()
            && let Some(d) = duplicates(ctx, doc, &prro, &z)?.first()
        {
            errors.push(FieldError::new(
                hf.z_fiscal_number.name(),
                format!(
                    "Z-звіт № {z} ПРРО {prro} уже введено: {}",
                    ctx.document_title(&d.id)?
                        .unwrap_or_else(|| d.number.clone())
                ),
            ));
        }
        for (f, v) in [
            (hf.shift_opened_at, &h.shift_opened_at),
            (hf.shift_closed_at, &h.shift_closed_at),
        ] {
            if let Some(v) = v
                && parse_datetime(v).is_none()
            {
                errors.push(FieldError::new(
                    f.name(),
                    "Некоректні дата й час: очікується РРРР-ММ-ДДTгг:хх",
                ));
            }
        }
        let t = ZReportTables::F;
        let sales = &draft.tables.sales;
        let returns = &draft.tables.returns;
        if sales.is_empty() && returns.is_empty() {
            errors.push(FieldError::new(
                t.sales.name(),
                "Додайте рядки продажів або повернень Z-звіту",
            ));
        }
        let base = ZLineBase::F;
        check_days(draft, errors)?;
        super::unit_codes::check(draft, ctx, errors)?;
        let rows = sales
            .iter()
            .map(|r| (&r.base, None))
            .enumerate()
            .map(|(i, (b, d))| (t.sales.name(), SALES_LABEL, i, b, d))
            .chain(
                returns
                    .iter()
                    .map(|r| (&r.base, Some(r.sale_date)))
                    .enumerate()
                    .map(|(i, (b, d))| (t.returns.name(), RETURNS_LABEL, i, b, d)),
            );
        for (table, label, i, row, sale_date) in rows {
            let is_return = sale_date.is_some();
            let msg = |m: &str| row_msg(label, i, m);
            let item = row.item;
            match item {
                Some(id) => {
                    if let Some(it) = ctx.catalog_item_opt(&id.id())?
                        && it.catalog_type == Item::CODE
                    {
                        if it.is_group {
                            errors.push(FieldError::new(
                                path(table, i, base.item),
                                msg(&format!(
                                    "«{}» — група номенклатури, оберіть товар",
                                    it.name
                                )),
                            ));
                        } else if matches!(
                            ItemKind::of(&it)?,
                            ItemKind::Material | ItemKind::LowValue
                        ) {
                            errors.push(FieldError::new(
                                path(table, i, base.item),
                                msg(&format!(
                                    "«{}» — не товар, не власна продукція і не послуга",
                                    it.name
                                )),
                            ));
                        }
                    }
                }
                None if itemised => errors.push(FieldError::new(
                    path(table, i, base.item),
                    msg("не заповнено поле «Номенклатура»"),
                )),
                None => {}
            }
            // saturate: a blank quantity is zero here and rejected just below as not positive
            let qty = row.qty.unwrap_or_default();
            if (itemised || item.is_some()) && !qty.is_positive() {
                errors.push(FieldError::new(
                    path(table, i, base.qty),
                    msg("кількість має бути більшою за нуль"),
                ));
            } else if qty.is_negative() {
                errors.push(FieldError::new(
                    path(table, i, base.qty),
                    msg("кількість не може бути від'ємною"),
                ));
            }
            // saturate: a blank amount is zero here and rejected just below
            let amount = row.amount.unwrap_or_default();
            if amount.is_negative() || (is_return && amount.is_zero()) {
                errors.push(FieldError::new(
                    path(table, i, base.amount),
                    msg(if is_return {
                        "сума повернення має бути більшою за нуль"
                    } else {
                        "сума не може бути від'ємною"
                    }),
                ));
            }
            if let Some(Some(d)) = sale_date
                // saturate: a blank value reads as its default; the document invariants reject
                // fields that must not be blank
                && d > row.check_date.unwrap_or(doc.date)
            {
                errors.push(FieldError::new(
                    path(table, i, ReturnLine::F.sale_date),
                    msg(if row.check_date.is_some() {
                        "дата продажу пізніша за дату чеків повернення"
                    } else {
                        "дата продажу пізніша за дату Z-звіту"
                    }),
                ));
            }
        }
        // 1. the sales rows add up to the payment totals
        let sales_sum = super::lines::lines_total(sales.iter().map(|r| r.base.amount));
        if sales_sum.amount() != pay.sales_due() {
            errors.push(FieldError::new(
                t.sales.name(),
                format!(
                    "Сума рядків продажу ({}) не дорівнює підсумку Z-звіту за формами оплати{} ({})",
                    kernel::format_amount_ua(sales_sum.amount()),
                    before_rounding(pay.sales_rounding),
                    kernel::format_amount_ua(pay.sales_due())
                ),
            ));
        }
        // 2. returns by payment form
        for (p, field) in [
            (Pay::Cash, hf.returns_cash),
            (Pay::Card, hf.returns_card),
            (Pay::Other, hf.returns_other),
        ] {
            let s = super::lines::lines_total(
                returns
                    .iter()
                    .filter(|r| Pay::of(r.payment_form) == p)
                    .map(|r| r.base.amount),
            );
            if s.amount() != pay.returns_due(p) {
                errors.push(FieldError::new(
                    field.name(),
                    format!(
                        "Сума рядків повернень з формою оплати «{}» ({}) не дорівнює підсумку Z-звіту{} ({})",
                        p.label(),
                        kernel::format_amount_ua(s.amount()),
                        before_rounding(pay.returns_due(p) - pay.returns_of(p)),
                        kernel::format_amount_ua(pay.returns_due(p))
                    ),
                ));
            }
        }
        // 3. the rows add up to the fiscal totals of the tax groups
        if ctx.is_vat_payer(&doc.org, doc.date)? && !doc.rows(t.taxes.name()).is_empty() {
            let groups = tax_groups(doc)?;
            let payer_lines = compute(ctx, doc, store.as_ref(), false)?;
            let mut rates: Vec<engine::vat::VatRate> = payer_lines.iter().map(|l| l.rate).collect();
            rates.extend(groups.keys().copied());
            rates.sort();
            rates.dedup();
            for key in rates {
                let rate = key;
                // saturate: a tax group the rows do not have: zero, compared with the Z-report right below
                let g = groups.get(&key).copied().unwrap_or_default();
                let s: GrossAmount = payer_lines
                    .iter()
                    .filter(|l| l.rate == rate && l.kind == LineKind::Sale)
                    .map(|l| l.amount)
                    .sum();
                let r: GrossAmount = payer_lines
                    .iter()
                    .filter(|l| l.rate == rate && l.kind != LineKind::Sale)
                    .map(|l| l.amount)
                    .sum();
                // Uses the rate's label from the tax groups (`VAT_RATES`), or, for a rate that is
                // not one of them (a seller who is not a payer), its code.
                let label = VAT_RATES
                    .iter()
                    .find(|(c, _)| *c == rate.code())
                    .map(|(_, l)| *l)
                    // saturate: for a rate that is not one of the tax groups (a seller who is not a
                    // payer), its code (see the comment above)
                    .unwrap_or(rate.code());
                if s != g.sales_gross {
                    errors.push(FieldError::new(
                        t.taxes.name(),
                        format!(
                            "Продажі за ставкою «{label}»: сума рядків {} не дорівнює фіскальному підсумку {}",
                            kernel::format_amount_ua(s.amount()),
                            kernel::format_amount_ua(g.sales_gross.amount())
                        ),
                    ));
                }
                if r != g.returns_gross {
                    errors.push(FieldError::new(
                        t.taxes.name(),
                        format!(
                            "Повернення за ставкою «{label}»: сума рядків {} не дорівнює фіскальному підсумку {}",
                            kernel::format_amount_ua(r.amount()),
                            kernel::format_amount_ua(g.returns_gross.amount())
                        ),
                    ));
                }
            }
        }
        if let Some(s) = &store
            && let Some(desk) = s.cash_desk
            && let Some(d) = ctx.catalog_item_opt(&desk.id())?
            && let Some(cur) = d.data_draft::<CashDeskData>().strict()?.currency
            && ctx.catalog_item(&cur.id())?.code != Currency::UAH.as_str()
        {
            errors.push(FieldError::new(
                crate::documents::common::store_field_name(),
                format!("Каса магазину «{}» ведеться не в гривні", d.name),
            ));
        }
        Ok(())
    }
}

/// Checks the split of a shift by the days of its checks (ПКУ п. 187.1 «б», п. 201.4): a shift that
/// crosses a month end must be split (an error otherwise, since the liabilities for the checks of
/// the month's last day belong to that month); the days are unique and lie between the day the
/// shift opened (the day before the Z-report if that is not given) and the date of the Z-report;
/// their totals add up to the header totals by forms of payment; a day's rows add up to that day's
/// totals; each row's check date is one of the days (or the date of the Z-report in a report
/// without the split).
fn check_days(draft: &DocDraft<RetailSalesReport>, errors: &mut Vec<FieldError>) -> Result<()> {
    let doc = &draft.doc;
    let h = &draft.header;
    let hf = ZReportHeader::F;
    let t = ZReportTables::F;
    let base = ZLineBase::F;
    let shift = |v: &Option<String>| v.as_deref().and_then(parse_datetime);
    let opened = shift(&h.shift_opened_at);
    let closed = shift(&h.shift_closed_at);
    let days = &draft.tables.check_days;
    let lines = draft
        .tables
        .sales
        .iter()
        .map(|r| (t.sales.name(), SALES_LABEL, &r.base, None))
        .enumerate()
        .map(|(i, (tb, l, b, p))| (tb, l, i, b, p))
        .chain(
            draft
                .tables
                .returns
                .iter()
                .map(|r| {
                    (
                        t.returns.name(),
                        RETURNS_LABEL,
                        &r.base,
                        Some(Pay::of(r.payment_form)),
                    )
                })
                .enumerate()
                .map(|(i, (tb, l, b, p))| (tb, l, i, b, p)),
        );
    if days.is_empty() {
        if let (Some(a), Some(b)) = (opened, closed)
            && Period::of(a.date()) != Period::of(b.date())
        {
            errors.push(FieldError::new(
                hf.shift_opened_at.name(),
                format!(
                    "Зміна перетинає межу місяця ({} — {}): податкові зобов'язання й ПН за щоденними підсумками виникають у день продажу незалежно від дати Z-звіту (п. 187.1 «б», п. 201.4 ПКУ), тож виручка й ПДВ чеків {} належать до періоду «{}». Заповніть «{DAYS_LABEL}» (якщо всі чеки зміни — одного дня, один рядок з цією датою) і дату чеків у рядках",
                    kernel::format_date_ua(a.date()),
                    kernel::format_date_ua(b.date()),
                    kernel::format_date_ua(a.date()),
                    Period::of(a.date()).label_ua()
                ),
            ));
        }
        for (table, label, i, row, _) in lines {
            if let Some(d) = row.check_date
                && d != doc.date
            {
                errors.push(FieldError::new(
                    path(table, i, base.check_date),
                    row_msg(
                        label,
                        i,
                        &format!(
                            "дата чеків {} відрізняється від дати Z-звіту: заповніть «{DAYS_LABEL}»",
                            kernel::format_date_ua(d)
                        ),
                    ),
                ));
            }
        }
        return Ok(());
    }
    let f = DayLine::F;
    let earliest = match opened {
        Some(a) => a.date(),
        // saturate: a blank value reads as its default; the document invariants reject
        // fields that must not be blank
        None => doc.date.pred_opt().unwrap_or(doc.date),
    };
    let mut seen: Vec<Date> = Vec::new();
    for (i, d) in days.iter().enumerate() {
        let msg = |m: &str| row_msg(DAYS_LABEL, i, m);
        let Some(day) = d.date else {
            errors.push(FieldError::new(
                path(t.check_days, i, f.date),
                msg("не заповнено день чеків"),
            ));
            continue;
        };
        if seen.contains(&day) {
            errors.push(FieldError::new(
                path(t.check_days, i, f.date),
                msg(&format!(
                    "день {} уже є в розбивці",
                    kernel::format_date_ua(day)
                )),
            ));
        }
        seen.push(day);
        if day > doc.date || day < earliest {
            errors.push(FieldError::new(
                path(t.check_days, i, f.date),
                msg(&format!(
                    "день чеків {} поза зміною: від {} до дати Z-звіту {}",
                    kernel::format_date_ua(day),
                    kernel::format_date_ua(earliest),
                    kernel::format_date_ua(doc.date)
                )),
            ));
        }
        for (field, v) in [
            (f.sales_cash, d.sales_cash),
            (f.sales_card, d.sales_card),
            (f.sales_other, d.sales_other),
            (f.returns_cash, d.returns_cash),
            (f.returns_card, d.returns_card),
            (f.returns_other, d.returns_other),
        ] {
            // saturate: a blank value reads as its default; the document invariants reject
            // fields that must not be blank
            if v.unwrap_or_default().is_negative() {
                errors.push(FieldError::new(
                    path(t.check_days, i, field),
                    msg("сума не може бути від'ємною"),
                ));
            }
        }
    }
    // The days add up to the totals of the header, form by form.
    let pay = Payments::of(doc)?;
    let by_day = day_payments(doc)?;
    let sum = |get: fn(&Payments) -> Amount| -> Amount { by_day.values().map(get).sum() };
    for (field, header, total) in [
        (hf.sales_cash, pay.sales_cash, sum(|p| p.sales_cash)),
        (hf.sales_card, pay.sales_card, sum(|p| p.sales_card)),
        (hf.sales_other, pay.sales_other, sum(|p| p.sales_other)),
        (hf.returns_cash, pay.returns_cash, sum(|p| p.returns_cash)),
        (hf.returns_card, pay.returns_card, sum(|p| p.returns_card)),
        (
            hf.returns_other,
            pay.returns_other,
            sum(|p| p.returns_other),
        ),
        (
            hf.sales_rounding,
            pay.sales_rounding,
            sum(|p| p.sales_rounding),
        ),
        (
            hf.returns_rounding,
            pay.returns_rounding,
            sum(|p| p.returns_rounding),
        ),
    ] {
        if header != total {
            errors.push(FieldError::new(
                t.check_days.name(),
                format!(
                    "{DAYS_LABEL}: «{}» — сума днів {} не дорівнює підсумку Z-звіту {}",
                    field.label(),
                    kernel::format_amount_ua(total),
                    kernel::format_amount_ua(header)
                ),
            ));
        }
    }
    // Checks that every row belongs to a day of the split and that a day's rows add up to its
    // totals.
    let mut sales_of: std::collections::BTreeMap<Date, GrossAmount> = Default::default();
    let mut returns_of: std::collections::BTreeMap<(Date, Pay), GrossAmount> = Default::default();
    for (table, label, i, row, pay_form) in lines {
        // saturate: a blank value reads as its default; the document invariants reject
        // fields that must not be blank
        let day = row.check_date.unwrap_or(doc.date);
        if !seen.contains(&day) {
            errors.push(FieldError::new(
                path(table, i, base.check_date),
                row_msg(
                    label,
                    i,
                    &format!(
                        "дня чеків {} немає в розбивці за днями чеків",
                        kernel::format_date_ua(day)
                    ),
                ),
            ));
            continue;
        }
        // saturate: a blank value reads as its default; the document invariants reject
        // fields that must not be blank
        let amount = row.amount.unwrap_or_default();
        match pay_form {
            None => *sales_of.entry(day).or_default() += amount,
            Some(p) => *returns_of.entry((day, p)).or_default() += amount,
        }
    }
    for (day, p) in &by_day {
        // saturate: a blank value reads as its default; the document invariants reject
        // fields that must not be blank
        let rows = sales_of.get(day).copied().unwrap_or_default();
        if rows.amount() != p.sales_due() {
            errors.push(FieldError::new(
                t.check_days.name(),
                format!(
                    "Продажі дня {}: сума рядків {} не дорівнює підсумку дня за формами оплати {}",
                    kernel::format_date_ua(*day),
                    kernel::format_amount_ua(rows.amount()),
                    kernel::format_amount_ua(p.sales_due())
                ),
            ));
        }
        for form in [Pay::Cash, Pay::Card, Pay::Other] {
            // saturate: a blank value reads as its default; the document invariants reject
            // fields that must not be blank
            let rows = returns_of.get(&(*day, form)).copied().unwrap_or_default();
            if rows.amount() != p.returns_due(form) {
                errors.push(FieldError::new(
                    t.check_days.name(),
                    format!(
                        "Повернення дня {} з формою оплати «{}»: сума рядків {} не дорівнює підсумку дня {}",
                        kernel::format_date_ua(*day),
                        form.label(),
                        kernel::format_amount_ua(rows.amount()),
                        kernel::format_amount_ua(p.returns_due(form))
                    ),
                ));
            }
        }
    }
    Ok(())
}

/// A Z-report's warnings about itself (shown in the form, [`Phase::Edit`]): the shift, the cash
/// order, the VAT of the fiscal report, rows without a name, returns past 1095 days and returns
/// with no sale on their day. They read only one key (`sold_value`) and the parameters. Warnings
/// that compare the report with the day's cash orders come from posting
/// ([`service_cash_warnings`]).
pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let h = ZReportHeader::read_draft(&doc.header).value;
    let hf = ZReportHeader::F;
    let shift = |v: &Option<String>| v.as_deref().and_then(parse_datetime);
    if let (Some(a), Some(b)) = (shift(&h.shift_opened_at), shift(&h.shift_closed_at))
        && (b - a).num_minutes() > 24 * 60
    {
        out.push(Notice::on(
            RetailNotice::ShiftOver24Hours,
            FieldError::new(
                hf.shift_closed_at.name(),
                "Зміна тривала понад 24 години: Z-звіт формується щодня (ст. 3 Закону № 265/95-ВР)",
            ),
        ));
    }
    // Under ПКУ п. 187.1 «б» the liabilities arise on the day of the sale, and the tax invoice of
    // the daily totals is made on that day «незалежно від дати формування Z-звіт» (ЗІР 101.06
    // № 44012). A shift that crosses a month end without the split is an error (`check_days`); one
    // that crosses midnight within a month gets a warning.
    if !is_split(doc)
        && let (Some(a), Some(b)) = (shift(&h.shift_opened_at), shift(&h.shift_closed_at))
        && a.date() != b.date()
        && Period::of(a.date()) == Period::of(b.date())
    {
        out.push(Notice::on(RetailNotice::ShiftCrossesDay, FieldError::new(
            hf.shift_opened_at.name(),
            format!(
                "Зміна перетинає межу дня ({} — {}): якщо пробито чеки двох днів, ПН за щоденними підсумками складається на кожен день продажу (п. 187.1 «б», п. 201.4 ПКУ) — заповніть «{DAYS_LABEL}» і дату чеків у рядках. Без розбивки вся зміна відображається датою Z-звіту",
                kernel::format_date_ua(a.date()),
                kernel::format_date_ua(b.date()),
            ),
        )));
    }
    // The kind of the reserved cash order follows the sign of the net cash (Положення НБУ № 148,
    // п. 25, 26 розд. III: receipts — ПКО, payments — ВКО).
    // saturate: a blank order number is checked right below
    let order = h.cash_order_number.clone().unwrap_or_default();
    let net = Payments::of(doc)?.net_cash();
    let (expected, wrong) = if net.is_negative() {
        ("видатковий (ВКО)", "ПКО-")
    } else {
        ("прибутковий (ПКО)", "ВКО-")
    };
    if !net.is_zero() && order.trim().starts_with(wrong) {
        out.push(Notice::on(RetailNotice::CashOrderKindMismatch, FieldError::new(
            CASH_ORDER_FIELD.name(),
            format!(
                "Номер {} не відповідає Z-звіту: на чисту готівку {} складається {} касовий ордер. Очистіть поле й присвойте номер знову",
                order.trim(),
                kernel::format_amount_ua(net),
                expected
            ),
        )));
    }
    let store = store_for_recalc(ctx, doc, h.store.store)?;
    let t = ZReportTables::F;
    if ctx.is_vat_payer(&doc.org, doc.date)? && !doc.rows(t.taxes.name()).is_empty() {
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        for (rate, g) in tax_groups(doc)? {
            for (gross, vat, what) in [
                (g.sales_gross, g.sales_vat, "продажів"),
                (g.returns_gross, g.returns_vat, "повернень"),
            ] {
                let expected = vat_of(&rates, gross, rate);
                if (vat - expected).abs() > policy.vat_tolerance_uah {
                    out.push(Notice::on(RetailNotice::FiscalVatDiffers, FieldError::new(
                        t.taxes.name(),
                        format!(
                            "ПДВ {what} за ставкою {}: фіскальне значення {} відрізняється від розрахункового {} \
                             більше ніж на {} (ПРРО рахує ПДВ по кожному чеку — перевірте Z-звіт)",
                            rate.code(),
                            kernel::format_amount_ua(vat),
                            kernel::format_amount_ua(expected),
                            kernel::format_amount_ua(policy.vat_tolerance_uah)
                        ),
                    )));
                }
            }
        }
    }
    let base = ZLineBase::F;
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let sales = doc.table_draft(t.sales).value;
    // saturate(input): `warnings` reads a form, a card or a draft before it is saved; the generic
    // check on save reports a malformed field
    let returns = doc.table_draft(t.returns).value;
    let bases = sales
        .iter()
        .map(|r| &r.base)
        .enumerate()
        .map(|(i, b)| (t.sales.name(), SALES_LABEL, i, b))
        .chain(
            returns
                .iter()
                .map(|r| &r.base)
                .enumerate()
                .map(|(i, b)| (t.returns.name(), RETURNS_LABEL, i, b)),
        );
    // One notice for the report, at its first row of goods of the retail excise.
    let mut excise_told = false;
    for (table, label, i, row) in bases {
        if !excise_told
            && let Some(item) = row.item
            && ctx
                .catalog_item_opt(&item.id())?
                .is_some_and(|it| it.catalog_type == Item::CODE)
        {
            let info = item_info(ctx, item)?;
            if bears_retail_excise(&info.uktzed) {
                excise_told = true;
                let vat = if ctx.is_vat_payer(&doc.org, doc.date)? {
                    " ПДВ документа пораховано з ціни разом з акцизом, а п. 188.1 ПКУ виключає його з бази ПДВ: зменште на акциз дохід і базу ПДВ, у податковій накладній за щоденними підсумками — обсяг."
                } else {
                    ""
                };
                out.push(Notice::on(RetailNotice::RetailExciseNotAccrued, FieldError::new(
                    path(table, i, base.item),
                    row_msg(
                        label,
                        i,
                        &format!(
                            "«{}» — підакцизний товар: акцизний податок з роздрібного продажу (пп. 213.1.9, 215.3.10 ПКУ) програма не нараховує — нарахуйте його ручною операцією.{vat}",
                            info.name
                        ),
                    ),
                )));
            }
        }
        // saturate: a missing name is treated as blank and checked right here
        if row.item.is_none() && row.name.as_deref().unwrap_or("").trim().is_empty() {
            out.push(Notice::on(RetailNotice::RowWithoutName, FieldError::new(
                path(table, i, base.name),
                row_msg(
                    label,
                    i,
                    "без номенклатури й найменування рядок не потрапить у податкову накладну як товар (п. 14 Порядку № 1307)",
                ),
            )));
        }
    }
    let sale_date = ReturnLine::F.sale_date;
    // Under ПКУ п. 192.1 абз. 2 the adjustment to the sale day's tax invoice cannot be registered
    // later than 1095 days after that invoice: the return is accepted, but the liabilities are not
    // decreased.
    if ctx.is_vat_payer(&doc.org, doc.date)? {
        for (i, row) in returns.iter().enumerate() {
            if let Some(day) = row.sale_date
                && let Some(last) = super::adjustment_last_day(ctx, day)?
                && doc.date > last
            {
                out.push(Notice::on(RetailNotice::ReturnPastAdjustmentTerm, FieldError::new(
                    path(t.returns, i, sale_date),
                    row_msg(
                        RETURNS_LABEL,
                        i,
                        &format!(
                            "ПН дня продажу {} старша за {} днів: розрахунок коригування вже не реєструється (п. 192.1 абз. 2 ПКУ) — податкові зобов'язання не зменшуються, ПДВ повернення списується на витрати (Дт 949 Кт 643)",
                            kernel::format_date_ua(day),
                            (last - day).num_days()
                        ),
                    ),
                )));
            }
        }
    }
    // A return of goods sold on an earlier day reverses that day's sale at its accounting value. If
    // the item was not sold in this store that day, the goods come back at the current price and a
    // later price change is not revalued.
    if let Some(s) = store
        .as_ref()
        .filter(|s| s.at_sale_prices && s.item_accounting)
    {
        for (i, row) in returns.iter().enumerate() {
            let (Some(item), Some(day)) = (row.base.item, row.sale_date) else {
                continue;
            };
            if day >= doc.date {
                continue;
            }
            // saturate: a blank quantity is rejected by the row check above
            let qty = row.base.qty.unwrap_or_default();
            if sold_value(ctx, &doc.org, s.warehouse, item, day, qty)?.is_none() {
                out.push(Notice::on(RetailNotice::ReturnWithoutSale, FieldError::new(
                    path(t.returns, i, sale_date),
                    row_msg(
                        RETURNS_LABEL,
                        i,
                        &format!(
                            "продажу цього товару в магазині {} не знайдено: товар повертається за поточною обліковою ціною без переоцінки — перевірте дату продажу",
                            kernel::format_date_ua(day)
                        ),
                    ),
                )));
            }
        }
    }
    Ok(out)
}

/// Compares the service cash of a Z-report with that day's cash orders (the Z-report itself does
/// not post them). It reads the day's cash desk movements, which come from other documents, so this
/// is a posting warning, not a form warning.
pub(super) fn service_cash_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    // saturate(input): `service_cash_warnings` reads the input of a form, a card or a draft before
    // it is saved; the generic check on save reports a malformed field
    let h = ZReportHeader::read_draft(&doc.header).value;
    let hf = ZReportHeader::F;
    let store = store_for_recalc(ctx, doc, h.store.store)?;
    if let Some(s) = &store
        && let Some(desk) = s.cash_desk
    {
        let (service_in, service_out) = (
            // saturate: a blank service deposit is none, as the Z-report prints it
            h.service_in.unwrap_or_default(),
            // saturate: a blank service payout is none, as the Z-report prints it
            h.service_out.unwrap_or_default(),
        );
        if service_in.is_positive() || service_out.is_positive() {
            let c = CashRecord::F;
            let movements = ctx.movements(
                &MovementQuery::new(CashRecord::CODE, doc.org)
                    .filter(
                        DimFilter::new()
                            .dim(c.kind, &HolderKind::Cash)
                            .dim(c.account, &HolderRef::new(desk.id())),
                    )
                    .after(MomentBound::start_of_day(doc.date))
                    .through(MomentBound::end_of_day(doc.date))
                    .exclude_recorder(doc.id),
            )?;
            let mut other: Vec<&StoredMovement> = Vec::new();
            for m in &movements {
                if ctx
                    .document_opt(&m.recorder_id)?
                    .is_none_or(|d| d.doc_type != RETAIL_SALES_REPORT)
                {
                    other.push(m);
                }
            }
            let sum = |sign: i8| -> Result<Amount> {
                other
                    .iter()
                    .filter(|m| m.sign == sign)
                    .map(|m| m.row.amount(c.amount.name()))
                    .sum()
            };
            if service_in.is_positive() && sum(1)? < service_in {
                out.push(Notice::on(RetailNotice::ServiceInWithoutOrders, FieldError::new(
                    hf.service_in.name(),
                    format!(
                        "Службове внесення {} за Z-звітом не оформлено прибутковими касовими ордерами каси магазину за цей день (оформлено {})",
                        kernel::format_amount_ua(service_in),
                        kernel::format_amount_ua(sum(1)?)
                    ),
                )));
            }
            if service_out.is_positive() && sum(-1)? < service_out {
                out.push(Notice::on(RetailNotice::ServiceOutWithoutOrders, FieldError::new(
                    hf.service_out.name(),
                    format!(
                        "Службова видача {} за Z-звітом не оформлена видатковими касовими ордерами каси магазину за цей день (оформлено {})",
                        kernel::format_amount_ua(service_out),
                        kernel::format_amount_ua(sum(-1)?)
                    ),
                )));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_times() {
        assert!(parse_datetime("2026-11-10T08:00:00").is_some());
        assert!(parse_datetime("2026-11-10T21:05").is_some());
        assert!(parse_datetime("10.11.2026 08:00").is_none());
    }
}
