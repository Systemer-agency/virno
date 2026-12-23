//! The checks of «Авансовий звіт»: the expenses or the per diem, the trip dates, the rates and
//! the norm of a trip abroad, the accounts of the rows (no money accounts, 372 or off-balance
//! ones; a supplier and a contract for the supplier settlement accounts; the item, the warehouse
//! and the quantity for the stock accounts).

use engine::analytics::DraftAddress;
use engine::prelude::*;
use kernel::FxRate;

use engine::acc;
use engine::typed::{DocDraft, DocInvariants, TypedRow};

use super::model::{AdvanceReportHeader, AdvanceReportKind, ExpenseLine};
use super::per_diem::{AbroadNorm, NORM_CURRENCY, PER_DIEM_ABROAD_NORM, per_diem};
use super::{TABLE, is_supplier_settlement, row_msg, row_path};

/// The invariants of the report on its structure, reporting every error at once (the pipeline runs
/// them on posting with the generic checks). The fields are read from the stored body the way
/// posting reads them: a malformed trip date, rate or amount stops the checks (`read(…)?`), and a
/// malformed account of a row counts as no account. The per diem comes from its calculation
/// ([`per_diem`]).
impl DocInvariants for AdvanceReportKind {
    type Reading = DocDraft<AdvanceReportKind>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        // A malformed value read with `?` stops the checks with its error alone: the messages found
        // before it are dropped, as they were.
        let mut own = Vec::new();
        check(ctx, &draft.doc, &mut own)?;
        errors.extend(own);
        Ok(())
    }
}

