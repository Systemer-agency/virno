//! The provider of [`engine::year_frame::PriorYear`]: a figure of the previous year with its
//! source. It is the only place where «the previous year» is looked up for the category of the
//! enterprise, the limits of the profit tax and the reports of Дія Сіті.
//!
//! The order:
//! 1. the comparatives in the statements for the frame's year (`statements.comparatives.set` or the
//!    import of a filed XML; column «На початок звітного року» for the state at the beginning of
//!    the year, «За аналогічний період попереднього року» for the turnovers), in any form of the
//!    statement (№ 1 / 1-м / 1-мс, № 2 / 2-м / 2-мс), with the totals computed by the formulas of
//!    the edition they were entered by. While the program has the books of that period they
//!    override the ledger as they do in the statements: source [`PriorYearSource::Entered`];
//!    otherwise [`PriorYearSource::Comparatives`];
//! 2. the ledger, when the program has the books of the period ([`YearFrame`]): the state at the
//!    beginning of the year, when the books start on 1 January of the frame's year or earlier (the
//!    opening balances dated 31.12 are that state); the turnovers of the previous year, when the
//!    books start on 1 January of the previous year or earlier. A start date that the card does not
//!    know counts as «the books cover the year» (as [`YearFrame`] does), but then a ledger with
//!    nothing in that period is «unknown», not a silent zero;
//! 3. otherwise `None`: the program does not know the figure, and the consumer says so.

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::year_frame::{PriorColumn, PriorYear, YearFrame};
use kernel::Sourced;

use crate::model::edition::{self, Edition, FormKind};
use crate::queries::store::{self, Comparative};

/// The provider of the statements.
struct StatementsPriorYear;

