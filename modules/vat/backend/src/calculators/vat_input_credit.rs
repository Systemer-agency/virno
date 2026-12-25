//! Calculator `vat.input_credit`: the parts of the tax credit of incoming tax invoices that are
//! recognized after the document's own date, on the date of the first event that covers them (ПКУ
//! п. 198.2; see [`crate::invoices::queries::input_credit`]).
//!
//! It watches `vat_events` (the first event of purchases: receipts, returns to the supplier,
//! payments and refunds) and `vat.invoices` (the incoming documents of a contract). For every
//! purchase contract (`direction = IN`) whose rows changed, it recomputes the
//! [`crate::invoices::queries::input_credit::schedule`] of its incoming tax invoices from the
//! register (the document's own credit rows). The document books its whole credit on its date
//! (source `primary`, as a repost builds it). If the first event does not cover the credit there,
//! this calculator writes rows with the invoice as recorder (under its own source): it takes back
//! the uncovered part on the date of the invoice (Дт 644 Кт 641, the `vat.invoices` expense) and
//! adds the parts on the dates of the later first events that cover it (Дт 641 Кт 644, receipts).
//! Part `j` of an invoice is line `j` of the source. A line that does not change is not rewritten,
//! so the parts in a closed month stay as they are.
//!
//! An invoice used in supplies that are not an object of VAT, or partly in taxable supplies, has
//! compensating liabilities (пп. «а» п. 198.5, ст. 199 ПКУ), which follow the parts. The part taken
//! back takes back its liabilities (a red storno of Дт 949 Кт 641 and an expense of `vat_events`),
//! and each later part gives its own on its date
//! ([`crate::invoices::queries::compensating::add_part_liabilities`]). The liabilities of a purchase
//! of an asset join its cost, on the account the asset is on at the part, so the calculator also
//! watches the assets put into use and disposed of (a commissioning entered later with an earlier
//! date).

use std::collections::{BTreeMap, BTreeSet};

use engine::ResValue;
use engine::acc;
use engine::ports::AssetTaxCost;
use engine::prelude::*;
use engine::typed::RegisterRecord;

use crate::registers::vat_invoices::{InvoiceDirection, VatInvoiceRecord};

/// The accounts the calculator writes: the credit Дт 641 Кт 644 and the compensating
/// liabilities Дт 949, of a purchase of non-current assets — Дт 15x, 10x, 11x, 12x
/// (`engine::ports::AssetTaxCost`).
const ACCOUNTS: &[&str] = &[
    acc::TAXES.code(),
    acc::TAX_CREDIT.code(),
    acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
    acc::CAPITAL_INVESTMENTS.code(),
    acc::FIXED_ASSETS.code(),
    acc::OTHER_TANGIBLE_ASSETS.code(),
    acc::INTANGIBLE_ASSETS.code(),
];

use crate::domain::rows::RateSums;
use crate::invoices::queries::first_event::{ContractKey, EVENTS};
use crate::invoices::queries::input_credit::rows::{add_part, content};
use crate::invoices::queries::input_credit::schedule::{self, Invoice, Piece, rows_between};
use crate::registers::vat_invoices::REGISTER;

/// Source code of the calculator's rows.
pub const CODE: &str = "vat.input_credit";

/// See the module documentation.
pub struct InputCreditCalculator;

impl Calculator for InputCreditCalculator {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> engine::Reads {
        engine::Reads {
            info: &[
                "accounting_policy",
                "tax_status",
                engine::rule_start::RULE_START,
            ],
            cards: &["contract", "counterparty", "organization"],
            // The asset of the purchase: its account and the state its cost is read by
            // (`engine::ports::AssetTaxCost`).
            posted_cards: &["expense_item", "fixed_asset", "tax", "vat_balance_kind"],
            // The registrations in ЄРПН of the decreasing adjustments of the organization, read
            // across the documents by the share of ст. 199 ПКУ of a purchase «Частково…»
            // (`compensating::add_part_liabilities` → `taxable_share` → `supply_figures`).
            tables: const { &[crate::model::schema::ERPN_STATUSES.name()] },
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some("Податковий кредит датою першої події")
    }

