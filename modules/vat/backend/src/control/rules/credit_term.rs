//! `vat.credit_only_registered_in_term` (template Т4 `Bounded`, per document): the tax credit by a
//! supplier's tax invoice or an increasing adjustment is recognized within 365 calendar days of the
//! date the supplier drew it up (ПКУ п. 198.6 абз. 4, 5: «протягом 365 календарних днів з дати
//! складення»). The days from the date of drawing up (`supplierDate`) to the latest credit row of
//! the document (the `vat.invoices` receipts `IN`, of the document itself and of the calculator
//! `vat.input_credit`) are at most the term in force on the date of drawing up. That term is the
//! parameter `vat.tax_credit_days`: 365 days, or 1095 for the documents of 03.12.2017–31.12.2021,
//! capped at the last day set by п. 80 підрозд. 2 розд. XX, `vat.tax_credit_last_day_transitional`
//! (06.06.2024: 365 days from 01.01.2022 with the suspension of пп. 69.9 підрозд. 10 розд. XX ПКУ).
//! It is extended by the days the registration was suspended (п. 198.6 ПКУ, from 01.01.2017,
//! `vat.credit_term_suspension_interrupts`). The rows are judged, not the header: the commit
//! compares them with the rows before the transaction, so only a new or a later credit is rejected
//! (1001 at `supplierDate`).

use std::collections::BTreeMap;

use crate::registers::vat_invoices::{InvoiceDirection, VatInvoiceRecord};
use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded};
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{Basis, CheckCtx, Finding, Gate, Level, Outcome, RuleMeta};

use crate::domain::rules::DeadlineRules;
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT};
use crate::model::rates::ua_date;
use crate::registers::vat_invoices::REGISTER;

pub const CODE: &str = "vat.credit_only_registered_in_term";

/// The days from the date the supplier drew the document up to its latest credit row, keyed by that
/// date and by the days of suspension of its registration in ЄРПН that lengthen the term
/// (`{[supplierDate, suspendedDays]: days}`; nothing for a document without a credit row).
fn days_to_credit(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Document { doc } = scope else {
        return Ok(BTreeMap::new());
    };
    if doc.doc_type != INCOMING && doc.doc_type != INCOMING_ADJUSTMENT {
        return Ok(BTreeMap::new());
    }
    let latest = doc
        .movements
        .iter()
        .filter(|m| {
            m.register == REGISTER
                && m.sign > 0
                && m.row.dim(VatInvoiceRecord::F.direction.name())
                    == Some(InvoiceDirection::In.code())
        })
        .map(|m| m.moment.date)
        .max();
    let Some(latest) = latest else {
        return Ok(BTreeMap::new());
    };
    let Some(d) = ctx.read.document_opt(&doc.id)? else {
        return Ok(BTreeMap::new());
    };
    // The supplier's invoice and adjustment name the dates alike.
    let h = IncomingTaxInvoiceHeader::F;
    let Some(supplied) = d.header.read(h.supplier_date)? else {
        return Ok(BTreeMap::new());
    };
    let days = (latest - supplied).num_days();
    let suspended =
        crate::invoices::documents::incoming_tax_invoice::suspended_days(&ctx.read, &d, supplied)?;
    Ok(BTreeMap::from([(
        vec![supplied.to_string(), suspended.to_string()],
        Decimal::from(days),
    )]))
}

/// The bound, under the same key: the days from the date of drawing up to the last day of the right
/// to the credit under the rules in force on that date (п. 198.6 ПКУ, п. 80 підрозд. 2 розд. XX),
/// plus the days registration was suspended.
fn allowed(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let mut out = BTreeMap::new();
    for k in days_to_credit(ctx, scope)?.into_keys() {
        // saturate: a key without the date of the supply is not of this rule (the keys are built by `days_to_credit`)
        let Some(supplied) = k.first().and_then(|v| v.parse::<chrono::NaiveDate>().ok()) else {
            continue;
        };
        // The key always carries the days (`days_to_credit`).
        let suspended = match k.get(1).map(|v| v.parse::<i64>()) {
            Some(Ok(n)) => n,
            // saturate: the key always carries the days (see the comment above); if there are none,
            // there is no suspension
            Some(Err(_)) | None => 0,
        };
        // If the date has no deadline rules, the check reports the gap «не задано» and does not
        // judge the document.
        let Some(rules) = DeadlineRules::read(ctx, supplied)?.in_force_value() else {
            continue;
        };
        let last = rules.final_credit_day(supplied) + chrono::Duration::days(suspended);
        out.insert(k, Decimal::from((last - supplied).num_days()));
    }
    Ok(out)
}

