//! The core's bookkeeping rules for the VAT base over the register `vat_events`, whoever writes it
//! (trade, money, assets, retail, the conditional supplies, the opening balances):
//!
//! * `engine.vat_events_match_document_totals` (document, declared with the template Т12
//!   `DocTotalsMirror`): the VAT of the supply events of a document (`SHIPMENT` less `RETURN` of
//!   its own posting) equals the VAT of its totals in amount (a document of returns shows their VAT
//!   as a positive or a negative sum), because the tax invoice and the tax credit are built from
//!   the events, the primary document shows the totals (ПКУ п. 187.1, 198.2; Закон № 996-XIV ст. 9
//!   ч. 1 — the primary document is the basis of the record);
//! * `engine.vat_rate_valid_on_date` (document, declared with the template Т11 `NormPresent`): the
//!   rate of an event is a rate in force on its date (ПКУ п. 193.1; the dated rates — the list
//!   `vat_rates`, [`VatRates`]): a 14 % rate of пп. «г» п. 193.1 before 01.03.2021 is not a rate of
//!   the law. The documents of trade reject such a row themselves (`vatRate` of the row); the rule
//!   covers every other writer;
//! * `engine.vat_amount_equals_base_times_rate` (document, declared with the template Т5
//!   `RateTimesBase`): the VAT of an event is its amount with VAT × rate / (100 + rate) within the
//!   rounding of its rows (ПКУ п. 193.1: the rate of the base; п. 188.1: the base is the price
//!   without VAT). The tolerance is half a kopeck per row of the document, the sum rounded up, at
//!   least one kopeck. A payment event without VAT (the cash of a Z-report, whose VAT is on the
//!   shipment event of the same day) has no VAT amount of its own and is skipped.

use kernel::Amount;
use serde_json::json;

use super::{VAT_EVENTS, VatRates};
use crate::accounting::format::money;
use crate::accounting::invariants::SINCE;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::integrity::templates::doc_totals_mirror::{
    Compare, DocTotalsMirror, Total, TotalsBreach,
};
use crate::platform::integrity::templates::norm_present::{
    Absent, Demand, Demands, NormPresent, Presence,
};
use crate::platform::integrity::templates::rate_times_base::{
    Formula, Rate, RateBreach, RateOf, RateTimesBase, Tolerance,
};
use crate::platform::integrity::{
    Basis, CheckCtx, Cost, Gate, Level, Outcome, RecorderData, RuleMeta,
};
use crate::platform::ledger::registers::StoredMovement;

/// Code of the rule that checks the events against the totals of the document.
pub const VAT_EVENTS_MATCH_DOCUMENT_TOTALS: &str = "engine.vat_events_match_document_totals";
/// Code of the rule that checks the rate on the date.
pub const VAT_RATE_VALID_ON_DATE: &str = "engine.vat_rate_valid_on_date";
/// Code of the rule that checks the VAT of an event.
pub const VAT_AMOUNT_EQUALS_BASE_TIMES_RATE: &str = "engine.vat_amount_equals_base_times_rate";

const PKU: &str = "Податковий кодекс України";
/// The version of the ПКУ that the norms were checked against.
const PKU_REDACTION: kernel::trace::Redaction = (2026, 11, 1);

/// The supply events of a document: the first event of a sale or a purchase, its return, and the
/// tax credit without a tax invoice from the documents of п. 201.11 ПКУ (an advance report: the VAT
/// in its totals covers all its rows, regardless of which document gives the credit).
const SUPPLY_EVENTS: &[&str] = &[
    "SHIPMENT",
    "RETURN",
    crate::accounting::registers::vat_events::VatEventKind::DocumentCredit.code(),
];

/// The signed VAT of a movement.
fn signed(m: &StoredMovement, resource: &str) -> Result<Amount> {
    let v = m.row.amount(resource)?;
    Ok(if m.sign < 0 { -v } else { v })
}

/// The prefix of the rate key of an event that names no code of its rate, only the basis points
/// (`bp:2000`). The code comes from the list of the rates on the date of the event
/// ([`event_code`]).
const BP: &str = "bp:";

/// Returns the rate as the event states it: its `attrs.vatRate`, or else its basis points ([`BP`])
/// if it bears VAT. A zero or a missing number means no rate.
fn rate_code(m: &StoredMovement) -> Result<Option<String>> {
    if let Some(rate) = m.attrs_as::<super::attrs::VatEventAttrs>()?.vat_rate {
        return Ok(Some(rate.code().to_string()));
    }
    // A rate with VAT by its basis points: the code is the list's on the date.
    let bp = m.row.int(
        crate::accounting::registers::vat_events::VatEventRecord::F
            .rate_bp
            .name(),
    )?;
    Ok((bp > 0).then(|| format!("{BP}{bp}")))
}

