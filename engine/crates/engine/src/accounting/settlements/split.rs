//! The «Уточнення розрахунків» calculator (`settlement_split`) keeps the split of settlements into
//! debt (361/362, 631/632) and advances (681, 371) in the ledger consistent with the `settlements`
//! register when documents of a contract are unposted, changed or back-dated.
//!
//! Every document that moves `settlements` splits its amount between the debt and the advance
//! account by the register balance *just before it*: a payment closes the debt and the rest becomes
//! an advance, a sale offsets the advance received, a refund returns the advance first, and so on.
//! When an earlier document of the same contract is unposted or reposted with another amount, or a
//! document is entered back-dated, the balance before the later documents changes and the split
//! they posted no longer matches it.
//!
//! The calculator watches `settlements` and, for every dirty key `(counterparty, contract, side)`,
//! replays the documents of the key in moment order, starting from the moment of the change. Take a
//! document with a register movement `m`, with the ledger holding `debt` on the debt account and
//! `advance` on the advance account before it. [`super::debt_change`] gives the correct change of
//! the debt: a growth of the debt first takes the advance on the advance account
//! (`m − min(advance⁺, m)`), and a settlement first closes the debt on the debt account
//! (`−min(debt⁺, |m|)`); the advance changes by the rest. An overpayment entered with the opening
//! balances on credit 361 (debit 631) is settled by that account itself and never offset through
//! 681 (371). The same goes for the overpayment that a decrease of the price of a paid sale leaves
//! when it is not credited as an advance (its movement carries [`super::KEEP_ON_DEBT`], so the
//! document settles the debt account by its whole amount). For a ledger split as the register says,
//! this is `max(b1, 0) − max(b0, 0)` (`b1 = b0 + m`). When the document's own entries make a
//! different change, they are **rebuilt as a repost would build them**: the document's own posting
//! is run again against the current register and its own entries are replaced. The ledger then does
//! not depend on the order in which documents were entered. A payment that closes a debt booked
//! back-dated is Дт 311 Кт 361 «Оплата від покупця» with the cash flow item of the payment (Ф3 line
//! 3000), not Дт 311 Кт 681 «Аванс від покупця» (line 3015) plus a reclassification, and a no-op
//! repost of the document changes nothing (Інструкція до Плану рахунків, наказ № 291: 361 —
//! заборгованість покупців, 681 — аванси одержані; НП(С)БО 4 «Звіт про рух грошових коштів»:
//! надходження від реалізації й аванси — окремі статті (unverified)).
//!
//! Only the document's own entries on the settlement accounts of the key are replaced (with the
//! money account or revenue on their other side), along with its VAT entries of the advance and of
//! the liabilities with the kopecks of their rounding (`crate::accounting::vat::liability`: the VAT
//! of an advance follows the advance). Its other entries (cost, other contracts) stay as they are.
//! Its movements that follow the balance before it (`settlements`, that is, the VAT inside the
//! balance it settles, `vatAmount`; the first event in `vat_events`; `money_nature`) are replaced
//! with those of the new posting where they differ. A document that settles the balance before it
//! is posted again even when its split stays: its VAT depends on the VAT of that balance, which an
//! earlier document may change. The entries are rebuilt only when the new posting moves the
//! register of the key by the same amount, keeps the sides of other contracts in the replaced
//! entries and gives exactly the correct split. Otherwise (a document whose posting fails now, a
//! foreign-currency sale whose hryvnia value depends on the advance, «Взаємозалік», which always
//! posts Дт 631 Кт 361), the difference `x` from the change the document actually made in the
//! ledger is booked on behalf of the document (source `settlement_split`, line of its register
//! movement):
//!
//! * customers: `x > 0` posts Дт 361 Кт 681 (an overpayment that the ledger shows as a credit of
//!   361 becomes an advance), `x < 0` posts Дт 681 Кт 361 (an advance offset against the debt);
//! * suppliers: `x > 0` posts Дт 371 Кт 631, `x < 0` posts Дт 631 Кт 371.
//!
//! The comparison is made in the contract currency (the currency amount of 362/632 for
//! foreign-currency contracts). For those contracts, the hryvnia value of the reclassified part is
//! the proportional share of the side that is being closed: the advance keeps its historical rate,
//! and a credit balance of 362 (debit of 632) its ledger value. When that side cannot cover it, the
//! document's own rate (register amount / currency amount) is used.
//!
//! Documents are left as they are when their own entries on the settlement accounts of the contract
//! do not add up to their register movement. Examples are entries entered without the register and,
//! on a foreign-currency contract, a currency amount on 362/632 other than the one in the register
//! when the document books no advance itself (the defect that
//! `engine.settlements_currency_matches_ledger` reports). The documents «Введення залишків» and
//! «Ручна операція» are also taken as given. The monthly check of settlements of the cash module
//! (closing step `cash.control`) reports such discrepancies.
//!
//! This is a core calculator: it runs in every application, first in each round. Other calculators
//! write entries on the settlement accounts of a document (the cost of a return to a supplier, its
//! price difference), and these re-trigger it for the keys of that document
//! ([`Calculator::watches_entries`]), so the split follows them in the next round.

use crate::MovementSource;
use crate::kinds::{Contract, Counterparty};
use crate::typed::Ref;
use std::collections::BTreeSet;