impl PriorYear for StatementsPriorYear {
    fn figure(
        &self,
        ctx: &dyn PostingReads,
        frame: &YearFrame,
        form: &str,
        column: PriorColumn,
        line: &str,
        to: NaiveDate,
    ) -> Result<Option<Sourced<Amount>>> {
        prior_year_figure(ctx, frame, form, column, line, to)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<dyn PriorYear>(StatementsPriorYear);
}

/// The forms of a statement whose comparatives can answer for `form` (`"1"`, `"1-м"`, `"2-мс"`, …),
/// with the requested one first.
fn forms_of(form: &str) -> Result<(FormKind, Vec<&'static str>)> {
    let code = edition::form_code(form)
        .ok_or_else(|| Error::internal(format!("PriorYear: невідома форма «{form}»")))?;
    let (kind, all): (FormKind, [&'static str; 3]) = match code.chars().next() {
        Some('1') => (FormKind::Balance, ["1", "1-м", "1-мс"]),
        Some('2') => (FormKind::Income, ["2", "2-м", "2-мс"]),
        _ => {
            return Err(Error::internal(format!(
                "PriorYear: показники попереднього року є лише для форм № 1 і № 2, а не «{form}»"
            )));
        }
    };
    let mut forms = vec![code];
    forms.extend(all.into_iter().filter(|f| *f != code));
    Ok((kind, forms))
}

/// The lines of the full form № 2 that make up the totals the small forms have: «Разом доходи»
/// (2280) and «Разом витрати» (2285). The latter are the expenses «від будь-якої діяльності»
/// (операційна, фінансова, інвестиційна, without the profit tax 2300: пп. 140.5.17 ПКУ), which in
/// form № 2 are the lines 2050, 2130, 2150, 2180, 2250, 2255, 2270 (ЗІР № 42051).
const FULL_INCOME_TOTALS: &[(&str, &[&str])] = &[
    ("2280", &["2000", "2010", "2120", "2200", "2220", "2240"]),
    (
        "2285",
        &["2050", "2130", "2150", "2180", "2250", "2255", "2270"],
    ),
];

/// The value of `line` in a column of `ed` whose value lines are `values` (with the formulas
/// applied). A total of the small forms that the full form № 2 lacks is the sum of its lines.
fn line_value(
    ed: &Edition,
    values: &std::collections::BTreeMap<String, Amount>,
    line: &str,
) -> Option<Amount> {
    if ed.line(line).is_some() {
        return values.get(line).copied();
    }
    FULL_INCOME_TOTALS
        .iter()
        .find(|(code, _)| *code == line && ed.form == "2")
        .map(|(_, parts)| parts.iter().filter_map(|p| values.get(*p).copied()).sum())
}

/// The figure of `line` from the stored comparatives of one form (`None` if that form has none).
fn from_comparatives(
    stored: &[Comparative],
    form: &str,
    column: &str,
    month: u32,
    line: &str,
) -> Result<Option<(Amount, bool)>> {
    let lines: Vec<&Comparative> = stored
        .iter()
        .filter(|c| c.form == form && c.column == column && c.month == month)
        .collect();
    let Some(first) = lines.first() else {
        return Ok(None);
    };
    let ed = edition::by_id(&format!("{form}@{}", first.edition)).ok_or_else(|| {
        Error::internal(format!(
            "порівняльні показники форми № {form} введено за невідомим виданням {}",
            first.edition
        ))
    })?;
    let mut values = std::collections::BTreeMap::new();
    for c in &lines {
        let v = c
            .exact
            .or_else(|| {
                c.presented
                    .map(|p| p.hryvnias().round(kernel::Rounding::Kopeck))
            })
            // A stored comparative has the exact or the presented value (`comparatives_set` refuses
            // a line with neither): without both the row is damaged.
            .ok_or_else(|| {
                Error::internal(format!(
                    "порівняльний показник рядка {} форми № {form} без значення",
                    c.line
                ))
            })?;
        values.insert(c.line.clone(), v);
    }
    for l in ed.value_lines() {
        values.entry(l.code.clone()).or_default();
    }
    crate::domain::formulas::apply_formulas(&ed.lines, &mut values);
    let manual = lines
        .iter()
        .any(|c| c.source == crate::queries::store::ComparativeSource::Manual);
    Ok(line_value(ed, &values, line).map(|v| (v, manual)))
}

/// The figure of the previous year (see the module).
pub fn prior_year_figure(
    ctx: &dyn PostingReads,
    frame: &YearFrame,
    form: &str,
    column: PriorColumn,
    line: &str,
    to: NaiveDate,
) -> Result<Option<Sourced<Amount>>> {
    let (kind, forms) = forms_of(form)?;
    let year = frame.year();
    let prev = year
        .prev()
        .ok_or_else(|| Error::internal("PriorYear: року перед цим немає"))?;
    let (col_key, month, ledger_known) = match column {
        PriorColumn::YearStart => (
            "begin",
            0,
            frame
                .accounting_start()
                .is_none_or(|s| s <= year.first_day()),
        ),
        PriorColumn::PreviousYear => (
            "previous",
            to.month(),
            frame
                .accounting_start()
                .is_none_or(|s| s <= prev.first_day()),
        ),
    };
    if kind == FormKind::Balance && column == PriorColumn::PreviousYear {
        return Err(Error::internal(
            "PriorYear: баланс має лише графу «на початок звітного року»",
        ));
    }
    let stored = store::comparatives_of(ctx, frame.org(), year.get())?;
    for f in &forms {
        if let Some((value, manual)) = from_comparatives(&stored, f, col_key, month, line)? {
            return Ok(Some(if ledger_known && manual {
                Sourced::entered(value)
            } else {
                Sourced::from_comparatives(value)
            }));
        }
    }
    if !ledger_known {
        return Ok(None);
    }
    let ledger_form = forms[0];
    let column = match column {
        PriorColumn::YearStart => {
            let end = prev.last_day();
            let ed = edition::select(ledger_form, end, None).map_err(Error::business)?;
            let col = crate::queries::compute::balance(ctx, frame.org(), end, ed)?;
            (ed, col)
        }
        PriorColumn::PreviousYear => {
            let end = crate::queries::run::year_earlier(to);
            let policy =
                crate::model::policy::StatementsPolicy::of(&ctx.policy(frame.org(), end)?)?;
            let ed = edition::select(ledger_form, end, policy.edition_for(ledger_form))
                .map_err(Error::business)?;
            let col = crate::queries::compute::income(
                ctx,
                frame.org(),
                prev.first_day(),
                end,
                ed,
                &policy,
            )?;
            (ed, col)
        }
    };
    let (ed, col) = column;
    // A start the card does not know: an empty ledger of the period is «unknown», not a zero.
    if frame.accounting_start().is_none() && col.values.values().all(|v| v.is_zero()) {
        return Ok(None);
    }
    // A line the ledger has no turnover of is a zero line of the form, the totals by its formulas.
    let mut values = col.values;
    for l in ed.value_lines() {
        values.entry(l.code.clone()).or_default();
    }
    crate::domain::formulas::apply_formulas(&ed.lines, &mut values);
    Ok(line_value(ed, &values, line).map(Sourced::from_ledger))
}
