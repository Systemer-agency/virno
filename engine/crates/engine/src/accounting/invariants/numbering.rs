//! `engine.document_numbering_continuous` («нові сімейства правил»: безперервна нумерація ПН і
//! касових ордерів): the documents of a type with [`Cap::ContinuousNumbering`] hold the numbers 1…N
//! of the engine's sequence for the type in each year of an organization: no number is missing and
//! none is held twice.
//!
//! This is the sequence that `doc.save` numbers new documents from (`ПКО-000017`: the prefix of the
//! type and the digits, per organization and year of the date, `WriteCtx::next_document_number`). A
//! number of the sequence is held by a document of the type (draft, posted or marked for deletion;
//! a document is never removed, so it keeps its number) or, for the cash orders, by a document of
//! another module that reserved it (the receipt cash order of a Z-report,
//! [`crate::cash::ORDER_NUMBER_FIELD`]). A number typed by hand with another prefix is not in the
//! sequence.
//!
//! Norms. Cash orders: every receipt and expense cash order is registered in the journal КО-3
//! before it goes to the cash desk (Положення НБУ № 148 п. 33 розд. III) and recorded in the cash
//! book under its number (п. 39 розд. IV), so a missing number is an order the books cannot account
//! for (unverified: the Положення does not name «безперервна нумерація» in so many words). Tax
//! invoices: the payer sets the order of the numbering, and a sequential number is not repeated on
//! one date (п. 6 Порядку заповнення податкової накладної, наказ Мінфіну № 1307); a break in the
//! sequence is not a violation of the Порядок (ДПС, ЗІР 101.27). Hence a warning: the gap is shown
//! to the accountant (a document typed with a number out of turn), and nothing is blocked.

use std::collections::BTreeMap;

use chrono::Datelike;
use kernel::Id;
use serde::Serialize;

use super::links::value;

use crate::accounting::caps::Cap;
use crate::accounting::cash::OrderKind;
use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::storage::tables::CASH_ORDER_NUMBER;

/// Code of [`DocumentNumberingContinuous`].
pub const DOCUMENT_NUMBERING_CONTINUOUS: &str = "engine.document_numbering_continuous";

/// How many missing numbers a finding names (the rest are counted).
const SHOWN: usize = 10;

pub struct DocumentNumberingContinuous;

/// The sequence number of `prefix` that a document number holds (`ПКО-000017` → 17).
fn serial(prefix: &str, number: &str) -> Option<i64> {
    kernel::DocNumber::parse(number).ok()?.serial(prefix)
}

/// What the numbers of one year of a sequence show: the missing numbers below the largest and
/// the numbers held more than once.
#[derive(Debug, Default, PartialEq, Eq)]
struct Breaks {
    missing: Vec<i64>,
    twice: Vec<i64>,
}

/// `first` is the first number of the sequence in the program («Початковий номер»): the program the
/// books came from issued the numbers below it, so none of them is missing.
fn breaks(held: &BTreeMap<i64, usize>, first: i64) -> Breaks {
    // saturate: a year without numbers has the largest 0
    let max = held.keys().next_back().copied().unwrap_or(0);
    Breaks {
        missing: (first.max(1)..=max)
            .filter(|n| !held.contains_key(n))
            .collect(),
        twice: held
            .iter()
            .filter(|(_, c)| **c > 1)
            .map(|(n, _)| *n)
            .collect(),
    }
}

impl Invariant for DocumentNumberingContinuous {
    fn code(&self) -> &str {
        DOCUMENT_NUMBERING_CONTINUOUS
    }

    fn label(&self) -> &str {
        "Касові ордери й податкові накладні пронумеровано без пропусків і повторів у межах року"
    }

