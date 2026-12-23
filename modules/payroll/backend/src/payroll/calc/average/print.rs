//! What the fingerprint of a base period ([`super::BasePrint`]) reads besides its months: the
//! employment terms of the window and the employee's absences in it. The values are recorded field
//! by field, each written as its own text (an id as its UUID, an account as its code, a rate and an
//! amount as their decimals, an absence by its code), and not as the `Debug` of the types that hold
//! them. So retyping a field (`Option<Id>` → `Option<Ref<Position>>`, `String` → `Account`) prints
//! the same text, and the stamps of the documents kept in the databases stay valid ([`PrintText`],
//! the tests).

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{Account, Ref};

use crate::hr::{Absence, AbsenceKind, Terms, WorkRate};

/// The version of the fingerprint a stamp keeps ([`super::BasePrint::version`]): `2` is the
/// explicit record of this module. A fingerprint without a version (`0`) is the one from the
/// `Debug` of the terms (an earlier version); it never matches, so its document is computed in
/// full, with the reason in the log, and its next fill stamps it anew.
pub const PRINT_VERSION: u32 = 2;

/// A value as the text of the fingerprint: the same text regardless of the type that holds it.
pub trait PrintText {
    fn print_text(&self) -> String;
}

impl PrintText for Id {
    fn print_text(&self) -> String {
        self.to_string()
    }
}

impl<K> PrintText for Ref<K> {
    fn print_text(&self) -> String {
        self.id().to_string()
    }
}

impl PrintText for String {
    fn print_text(&self) -> String {
        self.clone()
    }
}

impl PrintText for Account {
    fn print_text(&self) -> String {
        self.code().to_string()
    }
}

impl PrintText for WorkRate {
    fn print_text(&self) -> String {
        self.text()
    }
}

impl PrintText for Amount {
    fn print_text(&self) -> String {
        self.to_string()
    }
}

fn opt<T: PrintText>(v: Option<&T>) -> Option<String> {
    v.map(PrintText::print_text)
}

/// A part of the employment in the window with its terms.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct TermsPrint {
    from: NaiveDate,
    to: NaiveDate,
    salary: String,
    rate: String,
    position: Option<String>,
    division: Option<String>,
    schedule: Option<String>,
    expense_account: Option<String>,
    hourly: bool,
    expense_item: Option<String>,
}

impl TermsPrint {
    fn of(from: NaiveDate, to: NaiveDate, t: &Terms) -> Self {
        // Names every field of the terms, so a new one requires a decision about this print.
        let Terms {
            salary,
            rate,
            position,
            division,
            schedule,
            expense_account,
            hourly,
            expense_item,
            // The types of R in the address of the wages are not part of the base of the average.
            dims: _,
        } = t;
        TermsPrint {
            from,
            to,
            salary: salary.print_text(),
            rate: rate.print_text(),
            position: opt(position.as_ref()),
            division: opt(division.as_ref()),
            schedule: opt(schedule.as_ref()),
            expense_account: opt(expense_account.as_ref()),
            hourly: *hourly,
            expense_item: opt(expense_item.as_ref()),
        }
    }
}

/// An absence of the employee in the window.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AbsencePrint {
    doc: String,
    /// The kind by the name of its variant (`SUSPENSION`, `PAID_VACATION`).
    kind: AbsenceKind,
    from: NaiveDate,
    to: NaiveDate,
}

/// The record the digest of a fingerprint is of.
#[derive(serde::Serialize)]
struct ContextPrint {
    terms: Vec<TermsPrint>,
    absences: Vec<AbsencePrint>,
}

/// The context text of a fingerprint: the parts of the employment `terms` (from, to, the terms) and
/// the `absences`, in their order.
pub fn context_text<'a>(
    terms: &[(NaiveDate, NaiveDate, Terms)],
    absences: impl IntoIterator<Item = &'a Absence>,
) -> String {
    let print = ContextPrint {
        terms: terms
            .iter()
            .map(|(from, to, t)| TermsPrint::of(*from, *to, t))
            .collect(),
        absences: absences
            .into_iter()
            .map(|a| AbsencePrint {
                doc: a.doc.print_text(),
                kind: a.kind,
                from: a.from,
                to: a.to,
            })
            .collect(),
    };
    // saturate: a record of strings, dates and a bool serializes always; the fallback is never taken
    serde_json::to_string(&print).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn id(n: u128) -> Id {
        Id::from_u128(n)
    }

    fn terms() -> Terms {
        Terms {
            salary: Amount::from_int(20_000),
            rate: WorkRate::new(dec!(0.50)),
            position: Some(id(1)),
            division: Some(id(2)),
            schedule: None,
            expense_account: Some("92".to_string()),
            hourly: false,
            expense_item: Some(id(3)),
            dims: engine::analytics::Analytics::new(),
        }
    }

    /// The text of the fingerprint is pinned: a change to it changes every stamp kept in the
    /// databases, so it needs a new [`PRINT_VERSION`] and is never a side effect.
    #[test]
    fn the_text_of_the_fingerprint_is_pinned() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let absence = Absence {
            doc: id(9),
            kind: AbsenceKind::PaidVacation,
            from: d("2026-02-02"),
            to: d("2026-02-06"),
            number: "В-1".to_string(),
            employee: id(4),
            percent: None,
            short_tenure: false,
            cause: String::new(),
            open_end: false,
        };
        let text = context_text(&[(d("2026-01-01"), d("2026-03-31"), terms())], [&absence]);
        assert_eq!(
            text,
            r#"{"terms":[{"from":"2026-01-01","to":"2026-03-31","salary":"20000.00","rate":"0.5","position":"00000000-0000-0000-0000-000000000001","division":"00000000-0000-0000-0000-000000000002","schedule":null,"expenseAccount":"92","hourly":false,"expenseItem":"00000000-0000-0000-0000-000000000003"}],"absences":[{"doc":"00000000-0000-0000-0000-000000000009","kind":"PAID_VACATION","from":"2026-02-02","to":"2026-02-06"}]}"#
        );
    }

    /// Retyping a field of the terms prints the same text (an id held as `Id` or as `Ref<K>`, an
    /// account held as a `String` or as an `Account`), so the stamps stay valid.
    #[test]
    fn typing_a_field_of_the_terms_leaves_the_fingerprint() {
        let raw = Some(id(7));
        let typed: Option<Ref<engine::kinds::Employee>> = Some(Ref::new(id(7)));
        assert_eq!(opt(raw.as_ref()), opt(typed.as_ref()));
        let text = Some("661".to_string());
        let account = Some(engine::acc::WAGES.account());
        assert_eq!(opt(text.as_ref()), opt(account.as_ref()));
        assert_eq!(
            WorkRate::new(dec!(1.00)).print_text(),
            WorkRate::FULL.print_text()
        );
    }
}
