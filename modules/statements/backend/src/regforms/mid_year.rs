//! The warning of a package of the financial statements of an enterprise that started its books in
//! the program after 1 January of the year: without it, for example, S0111007 «2026 рік» of a ТОВ
//! with books from 01.12.2026 would show the revenue of December alone, with no word about it.
//!
//! The reporting period of the financial statements is the calendar year — «Звітним періодом для
//! складання фінансової звітності є календарний рік» (ч. 1 ст. 13 Закону № 996-XIV), and the
//! interim statements are cumulative from 1 January (НП(С)БО 1 п. 3). The income statement, the
//! cash flow and the changes in equity of such a package are only the turnovers since the start of
//! the books, unless the data before it are entered (the document «Обороти до початку обліку»): its
//! turnovers make the income statement and the result of form № 4 whole, and its cash flows do the
//! same for form № 3 of the direct method. Form № 3-н (the indirect method) starts from the changes
//! of the balances, which the months before the start do not have, so it is named regardless of
//! what is entered. The balance sheet at the end of the period consists of balances, so it needs no
//! warning.
//!
//! The program does not know whether the start of the books is a transfer from another program or
//! the registration of a new enterprise (whose first reporting period begins on its registration
//! and has no turnovers before it; the norm of the shorter first period is **(unverified)**), so
//! the advice to add the figures of the previous program is addressed to an enterprise that worked
//! before the start («Якщо підприємство працювало до …»).

use chrono::{Datelike, NaiveDate};
use engine::notice::Notice;
use engine::prelude::*;
use regforms::{FillRequest, TaxPeriodKind};

use crate::model::edition::FormKind;
use crate::rules::notices::StatementsNotice;

/// The warning for a [`FillRequest`] whose period starts on 1 January, before the start of the
/// books of its organization, and ends after it, for a package of the statements `kinds`. Returns
/// `None` if the books cover the period or no statement of the package is built from turnovers.
pub(crate) fn warning(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    kinds: &[FormKind],
) -> Result<Option<Notice>> {
    let to = req.period.last_day();
    let Some(start) = engine::closing::accounting_start(ctx, &req.org)? else {
        return Ok(None);
    };
    let year_start = kernel::dates::first_day_of_year(to);
    if start <= year_start || start > to {
        return Ok(None);
    }
    // The turnovers «до початку обліку» make the income statement and the result of form № 4 whole,
    // and the cash flows make form № 3 of the direct method whole.
    let frame = engine::year_frame::YearFrame::of_date(ctx, &req.org, to)?;
    let pre = frame.pre_start(ctx)?;
    let turnovers = pre.has(&engine::year_frame::PreStartPart::Turnovers);
    let cash_flows = pre.has(&engine::year_frame::PreStartPart::CashFlows);
    let kinds: Vec<FormKind> = kinds
        .iter()
        .copied()
        .filter(|k| match k {
            FormKind::Income | FormKind::Equity => !turnovers,
            FormKind::CashFlow => !cash_flows,
            FormKind::Balance | FormKind::CashFlowIndirect | FormKind::Notes => true,
        })
        .collect();
    Ok(text(start, to, req.period.kind(), &kinds)
        .map(|t| Notice::new(StatementsNotice::MidYearPackage, t)))
}

/// The text: the statements of turnovers of the package, the period they show, the norm.
fn text(
    start: NaiveDate,
    to: NaiveDate,
    kind: TaxPeriodKind,
    kinds: &[FormKind],
) -> Option<String> {
    let has = |k: &[FormKind]| kinds.iter().any(|x| k.contains(x));
    let mut names = Vec::new();
    if has(&[FormKind::Income]) {
        names.push("фінансові результати");
    }
    if has(&[FormKind::CashFlow, FormKind::CashFlowIndirect]) {
        names.push("рух грошових коштів");
    }
    if has(&[FormKind::Equity]) {
        names.push("власний капітал");
    }
    let (subject, verb) = match names.as_slice() {
        [] => return None,
        [one] => (format!("звіт про {one}"), "показує"),
        [init @ .., last] => (
            format!("звіти про {} і {last}", init.join(", ")),
            "показують",
        ),
    };
    let income = has(&[FormKind::Income, FormKind::Equity]);
    let year = to.year();
    let period = match kind {
        TaxPeriodKind::Year => format!("{year} рік"),
        TaxPeriodKind::NineMonths => format!("9 місяців {year} року"),
        TaxPeriodKind::HalfYear => format!("I півріччя {year} року"),
        TaxPeriodKind::Quarter => format!("I квартал {year} року"),
        TaxPeriodKind::Month => format!("{year} рік до {}", kernel::format_date_ua(to)),
    };
    let year_start = kernel::dates::first_day_of_year(to);
    let direct = has(&[FormKind::CashFlow]);
    let indirect = has(&[FormKind::CashFlowIndirect]);
    let (start_text, from) = (
        kernel::format_date_ua(start),
        kernel::format_date_ua(year_start),
    );
    // What the document «Обороти до початку обліку» would make whole.
    let what = match (income, direct) {
        (true, true) => Some(format!(
            "доходи й витрати з {from} (вкладка «Доходи й витрати») і рух коштів (вкладка «Рух коштів»)"
        )),
        (true, false) => Some(format!("доходи й витрати з {from}")),
        (false, true) => Some(format!("рух коштів з {from} на вкладці «Рух коштів»")),
        (false, false) => None,
    };
    // If the document has nothing to make whole (only form № 3-н is named), there is no such
    // advice.
    let mut advice = match what {
        Some(w) => format!(
            "Якщо підприємство працювало до {start_text}, внесіть {w} документом «Обороти до початку обліку» (розділ «Головне»)"
        ),
        None => String::new(),
    };
    if indirect {
        if !advice.is_empty() {
            advice.push_str(". ");
        }
        advice.push_str(&format!(
            "Звіт про рух грошових коштів за непрямим методом виходить зі змін статей балансу, а балансу на {from} програма не має: якщо підприємство працювало до {start_text}, складіть звіт прямим методом і внесіть рух коштів з {from} на вкладці «Рух коштів» документа «Обороти до початку обліку» або доповніть звіт даними попередньої облікової програми"
        ));
    }
    Some(format!(
        "Облік у програмі ведеться з {start}: {subject} за {period} {verb} лише {start}–{end}, а звітний період фінансової звітності — календарний рік (ч. 1 ст. 13 Закону № 996-XIV). {advice}",
        start = kernel::format_date_ua(start),
        end = kernel::format_date_ua(to),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap_or_default()
    }

    #[test]
    fn the_full_set_names_every_statement_of_turnovers() {
        let t = text(
            d(2026, 7, 1),
            d(2026, 12, 31),
            TaxPeriodKind::Year,
            &[
                FormKind::Balance,
                FormKind::Income,
                FormKind::CashFlow,
                FormKind::Equity,
                FormKind::Notes,
            ],
        );
        assert_eq!(
            t.as_deref()
                .map(|t| t.split(". ").next().unwrap_or_default()),
            Some(
                "Облік у програмі ведеться з 01.07.2026: звіти про фінансові результати, рух грошових коштів і власний капітал за 2026 рік показують лише 01.07.2026–31.12.2026, а звітний період фінансової звітності — календарний рік (ч"
            )
        );
    }

    #[test]
    fn a_balance_alone_needs_no_warning() {
        assert_eq!(
            text(
                d(2026, 7, 1),
                d(2026, 12, 31),
                TaxPeriodKind::Year,
                &[FormKind::Balance]
            ),
            None
        );
    }
}