use kernel::{Amount, CurAmount, Currency, Id, Moment, MomentBound};

use super::Side;
use super::accounts::SideAccounts;
use super::queries::{Position, filter};
use super::register::SettlementRecord;
use crate::accounting::fx;
use crate::error::Result;
use crate::gl::{GlEntry, StoredGlEntry};
use crate::platform::document::posting::{PostingCtx, ReadOnlyPhase};
use crate::platform::ledger::calc::{Calculator, DimKey, Span, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::registers::{MovementQuery, Recorder, RegMovement, StoredMovement};

/// The register of the key and the identifiers of its dimensions and resources.
const REG: &str = SettlementRecord::CODE;
const F: super::register::SettlementRecordFields = SettlementRecord::F;

/// Source of the calculator's entries.
pub const CODE: &str = "settlement_split";

/// Document types whose split is taken as entered: the opening balances and «Ручна операція», whose
/// entries are exactly what the accountant typed in the accounting certificate (Закон № 996-XIV
/// ст. 9 ч. 1, 7, 8: the primary document is the basis of the record, and its authors answer for
/// it; as in BAS, an algorithm never changes a manual operation). Their register movements still
/// count in the balance that later documents are split by. The monthly check of settlements of the
/// cash module reports a debt and an advance that they leave under one contract (the calculator
/// must not cancel a manual offset Дт 681 Кт 361).
const AS_ENTERED: &[&str] = &["opening_balance", "manual_operation"];

/// The registers whose movements of a document follow the balance of its key just before it and are
/// rebuilt with its entries ([`Rebuild::apply`]): the settlements themselves (the VAT inside what
/// the document settles, `vatAmount`; the exchange difference of a currency debt belongs to
/// `fx_settlement`), the first event of a payment (`vat_events`, п. 187.1, 198.2 ПКУ: the rates of
/// the goods paid for) and the VAT of the money (`money_nature`).
const REBUILT_REGISTERS: &[&str] = &[
    REG,
    crate::accounting::vat::event::VAT_EVENTS,
    crate::accounting::cash::nature::NatureRecord::CODE,
];

/// See the module documentation.
pub struct SettlementSplit;

/// Account groups whose entries, when another calculator writes them, re-trigger this calculator
/// for the keys of the recorder (36 customers, 37 advances issued, 63 suppliers, 68 advances
/// received: every account the policy may name for settlements lies under them).
const WATCHED_ENTRY_ACCOUNTS: &[&str] = &[
    crate::acc::CUSTOMERS.code(),
    crate::acc::OTHER_DEBTORS_GROUP.code(),
    crate::acc::SUPPLIERS_GROUP.code(),
    crate::acc::OTHER_SETTLEMENTS.code(),
];

/// One document's register movement on a key.
#[derive(Debug, Clone)]
struct Step {
    recorder: Id,
    moment: Moment,
    line: i64,
    uah: Amount,
    /// In the currency of the contract of the key.
    cur: CurAmount,
    /// The document leaves the part of its settlement above the debt on the debt account
    /// ([`super::KEEP_ON_DEBT`]).
    keep_on_debt: bool,
}

fn doc_type(tx: &DerivedTx<'_, '_>, id: &Id) -> Result<Option<String>> {
    tx.document_type_of(id)
}

/// Hryvnia value of a reclassification of `x` (contract currency) for a foreign-currency
/// contract; `after` is the ledger position right after the document, `b1_cur` the register
/// balance in currency after it.
fn foreign_value(x: Amount, after: Position, b1_cur: CurAmount, step: &Step) -> Amount {
    // All of them are in one currency, that of the key's contract.
    let (debt_cur, b1_cur, step_cur) =
        (after.debt_cur.amount(), b1_cur.amount(), step.cur.amount());
    let share = |part: Amount, cur: Amount, uah: Amount| -> Option<Amount> {
        if !cur.is_positive() || !uah.is_positive() || part > cur {
            return None;
        }
        if part == cur {
            return Some(uah);
        }
        Some(uah.mul_dec(part.decimal() / cur.decimal()))
    };
    let part = x.abs();
    let drained = if x.is_negative() {
        // The advance is offset: its currency amount is implied by debt − balance.
        share(part, debt_cur - b1_cur, after.advance_uah)
    } else {
        // A wrong-sided balance of the debt account becomes an advance.
        share(part, -debt_cur, -after.debt_uah)
    };
    drained.unwrap_or_else(|| {
        if step_cur.is_zero() {
            Amount::ZERO
        } else {
            part.mul_dec((step.uah.decimal() / step_cur.decimal()).abs())
        }
    })
}

/// What a document's own posting would change for one key.
struct Rebuild<'k> {
    accounts: &'k SideAccounts,
    /// Settlement accounts of both sides (customers and suppliers).
    settlement_accounts: &'k BTreeSet<String>,
    side: Side,
    counterparty: &'k str,
    contract: &'k str,
    /// The contract currency.
    currency: Currency,
}