/// Returns the code for a rate key of [`rate_code`], using the list of the rates: a code stays as
/// it is, and basis points give the code of the listed rate with exactly that value (`None` for any
/// other number).
fn event_code(rates: &VatRates, key: &str) -> Option<String> {
    match key.strip_prefix(BP) {
        Some(bp) => {
            let bp: i64 = bp.parse().ok()?;
            let code = rates.code_from_bp(bp)?;
            (rates.bp_of(code) == bp).then(|| code.to_string())
        }
        None => Some(key.to_string()),
    }
}

// --- engine.vat_events_match_document_totals (Т12 `DocTotalsMirror`) ---------------------------

/// Returns the VAT of a supply event. A return lowers the VAT of the supplies regardless of the
/// sign it is written with.
fn supply_vat(m: &StoredMovement) -> Result<Amount> {
    let v = signed(m, "vatAmount")?;
    Ok(if m.row.dim("event") == Some("RETURN") {
        -v.abs()
    } else {
        v
    })
}

/// A document whose VAT is the first event of another document (an incoming tax invoice of a
/// purchase) is not compared with its own totals. A document under a foreign-currency contract (a
/// resident VAT payer under a contract in USD) is compared by the VAT in hryvnias in its totals
/// (`totals.vatUah`), because its other totals are in the currency of the contract and its events
/// are in hryvnias (the VAT of the tax base is in hryvnias: Порядок № 1307 п. 4 абз. 2, п. 16; ПКУ
/// п. 188.1, 193.1). A foreign-currency document saved before its totals had this field (`m-trade`)
/// has no VAT in hryvnias to compare with, so it is not judged; its VAT is checked by the
/// settlements against the events (`engine.settlements_vat_matches_events`).
fn own_first_event(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<bool> {
    Ok(
        !super::vat_of_another_first_event(ctx.read.app(), &doc.doc_type)
            && (!foreign_contract(ctx, doc)? || has_vat_in_uah(ctx, doc)?),
    )
}

/// The contract dimension of a `vat_events` movement.
const CONTRACT_DIM: &str = "contract";

/// The totals field with the VAT in hryvnias of a foreign-currency document (trade documents, money
/// documents of a currency account), and the VAT field in the totals of the other documents.
const TOTALS_VAT_UAH: &str = "vatUah";
const TOTALS_VAT: &str = "vat";

/// Returns whether the VAT events of the document name a foreign-currency contract. It takes the
/// contract of the first event from the document's own movements, without reading the document. A
/// read error is no reason to skip the rule.
fn foreign_contract(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<bool> {
    let mut contract = None;
    for m in doc.movements.iter().filter(|m| m.register == VAT_EVENTS) {
        contract = m.row.dim_id(CONTRACT_DIM)?;
        if contract.is_some() {
            break;
        }
    }
    let Some(c) = contract else {
        return Ok(false);
    };
    // A contract is not treated as foreign here if reading its card is rejected (the check of the
    // card reports it).
    let foreign = crate::unless_refused(crate::accounting::fx::contract_is_foreign(&ctx.read, &c))?;
    Ok(foreign == Some(true))
}

/// Whether the totals of the document keep its VAT in hryvnias (read only for a document under a
/// contract in a foreign currency); a recorder without a document is judged.
fn has_vat_in_uah(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<bool> {
    Ok(match ctx.read.document_opt(&doc.id)? {
        Some(d) => present(&d.totals, TOTALS_VAT_UAH),
        None => true,
    })
}

fn present(totals: &crate::fields::Row, key: &str) -> bool {
    totals.get(key).is_some_and(|v| !v.is_null())
}

/// The VAT of the totals the events are compared with: in hryvnias when the totals keep it
/// (`vatUah`), else the VAT of the totals (a hryvnia document).
fn totals_vat(d: &Document) -> Result<Option<Amount>> {
    for key in [TOTALS_VAT_UAH, TOTALS_VAT] {
        if present(&d.totals, key) {
            return Ok(Some(d.totals.get_amount(key)?));
        }
    }
    Ok(None)
}

fn totals_message(b: &TotalsBreach<'_>) -> String {
    format!(
        "ПДВ подій ПДВ документа (відвантаження мінус повернення) — {}, а ПДВ у підсумках документа — {} (різниця {})",
        money(b.register_value.abs()),
        money(b.total.abs()),
        money(b.difference),
    )
}

fn totals_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = PKU_REDACTION;
    m.norm(Basis::verified(PKU, "п. 187.1", y, mo, d))
        .also(Basis::verified(PKU, "п. 198.2", y, mo, d))
        .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 1", 2026, 4, 1))
        .area("vat")
        .level(Level::L2)
        .gate(Gate::Commit)
        // The events and the totals come from the same rows, so a difference is a defect of the
        // program. The totals of a retail Z-report are net of its returns; with that accounted for,
        // every accounting scenario and the 5 demo templates give 0 findings.
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        // The documents of the modules that write the events declare themselves (`app.legal_path`);
        // the core writes the first-event state of the opening balances.
        .legal_paths(&["opening_balance"])
        .violation_scenario("trade/a-sale-with-a-vat-event-off-its-totals-is-rolled-back")
}

/// `engine.vat_events_match_document_totals` (template Т12 `DocTotalsMirror`): the VAT of the
/// supply events of a document (`SHIPMENT` less `RETURN` of its own posting, and the credit of a
/// document that needs no tax invoice) equals the VAT of its totals in amount. A document of
/// returns shows their VAT as a positive or a negative sum, so the magnitudes are compared. A
/// document without the VAT of its totals (a register of rows, a report) has nothing to compare the
/// events with.
pub const VAT_EVENTS_MATCH_DOCUMENT_TOTALS_RULE: DocTotalsMirror = DocTotalsMirror::on(
    VAT_EVENTS_MATCH_DOCUMENT_TOTALS,
    "ПДВ подій ПДВ документа дорівнює ПДВ його підсумків",
    "ПКУ п. 187.1, 198.2 (податкові зобов'язання і кредит — за першою подією постачання); Закон № 996-XIV ст. 9 ч. 1 (первинний документ — підстава запису)",
    VAT_EVENTS,
    "vatAmount",
    Total::Custom(totals_vat),
)
.source("primary")
.when(&[("event", SUPPLY_EVENTS)])
.value(supply_vat)
.compare(Compare::Magnitude)
.applies(own_first_event)
.names("eventsVat", "totalsVat")
.message(totals_message)
.cause("Перша подія ПДВ (з неї складається податкова накладна чи податковий кредит) відрізняється від ПДВ, показаного в первинному документі")
.fix("Перепроведіть документ; якщо розбіжність лишається, повідомте про помилку програми (Ctrl+Shift+B)")
.meta(totals_meta);

// --- engine.vat_rate_valid_on_date (Т11 `NormPresent`) ----------------------------------------

/// Returns the demand for a rate of an event on its date. The opening balances are not judged: they
/// infer the rate of the first-event state of a debt from its share of VAT, which is a guess, not a
/// rate the accountant chose.
fn rate_need(_doc: &RecorderData, m: &StoredMovement) -> Option<Demand> {
    // saturate: attributes that do not parse are a finding of `engine.attrs_read`, which blocks the
    // commit, so this rule demands nothing for them.
    let attrs = m.attrs_as::<super::attrs::VatEventAttrs>().ok()?;
    if attrs.doc_type.as_deref() == Some("opening_balance") {
        return None;
    }
    // saturate: `engine.vat_amount_equals_base_times_rate` judges a row whose rate cannot be read
    // (it reads the same rate with `?` and fails visibly), so this rule demands nothing here.
    let code = rate_code(m).ok().flatten()?;
    let date = m.moment.date;
    Some(
        Demand::new(code.clone(), date)
            // saturate: a register row without an event has a blank label.
            .label(m.row.dim("event").unwrap_or_default())
            .key(json!({"line": m.line_no, "rate": code}))
            .details(json!({
                "register": VAT_EVENTS,
                "event": m.row.dim("event"),
                "rate": code,
                "date": date,
            })),
    )
}

/// The dated rates of ПКУ п. 193.1 (the list `vat_rates`, [`VatRates::not_in_force`]).
fn rate_in_force(ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
    // A code without a percent of the list (a zero rate, an exemption) applies on any date.
    if !d.what.starts_with(BP) && !super::math::is_taxed(&d.what) {
        return Ok(None);
    }
    let rates = VatRates::on(ctx, d.at)?;
    Ok(event_code(&rates, &d.what).and_then(|code| rates.not_in_force(&code)))
}

fn rate_message(a: &Absent<'_>) -> String {
    format!(
        "Подія ПДВ «{}» від {}: {}",
        a.demand.label,
        kernel::format_date_ua(a.demand.at),
        a.why
    )
}

fn rate_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = PKU_REDACTION;
    m.norm(Basis::verified(PKU, "п. 193.1", y, mo, d))
        .also(Basis::verified(
            "Закон № 1115-IX",
            "розд. II (набрання чинності пп. «г» п. 193.1 ПКУ)",
            2021,
            2,
            24,
        ))
        .area("vat")
        .level(Level::L1)
        .gate(Gate::Commit)
        // The accountant chooses the rate: 1001 (triage: 0 findings).
        .outcome(Outcome::Business)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .legal_paths(&["opening_balance"])
}

/// `engine.vat_rate_valid_on_date` (template Т11 `NormPresent`): the rate of an event must be in
/// force on its date. The documents of trade reject a row with a rate that is not in force
/// themselves (`vatRate` of the row); the rule covers every other writer.
pub const VAT_RATE_VALID_ON_DATE_RULE: NormPresent = NormPresent::new(
    VAT_RATE_VALID_ON_DATE,
    "Ставка ПДВ події чинна на дату операції",
    "ПКУ п. 193.1 (ставки податку; пп. «г» — 14 % з 01.03.2021, Закон № 1115-IX), ст. 195",
    Demands::Movements {
        register: VAT_EVENTS,
        source: Some("primary"),
        need: rate_need,
    },
    Presence::Custom(rate_in_force),
)
.message(rate_message)
.cause("Ставку ПДВ застосовано до операції, дата якої не входить у період дії ставки (ставки ПДВ — дані з датою дії)")
.fix("Виправте ставку ПДВ у рядках документа на чинну на дату операції")
.meta(rate_meta);

// --- engine.vat_amount_equals_base_times_rate (Т5 `RateTimesBase`) -----------------------------

/// Returns the rate of an event: its code and the fraction of the code in the list of the rates on
/// the date of the event (0 for a code without a rate).
fn event_rate(ctx: &CheckCtx<'_>, _doc: &RecorderData, m: &StoredMovement) -> Result<Option<Rate>> {
    let Some(key) = rate_code(m)? else {
        return Ok(None);
    };
    // A code without VAT has a zero fraction, regardless of what the list says.
    if !key.starts_with(BP) && !super::math::is_taxed(&key) {
        return Ok(Some(Rate {
            value: Default::default(),
            code: key,
        }));
    }
    let rates = VatRates::on(&ctx.read, m.moment.date)?;
    Ok(event_code(&rates, &key).map(|code| Rate {
        // saturate: a code without a fraction of its rate is zero (no VAT)
        value: kernel::Exact::new(rates.fraction(&code).unwrap_or_default()),
        code,
    }))
}

/// Returns whether a movement is a payment without its own VAT. The cash of a Z-report is the
/// payment for the shipment of the same day, whose event carries the VAT (mod-retail, п. 187.1 ПКУ:
/// one first event). The cover of the payment is its gross amount.
fn payment_without_vat(m: &StoredMovement) -> Result<bool> {
    Ok(m.row.dim("event") == Some("PAYMENT")
        && m.row
            .amount(
                crate::accounting::registers::vat_events::VatEventRecord::F
                    .vat_amount
                    .name(),
            )?
            .is_zero())
}

fn amount_message(b: &RateBreach<'_>) -> String {
    format!(
        "Подія ПДВ «{}» за ставкою {} %: сума з ПДВ {}, ПДВ {}, а за ставкою — {} (різниця {})",
        // saturate: a register row without an event is shown blank.
        b.movement.row.dim("event").unwrap_or_default(),
        b.rate.code,
        money(Amount::new(b.base.decimal())),
        money(b.amount),
        money(b.expected),
        money(b.difference),
    )
}

fn amount_meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = PKU_REDACTION;
    m.norm(Basis::verified(PKU, "п. 193.1", y, mo, d))
        .also(Basis::verified(PKU, "п. 188.1", y, mo, d))
        .area("vat")
        .level(Level::L1)
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerRecorder)
        .registers(&[VAT_EVENTS])
}