fn what(b: &BoundBreach<'_>) -> &'static str {
    match b.scope {
        Scope::Document { doc } if doc.doc_type == INCOMING_ADJUSTMENT => "РК",
        Scope::Document { .. } | Scope::Moment { .. } => "ПН",
    }
}

fn supplied(b: &BoundBreach<'_>) -> Option<chrono::NaiveDate> {
    // saturate: a key without the date of the supply has none
    b.key.first().and_then(|k| k.value.parse().ok())
}

fn suspended(b: &BoundBreach<'_>) -> i64 {
    match b.key.get(1).map(|k| k.value.parse::<i64>()) {
        Some(Ok(n)) => n,
        // saturate: the key always carries the days; if there are none, there is no suspension
        Some(Err(_)) | None => 0,
    }
}

fn message(b: &BoundBreach<'_>) -> String {
    let last = supplied(b)
        .and_then(|d| {
            b.limit
                .decimal()
                .normalize()
                .to_string()
                .parse::<i64>()
                // saturate: a limit of days is a whole number; any other value gives no deadline
                // date
                .ok()
                .map(|n| (d, n))
        })
        .map(|(d, n)| ua_date(d + chrono::Duration::days(n)))
        // saturate: no date of the deadline: the text names none
        .unwrap_or_default();
    match suspended(b) {
        0 => format!(
            "Право на податковий кредит втрачено: з дати складання {} минуло понад {} днів, останній день — {last} (ПКУ п. 198.6)",
            what(b),
            b.limit.decimal().normalize()
        ),
        n => format!(
            "Право на податковий кредит втрачено: податковий кредит за {} — не пізніше {last}, з урахуванням {n} днів зупинення реєстрації в ЄРПН (ПКУ п. 198.6)",
            what(b),
        ),
    }
}

/// The key of the document and the field the accountant corrects.
fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: no date of the supply: the text names none
    let date = supplied(b).map(|d| d.to_string()).unwrap_or_default();
    f.key(json!({"supplierDate": date})).field("supplierDate")
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Податковий кодекс України",
        "п. 198.6 абз. 4, 5",
        2026,
        11,
        1,
    ))
    .area("vat")
    .reads_norms(&DeadlineRules::NORMS)
    .level(Level::L1)
    .gate(Gate::Commit)
    .outcome(Outcome::Business)
    .since("0.8.0")
    .registers(&[REGISTER])
    .legal_paths(&[INCOMING, INCOMING_ADJUSTMENT])
}

/// The declaration.
pub const RULE: Bounded = Bounded::per_document(
    CODE,
    "Податковий кредит — не пізніше 365 днів з дати складання ПН чи РК постачальника",
    "ПКУ п. 198.6 абз. 4, 5 (податковий кредит — протягом 365 календарних днів з дати складення податкової накладної чи розрахунку коригування; за документами 03.12.2017–31.12.2021 — 1095 днів, але не пізніше останнього дня п. 80 підрозд. 2 розд. XX — 06.06.2024)",
)
.bounds(&[Bound::at_most(Aggregate::Custom(days_to_credit), Aggregate::Custom(allowed))
    .named("днів до податкового кредиту", "строк права на податковий кредит")])
.message(message)
.fix("Податковий кредит за документом, складеним понад 365 днів тому (за ПН і РК, складеними до 01.01.2022, — після 06.06.2024, п. 80 підрозд. 2 розд. XX ПКУ), не відображається: перевірте дату складання або не реєструйте документ")
.finish(finish)
.meta(meta);