impl Rebuild<'_> {
    /// Runs the document's own posting again (as `doc.post` would, against the current register).
    /// When that posting moves the register of the key by the same amount and gives the correct
    /// split `expected` (contract currency), replaces the document's own entries on the settlement
    /// accounts of the key with the new ones. `false` means the entries are left as they are.
    ///
    /// The rows that other calculators wrote on the document for the key (the exchange difference
    /// of the settled part of a currency debt, `fx_settlement`: a hryvnia-only movement and its
    /// entry) stay and count on both sides, in the register movement of the document and in the
    /// change of its ledger. The difference itself follows the new split in the same round
    /// (`fx_settlement` runs after this calculator). The document's movements that follow the
    /// balance before it ([`REBUILT_REGISTERS`]: the VAT inside what it settles, `vatAmount`, its
    /// first event, the VAT of its money) are replaced together with its entries where the new
    /// posting gives different ones, as a repost would replace them.
    fn apply(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        reads: &ReadOnlyPhase<'_>,
        step: &Step,
        expected: Amount,
    ) -> Result<bool> {
        let Some(doc) = tx.document_opt(&step.recorder)? else {
            return Ok(false);
        };
        if doc.moment() != step.moment {
            return Ok(false);
        }
        let app = tx.app();
        let Ok(ty) = app.document_type(&doc.doc_type) else {
            return Ok(false);
        };
        // If a posting is now rejected (e.g. by a later check on the available money), the document
        // stays as it is, and the difference is booked as a correction.
        let Some(set) = crate::unless_refused(PostingCtx::new(tx.read(), &doc).build(ty))? else {
            return Ok(false);
        };
        // The register movement of the key must stay the same.
        let (mut uah, mut cur) = (Amount::ZERO, Amount::ZERO);
        // Number the movements of the posting as `write_movements` does: a movement without its own
        // line takes the next number among those without one.
        let mut new_moves: Vec<RegMovement> = Vec::new();
        let mut unnumbered = 0;
        for m in &set.regs {
            let mut m = m.clone();
            if m.line_no == 0 {
                unnumbered += 1;
                m.line_no = unnumbered;
            }
            if REBUILT_REGISTERS.contains(&m.register.as_str()) {
                new_moves.push(m.clone());
            }
            if !self.is_key_movement(&m) {
                continue;
            }
            let sign = if m.sign > 0 { 1 } else { -1 };
            let (mut m_uah, mut m_cur) = (Amount::ZERO, Amount::ZERO);
            for (name, value) in &m.values {
                let crate::registers::ResValue::Amount(v) = value else {
                    continue;
                };
                let v = if sign > 0 { *v } else { -*v };
                match name.as_str() {
                    n if n == F.amount.name() => m_uah += v,
                    n if n == F.cur_amount.name() => m_cur += v,
                    _ => {}
                }
            }
            uah += m_uah;
            cur += m_cur;
        }
        let stored_all = tx.recorder_movements(&step.recorder)?;
        // The movements of the key other calculators wrote on the document (the step counts them).
        let (mut derived_uah, mut derived_cur) = (Amount::ZERO, Amount::ZERO);
        if self.currency.is_foreign() {
            for m in &stored_all {
                if m.register == REG
                    && m.source != "primary"
                    && m.row.dim(F.counterparty.name()) == Some(self.counterparty)
                    && m.row.dim(F.contract.name()) == Some(self.contract)
                    && m.row.dim(F.side.name()) == Some(self.side.code())
                {
                    let (a, c) = (
                        m.row.amount(F.amount.name())?,
                        m.row.amount(F.cur_amount.name())?,
                    );
                    let (a, c) = if m.sign > 0 { (a, c) } else { (-a, -c) };
                    derived_uah += a;
                    derived_cur += c;
                }
            }
        }
        // These are the document's own stored movements of the registers that are rebuilt with it.
        let stored_moves: Vec<StoredMovement> = stored_all
            .into_iter()
            .filter(|m| m.source == "primary" && REBUILT_REGISTERS.contains(&m.register.as_str()))
            .collect();
        if cur + derived_cur != step.cur.amount() || uah + derived_uah != step.uah {
            return Ok(false);
        }
        let rec = Recorder {
            id: doc.id,
            org: doc.org,
            moment: doc.moment(),
        };
        // Take the movements that follow the balance before the document from the new posting, line
        // by line: the VAT inside what the document settles (`vatAmount`, a share of the VAT in the
        // balance just before it, which an earlier change has moved) with the VAT of its first
        // event (`firstEventVat`, the `vat_events` it records and the VAT of `money_nature`).
        let mut changed_moves: Vec<&RegMovement> = Vec::new();
        for m in &new_moves {
            if !tx
                .read()
                .movement_line_unchanged(&rec, &MovementSource::PRIMARY, m)?
            {
                changed_moves.push(m);
            }
        }
        // A line belongs to one register (the rows of a table keep their numbers across registers).
        let new_lines: BTreeSet<(&str, i64)> = new_moves
            .iter()
            .map(|m| (m.register.as_str(), m.line_no))
            .collect();
        let stale_lines: BTreeSet<(&str, i64)> = stored_moves
            .iter()
            .map(|m| (m.register.as_str(), m.line_no))
            .filter(|l| !new_lines.contains(l))
            .chain(
                changed_moves
                    .iter()
                    .map(|m| (m.register.as_str(), m.line_no)),
            )
            .collect();
        let moves_changed = !stale_lines.is_empty();
        let calculators: BTreeSet<&str> = app.calculators().iter().map(|c| c.code()).collect();
        let mut own: BTreeSet<MovementSource> = std::iter::once(MovementSource::PRIMARY).collect();
        own.extend(set.gl.iter().filter_map(|e| e.source.clone()));
        own.retain(|s| !calculators.contains(s.as_str()));
        // Line numbers as `write_movements` assigns them to a posting.
        let mut new: Vec<(MovementSource, GlEntry)> = Vec::new();
        let mut line = 0;
        for mut e in set.gl {
            if e.line_no == 0 {
                line += 1;
                e.line_no = line;
            }
            // saturate: an entry without its own source belongs to the writer, which is a
            // document's posting (`GlEntry::source`)
            let source = e.source.take().unwrap_or(MovementSource::PRIMARY);
            if !own.contains(&source) {
                return Ok(false);
            }
            new.push((source, e));
        }
        // The VAT of the advance follows the advance: the VAT entries of the document (Кт 643 / Кт
        // 641 of a shipment, Дт 643 Кт 641 of an advance received) are rebuilt together with its
        // entries on the settlement accounts.
        let touches = |e: &GlEntry| {
            self.accounts.touches(e, self.counterparty, self.contract)
                || crate::accounting::vat::liability::is_liability_entry(e)
        };
        // Entries of other writers on the document (cost of a return written by `inventory.costing`, the
        // price difference of a return) stay and count in its split.
        let (stored, derived): (Vec<StoredGlEntry>, Vec<StoredGlEntry>) = tx
            .recorder_entries(&step.recorder)?
            .into_iter()
            .filter(|e| e.source != CODE)
            .partition(|e| own.contains(&e.source));
        let (old_key, keep): (Vec<StoredGlEntry>, Vec<StoredGlEntry>) =
            stored.into_iter().partition(|e| touches(&e.entry));
        let new_key: Vec<(MovementSource, GlEntry)> =
            new.into_iter().filter(|(_, e)| touches(e)).collect();
        // Only the entries on the settlement accounts of the key are rebuilt; the rest of the
        // document (cost, VAT, other contracts) stays as it is. An entry between this contract
        // and another one must keep its side of the other contract.
        let mut old_other = self.other_keys(old_key.iter().map(|e| &e.entry));
        let mut new_other = self.other_keys(new_key.iter().map(|(_, e)| e));
        old_other.sort();
        new_other.sort();
        if old_other != new_other {
            return Ok(false);
        }
        let delta = Position::of_gl(
            new_key
                .iter()
                .map(|(_, e)| e)
                .chain(derived.iter().map(|e| &e.entry)),
            self.accounts,
            self.side,
            (self.counterparty, self.contract),
            self.currency,
        )?;
        let actual = if self.currency.is_foreign() {
            delta.debt_cur.amount()
        } else {
            delta.debt_uah
        };
        if delta.debt_uah - delta.advance_uah != uah + derived_uah || actual != expected {
            return Ok(false);
        }
        // The posting gives exactly the entries and movements the document already has (a refund
        // whose VAT of the advance is still right, a payment whose VAT inside the settled debt is
        // too), so there is nothing to rewrite.
        let text = |source: &str, e: &GlEntry| {
            let mut e = e.clone();
            (e.line_no, e.moment, e.source) = (0, None, None);
            // The hints of the write are not stored, so a stored entry has none.
            e.hints = Default::default();
            format!("{source}|{e:?}")
        };
        let mut was: Vec<String> = old_key.iter().map(|s| text(&s.source, &s.entry)).collect();
        let mut now: Vec<String> = new_key.iter().map(|(s, e)| text(s, e)).collect();
        was.sort();
        now.sort();
        if was == now && !moves_changed {
            return Ok(true);
        }
        let chart = tx.chart()?;
        reads.lower()?;
        // Rewrite the document's own sources as a repost would build them (`Writes::reposts`: the
        // scope of the calculator judges them at run time, not the type of `DerivedTx`).
        let mut tx = tx.reposts();
        // Write the rows of the posting as a repost does: under the module of the document type,
        // or, for a movement that an extension contributed, under the module of the extension
        // (`ledger::writer::author`, `WriteCtx::insert_movement`).
        let author = tx.author(&rec.id, "primary")?;
        if was != now {
            for source in &own {
                tx.delete_gl_entries(&step.recorder, Some(source), None)?;
            }
            for stored in &keep {
                let mut e = stored.entry.clone();
                e.line_no = stored.line_no;
                e.moment = Some(stored.moment);
                tx.insert_gl_entry(&rec, &stored.source, &e, &chart, author)?;
            }
            for (source, e) in &new_key {
                tx.insert_gl_entry(&rec, source, e, &chart, author)?;
            }
        }
        for (register, line) in &stale_lines {
            tx.delete_register_line(&step.recorder, &MovementSource::PRIMARY, *line, register)?;
        }
        for m in changed_moves {
            tx.insert_movement(&rec, &MovementSource::PRIMARY, m, author)?;
        }
        Ok(true)
    }

    /// Sides of `entries` on the settlement accounts of other contracts (or of the other side
    /// of settlements), as comparable strings.
    fn other_keys<'e>(&self, entries: impl IntoIterator<Item = &'e GlEntry>) -> Vec<String> {
        let mut out = Vec::new();
        for e in entries {
            for (dr, account, subs, cur) in [
                (true, &e.dr, &e.dr_sub, e.dr_cur),
                (false, &e.cr, &e.cr_sub, e.cr_cur),
            ] {
                if self.settlement_accounts.contains(account.as_str())
                    && !self
                        .accounts
                        .is_key(account, subs, self.counterparty, self.contract)
                {
                    out.push(format!("{dr}|{account}|{subs:?}|{}|{cur:?}", e.amount));
                }
            }
        }
        out
    }

    fn is_key_movement(&self, m: &RegMovement) -> bool {
        if m.register != REG {
            return false;
        }
        let dim = |name: &str| {
            m.dims
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        };
        dim(F.counterparty.name()) == Some(self.counterparty)
            && dim(F.contract.name()) == Some(self.contract)
            && dim(F.side.name()) == Some(self.side.code())
    }
}