    fn watches(&self) -> &[&str] {
        &[EVENTS, REGISTER]
    }

    fn watches_of_ports(&self, app: &engine::App) -> Vec<&'static str> {
        app.port::<dyn AssetTaxCost>()
            .map(|p| p.in_use_register())
            .into_iter()
            .collect()
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &[REGISTER, EVENTS],
            accounts: ACCOUNTS,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        _from: Moment,
    ) -> Result<()> {
        // Both registers have (counterparty, contract, direction, …) as their first dimensions.
        let mut contracts: BTreeSet<ContractKey> = keys
            .iter()
            .filter(|k| k.register == EVENTS || k.register == REGISTER)
            // `VatDirection::In` and `InvoiceDirection::In` are both `IN`
            .filter(|k| k.dim(2) == Some(InvoiceDirection::In.code()))
            .map(|k| ContractKey::stored(k.dim(0), k.dim(1)))
            .collect::<Result<_>>()?;
        let in_use = self.watches_of_ports(tx.app());
        for asset in keys
            .iter()
            .filter(|k| in_use.contains(&k.register.as_str()))
        {
            contracts.extend(contracts_of_asset(tx, org, asset.dim(0))?);
        }
        for key in contracts {
            let (plan, booked) = schedule::from_register(&tx.read(), org, key)?;
            for inv in &plan.invoices {
                let Some(doc) = tx.document_opt(&inv.doc)? else {
                    continue;
                };
                // saturate: the calculator has booked nothing for this invoice yet, so there are no
                // sums and all of its parts are written
                let sums = booked.sums.get(&inv.doc).cloned().unwrap_or_default();
                sync(tx, &doc, inv, &sums, plan.of(&inv.doc))?;
            }
        }
        Ok(())
    }
}

/// The accounts of the assets and their capital investments: the cost their taxes join.
const ASSET_ACCOUNTS: &[&str] = &[
    acc::CAPITAL_INVESTMENTS.code(),
    acc::FIXED_ASSETS.code(),
    acc::OTHER_TANGIBLE_ASSETS.code(),
    acc::INTANGIBLE_ASSETS.code(),
];

/// The purchase contracts whose tax invoices gave liabilities to the cost of the asset.
fn contracts_of_asset(
    tx: &DerivedTx<'_, '_>,
    org: &Id,
    asset: Option<&str>,
) -> Result<BTreeSet<ContractKey>> {
    let mut docs = BTreeSet::new();
    for account in ASSET_ACCOUNTS {
        docs.extend(
            tx.gl_entries(&EntryQuery {
                org: Some(*org),
                dr: Some((*account).to_string()),
                cr: Some(acc::TAXES.code().to_string()),
                account: Some((*account).to_string()),
                sub_filter: [asset.map(str::to_string), None, None],
                ..Default::default()
            })?
            .into_iter()
            .map(|e| e.recorder_id),
        );
    }
    let mut out = BTreeSet::new();
    for id in docs {
        for m in tx.recorder_movements(&id)? {
            if m.register != REGISTER {
                continue;
            }
            let rec = VatInvoiceRecord::from_movement(&m)?;
            if rec.direction == InvoiceDirection::In {
                out.insert(ContractKey {
                    counterparty: rec.counterparty.map(|c| c.id()),
                    contract: rec.contract.map(|c| c.id()),
                });
            }
        }
    }
    Ok(out)
}

/// One row of a part as it is compared: `(line, moment, debit or the register and the sign,
/// credit or the rate / event, base or the amount with VAT, vat)`.
type RowKey = (i64, Moment, String, String, Amount, Amount);

/// The amounts compared for a movement of the calculator: `(base, vat)` for `vat.invoices`,
/// `(amountWithVat, vatAmount)` for `vat_events`.
fn movement_amounts(register: &str) -> (&'static str, &'static str) {
    if register == EVENTS {
        ("amountWithVat", "vatAmount")
    } else {
        ("base", "vat")
    }
}

