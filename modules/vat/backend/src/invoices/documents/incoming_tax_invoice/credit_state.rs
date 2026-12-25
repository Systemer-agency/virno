//! How much of a supplier's tax invoice's credit the first event of the purchases covers (п. 198.2
//! ПКУ): the state shown with the document, the mark of an unconfirmed one and the warning of the
//! posting.

use engine::prelude::*;
use engine::typed::TypedRow;

use super::{H, INCOMING, awaits, registration, state_of};
use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::common::{contract_key, opt_str};
use crate::invoices::documents::rows::{InvoiceTotals, ROWS};
use crate::invoices::queries::input_credit::schedule;
use crate::model::rates::{money, ua_date};
use crate::registers::vat_invoices as register;

/// State code of an incoming tax invoice whose credit the first event does not cover.
pub const UNCONFIRMED: &str = "UNCONFIRMED";
/// State code of an incoming tax invoice whose whole credit is recognized.
pub const CONFIRMED: &str = "CONFIRMED";
/// The state «Не підтверджена обліковими даними».
pub const UNCONFIRMED_LABEL: &str = "Не підтверджена обліковими даними";
/// The state «Підтверджена обліковими даними».
pub const CONFIRMED_LABEL: &str = "Підтверджена обліковими даними";
/// The warning for an invoice that exceeds the first event.
pub const ABOVE_FIRST_EVENT: &str = "Сума податкової накладної перевищує суму підтверджених перших подій в обліку. Податковий кредит буде відображено після реєстрації надходження або оплати";

/// The credit state of a posted incoming tax invoice, read from the books: the part that the
/// calculator `vat.input_credit` took back on the invoice date and has not yet recognized on the
/// date of a later first event (the calculator's own rows of `vat.invoices` with the invoice as
/// recorder). It is cheap (the movements of one recorder), so the journal shows it on every row.
pub fn credit_state(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<BusinessState>> {
    if doc.is_posted() && !doc.deletion_mark && awaits(doc)? {
        return Ok(Some(registration::business_state(state_of(doc)?)));
    }
    let Some(CreditParts {
        gross,
        uncovered,
        uncovered_vat,
        recognized_later,
    }) = credit_parts(ctx, doc)?
    else {
        return Ok(None);
    };
    Ok(Some(if uncovered.is_positive() {
        BusinessState {
            code: UNCONFIRMED.into(),
            label: UNCONFIRMED_LABEL.into(),
            outcome: ValueOutcome::Attention,
            hint: Some(format!(
                "Перша подія в обліку (оплата чи надходження) підтверджує {} з {} (з ПДВ): податковий кредит {} (ПДВ з непокритих {}) буде відображено після реєстрації надходження або оплати (ПКУ п. 198.2)",
                money(gross - uncovered),
                money(gross),
                money(uncovered_vat),
                money(uncovered)
            )),
        }
    } else {
        BusinessState {
            code: CONFIRMED.into(),
            label: CONFIRMED_LABEL.into(),
            outcome: ValueOutcome::Done,
            hint: recognized_later.then(|| {
                "Податковий кредит визнано датами першої події в обліку (ПКУ п. 198.2)".to_string()
            }),
        }
    }))
}

/// The parts of the credit of a posted incoming tax invoice (`credit_state`): the gross amount
/// of its rows, the part the first event does not cover yet, the VAT of that part, and whether the
/// calculator moved anything at all.
struct CreditParts {
    gross: Amount,
    uncovered: Amount,
    uncovered_vat: Amount,
    recognized_later: bool,
}

fn credit_parts(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<CreditParts>> {
    if doc.doc_type != INCOMING || !doc.is_posted() || doc.deletion_mark || awaits(doc)? {
        return Ok(None);
    }
    let gross = schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?);
    if !gross.is_positive() {
        return Ok(None);
    }
    // Reads the calculator's rows with this invoice as recorder (a bounded read: the rows of one
    // recorder).
    let rows: Vec<_> = ctx
        .recorder_movements(&doc.id)?
        .into_iter()
        .filter(|m| {
            m.register == register::REGISTER
                && m.source == crate::calculators::vat_input_credit::CODE
        })
        .collect();
    // Taken back (−) and recognized later (+): what is still below zero is not covered.
    let net: Amount = rows
        .iter()
        .map(|m| {
            let g = m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .base
                    .name(),
            )? + m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .vat
                    .name(),
            )?;
            Ok(if m.sign < 0 { -g } else { g })
        })
        .sum::<Result<Amount>>()?;
    let uncovered = (-net).max(Amount::ZERO).min(gross);
    // The tax credit is the VAT of the part (not «податковий кредит на 24 000,00» when 4 000,00 of
    // VAT was moved).
    let uncovered_vat: Amount = (-rows
        .iter()
        .map(|m| {
            let v = m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .vat
                    .name(),
            )?;
            Ok(if m.sign < 0 { -v } else { v })
        })
        .sum::<Result<Amount>>()?)
    .max(Amount::ZERO);
    Ok(Some(CreditParts {
        gross,
        uncovered,
        uncovered_vat,
        recognized_later: !rows.is_empty(),
    }))
}