/// Rebuilds the corrections of one key from `from` (inclusive).
pub fn rebuild_key(
    tx: &mut DerivedTx<'_, '_>,
    org: &Id,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    side: Side,
    span: Span,
) -> Result<()> {
    let from = span.from;
    let filter = filter(counterparty, contract, side);
    // Replay the documents of the key from the change on, or only up to the reposted documents when
    // the engine cuts their propagation off (`platform::ledger::cutoff`): every later step reads
    // the books before it, which those documents leave as they were unless their rows change.
    let mut query = MovementQuery::new(super::REGISTER, *org)
        .filter(filter.clone())
        .after(MomentBound::Before(from));
    if let Some(through) = span.through {
        query = query.through(MomentBound::Through(through));
    }
    let movements = tx.movements(&query)?;
    // Whether the key keeps any balance by an invoice for payment (then the documents of an invoice
    // settle the balance of their invoice, below).
    let any_invoice = movements.iter().any(|m| {
        m.row
            .dim(super::invoice::dim())
            .is_some_and(|v| !v.is_empty())
    });
    let currency = fx::contract_currency_strict(tx, contract)?;
    let foreign = currency.is_foreign();
    let mut steps: Vec<Step> = Vec::new();
    for m in movements {
        let sign = if m.sign > 0 {
            Amount::from_int(1)
        } else {
            Amount::from_int(-1)
        };
        let uah = m.row.amount(F.amount.name())?.mul_dec(sign.decimal());
        let cur = CurAmount::new(
            m.row.amount(F.cur_amount.name())?.mul_dec(sign.decimal()),
            currency,
        );
        let keep = super::keeps_on_debt(&m)?;
        match steps.last_mut() {
            Some(last) if last.recorder == m.recorder_id && last.moment == m.moment => {
                last.uah += uah;
                last.cur = last.cur.checked_add(cur)?;
                last.line = last.line.min(m.line_no);
                last.keep_on_debt |= keep;
            }
            _ => steps.push(Step {
                recorder: m.recorder_id,
                moment: m.moment,
                line: m.line_no,
                uah,
                cur,
                keep_on_debt: keep,
            }),
        }
    }
    let Some(first) = steps.first() else {
        return Ok(());
    };
    for s in &steps {
        tx.delete_gl_entries(&s.recorder, Some(s.line))?;
    }
    // The debt account by the party (362 / 632 for a nonresident), the comparison in the currency
    // by the contract.
    let party = super::accounts::foreign_accounts(tx, &counterparty.id())?;
    let accounts = SideAccounts::resolve(tx, org, first.moment.date, side, party)?;
    let chart = tx.chart()?;
    let debt_is_currency = chart.get(&accounts.debt).is_some_and(|a| a.currency);
    let other_side = SideAccounts::resolve(tx, org, first.moment.date, side.opposite(), party)?;
    let settlement_accounts: BTreeSet<String> = [&accounts, &other_side]
        .into_iter()
        .flat_map(|a| a.debt_accounts.iter().chain(&a.advance_accounts).cloned())
        .collect();
    let start = tx.balance_total(REG, org, MomentBound::Before(first.moment), &filter)?;
    let (mut b_uah, mut b_cur) = (
        start.amount(F.amount.name())?,
        start.amount(F.cur_amount.name())?,
    );
    // The split follows where the balance lies in the ledger, not only the register. Read the
    // position of the key just before the first step; every step then moves it.
    let mut ledger = Position::at(
        tx,
        org,
        &accounts,
        side,
        counterparty,
        contract,
        MomentBound::Before(first.moment),
    )?;
    let cp_s = counterparty.to_string();
    let contract_s = contract.to_string();
    // The re-run postings for the documents of the key form one read phase: their read-only windows
    // share one switch of `query_only` (each switch expires every prepared statement), lifted only
    // before a write. Most of them give exactly the rows the document already has.
    let conn = tx.conn();
    let reads = ReadOnlyPhase::begin(conn);
    // These are the balances of a buyer by invoice for payment just before every step: a document
    // of an invoice settles the balance of its invoice (`super::invoice`), the others the balance
    // of the contract.
    let mut keyed = match side {
        Side::Customer => Some(super::invoice::KeyedBalances::read(
            &tx.read(),
            org,
            (counterparty, contract, side),
            MomentBound::Before(first.moment),
            None,
        )?)
        .filter(|k| any_invoice || !k.is_plain()),
        Side::Supplier => None,
    };
    let mut previous: Option<Id> = None;
    for s in &steps {
        // The previous step, as it stands now (rebuilt or corrected), moves the keyed balances.
        if let (Some(k), Some(p)) = (keyed.as_mut(), previous.take()) {
            k.absorb(&tx.recorder_movements(&p)?, (counterparty, contract, side))?;
        }
        previous = Some(s.recorder);
        let invoice = match &keyed {
            Some(_) => match tx.document_opt(&s.recorder)? {
                Some(doc) => super::invoice::invoice_key(&tx.read(), &doc, counterparty)?,
                None => super::invoice::DealKey::Contract,
            },
            None => super::invoice::DealKey::Contract,
        };
        let (b0_uah, b0_cur) = (b_uah, b_cur);
        b_uah += s.uah;
        b_cur += s.cur.amount();
        let entries = tx.recorder_entries(&s.recorder)?;
        let delta = Position::of_entries(
            &entries,
            CODE,
            &accounts,
            side,
            (&cp_s, &contract_s),
            currency,
        )?;
        // The debt and the advance of the ledger before the document, in the currency of the
        // comparison (a currency contract: the advance implied by the register).
        let (debt0, advance0) = if foreign {
            (ledger.debt_cur.amount(), ledger.debt_cur.amount() - b0_cur)
        } else {
            (ledger.debt_uah, ledger.advance_uah)
        };
        let kind = doc_type(tx, &s.recorder)?;
        if kind.as_deref().is_some_and(|k| AS_ENTERED.contains(&k)) {
            ledger.shift(delta)?;
            continue;
        }
        // The document's own entries must reflect its register movement in hryvnias and, on a
        // foreign-currency contract without an advance of its own, also in the currency of the
        // contract (the advance accounts carry no currency amount). A document that books a
        // currency amount other than the one it moves in the register has a defective posting: it
        // is left as it is for `engine.settlements_currency_matches_ledger` to report, not hidden
        // behind a reclassification to the advance account.
        if delta.debt_uah - delta.advance_uah != s.uah
            || (foreign
                && debt_is_currency
                && delta.advance_uah.is_zero()
                && delta.debt_cur != s.cur)
        {
            ledger.shift(delta)?;
            continue;
        }
        let (m, actual) = if foreign {
            (s.cur.amount(), delta.debt_cur.amount())
        } else {
            (s.uah, delta.debt_uah)
        };
        // Apply the one rule of the documents (`super::debt_change`): a growth of the debt first
        // takes the advance on the advance account, a settlement first closes the debt on the debt
        // account, and an overpayment entered on the debt account is settled by that account. A
        // settlement marked to keep its excess on the debt account (a decrease of the price of a
        // paid sale, not credited as an advance) settles the debt account by its whole amount: the
        // overpayment is the seller's debt on the credit of 361.
        let view = keyed.as_ref().and_then(|k| k.view(invoice));
        let expected = if s.keep_on_debt && m.is_negative() {
            m
        } else if let Some(l) = view.and_then(|v| v.ledger) {
            // A document of an invoice takes the debt and the advance of its invoice.
            if foreign {
                super::debt_change(l.debt_cur.amount(), l.advance_cur.amount(), m)
            } else {
                super::debt_change(l.debt_uah, l.advance_uah, m)
            }
        } else {
            super::debt_change(debt0, advance0, m)
        };
        // The document ends up with the debt change `expected` (rebuilt or corrected below).
        ledger.shift(Position {
            debt_uah: if foreign { delta.debt_uah } else { expected },
            debt_cur: if foreign {
                CurAmount::new(expected, currency)
            } else {
                delta.debt_cur
            },
            advance_uah: if foreign {
                delta.advance_uah
            } else {
                expected - s.uah
            },
        })?;
        let x = expected - actual;
        // A document that settles the balance before it (a payment of a debt, a sale offsetting an
        // advance, a refund of an advance) reads the VAT inside that balance: the VAT of the debt
        // it settles (`settlements.vatAmount`), the VAT of the advance it closes on 643, together
        // with the rounding kopecks, and the VAT of the advance it returns. An earlier document of
        // the key may change that VAT without changing the split of this document, so the document
        // is also posted again for its VAT. Otherwise the order of entry would decide the kopecks
        // (a refund's transition is 2,34 when entered and 2,33 when reposted; a sale closes 3,84 of
        // an advance whose VAT is 3,83).
        let settles = if foreign { b0_cur } else { b0_uah };
        // A document at the moment of the change is the changed document itself: its posting has
        // just read the balance before it, and nothing at or after its own moment moves that
        // balance.
        let vat_follows = x.is_zero()
            && ((s.moment > from
                && ((settles.is_positive() && m.is_negative())
                    || (settles.is_negative() && m.is_positive())))
                || (side == Side::Customer
                    && returns_advance(
                        &entries,
                        &accounts,
                        &settlement_accounts,
                        &cp_s,
                        &contract_s,
                    )));
        if x.is_zero() && !vat_follows {
            continue;
        }
        let rebuild = Rebuild {
            accounts: &accounts,
            settlement_accounts: &settlement_accounts,
            side,
            counterparty: &cp_s,
            contract: &contract_s,
            currency,
        };
        if rebuild.apply(tx, &reads, s, expected)? {
            continue;
        }
        if x.is_zero() {
            continue;
        }
        let uah = if foreign {
            let after = Position::at(
                tx,
                org,
                &accounts,
                side,
                counterparty,
                contract,
                MomentBound::Through(s.moment),
            )?;
            foreign_value(x, after, CurAmount::new(b_cur, currency), s)
        } else {
            x.abs()
        };
        let debt_grows = x.is_positive();
        // Customers: the debt grows with a debit of 361; suppliers: with a credit of 631.
        let debt_on_debit = match side {
            Side::Customer => debt_grows,
            Side::Supplier => !debt_grows,
        };
        let (dr, cr) = if debt_on_debit {
            (&accounts.debt, &accounts.advance)
        } else {
            (&accounts.advance, &accounts.debt)
        };
        let mut e = GlEntry::between(
            crate::typed::Account::stored(dr),
            crate::typed::Account::stored(cr),
            uah,
        )
        .dr_subs([&cp_s, &contract_s])
        .cr_subs([&cp_s, &contract_s])
        .content(correction_text(side, debt_grows))
        .line(s.line);
        if foreign && debt_is_currency {
            e = super::with_cur(e, debt_on_debit, CurAmount::new(x.abs(), currency));
        }
        let rec = Recorder {
            id: s.recorder,
            org: *org,
            moment: s.moment,
        };
        reads.lower()?;
        tx.insert_gl_entry(&rec, &e, &chart)?;
    }
    Ok(())
}