/// The dimension that tells the calculator's movements apart: the rate for `vat.invoices`, the
/// event for `vat_events`.
fn movement_dim(register: &str) -> &'static str {
    if register == EVENTS { "event" } else { "rate" }
}

/// The parts of an invoice's credit that the calculator owns, as
/// `(moment, cumulative from, to, first event)`. First comes the part that the first event does not
/// cover on the date of the invoice, taken back on that date (from the whole gross down to the
/// covered part); then come the parts on the dates of the later first events.
fn parts(inv: &Invoice, pieces: &[Piece]) -> Vec<(Moment, Amount, Amount, bool)> {
    let on_date = pieces
        .iter()
        .find(|p| p.moment == inv.moment)
        .map(|p| p.gross)
        // saturate: with no piece of the first event on the date of the invoice, nothing is covered
        // then and the whole credit waits (п. 198.2 ПКУ)
        .unwrap_or(Amount::ZERO);
    if on_date >= inv.gross {
        return Vec::new();
    }
    let mut out = vec![(inv.moment, inv.gross, on_date, false)];
    let mut c = on_date;
    for p in pieces.iter().filter(|p| p.moment != inv.moment) {
        out.push((p.moment, c, c + p.gross, true));
        c += p.gross;
    }
    out
}

fn dim_of(m: &RegMovement, dim: &str) -> String {
    m.dims
        .iter()
        .find(|(d, _)| d == dim)
        .map(|(_, v)| v.clone())
        // saturate: a movement without the dimension is keyed as blank (the rate or event dimension
        // is always written)
        .unwrap_or_default()
}

fn amount_of(m: &RegMovement, res: &str) -> Amount {
    m.values
        .iter()
        .find_map(|(r, v)| match v {
            ResValue::Amount(a) if r == res => Some(*a),
            ResValue::Amount(_) | ResValue::Qty(_) | ResValue::Int(_) => None,
        })
        // saturate: a movement without the resource: zero (the amount resources are always written)
        .unwrap_or(Amount::ZERO)
}

/// The debit of an entry as it is compared: an asset is told by its analytics (two assets of an
/// invoice may be on one account with the same amount).
fn debit_of(e: &GlEntry) -> String {
    match &e.dr_sub[0] {
        Some(sub) => format!("{} {sub}", e.dr),
        None => e.dr.to_string(),
    }
}