    fn norm(&self) -> &str {
        "Положення НБУ № 148 п. 33 розд. III (реєстрація касових ордерів у журналі), п. 39 розд. IV (касова книга); Порядок заповнення податкової накладної (наказ Мінфіну № 1307) п. 6 (порядок нумерації встановлює платник) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3, `In·Warn`: neither norm explicitly requires numbering without gaps (see the module
    /// documentation), so the rule shows a gap to the accountant and blocks nothing (option (а)).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Положення НБУ № 148",
                "п. 33 розд. III, п. 39 розд. IV",
            ))
            .also(Basis::new("Порядок № 1307", "п. 6"))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let app = read.app();
        let types = app.documents_with(Cap::ContinuousNumbering);
        if types.is_empty() {
            return Ok(());
        }
        // The numbering is per year: the years of the area, whole.
        let from = area
            .from
            .and_then(|d| chrono::NaiveDate::from_ymd_opt(d.year(), 1, 1));
        let to = area.to.and_then(|d| kernel::dates::year_last_day(d.year()));
        let series: Vec<String> = [OrderKind::Receipt, OrderKind::Expense]
            .into_iter()
            .filter_map(|k| k.doc_type(read))
            .collect();
        for ty in types {
            let Some(meta) = app.document_meta(&ty) else {
                continue;
            };
            let prefix = meta.number_prefix.clone();
            if prefix.is_empty() {
                continue;
            }
            let (held, first) = held_numbers(read, org, &ty, &prefix, from, to, &series)?;
            for (year, numbers) in &held {
                let start = read.numbering_of(org, &ty, *year)?.first();
                let b = breaks(numbers, start);
                let name = |n: i64| {
                    // saturate: the number of documents in a year is far below `u64::MAX` and never
                    // negative
                    kernel::DocNumber::sequential(&prefix, u64::try_from(n).unwrap_or(0))
                        .into_string()
                };
                let at = kernel::dates::year_last_day(*year);
                if !b.missing.is_empty() {
                    let shown: Vec<String> =
                        b.missing.iter().take(SHOWN).map(|n| name(*n)).collect();
                    let more = if b.missing.len() > SHOWN {
                        format!(" і ще {}", b.missing.len() - SHOWN)
                    } else {
                        String::new()
                    };
                    let mut f = Finding::new(format!(
                        "Нумерація «{}» за {year} рік має пропуски: немає документів з номерами {}{more}",
                        meta.label_plural,
                        shown.join(", ")
                    ))
                    .cause("Номер документа введено вручну не по черзі або документ з цим номером створено в іншій програмі")
                    .fix("Перевірте журнал документів: зіпсований чи втрачений документ оформіть з пропущеним номером або поясніть пропуск у журналі реєстрації")
                    .key(value(&GapKey {
                        doc_type: &ty,
                        year,
                        kind: "missing",
                    }))
                    .details(value(&MissingFigures {
                        doc_type: &ty,
                        year,
                        missing: &b.missing,
                    }));
                    if let Some(d) = at {
                        f = f.at(d);
                    }
                    if let Some(id) = first.get(year) {
                        f = f.document(*id);
                    }
                    out.push(f);
                }
                if !b.twice.is_empty() {
                    let shown: Vec<String> = b.twice.iter().take(SHOWN).map(|n| name(*n)).collect();
                    let mut f = Finding::new(format!(
                        "Нумерація «{}» за {year} рік: номер має більше ніж один документ — {}",
                        meta.label_plural,
                        shown.join(", ")
                    ))
                    .key(value(&GapKey {
                        doc_type: &ty,
                        year,
                        kind: "twice",
                    }))
                    .details(value(&TwiceFigures {
                        doc_type: &ty,
                        year,
                        twice: &b.twice,
                    }));
                    if let Some(d) = at {
                        f = f.at(d);
                    }
                    out.push(f);
                }
            }
        }
        Ok(())
    }
}

/// Year → number of the sequence → how many documents hold it.
type Held = BTreeMap<i32, BTreeMap<i64, usize>>;

/// The sequence numbers of a document type held in the years of `from`…`to`: (year, number) → how
/// many documents hold it, plus the first holder of each year. A number is held by a document of
/// the type (in any state) or, for the cash orders (`series`), by a document of another module that
/// reserved it (the key [`CASH_ORDER_NUMBER`]).
fn held_numbers(
    read: &crate::ctx::ReadCtx<'_>,
    org: &Id,
    ty: &str,
    prefix: &str,
    from: Option<chrono::NaiveDate>,
    to: Option<chrono::NaiveDate>,
    series: &[String],
) -> Result<(Held, BTreeMap<i32, Id>)> {
    let mut held: Held = BTreeMap::new();
    let mut first: BTreeMap<i32, Id> = BTreeMap::new();
    let mut note = |date: chrono::NaiveDate, number: &str, id: Id| {
        if let Some(n) = serial(prefix, number) {
            *held.entry(date.year()).or_default().entry(n).or_default() += 1;
            first.entry(date.year()).or_insert(id);
        }
    };
    {
        let mut stmt = read.conn().prepare_cached(
            "SELECT number, date, id FROM pri_core_documents WHERE org_id = ?1 AND type = ?2
               AND (?3 IS NULL OR date >= ?3) AND (?4 IS NULL OR date <= ?4)
             ORDER BY date, seq",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, ty, from, to], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, chrono::NaiveDate>(1)?,
                r.get::<_, Id>(2)?,
            ))
        })?;
        for row in rows {
            let (number, date, id) = row?;
            note(date, &number, id);
        }
    }
    if series.iter().any(|s| s == ty) {
        // The numbers of the cash orders another module reserved for its documents: the key
        // `CASH_ORDER_NUMBER`, its expression and the condition of its index.
        const RESERVED: &str = crate::__const_concat!(
            "SELECT ",
            CASH_ORDER_NUMBER.number(),
            ", date, id FROM pri_core_documents WHERE org_id = ?1 AND type <> ?2 AND ",
            CASH_ORDER_NUMBER.condition,
            " AND (?3 IS NULL OR date >= ?3) AND (?4 IS NULL OR date <= ?4) ORDER BY date, seq"
        );
        let mut stmt = read.conn().prepare_cached(RESERVED)?;
        let rows = stmt.query_map(rusqlite::params![org, ty, from, to], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, chrono::NaiveDate>(1)?,
                r.get::<_, Id>(2)?,
            ))
        })?;
        for row in rows {
            let (number, date, id) = row?;
            if let Some(number) = number {
                note(date, &number, id);
            }
        }
    }
    Ok((held, first))
}