/// The checks of the report ([`AdvanceReportKind`]'s invariants).
fn check(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let chart = ctx.chart()?;
    let h = AdvanceReportHeader::F;
    let l = ExpenseLine::F;
    let rows = doc.rows(TABLE);
    let pd = per_diem(ctx, doc)?;
    if rows.is_empty() && pd.amount.is_zero() {
        errors.push(FieldError::new(
            TABLE,
            "Додайте хоча б одну витрату або добові",
        ));
    }
    if let (Some(from), Some(to)) = (doc.header.read(h.trip_from)?, doc.header.read(h.trip_to)?)
        && to < from
    {
        errors.push(FieldError::new(
            h.trip_to.name(),
            "Дата завершення відрядження раніша за дату початку",
        ));
    }
    if doc
        .header
        .read(h.per_diem_days)?
        .is_some_and(|d| d.get() < 0)
    {
        errors.push(FieldError::new(
            h.per_diem_days.name(),
            "Кількість днів не може бути від'ємною",
        ));
    }
    if doc
        .header
        .read(h.per_diem_rate)?
        .is_some_and(|r| r.is_negative())
    {
        errors.push(FieldError::new(
            h.per_diem_rate.name(),
            "Добові не можуть бути від'ємними",
        ));
    }
    if let Some(a) = &pd.abroad {
        if a.rate_cur.is_negative() {
            errors.push(FieldError::new(
                h.per_diem_rate_cur.name(),
                "Добові не можуть бути від'ємними",
            ));
        }
        if a.rate_cur.is_positive() {
            // First the rate date of the per diem in the books, then the days of the trip: the norm
            // of every day is at the rates of that day (пп. 170.9.1 ПКУ).
            type Day = (Date, Option<FxRate>, Option<FxRate>, AbroadNorm);
            let mut dates: Vec<Day> = vec![(a.rate_date, a.fx_rate, a.eur_rate, a.norm)];
            dates.extend(
                a.days
                    .iter()
                    .map(|d| (d.date, d.fx_rate, d.eur_rate, d.norm)),
            );
            // The euro rate values only a norm in euro (from 01.01.2017); the hryvnia norm before
            // needs none.
            type RateOf = fn(&Day) -> Option<Option<FxRate>>;
            let checks: [(kernel::Currency, RateOf); 2] = [
                (a.currency, |d| Some(d.1)),
                (NORM_CURRENCY, |d| d.3.eur().map(|_| d.2)),
            ];
            for (code, rate) in checks {
                if let Some(d) = dates.iter().find(|d| rate(d) == Some(None)) {
                    errors.push(FieldError::new(
                        h.per_diem_rate_date.name(),
                        format!(
                            "Курс НБУ {code} на {} не встановлено; задайте курс у розділі «Курси валют» — без нього не визначити добові та їх норму",
                            kernel::format_date_ua(d.0)
                        ),
                    ));
                }
            }
            let zero = |n: AbroadNorm| match n {
                AbroadNorm::Eur(e) => e.is_zero(),
                AbroadNorm::Uah(a) => a.is_zero(),
            };
            if let Some(d) = dates.iter().find(|d| zero(d.3)) {
                errors.push(FieldError::new(
                    h.per_diem_rate_date.name(),
                    format!(
                        "Норма законодавства «{PER_DIEM_ABROAD_NORM}» (добові за кордоном) на {} не задано",
                        kernel::format_date_ua(d.0)
                    ),
                ));
            }
        }
    }
    // В7: the extended term of a trip paid with a card (пп. 170.9.3 «б» ПКУ в ред. до 01.04.2023)
    let mut paid_by_card = false;
    for row in rows {
        paid_by_card |= row.read(l.by_card)? == Some(true);
    }
    super::card_terms::check(ctx, doc, paid_by_card, errors)?;
    for (i, row) in rows.iter().enumerate() {
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        let amount = row.read(l.amount)?.unwrap_or(Amount::ZERO);
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        let vat = row.read(l.vat_amount)?.unwrap_or(Amount::ZERO);
        if !amount.is_positive() {
            errors.push(FieldError::new(
                row_path(i, l.amount.name()),
                row_msg(i, "сума має бути більшою за нуль"),
            ));
        }
        if vat.is_negative() || (amount.is_positive() && vat >= amount) {
            errors.push(FieldError::new(
                row_path(i, l.vat_amount.name()),
                row_msg(i, "ПДВ має бути невід'ємним і меншим за суму з ПДВ"),
            ));
        }
        if vat.is_positive() && row.blank_at(l.counterparty) {
            errors.push(FieldError::new(
                row_path(i, l.counterparty.name()),
                row_msg(i, "для податкового кредиту вкажіть постачальника"),
            ));
        }
        // The account chosen in the address, a leaf.
        let account = row
            .address_account(l.expense)
            // saturate: a blank account of a row is reported by the check of the field itself
            .unwrap_or_default()
            .to_string();
        let account_path = row_path(
            i,
            &format!("{}.{}", l.expense.name(), engine::meta::ADDRESS_ACCOUNT),
        );
        let Some(acc) = chart.get(&account) else {
            continue;
        };
        if chart.is_under(&account, engine::acc::CASH.code())
            || chart.is_under(&account, engine::acc::BANK_ACCOUNTS.code())
            || acc::ACCOUNTABLE_PERSONS.is(&account)
            || acc.off_balance
            || account == engine::acc::OPENING_BALANCES.code()
        {
            errors.push(FieldError::new(
                account_path.clone(),
                row_msg(
                    i,
                    &format!("рахунок {account} не може бути рахунком витрат авансового звіту"),
                ),
            ));
        }
        if is_supplier_settlement(&account)
            && (row.blank_at(l.counterparty) || row.blank_at(l.contract))
        {
            errors.push(FieldError::new(
                row_path(i, l.contract.name()),
                row_msg(
                    i,
                    &format!(
                        "для рахунку {account} (оплата постачальнику) вкажіть постачальника і договір"
                    ),
                ),
            ));
        }
        if acc.quantitative {
            if row.blank_at(l.item) || row.blank_at(l.warehouse) {
                errors.push(FieldError::new(
                    row_path(i, l.item.name()),
                    row_msg(
                        i,
                        &format!("для рахунку {account} вкажіть номенклатуру і склад"),
                    ),
                ));
            }
            if !row.read(l.qty)?.is_some_and(|q| q.is_positive()) {
                errors.push(FieldError::new(
                    row_path(i, l.qty.name()),
                    row_msg(i, "кількість має бути більшою за нуль"),
                ));
            }
        }
    }
    Ok(())
}
