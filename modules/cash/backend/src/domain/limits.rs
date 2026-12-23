//! Cash settlement limit per day.
//!
//! Положення про ведення касових операцій у національній валюті в Україні (постанова Правління НБУ
//! від 29.12.2017 № 148), п. 6 розд. II: during one day an enterprise may settle in cash
//! * with another business (legal entity or ФОП) up to 10 000 грн inclusive; a ФОП is a «суб'єкт
//!   господарювання» of розд. I п. 1 of the same Положення;
//! * with an individual up to 50 000 грн inclusive: «фізична особа — громадянин України, іноземець,
//!   особа без громадянства, яка не здійснює підприємницької діяльності» (розд. I п. 3 пп. 19), so
//!   this includes a nonresident individual,
//!
//! by one or several payment documents. The limits are norms of the legislation
//! (`setup::norms::CASH_LIMIT_BUSINESS` / `CASH_LIMIT_INDIVIDUAL`) with their legal reference, so a
//! change of the regulation is one new version of the norm.
//!
//! What is counted for a counterparty and a day (separately for money received and money paid):
//! * posted «Прибутковий касовий ордер» / «Видатковий касовий ордер» of hryvnia cash desks with a
//!   settlement operation (payment, refund) of that counterparty;
//! * rows of posted advance reports where an accountable person paid that supplier in cash (row
//!   date = the date of the supplier's document, or the report date), unless the row is marked
//!   «Оплачено карткою» or the report is a report on a business trip.
//!
//! П. 8 розд. II: the limits do not apply to settlements with the budgets and the funds, donations
//! and charity, «використання готівки, виданої на відрядження», payments of wages and the funds of
//! НАБУ, БЕБ and ДБР. Payments to the budget, wages and advances are not settlement operations of
//! the money documents, so they are never counted; the rows of a trip report are skipped. The
//! control works in documents (a warning or an error by the policy option `cash.cashLimitControl`)
//! and in the closing step `cash.control`. [`crate::queries::limits`] reads the documents; this
//! file holds the rules.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::TypedRow;

use crate::documents::advance_report::model::{
    AdvanceReportHeader, AdvanceReportTables, ExpenseLine,
};

use crate::model::ops::Direction;

/// Basis cited in messages.
pub const NORM: &str = "п. 6 розд. II Положення НБУ № 148";

/// One cash payment counted for the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Payment {
    pub date: Date,
    pub counterparty: Id,
    pub direction: Direction,
    pub amount: Amount,
    pub doc: Id,
}

/// Total cash settlements with a counterparty in one direction on a day that exceed the limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excess {
    pub date: Date,
    pub counterparty: Id,
    pub counterparty_name: String,
    pub direction: Direction,
    pub total: Amount,
    pub limit: Amount,
    /// Documents of the day in moment order (the last one completes the excess).
    pub documents: Vec<Id>,
}

impl Excess {
    pub fn excess(&self) -> Amount {
        self.total - self.limit
    }

    /// Text of the warning: «… 11 000,00 грн > 10 000,00 грн, перевищення 1 000,00 грн …».
    pub fn message(&self) -> String {
        excess_text(
            &self.counterparty_name,
            &kernel::format_date_ua(self.date),
            self.direction,
            self.total,
            self.limit,
        )
    }
}

/// The text of an excess by its parts: the warning of the document ([`Excess::message`]) and the
/// finding of the rule `cash.settlement_limit`, which has the key of the day only.
pub fn excess_text(
    counterparty_name: &str,
    date: &str,
    direction: Direction,
    total: Amount,
    limit: Amount,
) -> String {
    let what = match direction {
        Direction::In => "отримано",
        Direction::Out => "сплачено",
    };
    format!(
        "Розрахунки готівкою з {counterparty_name} за {date} ({what}): {} грн > {} грн, перевищення {} грн — гранична сума розрахунків готівкою протягом дня ({NORM})",
        kernel::format_amount_ua(total),
        kernel::format_amount_ua(limit),
        kernel::format_amount_ua(total - limit),
    )
}

/// Whether an advance report is a report on a business trip: the trip dates or a per-diem amount
/// are filled (the report form of наказ Мінфіну № 841 is common for trips and other advances).
pub fn is_trip_report(doc: &Document) -> Result<bool> {
    let h = AdvanceReportHeader::F;
    Ok(doc.header.read(h.trip_from)?.is_some()
        || doc.header.read(h.trip_to)?.is_some()
        || doc
            .header
            .read(h.per_diem_amount)?
            .is_some_and(|a| a.is_positive()))
}