/// The VAT of the part of a posted incoming tax invoice's credit that the first event does not
/// cover yet (the state «Не підтверджена обліковими даними»). `None` if it is confirmed, not posted
/// or not an incoming tax invoice. The signal «Вхідні ПН не підтверджені обліковими даними» counts
/// these.
pub fn unconfirmed_vat(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Amount>> {
    Ok(credit_parts(ctx, doc)?
        .filter(|p| p.uncovered.is_positive())
        .map(|p| p.uncovered_vat))
}

/// The mark «Не підтверджена обліковими даними» of a posted incoming tax invoice (`engine::marks`):
/// the first event does not cover part of its credit ([`unconfirmed_vat`]). The signal «Вхідні ПН
/// не підтверджені обліковими даними» reads the organization's marked invoices by the key of the
/// mark, not every incoming invoice in the history with its movements. The rule reads the invoice
/// and its own movements of the credit calculator, which a payment or a receipt of the contract
/// rewrites within its call. So the mark follows the movements of the invoice
/// ([`engine::marks::DocMark::own_movements`]), and no source type of another module is named.
pub static UNCONFIRMED_MARK: engine::marks::DocMark = engine::marks::DocMark {
    code: "vat.incoming_unconfirmed",
    types: &[INCOMING],
    document_sources: &[],
    card_sources: &[],
    own_movements: true,
    rule: |ctx, d| Ok(unconfirmed_vat(ctx, d)?.is_some()),
    of_document: |_, _| Ok(Vec::new()),
    of_card: |_, _| Ok(Vec::new()),
};

/// Warns about an invoice whose credit the first event does not cover on its date: the part, and
/// when it is recognized (ПКУ п. 198.2: the date of the buyer's first event).
pub(super) fn first_event_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Option<String>> {
    if doc.header.read(H.counterparty)?.is_none() {
        return Ok(None);
    }
    let key = contract_key(doc)?;
    let gross = schedule::gross_of(&sums_by_rate(doc.rows(ROWS))?);
    if !gross.is_positive() {
        return Ok(None);
    }
    let plan = schedule::load(ctx, &doc.org, key, Some(doc))?;
    deferral_text(ctx, doc, key, gross, plan.of(&doc.id))
}

/// The text about the parts of `doc`'s credit recognized after its date (`None` if the whole credit
/// is recognized on its date).
pub(crate) fn deferral_text(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    key: crate::invoices::queries::first_event::ContractKey,
    gross: Amount,
    pieces: &[schedule::Piece],
) -> Result<Option<String>> {
    let on_date = pieces
        .iter()
        .find(|p| p.moment == doc.moment())
        .map(|p| p.gross)
        // saturate: if no piece of the first event falls on the date of the invoice, nothing is
        // covered then (п. 198.2 ПКУ)
        .unwrap_or(Amount::ZERO);
    if on_date >= gross {
        return Ok(None);
    }
    let scope = match key.contract {
        Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
        None => format!("постачальником «{}»", ctx.repr(&opt_str(key.counterparty))?),
    };
    let later: Vec<String> = pieces
        .iter()
        .filter(|p| p.moment != doc.moment())
        .map(|p| format!("{} — {}", money(p.gross), ua_date(p.moment.date)))
        .collect();
    let credited: Amount = pieces.iter().map(|p| p.gross).sum();
    // The warning, then the amounts the part with VAT and its VAT, the tax credit.
    let vat_of = |part: Amount| -> Result<Amount> {
        // saturate: a blank document total is zero, as the form shows it
        let vat = doc.totals.read(InvoiceTotals::F.vat)?.unwrap_or_default();
        Ok(Amount::new(
            vat.decimal() * part.decimal() / gross.decimal(),
        ))
    };
    let mut text = format!(
        "{ABOVE_FIRST_EVENT} (ПКУ п. 198.2). Вхідні ПН за {scope} перевищують першу подію (оплату чи надходження) на {} на {} з ПДВ (податковий кредит {})",
        ua_date(doc.date),
        money(gross - on_date),
        money(vat_of(gross - on_date)?)
    );
    if !later.is_empty() {
        text.push_str(&format!("; визнано {}", later.join(", ")));
    }
    if credited < gross {
        text.push_str(&format!(
            "; {} ще не покрито першою подією — внесіть оплату постачальнику чи надходження",
            money(gross - credited)
        ));
    }
    Ok(Some(text))
}