/// Whether the document's own entries return an advance of the key in money (Дт 681 of the
/// contract, with the other side outside the settlement accounts: «Повернення авансу покупцю») or
/// move the VAT of an advance between the kinds of 643 (Дт 643 Кт 643). Such a posting reads the
/// contract's «ПДВ авансу» balance before it.
fn returns_advance(
    entries: &[StoredGlEntry],
    accounts: &SideAccounts,
    settlement_accounts: &BTreeSet<String>,
    counterparty: &str,
    contract: &str,
) -> bool {
    let vat = crate::accounting::vat::liability::ADVANCE_VAT;
    entries.iter().filter(|e| e.source != CODE).any(|s| {
        let e = &s.entry;
        (e.dr.starts_with(vat) && e.cr.starts_with(vat))
            || (accounts.advance_accounts.contains(e.dr.as_str())
                && accounts.is_key(&e.dr, &e.dr_sub, counterparty, contract)
                && !settlement_accounts.contains(e.cr.as_str())
                && !e.cr.starts_with(vat))
    })
}

fn correction_text(side: Side, debt_grows: bool) -> &'static str {
    match (side, debt_grows) {
        (Side::Customer, false) => {
            "Уточнення розрахунків: залік авансу покупця в погашення заборгованості"
        }
        (Side::Customer, true) => "Уточнення розрахунків: переплата покупця віднесена на аванси",
        (Side::Supplier, false) => {
            "Уточнення розрахунків: залік авансу постачальнику в погашення заборгованості"
        }
        (Side::Supplier, true) => {
            "Уточнення розрахунків: переплата постачальнику віднесена на аванси"
        }
    }
}