/// `engine.vat_amount_equals_base_times_rate` (template Т5 `RateTimesBase`): the VAT of an event
/// equals its amount with VAT × rate / (100 + rate), within the rounding of its rows. The rate
/// applies to the base (ПКУ п. 193.1), and the base is the price without VAT (п. 188.1). The
/// tolerance is half a kopeck per row of the document, rounded up, and at least one kopeck.
pub const VAT_AMOUNT_EQUALS_BASE_TIMES_RATE_RULE: RateTimesBase = RateTimesBase::on(
    VAT_AMOUNT_EQUALS_BASE_TIMES_RATE,
    "ПДВ події дорівнює сумі з ПДВ × ставка / (100 + ставка)",
    "ПКУ п. 193.1 (ставка від бази оподаткування), п. 188.1 (база — без ПДВ)",
    VAT_EVENTS,
    "amountWithVat",
    "vatAmount",
    RateOf::Custom(event_rate),
)
.source("primary")
.formula(Formula::InGross)
.tolerance(Tolerance::HalfKopeckPerRow)
.dims(&["event"])
.skip(payment_without_vat)
.message(amount_message)
.cause("ПДВ події не відповідає ставці: рядки документа мають ПДВ, обчислений не за ставкою рядка, або подію записано з іншою ставкою")
.fix("Перевірте ставку й суму ПДВ у рядках документа")
.meta(amount_meta);
