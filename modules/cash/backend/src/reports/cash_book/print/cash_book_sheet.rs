//! «Вкладний аркуш касової книги»: the default form of the report «Касова книга» (`cash.book`).
//!
//! Layout source: typical form № КО-4, додаток 5 до Положення про ведення касових операцій у
//! національній валюті в Україні (постанова Правління НБУ від 29.12.2017 № 148, пункт 39 розділу
//! IV) with its explanations:
//! * every day with cash operations is a sheet of two equal parts, «Вкладний аркуш касової книги»
//!   (stays in the book) and «Звіт касира» (handed to the accountant with the cash documents), both
//!   with the same number;
//! * a sheet has «Каса за … Сторінка …», the columns «Номер документа», «Від кого отримано чи кому
//!   видано», «Номер кореспондуючого рахунку, субрахунку», «Надходження», «Видаток», the rows
//!   «Залишок на початок дня», «Разом за день», «Залишок на кінець дня», «у тому числі на
//!   зарплату», the cashier's signature and «Записи в касовій книзі перевірив і документи в
//!   кількості … прибуткових та … видаткових одержав. Бухгалтер»;
//! * pages are numbered automatically from the beginning of the year (here, the ordinal of the day
//!   among the days with operations of the cash desk in its year); at the end of a month (and of
//!   the year) the number of sheets of the month (year) is printed.
//!
//! The figures come from the computed report: its opening balance and the day groups with their
//! documents (number, person, corresponding accounts, receipt, expense).

use std::collections::BTreeSet;

use chrono::{Datelike, NaiveDate};
use engine::core_docs::OpeningBalance;
use engine::kernel::SignatoryName;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::Kind as _;
use print::words::{self, Gender};
use print::{data, format};
use serde::Serialize;

use crate::print::common::{cashier, date_quoted};
use crate::reports::book::{
    BALANCE, BookOf, CASH_PARTNER_LABEL, CORR_ACCOUNT, CORR_ACCOUNT_LABEL, DATE, EXPENSE, NUMBER,
    NUMBER_LABEL, PARTNER, RECEIPT,
};
use engine::cash::{Holder, HolderKind};

/// Code of the form.
pub const CASH_BOOK_SHEET: &str = "cash.book_sheet";

const TEMPLATE: &str = include_str!("../../../../templates/cash_book_sheet.typ");

/// Documents of a day up to which both parts of the sheet fit on one A4 page; a longer day
/// prints «Звіт касира» from a new page.
const ONE_PAGE_ROWS: usize = 10;

/// «Вкладний аркуш касової книги».
pub struct CashBookSheet;

/// The data of the template `cash_book_sheet.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SheetData<'a> {
    frame: Value,
    form_ref: [&'static str; 4],
    form_code: &'static str,
    org_name: &'a str,
    org_code: &'a str,
    org_code_label: &'a str,
    desk: &'a str,
    currency: &'a str,
    period: String,
    receipt_title: String,
    expense_title: String,
    days: Vec<Day>,
    cashier: SignatoryName,
}

/// One day's sheet: «Вкладний аркуш» and «Звіт касира».
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Day {
    date: String,
    page: String,
    opening: String,
    /// Номер документа, від кого отримано чи кому видано, кореспондуючий рахунок,
    /// надходження, видаток.
    rows: Vec<[String; 5]>,
    receipt: String,
    expense: String,
    closing: String,
    receipt_docs: String,
    expense_docs: String,
    separate: bool,
    notes: Vec<String>,
}

/// `2 (два)`.
#[expect(
    clippy::as_conversions,
    reason = "usize → u64 is lossless: no target of Rust has pointers wider than 64 bits"
)]
fn count_text(n: usize) -> String {
    format!(
        "{n} ({})",
        words::number_in_words(n as u64, Gender::Masculine)
    )
}

/// The last day of the month of `d`.
fn month_end(d: NaiveDate) -> NaiveDate {
    kernel::dates::last_day_of_month(d)
}