/// A key of the settlements: the counterparty, the contract and the side.
type SettlementKey = (Ref<Counterparty>, Ref<Contract>, Side);

/// Parses the key of a dirty settlements entry. A key of another register or an incomplete key
/// gives `None`; a counterparty or contract that is not an id means a damaged database and returns
/// an error that names it.
fn parse_key(key: &DimKey) -> Result<Option<SettlementKey>> {
    if key.register != REG {
        return Ok(None);
    }
    let (Some(cp), Some(contract), Some(side)) = (
        crate::stored_id(key.dim(0), "вимір «Контрагент» регістра")?,
        crate::stored_id(key.dim(1), "вимір «Договір» регістра")?,
        key.dim(2).and_then(Side::parse),
    ) else {
        return Ok(None);
    };
    Ok(Some((Ref::new(cp), Ref::new(contract), side)))
}

impl Calculator for SettlementSplit {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> crate::calc::Reads {
        crate::calc::Reads {
            info: &[
                "accounting_policy",
                "diia_city_status",
                "exchange_rate",
                "tax_status",
            ],
            cards: &["contract", "counterparty", "organization"],
            // It rebuilds the postings of documents of any module (`Writes::reposts`), so it reads
            // what they name (an item, a fixed asset, a store of a module, a receivable item). It
            // also reads cards that no document names (`calc_reads::unnamed`): the currency of a
            // contract and the national currency, of which it reads only the code (a column of the
            // card, not its data: the contract of the key replays it through `cards`), and the
            // classifiers found by their codes (a cash flow item, an expense or income item, a
            // receivables item, a tax, a kind of VAT balance). Their ids are subcontos and their
            // data gives the accounts of the other legs (the account of the item of a commission
            // agent's fee, of a tax), never the split of the key. So a change replays nothing, and
            // a rebuilt entry takes the card as a repost would. A card found by a value that its
            // documents name is declared by its catalog (`CatalogTypeMeta::found_by`: the store of
            // a warehouse).
            posted_cards: &[
                crate::calc::Reads::ANY_POSTED,
                "cash_flow_item",
                "currency",
                "expense_item",
                "income_item",
                "receivable_item",
                "tax",
                "vat_balance_kind",
            ],
            tables: &[],
            document_tables: &[],
        }
    }
    fn label(&self) -> Option<&str> {
        Some("Розподіл оплати (борг / аванс)")
    }