/// Rows of an advance report paid in cash to suppliers. A trip report gives none: the limits
/// «не стосуються … використання готівки, виданої на відрядження» (пп. 3 п. 8 розд. II
/// Положення НБУ № 148).
pub fn advance_report_payments(doc: &Document) -> Result<Vec<Payment>> {
    let mut out = Vec::new();
    if is_trip_report(doc)? {
        return Ok(out);
    }
    let l = ExpenseLine::F;
    for row in doc.rows(AdvanceReportTables::F.expenses.name()) {
        // saturate: a blank flag in a draft is off
        if row.read(l.by_card)?.unwrap_or(false) {
            continue;
        }
        let Some(counterparty) = row.read(l.counterparty)?.map(|r| r.id()) else {
            continue;
        };
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let amount = row.read(l.amount)?.unwrap_or(Amount::ZERO);
        if !amount.is_positive() {
            continue;
        }
        out.push(Payment {
            // saturate: a row without its own date is paid on the document date
            date: row.read(l.doc_date)?.unwrap_or(doc.date),
            counterparty,
            direction: Direction::Out,
            amount,
            doc: doc.id,
        });
    }
    Ok(out)
}

/// Whether a counterparty is an individual who is not a business (розд. I п. 3 пп. 19 Положення НБУ
/// № 148: «фізична особа — громадянин України, іноземець, особа без громадянства, яка не здійснює
/// підприємницької діяльності»): a «Фізична особа», or a «Нерезидент» whose «Вид нерезидента» is
/// `nonresidentKind = PERSON` (a field of the counterparty card; blank means a business).
///
/// The kind decides the limit, so it is read strictly, as `mod-finance` reads it for the tax on
/// dividends: a card without its kind (only data stored before the field was required) or with a
/// value outside the list is an error that names the card, never a business by default.
pub fn is_individual(counterparty: &CatalogItem) -> Result<bool> {
    use engine::accounting::catalogs::{CounterpartyData, CounterpartyKind, NonresidentKind};
    let f = CounterpartyData::F;
    let named = |e| crate::documents::common::in_card("контрагента", &counterparty.name, e);
    let kind = counterparty
        .data
        .read(f.kind)
        .map_err(named)?
        .ok_or_else(|| {
            Error::field(
                f.kind.name(),
                format!(
                    "У картці контрагента «{}» не вказано вид контрагента",
                    counterparty.name
                ),
            )
        })?;
    Ok(match kind {
        CounterpartyKind::Person => true,
        // A blank «Вид нерезидента» is a business (the meaning of the field).
        CounterpartyKind::Nonresident => {
            counterparty.data.read(f.nonresident_kind).map_err(named)?
                == Some(NonresidentKind::Person)
        }
        CounterpartyKind::Legal | CounterpartyKind::Fop => false,
    })
}

/// Cash settlements with one counterparty in one direction on one day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayGroup {
    pub date: Date,
    pub counterparty: Id,
    pub counterparty_name: String,
    pub direction: Direction,
    pub total: Amount,
    /// The limit for the counterparty; `None` if the parameter is not set on the date.
    pub limit: Option<Amount>,
    /// Documents of the day in moment order with their amounts.
    pub payments: Vec<(Id, Amount)>,
}

impl DayGroup {
    pub fn exceeded(&self) -> bool {
        self.limit.is_some_and(|l| self.total > l)
    }
}

/// A group of [`totals`]: the day, the counterparty and the direction (0 for received, 1 for paid).
pub type DayKey = (Date, Id, u8);