/// The largest sequence number of a document type of an organization held in a year (by a document
/// of the type or, for a cash order, a number that another module reserved): «Початковий номер»
/// must be above it (`numbering.start.set`). `None` if the type has no prefix or no number of the
/// sequence is held.
pub fn largest_held(
    read: &crate::ctx::ReadCtx<'_>,
    org: &Id,
    ty: &str,
    year: i32,
) -> Result<Option<i64>> {
    let Some(meta) = read.app().document_meta(ty) else {
        return Ok(None);
    };
    if meta.number_prefix.is_empty() {
        return Ok(None);
    }
    let series: Vec<String> = [OrderKind::Receipt, OrderKind::Expense]
        .into_iter()
        .filter_map(|k| k.doc_type(read))
        .collect();
    let (from, to) = (
        chrono::NaiveDate::from_ymd_opt(year, 1, 1),
        kernel::dates::year_last_day(year),
    );
    let (held, _) = held_numbers(read, org, ty, &meta.number_prefix, from, to, &series)?;
    Ok(held.get(&year).and_then(|n| n.keys().next_back().copied()))
}

/// The key of a numbering finding for a type in a year: the gaps or the repeats.
#[derive(Serialize)]
struct GapKey<'a, T: Serialize + ?Sized, Y: Serialize> {
    #[serde(rename = "type")]
    doc_type: &'a T,
    year: Y,
    kind: &'static str,
}

/// The details of the gaps in a numbering.
#[derive(Serialize)]
struct MissingFigures<'a, T: Serialize + ?Sized, Y: Serialize, N: Serialize + ?Sized> {
    #[serde(rename = "type")]
    doc_type: &'a T,
    year: Y,
    missing: &'a N,
}

/// The details of the repeats in a numbering.
#[derive(Serialize)]
struct TwiceFigures<'a, T: Serialize + ?Sized, Y: Serialize, N: Serialize + ?Sized> {
    #[serde(rename = "type")]
    doc_type: &'a T,
    year: Y,
    twice: &'a N,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_serial_is_the_digits_after_the_prefix_of_the_type() {
        assert_eq!(serial("ПКО-", "ПКО-000017"), Some(17));
        assert_eq!(serial("ПКО-", "ВКО-000017"), None);
        assert_eq!(serial("ПКО-", "ПКО-17а"), None);
        assert_eq!(serial("ПКО-", "ПКО-000000"), None);
        assert_eq!(serial("ПН-", "ПН-"), None);
    }

    #[test]
    fn gaps_below_the_largest_number_and_numbers_held_twice() {
        let held: BTreeMap<i64, usize> = [(1, 1), (2, 2), (4, 1), (7, 1)].into_iter().collect();
        assert_eq!(
            breaks(&held, 1),
            Breaks {
                missing: vec![3, 5, 6],
                twice: vec![2]
            }
        );
        assert_eq!(breaks(&BTreeMap::new(), 1), Breaks::default());
    }

    #[test]
    fn the_numbers_below_the_start_of_the_numbering_are_not_missing() {
        // With «Початковий номер» 5, the numbers 1…4 were issued in BAS.
        let held: BTreeMap<i64, usize> = [(5, 1), (7, 1)].into_iter().collect();
        assert_eq!(
            breaks(&held, 5),
            Breaks {
                missing: vec![6],
                twice: vec![]
            }
        );
    }
}
