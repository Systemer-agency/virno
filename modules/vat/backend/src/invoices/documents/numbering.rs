//! Sequential numbers of tax invoices and adjustments («Порядковий номер», `HNUM` in the XML): a
//! positive integer of up to 7 digits that must not repeat within the numbering period chosen by
//! the payer, and never on the same date (п. 6 Порядку заповнення податкової накладної, наказ
//! Мінфіну № 1307; наказ № 729: `HNUM` 1…9 999 999).
//!
//! A document number in the books looks like `ПН-000015`. The sequential number of the document is
//! the field `serialNumber` if set, else the trailing digits of the document number (the books
//! number documents within a year, which is the default policy `vat.taxInvoiceNumbering = year`).
//! With the policy `month`, a new document gets the next number of its month.

use chrono::Datelike;
use engine::prelude::*;

use crate::invoices::registers::erpn;
use crate::model::policy::{Numbering, VatPolicy};
use crate::model::rates::ua_date;

/// Header field with the sequential number.
pub const SERIAL: &str = "serialNumber";
/// The largest sequential number (`HNUM`, 7 digits).
pub const MAX_SERIAL: i64 = 9_999_999;

/// Trailing digits of a document number (`ПН-000015` → 15).
pub fn digits_of(number: &str) -> Option<i64> {
    let digits: String = number
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    // saturate: a number without trailing digits (or too long for i64) has no sequential number
    digits.parse().ok()
}

fn header_serial(doc: &Document) -> Option<i64> {
    match doc.header.get(SERIAL) {
        Some(Value::Number(n)) => n.as_i64(),
        // saturate: a serial that is not an integer counts as none, and the fill assigns the next
        // one
        Some(Value::String(s)) if !s.trim().is_empty() => s.trim().parse().ok(),
        _ => None,
    }
}

/// The sequential number of a document (`None` when the number has no digits).
pub fn serial_of(doc: &Document) -> Option<i64> {
    header_serial(doc).or_else(|| digits_of(&doc.number))
}

/// First and last day of the numbering period of a date.
fn period_of(numbering: Numbering, date: Date) -> (Date, Date) {
    match numbering {
        Numbering::Month => {
            let p = Period::of(date);
            (p.first_day(), p.last_day())
        }
        Numbering::Year => (
            // saturate: 1 January exists in every year
            Date::from_ymd_opt(date.year(), 1, 1).unwrap_or(date),
            // saturate: 31 December exists in every year
            kernel::dates::year_last_day(date.year()).unwrap_or(date),
        ),
    }
}

/// `(id, number, date, sequential number)` of a document.
type Numbered = (Id, String, Date, Option<i64>);