    fn watches(&self) -> &[&str] {
        &[REG]
    }

    /// A document's split counts the entries that other calculators wrote on it on the settlement
    /// accounts, such as the cost of a return valued by the costing calculator or the price
    /// difference of a return to a supplier. A change to them re-triggers this calculator for the
    /// keys of the document; otherwise a price difference re-valued in a later round of the
    /// calculators would leave the split of the return unchanged. So it needs no place after them
    /// in a round: it runs first, and the core registers it before the modules.
    fn watches_entries(&self) -> &[&'static str] {
        WATCHED_ENTRY_ACCOUNTS
    }

    /// Writes its corrections on the debt and advance accounts (361/362 ↔ 681, 631/632 ↔ 371; the
    /// policy `trade_accounts` may name others), and rebuilds the document's own entries of the
    /// key, with its movements that follow the balance before it ([`REBUILT_REGISTERS`]), as a
    /// repost would build them. The movement of the key itself belongs to the document, and the
    /// exchange difference of its settled part belongs to `fx_settlement`.
    fn writes(&self) -> Writes {
        Writes {
            registers: REBUILT_REGISTERS,
            accounts: const {
                &[
                    crate::acc::DOMESTIC_CUSTOMERS.code(),
                    crate::acc::FOREIGN_CUSTOMERS.code(),
                    crate::acc::ADVANCES_ISSUED.code(),
                    crate::acc::SUPPLIERS.code(),
                    crate::acc::FOREIGN_SUPPLIERS.code(),
                    crate::acc::ADVANCES_RECEIVED.code(),
                ]
            },
            reposts: true,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let span = Span {
            from,
            through: None,
        };
        for key in keys {
            if let Some((cp, contract, side)) = parse_key(key)? {
                rebuild_key(tx, org, cp, contract, side, span)?;
            }
        }
        Ok(())
    }

    /// Keys are independent: each is replayed from its own moment.
    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        let keys: Vec<(DimKey, Span)> = keys
            .iter()
            .map(|(k, from)| {
                (
                    k.clone(),
                    Span {
                        from: *from,
                        through: None,
                    },
                )
            })
            .collect();
        self.recalc_spans(tx, org, &keys)
    }