/// Days with movements of the cash desk from the 1st of January of `from`'s year through the end
/// of `to`'s month (the sheet numbers and the sheet counts of the months).
fn operation_days(
    ctx: &PrintCtx<'_>,
    org: Id,
    h: &Holder,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<BTreeSet<NaiveDate>> {
    // saturate: January 1 of an existing year: the fallback is unreachable
    let start = NaiveDate::from_ymd_opt(from.year(), 1, 1).unwrap_or(from);
    let q = MovementQuery::new(engine::cash::REGISTER, org)
        .filter(h.cash_filter())
        .after(MomentBound::start_of_day(start))
        .through(MomentBound::end_of_day(month_end(to)));
    // The opening balances of the money register are not cash operations.
    let mut kinds: std::collections::HashMap<Id, bool> = std::collections::HashMap::new();
    let mut days = BTreeSet::new();
    for m in ctx.movements(&q)? {
        let opening = match kinds.get(&m.recorder_id) {
            Some(k) => *k,
            None => {
                let k = ctx.document(&m.recorder_id)?.doc_type == OpeningBalance::CODE;
                kinds.insert(m.recorder_id, k);
                k
            }
        };
        if !opening {
            days.insert(m.moment.date);
        }
    }
    Ok(days)
}

/// Sheet notes printed after the last sheet of a month (and of a year) within the period.
fn closing_notes(days: &BTreeSet<NaiveDate>, day: NaiveDate, to: NaiveDate) -> Vec<String> {
    let mut out = Vec::new();
    let end = month_end(day);
    let last_of_month = days
        .range(kernel::dates::next_day(day)..=end)
        .next()
        .is_none();
    if last_of_month && to >= end {
        let n = days
            .iter()
            .filter(|d| d.year() == day.year() && d.month() == day.month())
            .count();
        out.push(format!(
            "Кількість аркушів касової книги за {} {} р.: {}",
            format::month_name(day.month()),
            day.year(),
            count_text(n)
        ));
        if day.month() == 12 {
            let n = days.iter().filter(|d| d.year() == day.year()).count();
            out.push(format!(
                "Кількість аркушів касової книги за {} рік: {}",
                day.year(),
                count_text(n)
            ));
        }
    }
    out
}

impl PrintForm for CashBookSheet {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CASH_BOOK_SHEET, "Вкладний аркуш касової книги (КО-4)")
            .report("cash.book")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, result, .. } = input else {
            return Err(Error::internal(
                "«Вкладний аркуш касової книги» друкується зі звіту «Касова книга»",
            ));
        };
        let p = BookOf::cash(params)?;
        let (org, from, to, desk) = (p.org(), p.from, p.to, p.holder);
        let h = Holder::load(
            ctx,
            HolderKind::Cash,
            &org,
            engine::cash::HolderRef::new(desk),
        )?;
        let party = ctx.organization(&org, to)?;
        let all_days = operation_days(ctx, org, &h, from, to)?;

        let mut balance = result
            .rows
            .first()
            .filter(|r| r.style == RowStyle::Total)
            .map(|r| r.cells.get_amount(BALANCE.key()))
            .transpose()?
            // saturate: a key without movements has a zero balance
            .unwrap_or(Amount::ZERO);
        let mut days = Vec::new();
        for group in result.rows.iter().filter(|r| r.style == RowStyle::Group) {
            let Some(day) = group.cells.get_date(DATE.key())? else {
                continue;
            };
            let opening = balance;
            let (mut d_in, mut d_out) = (Amount::ZERO, Amount::ZERO);
            let (mut n_in, mut n_out) = (0usize, 0usize);
            let mut rows = Vec::new();
            for r in &group.children {
                let cin = r.cells.get_amount(RECEIPT.key())?;
                let cout = r.cells.get_amount(EXPENSE.key())?;
                d_in += cin;
                d_out += cout;
                if cin.is_positive() {
                    n_in += 1;
                }
                if cout.is_positive() {
                    n_out += 1;
                }
                rows.push([
                    r.cells.text_of(NUMBER.key(), NUMBER_LABEL)?,
                    r.cells.text_of(PARTNER.key(), CASH_PARTNER_LABEL)?,
                    r.cells.text_of(CORR_ACCOUNT.key(), CORR_ACCOUNT_LABEL)?,
                    format::amount_or_blank(cin),
                    format::amount_or_blank(cout),
                ]);
            }
            balance = opening + d_in - d_out;
            // A day with the opening balance only has no sheet; its amount is carried forward.
            if !all_days.contains(&day) {
                continue;
            }
            let page = all_days
                .iter()
                .filter(|d| d.year() == day.year() && **d <= day)
                .count();
            days.push(Day {
                date: date_quoted(day),
                page: page.to_string(),
                opening: format::amount(opening),
                separate: rows.len() > ONE_PAGE_ROWS,
                rows,
                receipt: format::amount(d_in),
                expense: format::amount(d_out),
                closing: format::amount(balance),
                receipt_docs: count_text(n_in),
                expense_docs: count_text(n_out),
                notes: closing_notes(&all_days, day, to),
            });
        }

        let foreign = h.is_foreign();
        let title = "Касова книга";
        let subtitle = format!("{}, {}", h.name, period_subtitle(from, to));
        let cur = if foreign {
            format!(", {}", h.currency)
        } else {
            String::new()
        };
        let data = SheetData {
            frame: data::report_frame(title, &subtitle, false),
            form_ref: [
                "Додаток 5",
                "до Положення про ведення касових операцій",
                "у національній валюті в Україні",
                "(пункт 39 розділу IV)",
            ],
            form_code: "Типова форма № КО-4",
            org_name: &party.full_name,
            org_code: &party.code,
            // ЄДРПОУ of a legal entity, РНОКПП of a ФОП (the helper of a party)
            org_code_label: party.code_label.label(),
            desk: &h.name,
            currency: if foreign { &h.currency } else { "" },
            period: format::date_range(from, to),
            receipt_title: format!("Надходження{cur}"),
            expense_title: format!("Видаток{cur}"),
            days,
            cashier: cashier(ctx, &desk, to)?,
        };
        Ok(PrintSource::new(
            TEMPLATE,
            serde_json::to_value(&data)?,
            format!("{title} {}, {}", h.name, format::date_range(from, to)),
        )
        .with_file("/cash.typ", crate::print::common::CASH_TYP))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn month_ends_and_counts() {
        assert_eq!(month_end(d(2, 10)), d(2, 28));
        assert_eq!(month_end(d(12, 1)), d(12, 31));
        assert_eq!(count_text(2), "2 (два)");
        assert_eq!(count_text(21), "21 (двадцять один)");
    }

    #[test]
    fn notes_follow_the_last_sheet_of_a_month() {
        let days: BTreeSet<NaiveDate> = [d(3, 2), d(3, 15), d(4, 1)].into_iter().collect();
        // Not the last day of March with operations.
        assert!(closing_notes(&days, d(3, 2), d(4, 30)).is_empty());
        // The last one, the period covers the end of March: 2 sheets.
        assert_eq!(
            closing_notes(&days, d(3, 15), d(4, 30)),
            vec!["Кількість аркушів касової книги за березень 2026 р.: 2 (два)".to_string()]
        );
        // The period ends before the end of the month: the month is not over.
        assert!(closing_notes(&days, d(3, 15), d(3, 20)).is_empty());
        let dec: BTreeSet<NaiveDate> = [d(11, 3), d(12, 30)].into_iter().collect();
        assert_eq!(
            closing_notes(&dec, d(12, 30), d(12, 31)),
            vec![
                "Кількість аркушів касової книги за грудень 2026 р.: 1 (один)".to_string(),
                "Кількість аркушів касової книги за 2026 рік: 2 (два)".to_string(),
            ]
        );
    }
}