/// `(id, number, date, sequential number)` of the other documents of the type in a range.
fn others(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    from: Date,
    to: Date,
) -> Result<Vec<Numbered>> {
    // The header is enough, so the rows of a month of tax invoices are not read on every save.
    let docs = ctx.all_document_heads(&DocFilter {
        org: Some(doc.org),
        types: Some(vec![doc.doc_type.clone()]),
        include_deleted: Some(false),
        ids_not: [doc.id].into_iter().collect(),
        from: Some(from),
        to: Some(to),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        // Accepts a JSON integer or a number written as text.
        let serial = match d.header.get("serialNumber") {
            Some(Value::Number(n)) => n.as_i64(),
            // saturate: a serial that is not an integer is none: the trailing digits of the number are tried right below
            Some(Value::String(t)) => t.trim().parse().ok(),
            _ => None,
        };
        let serial = serial.or_else(|| digits_of(&d.number));
        out.push((d.id, d.number, d.date, serial));
    }
    Ok(out)
}

/// Under monthly numbering, fills the sequential number of a new document with the largest number
/// of the month + 1. Documents already sent to ЄРПН are never renumbered. It reads the documents of
/// the month, so it runs only on saving (`DocumentType::fill_on_save`): the form of a new document
/// shows the number once it is saved, like the number of the document itself.
pub fn fill(ctx: &dyn engine::PostingReads, doc: &mut Document) -> Result<()> {
    if header_serial(doc).is_some() {
        return Ok(());
    }
    let policy = VatPolicy::load(ctx, &doc.org, doc.date)?;
    if policy.numbering != Numbering::Month {
        return Ok(());
    }
    if doc.version > 0 && erpn::status_of(ctx, &doc.id)?.freezes_document() {
        return Ok(());
    }
    let (from, to) = period_of(Numbering::Month, doc.date);
    let max = others(ctx, doc, from, to)?
        .into_iter()
        .filter_map(|(_, _, _, s)| s)
        .max()
        // saturate: the first document of the month is number 1 (0 + 1)
        .unwrap_or(0);
    doc.header.put(SERIAL, max + 1);
    Ok(())
}

/// Checks of the sequential number: 1…9 999 999, unique on the date and in the numbering
/// period (п. 6 Порядку № 1307).
pub fn validate(
    ctx: &dyn engine::PostingReads,
    doc: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let what = if doc.doc_type == crate::invoices::documents::TAX_INVOICE {
        "податкової накладної"
    } else {
        "розрахунку коригування"
    };
    if doc.header.get(SERIAL).is_some_and(|v| !v.is_null()) && header_serial(doc).is_none() {
        errors.push(FieldError::new(
            SERIAL,
            format!("Порядковий номер {what} — ціле число від 1 до 9 999 999"),
        ));
        return Ok(());
    }
    let Some(serial) = serial_of(doc) else {
        errors.push(FieldError::new(
            SERIAL,
            format!(
                "Номер документа «{}» не містить цифр: вкажіть порядковий номер {what} (ціле число)",
                doc.number
            ),
        ));
        return Ok(());
    };
    if !(1..=MAX_SERIAL).contains(&serial) {
        errors.push(FieldError::new(
            SERIAL,
            format!(
                "Порядковий номер {what} має бути від 1 до 9 999 999 (п. 6 Порядку № 1307), а не {serial}"
            ),
        ));
        return Ok(());
    }
    let policy = VatPolicy::load(ctx, &doc.org, doc.date)?;
    let (from, to) = period_of(policy.numbering, doc.date);
    let period = match policy.numbering {
        Numbering::Month => format!("у {}", Period::of(doc.date).label_ua()),
        Numbering::Year => format!("у {} році", doc.date.year()),
    };
    if let Some((_, number, date, _)) = others(ctx, doc, from, to)?
        .into_iter()
        .find(|(_, _, _, s)| *s == Some(serial))
    {
        let same_day = date == doc.date;
        errors.push(FieldError::new(
            SERIAL,
            format!(
                "Порядковий номер {serial} уже має документ {number} від {}: номер {what} не може повторюватися {} (п. 6 Порядку № 1307)",
                ua_date(date),
                if same_day {
                    "за однією датою".to_string()
                } else {
                    period
                }
            ),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_of_numbers() {
        assert_eq!(digits_of("ПН-000015"), Some(15));
        assert_eq!(digits_of("РК-000001"), Some(1));
        assert_eq!(digits_of("15"), Some(15));
        assert_eq!(digits_of("Б/Н"), None);
    }

    #[test]
    fn serial_from_header_or_number() {
        let mut d = Document::new(
            "vat.tax_invoice",
            Id::new(),
            Date::from_ymd_opt(2026, 10, 15).unwrap(),
        );
        d.number = "ПН-000123".into();
        assert_eq!(serial_of(&d), Some(123));
        d.header.put(SERIAL, 15);
        assert_eq!(serial_of(&d), Some(15));
        d.header.put(SERIAL, "16");
        assert_eq!(serial_of(&d), Some(16));
    }

    #[test]
    fn numbering_periods() {
        let d = Date::from_ymd_opt(2026, 2, 10).unwrap();
        assert_eq!(
            period_of(Numbering::Month, d),
            (
                Date::from_ymd_opt(2026, 2, 1).unwrap(),
                Date::from_ymd_opt(2026, 2, 28).unwrap()
            )
        );
        assert_eq!(
            period_of(Numbering::Year, d).1,
            Date::from_ymd_opt(2026, 12, 31).unwrap()
        );
    }
}