    /// The documents of a key replay one by one in the order of their moments, each against the
    /// books before it: a span stops after its last moment.
    fn replays_spans(&self) -> bool {
        true
    }

    fn recalc_spans(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Span)],
    ) -> Result<()> {
        for (key, span) in keys {
            if let Some((cp, contract, side)) = parse_key(key)? {
                rebuild_key(tx, org, cp, contract, side, *span)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    fn step(uah: &str, cur: &str) -> Step {
        Step {
            recorder: Id::new(),
            moment: Moment::start_of(kernel::Date::from_ymd_opt(2026, 3, 1).unwrap()),
            line: 1,
            uah: a(uah),
            cur: usd(cur),
            keep_on_debt: false,
        }
    }

    #[test]
    fn foreign_offset_keeps_advance_rate() {
        // An advance of 100 USD was received at 40.00 (4000.00 on 681). 362 shows a debt of 100 USD
        // (4100.00 at 41.00) that the register says is already covered (balance 0), so offsetting
        // 100 USD takes the advance's 4000.00, not 4100.00.
        let after = Position {
            debt_uah: a("4100"),
            debt_cur: usd("100"),
            advance_uah: a("4000"),
        };
        assert_eq!(
            foreign_value(a("-100"), after, usd("0"), &step("4100", "100")),
            a("4000.00")
        );
        // Half of it: 50 / 100 × 4000.00 = 2000.00.
        let after = Position {
            debt_uah: a("2050"),
            debt_cur: usd("50"),
            advance_uah: a("4000"),
        };
        // Balance after = −50 USD (advance 100 − debt 50) → implied advance 50 − (−50) = 100.
        assert_eq!(
            foreign_value(a("-50"), after, usd("-50"), &step("2050", "50")),
            a("2000.00")
        );
    }

    #[test]
    fn foreign_overpayment_moves_ledger_value() {
        // 362 has a credit of 100 USD worth 4150.00: it becomes an advance at that value.
        let after = Position {
            debt_uah: a("-4150"),
            debt_cur: usd("-100"),
            advance_uah: Amount::ZERO,
        };
        assert_eq!(
            foreign_value(a("100"), after, usd("-100"), &step("-4150", "-100")),
            a("4150.00")
        );
    }

    #[test]
    fn foreign_fallback_uses_document_rate() {
        // Neither side has a balance to close, so the document's own rate applies: 30 USD at 41.50
        // = 1245.00.
        let after = Position::zero(Currency::USD);
        assert_eq!(
            foreign_value(a("30"), after, usd("0"), &step("-4150", "-100")),
            a("1245.00")
        );
    }
}