/// Updates the calculator's rows on `doc` to match the schedule.
fn sync(
    tx: &mut DerivedTx<'_, '_>,
    doc: &Document,
    inv: &Invoice,
    sums: &BTreeMap<String, RateSums>,
    pieces: &[Piece],
) -> Result<()> {
    let stored = tx.recorder_movements(&doc.id)?;
    let mut want = MovementSet::new();
    // `no` is the 1-based line of the part in the source.
    for (no, (moment, from, to, later)) in (1i64..).zip(parts(inv, pieces)) {
        // A part taken back is the difference «down»: negative rows.
        let rows = rows_between(sums, inv.gross, from.min_of(to), from.max_of(to));
        let rows: BTreeMap<String, RateSums> = if to < from {
            rows.into_iter()
                .map(|(r, s)| {
                    (
                        r,
                        RateSums {
                            base: -s.base,
                            vat: -s.vat,
                        },
                    )
                })
                .collect()
        } else {
            rows
        };
        let words = if later {
            content(doc, Some(moment.date))?
        } else {
            format!(
                "{} — перенесено на дату першої події (п. 198.2 ПКУ)",
                content(doc, None)?
            )
        };
        add_part(
            &tx.read(),
            doc,
            &rows,
            Some(moment),
            Some(no),
            words,
            &mut want,
        )?;
        crate::invoices::queries::compensating::add_part_liabilities(
            &tx.read(),
            doc,
            &rows,
            &format!(
                "за ПН № {}",
                engine::typed::TypedRow::read(
                    &doc.header,
                    crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader::F
                        .supplier_number
                )?
                // saturate: an invoice without the supplier's number names none in the content
                .unwrap_or_default()
            ),
            (MomentBound::Before(moment), Some((moment, no))),
            &mut want,
        )?;
    }
    let mut have: BTreeMap<i64, BTreeSet<RowKey>> = BTreeMap::new();
    for m in stored
        .iter()
        .filter(|m| (m.register == REGISTER || m.register == EVENTS) && m.source == CODE)
    {
        let (a, b) = movement_amounts(&m.register);
        have.entry(m.line_no).or_default().insert((
            m.line_no,
            m.moment,
            format!("{}{}", m.register, m.sign),
            m.row
                .dim(movement_dim(&m.register))
                // saturate: a movement without the dimension is keyed as blank (the rate or event
                // dimension is always written)
                .unwrap_or_default()
                .to_string(),
            m.row.amount(a)?,
            m.row.amount(b)?,
        ));
    }
    for e in tx.gl_entries(&EntryQuery {
        recorder: Some(doc.id),
        ..Default::default()
    })? {
        if e.source != CODE {
            continue;
        }
        have.entry(e.line_no).or_default().insert((
            e.line_no,
            e.moment,
            debit_of(&e.entry),
            e.entry.cr.to_string(),
            e.entry.amount,
            Amount::ZERO,
        ));
    }
    let at = doc.moment();
    let mut wanted: BTreeMap<i64, BTreeSet<RowKey>> = BTreeMap::new();
    for m in &want.regs {
        let (a, b) = movement_amounts(&m.register);
        wanted.entry(m.line_no).or_default().insert((
            m.line_no,
            // saturate: a movement stored without a moment takes the moment of its document
            m.moment.unwrap_or(at),
            format!("{}{}", m.register, m.sign),
            dim_of(m, movement_dim(&m.register)),
            amount_of(m, a),
            amount_of(m, b),
        ));
    }
    for e in &want.gl {
        wanted.entry(e.line_no).or_default().insert((
            e.line_no,
            // saturate: an entry stored without a moment takes the moment of its document
            e.moment.unwrap_or(at),
            debit_of(e),
            e.cr.to_string(),
            e.amount,
            Amount::ZERO,
        ));
    }
    let lines: BTreeSet<i64> = have.keys().chain(wanted.keys()).copied().collect();
    let changed: Vec<i64> = lines
        .into_iter()
        .filter(|l| have.get(l) != wanted.get(l))
        .collect();
    if changed.is_empty() {
        return Ok(());
    }
    let mut set = MovementSet::new();
    for line in &changed {
        tx.delete_movements(&doc.id, Some(*line))?;
        tx.delete_gl_entries(&doc.id, Some(*line))?;
    }
    for e in want.gl.into_iter().filter(|e| changed.contains(&e.line_no)) {
        set.entry(e);
    }
    for m in want
        .regs
        .into_iter()
        .filter(|m| changed.contains(&m.line_no))
    {
        set.movement(m);
    }
    let recorder = Recorder::of(doc).at(at);
    tx.write_movements(&recorder, set)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::{amount, date};

    #[test]
    fn the_uncovered_part_is_taken_back_on_the_date_and_given_on_the_later_events() {
        let at = Moment::new(date("2026-03-05"), 10);
        let later = Moment::new(date("2026-03-20"), 10);
        let inv = Invoice {
            doc: Id::from_u128(1),
            moment: at,
            gross: amount("6000"),
            final_day: date("2027-03-05"),
            drawn_up: date("2026-03-05"),
            linked: false,
            claim: at,
        };
        let pieces = [
            Piece {
                moment: at,
                gross: amount("2400"),
            },
            Piece {
                moment: later,
                gross: amount("600"),
            },
        ];
        // 6 000 back to 2 400 on 05.03, then 2 400 → 3 000 on 20.03
        assert_eq!(
            parts(&inv, &pieces),
            vec![
                (at, amount("6000"), amount("2400"), false),
                (later, amount("2400"), amount("3000"), true)
            ]
        );
        // An invoice covered on its date leaves nothing for the calculator.
        let full = [Piece {
            moment: at,
            gross: amount("6000"),
        }];
        assert!(parts(&inv, &full).is_empty());
    }
}
