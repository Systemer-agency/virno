//! Helpers of a statement run: the step of the presented sums, the tax period, the warnings about a
//! cash credit balance and a moved rounding difference, the rounding spec, and the year start from
//! the opening data.

use super::*;

/// A sum of presented units as thousands of hryvnias with the sign: `1 120`, `−0,4`.
pub(super) fn presented_sum_text(units: i64, step: u32) -> String {
    let text = crate::queries::view::number_text(
        units_decimal(units.abs(), step),
        if step == 100 { 1 } else { 0 },
    );
    if units < 0 {
        format!("−{text}")
    } else {
        text
    }
}

pub(super) fn snap_step(edition_id: &str, form: &str) -> u32 {
    edition::all()
        .iter()
        .find(|e| e.form == form && e.edition == edition_id)
        .map(|e| e.step)
        // saturate: a snapshot of an edition that the program no longer has uses whole thousands,
        // the step of the full forms
        .unwrap_or(1000)
}

/// The reporting period of the statements ending on `to` (`PERIOD_TYPE` of наказ № 729): the I
/// quarter (March), the half-year, the nine months or the year; any other end date gives its month.
pub fn tax_period_of(to: NaiveDate) -> TaxPeriod {
    let end = Period::of(to);
    let year = Year::of(to);
    match to.month() {
        3 => TaxPeriod::quarter_of(end),
        6 => TaxPeriod::half_year(year),
        9 => TaxPeriod::nine_months(year),
        12 => TaxPeriod::year(year),
        _ => TaxPeriod::month(end),
    }
}

/// Warns about a credit balance of a cash account (30, 31, 33) in line 1165 of the balance sheet.
/// Money is never negative, so this is a mistake in the books, and it makes the «у тому числі»
/// lines 1166 + 1167 exceed 1165 (НП(С)БО 1, ф. № 1; the control 1165 ≥ 1166 + 1167 of наказ
/// Мінфіну № 476 is (unverified)). The form shows the books as they are and names the account.
pub(super) fn cash_credit_warning(run: &mut FormRun) {
    let mut found = Vec::new();
    for c in &run.columns {
        for x in c.exact.accounts_of(crate::queries::compute::CASH_LINE) {
            if x.amount.is_negative() {
                found.push(format!(
                    "рахунок {} — кредитове сальдо {} на {}",
                    x.account,
                    money(-x.amount),
                    kernel::format_date_ua(c.to)
                ));
            }
        }
    }
    if !found.is_empty() {
        run.diagnostics.push(
            Notice::new(
                N::CashCreditBalance,
                format!(
                    "Грошові кошти не бувають від'ємними: {}. Через це рядки 1166 і 1167 разом більші за рядок 1165",
                    found.join("; ")
                ),
            )
            .into(),
        );
    }
}

/// The lines that absorbed a rounding difference of a total («різницю програма знімає на найменш
/// суттєвому «іншому» рядку і показує це бухгалтерові»).
pub(super) fn moved_diagnostics(run: &mut FormRun, moved: Vec<(String, round::Moved)>) {
    let step = run.edition.step;
    for (column, m) in moved {
        let unit = units_decimal(m.units.abs(), step);
        run.diagnostics.push(Diagnostic::from(Notice::new(
            N::RoundingDifference,
            format!(
                "{}, графа «{column}»: рядок {} подано на {unit} тис. грн {} за його арифметичне округлення — так сходиться підсумок {} (різницю округлення бере рядок «інших» або складова підсумку)",
                run.edition.display(),
                m.line,
                if m.units > 0 { "більше" } else { "менше" },
                m.total,
            ),
        )));
    }
}

/// Rounding specification of a line form (algorithm R inputs).
pub fn round_spec(ed: &Edition) -> RoundSpec {
    let mut s = RoundSpec {
        order: ed
            .value_lines()
            .filter(|l| l.section != "eps")
            .map(|l| l.code.clone())
            .collect(),
        roots: ed.roots.clone(),
        protected: ed.protected.iter().cloned().collect(),
        ..RoundSpec::default()
    };
    for l in ed.value_lines() {
        if let Some(f) = l.formula.as_deref()
            && let Ok(terms) = parse_formula(f)
        {
            s.formulas.insert(l.code.clone(), terms);
            if !l.others.is_empty() {
                s.others.insert(l.code.clone(), l.others.clone());
            }
            if !l.last.is_empty() {
                s.last.insert(l.code.clone(), l.last.clone());
            }
        }
        if l.kind == LineKind::Memo {
            s.memos.push((l.code.clone(), l.parent.clone()));
        }
    }
    s
}

/// The result of the turnovers «до початку обліку»: the income of class 7 (credit − debit) less the
/// expenses of class 9 (debit − credit). Class 8 is carried to class 9 and 23, and 79 is not
/// counted in the income of class 7.
pub(super) fn pre_start_result(pre: &PreStartData) -> Amount {
    pre.turnovers
        .iter()
        .fold(Amount::ZERO, |acc, t| match t.account.chars().next() {
            Some('7') if !t.account.starts_with(engine::acc::FINANCIAL_RESULTS.code()) => {
                acc + t.cr - t.dr
            }
            Some('9') => acc - (t.dr - t.cr),
            _ => acc,
        })
}

/// Adds the warning to a form whose column «на початок звітного року» is the opening balances
/// ([`ColumnSource::Opening`]).
pub(super) fn year_start_from_opening(run: &mut FormRun) {
    let Some(c) = run
        .columns
        .iter()
        .find(|c| c.key == "begin" && c.source == ColumnSource::Opening)
    else {
        return;
    };
    let Some(start) = c.to.succ_opt() else {
        return;
    };
    let year_start = kernel::dates::first_day_of_year(start);
    run.diagnostics.push(
        Notice::new(
            N::YearStartFromOpening,
            format!(
                "Облік у програмі ведеться з {}: графа «На початок звітного року» показує вступні залишки на {}, а не стан на {} — порівняльних показників балансу на {} немає",
                kernel::format_date_ua(start),
                kernel::format_date_ua(c.to),
                kernel::format_date_ua(year_start),
                kernel::format_date_ua(year_start),
            ),
        )
        .cause(format!(
            "Звітним періодом є календарний рік (ч. 1 ст. 13 Закону № 996-XIV), а стан на 1 січня року початку обліку — у попередній програмі: внесіть порівняльні показники балансу на {} (графа 4 балансу за попередній рік) або імпортуйте їх з XML поданої звітності",
            kernel::format_date_ua(year_start)
        ))
        .into(),
    );
}