/// Sums cash payments by day, counterparty and direction (received before paid), ordered by date
/// and counterparty. Each group lists the amount of each of its documents in moment order.
pub fn totals(payments: Vec<Payment>) -> BTreeMap<DayKey, (Amount, Vec<(Id, Amount)>)> {
    let mut totals: BTreeMap<DayKey, (Amount, Vec<(Id, Amount)>)> = BTreeMap::new();
    for p in payments {
        let dir = match p.direction {
            Direction::In => 0,
            Direction::Out => 1,
        };
        let e = totals
            .entry((p.date, p.counterparty, dir))
            .or_insert((Amount::ZERO, Vec::new()));
        e.0 += p.amount;
        match e.1.iter_mut().find(|(d, _)| *d == p.doc) {
            Some((_, a)) => *a += p.amount,
            None => e.1.push((p.doc, p.amount)),
        }
    }
    totals
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The card's kind decides the limit (розд. II п. 6 Положення НБУ № 148), so it is read
    /// strictly: a card without its kind or with a value outside the list is an error that names
    /// the card, not a business with the limit of 10 000 (as in `mod-finance` `kind_of_card`).
    #[test]
    fn the_kind_of_the_card_is_read_strictly() {
        use engine::accounting::catalogs::{CounterpartyData, CounterpartyKind, NonresidentKind};
        use engine::typed::Kind as _;
        let f = CounterpartyData::F;
        let card = |data: Row| CatalogItem {
            data,
            ..CatalogItem::new(engine::kinds::Counterparty::CODE, "Петренко П. П.")
        };
        let of = |kind: CounterpartyKind, nr: Option<NonresidentKind>| {
            let mut data = Row::new();
            data.write(f.kind, kind);
            if let Some(nr) = nr {
                data.write(f.nonresident_kind, nr);
            }
            is_individual(&card(data)).unwrap()
        };
        assert!(of(CounterpartyKind::Person, None));
        assert!(!of(CounterpartyKind::Legal, None));
        assert!(!of(CounterpartyKind::Fop, None));
        assert!(!of(CounterpartyKind::Nonresident, None));
        assert!(of(
            CounterpartyKind::Nonresident,
            Some(NonresidentKind::Person)
        ));
        assert!(!of(
            CounterpartyKind::Nonresident,
            Some(NonresidentKind::Legal)
        ));

        let Err(Error::Validation { messages }) = is_individual(&card(Row::new())) else {
            panic!("a blank kind must be refused");
        };
        assert_eq!(messages[0].field, f.kind.name());
        assert_eq!(
            messages[0].message,
            "У картці контрагента «Петренко П. П.» не вказано вид контрагента"
        );
        let mut damaged = Row::new();
        damaged.insert(f.kind.name().to_string(), Value::String("ФІЗОСОБА".into()));
        let Err(Error::Validation { messages }) = is_individual(&card(damaged)) else {
            panic!("a value outside the list must be refused");
        };
        assert_eq!(messages[0].field, f.kind.name());
        assert_eq!(
            messages[0].message,
            "У картці контрагента «Петренко П. П.» поле «Вид»: недопустиме значення «ФІЗОСОБА»"
        );
    }

    fn d(s: &str) -> Date {
        s.parse().expect("date")
    }

    fn a(s: &str) -> Amount {
        s.parse().expect("amount")
    }

    fn pay(date: &str, counterparty: Id, direction: Direction, amount: &str, doc: Id) -> Payment {
        Payment {
            date: d(date),
            counterparty,
            direction,
            amount: a(amount),
            doc,
        }
    }

    /// One counterparty, one day: 6 000 + 5 000 by two orders and another 1 000 by the first order
    /// make 12 000 received. The 3 000 paid the same day is a separate group (received before
    /// paid), and the next day starts a new group.
    #[test]
    fn payments_are_summed_by_day_counterparty_and_direction() {
        let (cp, ko1, ko2, ko3) = (Id::new(), Id::new(), Id::new(), Id::new());
        let t = totals(vec![
            pay("2026-03-02", cp, Direction::Out, "3000", ko3),
            pay("2026-03-02", cp, Direction::In, "6000", ko1),
            pay("2026-03-02", cp, Direction::In, "5000", ko2),
            pay("2026-03-02", cp, Direction::In, "1000", ko1),
            pay("2026-03-03", cp, Direction::In, "500", ko2),
        ]);
        let groups: Vec<_> = t.into_iter().collect();
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].0, (d("2026-03-02"), cp, 0));
        assert_eq!(
            groups[0].1,
            (a("12000"), vec![(ko1, a("7000")), (ko2, a("5000"))])
        );
        assert_eq!(groups[1].0, (d("2026-03-02"), cp, 1));
        assert_eq!(groups[1].1, (a("3000"), vec![(ko3, a("3000"))]));
        assert_eq!(groups[2].0, (d("2026-03-03"), cp, 0));
    }

    /// п. 6 розд. II Положення НБУ № 148 says «до 10 000 гривень включно»: 10 000,00 is within the
    /// limit and 10 000,01 is above it. Without the parameter on the date, nothing exceeds the
    /// limit.
    #[test]
    fn the_limit_is_inclusive() {
        let group = |total: &str, limit: Option<&str>| DayGroup {
            date: d("2026-03-02"),
            counterparty: Id::new(),
            counterparty_name: "ТОВ «Альфа»".into(),
            direction: Direction::In,
            total: a(total),
            limit: limit.map(a),
            payments: Vec::new(),
        };
        assert!(!group("10000.00", Some("10000.00")).exceeded());
        assert!(group("10000.01", Some("10000.00")).exceeded());
        assert!(!group("99999.00", None).exceeded());
    }

    #[test]
    fn the_message_names_the_day_the_totals_and_the_norm() {
        let e = Excess {
            date: d("2026-03-02"),
            counterparty: Id::new(),
            counterparty_name: "ТОВ «Альфа»".into(),
            direction: Direction::Out,
            total: a("11000"),
            limit: a("10000"),
            documents: Vec::new(),
        };
        // 11 000,00 − 10 000,00 = 1 000,00
        assert_eq!(e.excess(), a("1000"));
        assert_eq!(
            e.message(),
            "Розрахунки готівкою з ТОВ «Альфа» за 02.03.2026 (сплачено): 11 000,00 грн > 10 000,00 грн, перевищення 1 000,00 грн — гранична сума розрахунків готівкою протягом дня (п. 6 розд. II Положення НБУ № 148)"
        );
    }
}
