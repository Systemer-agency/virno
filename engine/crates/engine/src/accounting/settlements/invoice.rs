//! Settlements with a buyer by invoice for payment: «якщо оплата прямо віднесена платником до
//! конкретного рахунка (зокрема через реквізит «Рахунок на оплату» або однозначне призначення
//! платежу), то для цілей ПДВ перша подія визначається щодо цього рахунка». This applies both
//! without a written contract («Основний договір») and under one. The balance of the contract
//! decides only when the payment does not say what it pays.
//!
//! A paid invoice is a separate deal (ЦК ст. 642 ч. 2: paying an invoice accepts the offer). So the
//! money paid for it is «оплата товарів/послуг, що підлягають постачанню» under that deal (ПКУ
//! пп. «а» п. 187.1): the first event of the supply on that invoice, whatever else the buyer owes
//! under the contract. The registers `settlements` and `vat_events` keep the invoice as their
//! dimension `invoice`, while the ledger keeps the contract (361 / 681 per counterparty and
//! contract). So a contract may have a debt on 361 for one deal and an advance on 681 for another;
//! the «register = ledger» mirror compares their sum.
//!
//! **The key of a document** ([`invoice_key`]) is the field «Рахунок на оплату» (`invoice`) of a
//! money document, the invoice it is entered «на підставі», or the key of the document it is
//! entered on the basis of (a sale on the basis of the invoice, a return or a payment on the basis
//! of that sale). A blank key means the document does not say what deal it settles. The base counts
//! only for a type whose base sets the deal ([`Cap::Basis`]`(`[`BasisDeal::Sets`]`)`). A document
//! whose base only fills in its details (a debt offset, a transfer of a debt, an assignment of a
//! claim, a report of a commission agent, [`BasisDeal::Fills`]) settles the balance of its
//! contract, whatever its base. Every type that moves the settlements «на підставі» declares which
//! of the two applies ([`basis_deal_check`]).
//!
//! **What a document settles** ([`KeyedBalances::allocate`]; one rule for every writer of a buyer's
//! settlements and for the calculator `settlement_split`):
//!
//! | the document | moves the balance | settles |
//! |---|---|---|
//! | with invoice X | down (a payment, a return) | the debt of X; the rest is the advance of X |
//! | with invoice X | up (a sale, a refund) | the advance of X, then the advance paid without an invoice; the rest is the debt of X |
//! | without an invoice | down | the debt without an invoice, then the invoice debts (oldest first); the rest is an advance without an invoice |
//! | without an invoice | up | the advance without an invoice, then the invoice advances (oldest first); the rest is a debt without an invoice |
//!
//! A payment for invoice X never settles the debt of another deal («акт № 1 від 10.03 залишається
//! непогашеним»). Money that does not say what it pays (blank) belongs to the balance of the
//! contract: it settles every debt and is offset by every supply. That payment was the first event
//! of the supply it covers, so no second tax invoice arises (п. 187.1 ПКУ).

use std::collections::BTreeMap;

use crate::kinds::{Contract, Counterparty};
use crate::typed::{AnyDocRef, Ref};

use kernel::{Amount, CurAmount, Currency, Id, MomentBound};

use super::register::SettlementRecord;
use super::service::{Balance, LedgerParts};
use super::{REGISTER, Side};
use crate::PostingReads;
use crate::accounting::caps::{BasisDeal, Cap};
use crate::error::Result;
use crate::fields::Fields;
use crate::platform::document::{Document, MovementSet};
use crate::registers::{RegMovement, ResValue};

/// The name of the dimension «Рахунок на оплату» of `settlements` (and of `vat_events`).
pub fn dim() -> &'static str {
    SettlementRecord::F.invoice.name()
}

/// How many documents «на підставі» back [`invoice_key`] looks for the invoice.
const BASIS_DEPTH: usize = 3;

/// The header field «Рахунок на оплату» of the money documents.
const INVOICE_FIELD: &str = "invoice";

/// What deal of a buyer a document settles ([`invoice_key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DealKey {
    /// The document does not say what it settles (no invoice, no basis), so it takes the balance of
    /// the contract: the debts and advances of every deal, the one without an invoice first.
    Contract,
    /// The deal without an invoice: the document is entered on the basis of a document that names
    /// no invoice (a return of a sale without an invoice, a payment on the basis of it).
    Unassigned,
    /// The deal of the invoice for payment.
    Invoice(Id),
}

impl DealKey {
    /// The register key on which the rest of the document's movement stays.
    pub fn own(self) -> Option<Id> {
        match self {
            DealKey::Invoice(x) => Some(x),
            DealKey::Unassigned | DealKey::Contract => None,
        }
    }

    /// Returns, in order, the keys from `keys` (every key of the contract, the one without an
    /// invoice first) that a movement of the document reaches. `up` means a supply or a refund (the
    /// advances it takes); otherwise it is a payment or a return (the debts it settles).
    pub fn reach(self, up: bool, keys: impl IntoIterator<Item = Option<Id>>) -> Vec<Option<Id>> {
        match self {
            DealKey::Invoice(x) if up => vec![Some(x), None],
            DealKey::Invoice(x) => vec![Some(x)],
            DealKey::Unassigned => vec![None],
            DealKey::Contract => keys.into_iter().collect(),
        }
    }
}

/// The invoice for payment that the settlements of the buyer `counterparty` of `doc` are kept by:
/// its field «Рахунок на оплату», the invoice it is entered on the basis of, or the invoice of the
/// document it is entered on the basis of (a short chain: a sale on the basis of the invoice, a
/// return on the basis of that sale). It must be an invoice of that buyer. If the document does not
/// tell what deal of the buyer it settles, the key is [`DealKey::Contract`]; if it is entered on
/// the basis of a document without an invoice, the key is the deal without one
/// ([`DealKey::Unassigned`]).
pub fn invoice_key(
    reads: &dyn crate::posting::BoundedReads,
    doc: &Document,
    counterparty: Ref<Counterparty>,
) -> Result<DealKey> {
    // Look for the invoice that the document names, or that a document in its short chain of bases
    // names (a return on the basis of a sale on the basis of the invoice; a refund on the basis of
    // a demand on the basis of a payment for it). A base that only fills in details says nothing
    // about the deal (a debt offset on the basis of a sale settles the balance of the contract), so
    // its chain is not followed.
    let deal_basis = |d: &Document| d.based_on.filter(|_| basis_sets_deal(reads.app(), d));
    let mut named = own_invoice(reads, doc, deal_basis(doc))?;
    let mut basis = deal_basis(doc);
    for _ in 0..BASIS_DEPTH {
        if named.is_some() {
            break;
        }
        let Some(id) = basis else {
            break;
        };
        let Some(b) = reads.document_opt(&id)? else {
            break;
        };
        named = own_invoice(reads, &b, deal_basis(&b))?;
        basis = deal_basis(&b);
    }
    Ok(match named {
        // An invoice of another buyer is not a deal of this one.
        Some(id) if invoice_of(reads, &id, counterparty)? => DealKey::Invoice(id),
        // Entered on the basis of a document of a deal without an invoice: that deal.
        Some(_) | None if deal_basis(doc).is_some() => DealKey::Unassigned,
        Some(_) | None => DealKey::Contract,
    })
}

/// Returns whether the base «на підставі» of `doc` sets the deal the document settles
/// ([`BasisDeal::Sets`]). A type that declares neither moves no settlements (the check
/// [`basis_deal_check`]), so its base says nothing about a deal.
fn basis_sets_deal(app: &crate::App, doc: &Document) -> bool {
    app.document_has(&doc.doc_type, Cap::Basis(BasisDeal::Sets))
}

/// The registers whose movements a document keys by the deal it settles ([`invoice_key`]).
const KEYED_REGISTERS: [&str; 2] = [REGISTER, crate::accounting::vat::event::VAT_EVENTS];

/// A `build` check (the point `BuildChecks`): every document type that moves [`KEYED_REGISTERS`]
/// and has a source «на підставі» declares what its base says about the deal, with exactly one of
/// [`Cap::Basis`]`(`[`BasisDeal::Sets`]`)` and [`Cap::Basis`]`(`[`BasisDeal::Fills`]`)`. So a new
/// type cannot by default either settle by the deal of its base or ignore it.
pub fn basis_deal_check(view: &crate::app::BuildView<'_>, errors: &mut Vec<String>) {
    let sets = Cap::Basis(BasisDeal::Sets);
    let fills = Cap::Basis(BasisDeal::Fills);
    for meta in view.document_metas() {
        let keyed = meta.related.iter().any(|r| {
            r.kind == crate::meta::RelatedKind::Register
                && r.code
                    .as_deref()
                    .is_some_and(|c| KEYED_REGISTERS.contains(&c))
        });
        if !keyed || (meta.based_on.is_empty() && meta.based_on_optional.is_empty()) {
            continue;
        }
        match (meta.has_capability(sets), meta.has_capability(fills)) {
            (true, false) | (false, true) => {}
            (true, true) => errors.push(format!(
                "документ `{}`: підстава або задає угоду розрахунків ({}), або лише заповнює \
                 реквізити ({}) — не обидва",
                meta.code,
                sets.code(),
                fills.code()
            )),
            (false, false) => errors.push(format!(
                "документ `{}` веде розрахунки й вводиться «на підставі»: оголосіть, чи підстава \
                 задає угоду, яку він гасить ({}), чи лише заповнює реквізити, а він гасить \
                 сальдо договору ({})",
                meta.code,
                sets.code(),
                fills.code()
            )),
        }
    }
}

/// Returns the invoice that `doc` itself names, in its field «Рахунок на оплату» or its `basis`
/// (the base that sets the deal, [`basis_sets_deal`]).
fn own_invoice(
    reads: &dyn crate::posting::BoundedReads,
    doc: &Document,
    basis: Option<Id>,
) -> Result<Option<Id>> {
    // A malformed value is an error; the field is also validated by its own type.
    let field = doc.header.get_id(INVOICE_FIELD)?;
    for id in field.into_iter().chain(basis) {
        if is_invoice(reads, &id)? {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

/// Whether `id` is a document with the capability of an invoice for payment.
fn is_invoice(reads: &dyn crate::posting::BoundedReads, id: &Id) -> Result<bool> {
    Ok(reads
        .document_type_of(id)?
        .is_some_and(|t| reads.app().document_has(&t, Cap::InvoiceForPayment)))
}

/// The balance of one key, signed as in the register: positive for a debt, negative for an advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Part {
    /// Hryvnias.
    pub uah: Amount,
    /// In the currency of the contract (the hryvnias of a hryvnia contract).
    pub cur: CurAmount,
    /// The VAT inside it.
    pub vat: Amount,
}

impl Part {
    /// No balance in `currency`.
    fn zero(currency: Currency) -> Part {
        Part {
            uah: Amount::ZERO,
            cur: CurAmount::zero(currency),
            vat: Amount::ZERO,
        }
    }

    /// Adds a part in the same currency; a part in another currency is an error.
    fn add(&mut self, o: Part) -> Result<()> {
        self.uah += o.uah;
        self.cur = self.cur.checked_add(o.cur)?;
        self.vat += o.vat;
        Ok(())
    }

    fn neg(self) -> Part {
        Part {
            uah: -self.uah,
            cur: -self.cur,
            vat: -self.vat,
        }
    }

    fn is_zero(&self) -> bool {
        self.uah.is_zero() && self.cur.is_zero() && self.vat.is_zero()
    }

    /// The part `of` (in the currency) of this balance with its hryvnias and VAT in proportion; all
    /// of them when `of` is the whole.
    fn share(&self, of: CurAmount) -> Part {
        if of == self.cur {
            return *self;
        }
        let share =
            |v: Amount| crate::accounting::vat::liability::share(v, of.amount(), self.cur.amount());
        Part {
            uah: share(self.uah),
            cur: of,
            vat: share(self.vat),
        }
    }
}

/// A buyer's settlement balances under a contract by invoice just before a moment: first the key
/// `None` (without an invoice), then the invoices, oldest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyedBalances {
    /// The contract currency: every part is in it.
    currency: Currency,
    keys: Vec<(Option<Id>, Part)>,
}

impl KeyedBalances {
    /// Reads the balances of `(counterparty, contract, side)` at `at`, by invoice.
    pub fn read(
        reads: &dyn crate::posting::BoundedReads,
        org: &Id,
        (counterparty, contract, side): (Ref<Counterparty>, Ref<Contract>, Side),
        at: MomentBound,
        own: Option<AnyDocRef>,
    ) -> Result<KeyedBalances> {
        let f = SettlementRecord::F;
        // The document being posted reads the balance without its own movements, as
        // `PostingCtx::balance` does (a document moved to a later date had them before its new
        // moment). This is a bounded read, by invoice, of the contract key's balance.
        let rows = match own {
            Some(doc) => reads.key_balance_excluding(
                REGISTER,
                org,
                at,
                &super::queries::key(counterparty, contract, side),
                &[dim()],
                &crate::registers::Exclude::recorder(doc.id()),
            )?,
            None => reads.key_balance(
                REGISTER,
                org,
                at,
                &super::queries::key(counterparty, contract, side),
                &[dim()],
            )?,
        };
        let currency = crate::accounting::fx::contract_currency_strict(reads, contract)?;
        let mut none = Part::zero(currency);
        let mut keyed: Vec<(Id, Part)> = Vec::new();
        for r in rows {
            let part = Part {
                uah: r.amount(f.amount.name())?,
                cur: CurAmount::new(r.amount(f.cur_amount.name())?, currency),
                vat: r.amount(f.vat_amount.name())?,
            };
            match r.dim_id(dim())? {
                // A settled deal keeps no balance to settle.
                Some(_) if part.is_zero() => {}
                Some(id) => keyed.push((id, part)),
                None => none.add(part)?,
            }
        }
        // Sort the invoices oldest first by their date (an invoice entered later with an earlier
        // date is the older one), and by creation time within one date (the ids grow with it). The
        // order matters only between two open invoices, so a single one reads no document.
        if keyed.len() > 1 {
            let mut dated = Vec::with_capacity(keyed.len());
            for (id, part) in keyed {
                let date = reads.document_opt(&id)?.map(|d| d.date);
                dated.push(((date.is_none(), date, id), part));
            }
            dated.sort_by_key(|(k, _)| *k);
            keyed = dated.into_iter().map(|((_, _, id), p)| (id, p)).collect();
        }
        Ok(KeyedBalances {
            currency,
            keys: std::iter::once((None, none))
                .chain(keyed.into_iter().map(|(id, p)| (Some(id), p)))
                .collect(),
        })
    }

    /// Whether no balance is kept by an invoice: then every document settles the balance of the
    /// contract.
    pub fn is_plain(&self) -> bool {
        self.keys.iter().all(|(k, p)| k.is_none() || p.is_zero())
    }

    /// The balance of one key.
    pub fn part(&self, key: Option<Id>) -> Part {
        // A key without a movement has no balance.
        match self.keys.iter().find(|(k, _)| *k == key) {
            Some((_, p)) => *p,
            None => Part::zero(self.currency),
        }
    }

    /// Returns the balance that a document with the invoice `key` settles, with its parts on the
    /// debt and advance accounts split as the register splits them. It covers the balance of the
    /// invoice and, on the advance account, the advance paid without an invoice
    /// ([`KeyedBalances::allocate`]: a supply takes that advance, while a payment settles only the
    /// debt of the invoice). The register balance and its VAT are the invoice's; the VAT of an
    /// advance taken comes from [`KeyedBalances::reached_advance`]. `None` for a document without
    /// an invoice, which settles the balance of the contract (the caller keeps its ledger).
    pub fn view(&self, key: DealKey) -> Option<Balance> {
        if key == DealKey::Contract {
            return None;
        }
        let own = self.part(key.own());
        let none = self.part(None);
        let sum = own;
        // One currency, that of the contract.
        let (own_cur, none_cur) = (own.cur.amount(), none.cur.amount());
        let mut debt = (own.uah.max_of(Amount::ZERO), own_cur.max_of(Amount::ZERO));
        let mut advance = (
            (-own.uah).max_of(Amount::ZERO),
            (-own_cur).max_of(Amount::ZERO),
        );
        // A supply of the invoice takes the money paid without an invoice, whatever the invoice
        // owes ([`KeyedBalances::allocate`]: first the invoice, then the money without one). This
        // affects the advance account only: the register balance and its VAT stay the invoice's,
        // that is, the debt that a payment of the invoice settles.
        if key.own().is_some() && none_cur.is_negative() {
            advance.0 += -none.uah;
            advance.1 += -none_cur;
        }
        if debt.1.is_zero() {
            debt.0 = Amount::ZERO;
        }
        Some(
            Balance {
                ledger: Some(LedgerParts {
                    debt_uah: debt.0,
                    debt_cur: CurAmount::new(debt.1, self.currency),
                    advance_uah: advance.0,
                    advance_cur: CurAmount::new(advance.1, self.currency),
                }),
                ..Balance::of_register(sum.uah, sum.cur)
            }
            .with_vat(sum.vat),
        )
    }

    /// Returns the balance of the contract: the sum of the keys, with the debts and advances of the
    /// keys on their accounts as the register splits each key (a debt of one deal and an advance of
    /// another stay apart, on 361 and 681).
    pub fn contract_view(&self) -> Balance {
        // Every part is in the currency of the contract, so the numbers add up.
        let (mut uah, mut cur, mut vat) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let (mut debt, mut advance) = ((Amount::ZERO, Amount::ZERO), (Amount::ZERO, Amount::ZERO));
        for (_, p) in &self.keys {
            let c = p.cur.amount();
            (uah, cur, vat) = (uah + p.uah, cur + c, vat + p.vat);
            if c.is_positive() || (c.is_zero() && p.uah.is_positive()) {
                debt = (debt.0 + p.uah, debt.1 + c);
            } else {
                advance = (advance.0 - p.uah, advance.1 - c);
            }
        }
        let in_currency = |n: Amount| CurAmount::new(n, self.currency);
        Balance {
            ledger: Some(LedgerParts {
                debt_uah: debt.0,
                debt_cur: in_currency(debt.1),
                advance_uah: advance.0,
                advance_cur: in_currency(advance.1),
            }),
            ..Balance::of_register(uah, in_currency(cur))
        }
        .with_vat(vat)
    }

    /// Returns the advance that a supply of the invoice `key` takes and its VAT (positive): the
    /// advance of the invoice plus the money paid without an invoice ([`KeyedBalances::view`]).
    pub fn reached_advance(&self, key: DealKey) -> (Amount, Amount) {
        let mut out = (Amount::ZERO, Amount::ZERO);
        let keys = key.reach(true, self.keys.iter().map(|(k, _)| *k));
        for k in keys {
            let p = self.part(k);
            if p.cur.is_negative() || (p.cur.is_zero() && p.uah.is_negative()) {
                out.0 += -p.uah;
                out.1 += -p.vat;
            }
        }
        out
    }

    /// Splits a movement `m` of a document with the invoice `key` into parts by key (signed as in
    /// the register; see the module documentation): what it settles of each key, with the rest on
    /// its own key. The balances change by these parts.
    pub fn allocate(&mut self, key: DealKey, m: Part) -> Result<Vec<(Option<Id>, Part)>> {
        let currency = self.currency;
        // The movement must be in the currency of the contract.
        if m.cur.currency() != currency {
            return Err(crate::error::Error::internal(format!(
                "рух розрахунків у {} за договором у {currency}",
                m.cur.currency()
            )));
        }
        let up = m.cur.is_positive() || (m.cur.is_zero() && m.uah.is_positive());
        // These are the keys whose opposite balance the movement settles, in order.
        let order = key.reach(up, self.keys.iter().map(|(k, _)| *k));
        let mut rest = m;
        let mut out: Vec<(Option<Id>, Part)> = Vec::new();
        for k in order {
            if rest.cur.is_zero() {
                break;
            }
            let bal = self.part(k);
            // One currency, that of the contract.
            let (bal_cur, rest_cur) = (bal.cur.amount(), rest.cur.amount());
            // The opposite balance: an advance (negative) for a movement up, a debt for one down.
            let open = if up {
                (-bal_cur).max_of(Amount::ZERO)
            } else {
                bal_cur.max_of(Amount::ZERO)
            };
            let take = open.min_of(rest_cur.abs());
            if take.is_zero() {
                continue;
            }
            let signed = if up { take } else { -take };
            let part = if signed == rest_cur {
                rest
            } else {
                // The hryvnias and the VAT of the settled amount come from the balance being
                // settled.
                let settled = bal.share(CurAmount::new(if up { -take } else { take }, currency));
                let p = settled.neg();
                Part {
                    uah: p.uah,
                    cur: CurAmount::new(signed, currency),
                    vat: p.vat,
                }
            };
            push(&mut out, k, part)?;
            rest = Part {
                uah: rest.uah - part.uah,
                cur: rest.cur.checked_sub(part.cur)?,
                vat: rest.vat - part.vat,
            };
        }
        if !rest.is_zero() {
            push(&mut out, key.own(), rest)?;
        }
        for (k, p) in &out {
            self.add(*k, *p)?;
        }
        Ok(out)
    }

    /// Moves the balances by the stored movements `ms` of a document on the key `(counterparty,
    /// contract, side)` (the calculator `settlement_split` follows the documents of a key so).
    pub fn absorb(
        &mut self,
        ms: &[crate::registers::StoredMovement],
        (counterparty, contract, side): (Ref<Counterparty>, Ref<Contract>, Side),
    ) -> Result<()> {
        let (counterparty, contract) = (&counterparty.id(), &contract.id());
        let f = SettlementRecord::F;
        for m in ms {
            if m.register != REGISTER
                || m.row.dim(f.side.name()) != Some(side.code())
                || m.row.ref_id(f.counterparty)? != Some(*counterparty)
                || m.row.ref_id(f.contract)? != Some(*contract)
            {
                continue;
            }
            let signed = |v: Amount| if m.sign < 0 { -v } else { v };
            self.add(
                m.row.dim_id(dim())?,
                Part {
                    uah: signed(m.row.amount(f.amount.name())?),
                    cur: CurAmount::new(signed(m.row.amount(f.cur_amount.name())?), self.currency),
                    vat: signed(m.row.amount(f.vat_amount.name())?),
                },
            )?;
        }
        Ok(())
    }

    fn add(&mut self, key: Option<Id>, p: Part) -> Result<()> {
        match self.keys.iter_mut().find(|(k, _)| *k == key) {
            Some((_, part)) => part.add(p)?,
            None => self.keys.push((key, p)),
        }
        Ok(())
    }

    /// The contract currency.
    pub fn currency(&self) -> Currency {
        self.currency
    }
}

/// Adds `p` to the part of `key` in `out`.
fn push(out: &mut Vec<(Option<Id>, Part)>, key: Option<Id>, p: Part) -> Result<()> {
    match out.iter_mut().find(|(k, _)| *k == key) {
        Some((_, part)) => part.add(p)?,
        None => out.push((key, p)),
    }
    Ok(())
}

/// The posting stage that puts the invoice on a document's settlements with buyers and on their
/// first-event records (`vat_events` of `OUT`, [`KeyedBalances::allocate`]): it splits the
/// movements by the keys they settle. For a document without an invoice under a contract that keeps
/// no balance by an invoice it changes nothing (most documents).
pub fn key_movements(
    reads: &dyn PostingReads,
    doc: &Document,
    set: &mut MovementSet,
) -> Result<()> {
    let f = SettlementRecord::F;
    let customer = Side::Customer.code();
    let deals: Vec<(Id, Id)> = {
        let mut v: Vec<(Id, Id)> = Vec::new();
        for m in &set.regs {
            if m.register == REGISTER
                && dim_of(m, f.side.name()) == Some(customer)
                && let (Some(cp), Some(c)) = (
                    id_of(m, f.counterparty.name())?,
                    id_of(m, f.contract.name())?,
                )
                && !v.contains(&(cp, c))
            {
                v.push((cp, c));
            }
        }
        v
    };
    // Some deals get a first event from the document while their settlements do not move (a refund
    // of an overpayment kept on 685, a crediting by a payment agent); their events follow the
    // covers of the keys too.
    let e = crate::accounting::registers::vat_events::VatEventRecord::F;
    let mut bare: Vec<(Id, Id)> = Vec::new();
    for m in &set.regs {
        if m.register == crate::accounting::vat::VAT_EVENTS
            && dim_of(m, e.direction.name()) == Some(crate::accounting::vat::OUT)
            && let (Some(cp), Some(c)) = (
                id_of(m, e.counterparty.name())?,
                id_of(m, e.contract.name())?,
            )
            && !deals.contains(&(cp, c))
            && !bare.contains(&(cp, c))
        {
            bare.push((cp, c));
        }
    }
    for (cp, contract) in bare {
        let key = invoice_key(reads, doc, Ref::new(cp))?;
        key_cover_events(reads, doc, set, (&cp, &contract), key)?;
    }
    for (cp, contract) in deals {
        let key = invoice_key(reads, doc, Ref::new(cp))?;
        let mut balances = KeyedBalances::read(
            reads,
            &doc.org,
            (Ref::new(cp), Ref::new(contract), Side::Customer),
            MomentBound::Before(doc.moment()),
            Some(AnyDocRef(doc.id)),
        )?;
        if key == DealKey::Contract && balances.is_plain() {
            continue;
        }
        let mut regs: Vec<RegMovement> = Vec::with_capacity(set.regs.len());
        for m in std::mem::take(&mut set.regs) {
            let ours = m.register == REGISTER
                && dim_of(&m, f.side.name()) == Some(customer)
                && id_of(&m, f.counterparty.name())? == Some(cp)
                && id_of(&m, f.contract.name())? == Some(contract);
            if !ours {
                regs.push(m);
                continue;
            }
            let negative = m.sign < 0;
            let signed = |v: Amount| if negative { -v } else { v };
            let value = |name: &str| signed(amount_of(&m, name));
            let moved = Part {
                uah: value(f.amount.name()),
                cur: CurAmount::new(value(f.cur_amount.name()), balances.currency()),
                vat: value(f.vat_amount.name()),
            };
            let parts = balances.allocate(key, moved)?;
            // The VAT of the first event the movement tells (`FIRST_EVENT_VAT`), split as its
            // parts.
            let told = first_event_told(&m)?;
            let told_parts = match (told, parts.len()) {
                (Some(v), n) if n > 1 => {
                    let w: Vec<Amount> = parts
                        .iter()
                        .map(|(_, p)| p.cur.amount().abs().max_of(p.uah.abs()))
                        .collect();
                    Some(split_by(v, &w))
                }
                (Some(_) | None, _) => None,
            };
            for (i, (k, p)) in parts.into_iter().enumerate() {
                let mut part = m.clone();
                if let Some(shares) = &told_parts
                    && let Some(serde_json::Value::Object(map)) = &mut part.attrs
                {
                    map.insert(
                        super::service::FIRST_EVENT_VAT.into(),
                        crate::platform::ledger::attrs::to_value(&super::service::FirstEventVat(
                            shares[i],
                        )),
                    );
                }
                // Each part has the sign of the movement; a part never flips it.
                part.values = m
                    .values
                    .iter()
                    .map(|(name, v)| {
                        let v = match v {
                            ResValue::Amount(_) if name == f.amount.name() => {
                                ResValue::Amount(signed(p.uah))
                            }
                            ResValue::Amount(_) if name == f.cur_amount.name() => {
                                ResValue::Amount(signed(p.cur.amount()))
                            }
                            ResValue::Amount(_) if name == f.vat_amount.name() => {
                                ResValue::Amount(signed(p.vat))
                            }
                            v @ (ResValue::Amount(_) | ResValue::Qty(_) | ResValue::Int(_)) => *v,
                        };
                        (name.clone(), v)
                    })
                    .collect();
                set_dim(&mut part, k);
                regs.push(part);
            }
        }
        set.regs = regs;
        key_cover_events(reads, doc, set, (&cp, &contract), key)?;
    }
    Ok(())
}

/// Splits a document's first-event records for the buyer `deal` (`vat_events` of `OUT`) by the
/// first-event keys they move, under the cover rule that the postings read
/// (`crate::accounting::vat::cover::KeyedCover`): a shipment of invoice X takes the payments of X,
/// then the money paid without an invoice; a payment of X pays the shipments of X; a return gives
/// back the shipments it reaches (a return of X gives back those of X); a document without an
/// invoice moves the keys of the contract, the one without an invoice first. If the contract keeps
/// no first event by an invoice and the document has no invoice, there is nothing to put.
fn key_cover_events(
    reads: &dyn PostingReads,
    doc: &Document,
    set: &mut MovementSet,
    (cp, contract): (&Id, &Id),
    key: DealKey,
) -> Result<()> {
    use crate::accounting::registers::vat_events::{VatEventKind, VatEventRecord};
    let e = VatEventRecord::F;
    let ours = |m: &RegMovement| -> Result<bool> {
        Ok(m.register == crate::accounting::vat::VAT_EVENTS
            && dim_of(m, e.direction.name()) == Some(crate::accounting::vat::OUT)
            && id_of(m, e.counterparty.name())? == Some(*cp)
            && id_of(m, e.contract.name())? == Some(*contract))
    };
    let mut any = false;
    for m in &set.regs {
        any |= ours(m)?;
    }
    if !any {
        return Ok(());
    }
    let mut cover = crate::accounting::vat::cover::replay(
        reads,
        &doc.org,
        crate::accounting::vat::OUT,
        Ref::new(*cp),
        Ref::new(*contract),
        MomentBound::Before(doc.moment()),
    )?;
    if !matches!(key, DealKey::Invoice(_)) && cover.keys.iter().all(|(k, _)| k.is_none()) {
        return Ok(());
    }
    let card = reads.catalog_item_opt(cp)?;
    let refund_first =
        crate::accounting::vat::cover::refund_first(card.as_ref().map(|c| &c.data), doc.date)?;
    let mut regs: Vec<RegMovement> = Vec::with_capacity(set.regs.len());
    for m in std::mem::take(&mut set.regs) {
        if !ours(&m)? {
            regs.push(m);
            continue;
        }
        let gross = amount_of(&m, e.amount_with_vat.name());
        let signed = if m.sign < 0 { -gross } else { gross };
        let parts: Vec<(Option<Id>, Amount)> = match dim_of(&m, e.event.name())
            .and_then(VatEventKind::parse)
        {
            Some(VatEventKind::Shipment | VatEventKind::PriceIncrease) => cover.ship(key, signed),
            Some(VatEventKind::Payment | VatEventKind::AgentCredit) => cover.pay(key, signed),
            Some(VatEventKind::Return) => {
                let credited = crate::accounting::vat::cover::credits_as_advance(m.attrs.as_ref())?;
                let parts = cover.give_back_parts(key, gross, refund_first);
                if credited {
                    for (k, _, freed) in &parts {
                        cover.credit_key(*k, *freed);
                    }
                }
                parts.into_iter().map(|(k, g, _)| (k, g)).collect()
            }
            Some(VatEventKind::AgentHeld) => {
                cover.hold(key.own(), signed);
                vec![(key.own(), signed)]
            }
            // Special events are not a shipment, payment or return of a key, so they go to the key
            // of the document.
            Some(_) | None => vec![(key.own(), signed)],
        };
        let weights: BTreeMap<Option<Id>, Amount> =
            parts.iter().fold(BTreeMap::new(), |mut acc, (k, a)| {
                *acc.entry(*k).or_default() += a.abs();
                acc
            });
        let mut one = MovementSet::new();
        one.regs.push(m);
        key_events(&mut one, (cp, contract), &weights)?;
        regs.extend(one.regs);
    }
    set.regs = regs;
    Ok(())
}

/// Returns whether the invoice `id` belongs to the buyer `counterparty` (its deal party).
fn invoice_of(
    reads: &dyn crate::posting::BoundedReads,
    id: &Id,
    counterparty: Ref<Counterparty>,
) -> Result<bool> {
    Ok(match reads.document_opt(id)? {
        Some(d) => {
            crate::platform::document::party::deal_party_id(reads.app(), &d)?
                == Some(counterparty.id())
        }
        None => false,
    })
}

/// Splits `total` in proportion to `weights` (positive); the rounding remainder goes to the last
/// part.
fn split_by(total: Amount, weights: &[Amount]) -> Vec<Amount> {
    let whole: Amount = weights.iter().copied().sum();
    let mut out: Vec<Amount> = weights
        .iter()
        .map(|w| crate::accounting::vat::liability::share(total, *w, whole))
        .collect();
    let rest = total - out.iter().copied().sum::<Amount>();
    if let Some(last) = out.last_mut() {
        *last += rest;
    }
    out
}

/// The VAT of the first event a movement being built tells ([`super::service::FIRST_EVENT_VAT`]).
fn first_event_told(m: &RegMovement) -> Result<Option<Amount>> {
    Ok(
        crate::platform::ledger::attrs::attr_in::<super::service::FirstEventVat>(m.attrs.as_ref())?
            .map(|v| v.0),
    )
}

/// An amount resource of a movement (zero when it has none).
fn amount_of(m: &RegMovement, name: &str) -> Amount {
    // A resource the writer did not put is zero, as the register keeps zero for it.
    let found = m.values.iter().find_map(|(n, v)| match v {
        ResValue::Amount(a) if n == name => Some(*a),
        ResValue::Amount(_) | ResValue::Qty(_) | ResValue::Int(_) => None,
    });
    match found {
        Some(a) => a,
        None => Amount::ZERO,
    }
}

/// A dimension of a movement being built.
fn dim_of<'m>(m: &'m RegMovement, name: &str) -> Option<&'m str> {
    m.dims
        .iter()
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.as_str())
        .filter(|v| !v.is_empty())
}

/// A dimension of a movement being built that holds an id; a malformed one is the writer's defect.
fn id_of(m: &RegMovement, name: &str) -> Result<Option<Id>> {
    dim_of(m, name)
        .map(|v| {
            Id::parse(v).map_err(|e| {
                crate::error::Error::internal(format!("вимір «{name}» руху {}: {e}", m.register))
            })
        })
        .transpose()
}

/// Puts the invoice `key` in the dimension of a movement (blank if there is none).
fn set_dim(m: &mut RegMovement, key: Option<Id>) {
    m.dims.retain(|(n, _)| n != dim());
    if let Some(id) = key {
        m.dims.push((dim().to_string(), id.to_string()));
    }
}

/// A document's first-event records for the buyer `deal` (`vat_events` of `OUT`), split in
/// proportion to `weights` by the keys its settlements moved (with a single key, that key takes the
/// event).
fn key_events(
    set: &mut MovementSet,
    (cp, contract): (&Id, &Id),
    weights: &BTreeMap<Option<Id>, Amount>,
) -> Result<()> {
    use crate::accounting::registers::vat_events::VatEventRecord;
    let e = VatEventRecord::F;
    let keys: Vec<(Option<Id>, Amount)> = weights
        .iter()
        .filter(|(_, w)| w.is_positive())
        .map(|(k, w)| (*k, *w))
        .collect();
    if keys.is_empty() {
        return Ok(());
    }
    let shares: Vec<Amount> = keys.iter().map(|(_, w)| *w).collect();
    let mut regs: Vec<RegMovement> = Vec::with_capacity(set.regs.len());
    for m in std::mem::take(&mut set.regs) {
        let ours = m.register == crate::accounting::vat::VAT_EVENTS
            && dim_of(&m, e.direction.name()) == Some(crate::accounting::vat::OUT)
            && id_of(&m, e.counterparty.name())? == Some(*cp)
            && id_of(&m, e.contract.name())? == Some(*contract);
        if !ours {
            regs.push(m);
            continue;
        }
        if keys.len() == 1 {
            let mut m = m;
            set_dim(&mut m, keys[0].0);
            regs.push(m);
            continue;
        }
        let amounts: Vec<(String, Vec<Amount>)> = m
            .values
            .iter()
            .filter_map(|(n, v)| match v {
                ResValue::Amount(a) => Some((n.clone(), *a)),
                ResValue::Qty(_) | ResValue::Int(_) => None,
            })
            .map(|(n, a)| (n, split_by(a, &shares)))
            .collect();
        for (i, (k, _)) in keys.iter().enumerate() {
            let mut part = m.clone();
            for (name, v) in part.values.iter_mut() {
                if let Some((_, parts)) = amounts.iter().find(|(n, _)| n == name) {
                    *v = ResValue::Amount(parts[i]);
                }
            }
            if part
                .values
                .iter()
                .all(|(_, v)| !matches!(v, ResValue::Amount(a) if !a.is_zero()))
            {
                continue;
            }
            set_dim(&mut part, *k);
            regs.push(part);
        }
    }
    set.regs = regs;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn part(v: &str) -> Part {
        Part {
            uah: a(v),
            cur: CurAmount::uah(a(v)),
            vat: Amount::ZERO,
        }
    }

    /// The example: act № 1 owes 1 200,00 without an invoice. The payment of 2 400,00 for invoice
    /// № 2 is its advance, and the debt of the act stays. Act № 2, entered on the basis of the
    /// invoice, offsets the advance.
    #[test]
    fn a_payment_for_an_invoice_settles_no_other_deal() {
        let x = Id::new();
        let mut b = KeyedBalances {
            currency: Currency::UAH,
            keys: vec![(None, part("1200"))],
        };
        assert_eq!(
            b.allocate(DealKey::Invoice(x), part("-2400")).unwrap(),
            vec![(Some(x), part("-2400"))]
        );
        assert_eq!(b.part(None), part("1200"));
        assert_eq!(b.part(Some(x)), part("-2400"));
        let view = b.view(DealKey::Invoice(x)).unwrap();
        assert_eq!(view.ledger.unwrap().advance_uah, a("2400"));
        assert_eq!(view.ledger.unwrap().debt_uah, Amount::ZERO);
        assert_eq!(
            b.allocate(DealKey::Invoice(x), part("2400")).unwrap(),
            vec![(Some(x), part("2400"))]
        );
        assert_eq!(b.part(Some(x)), Part::zero(Currency::UAH));
        assert_eq!(b.part(None), part("1200"));
    }

    /// Money that does not say what it pays settles the debt without an invoice, then the invoice
    /// debts; a supply without an invoice takes the invoice advances.
    #[test]
    fn money_without_an_invoice_settles_the_contract() {
        let x = Id::new();
        let mut b = KeyedBalances {
            currency: Currency::UAH,
            keys: vec![(None, part("1200")), (Some(x), part("2400"))],
        };
        assert_eq!(
            b.allocate(DealKey::Contract, part("-3000")).unwrap(),
            vec![(None, part("-1200")), (Some(x), part("-1800"))]
        );
        let mut b = KeyedBalances {
            currency: Currency::UAH,
            keys: vec![(None, Part::zero(Currency::UAH)), (Some(x), part("-2400"))],
        };
        assert_eq!(
            b.allocate(DealKey::Contract, part("3000")).unwrap(),
            vec![(Some(x), part("2400")), (None, part("600"))]
        );
    }

    /// A supply for the invoice takes the advance paid without an invoice once the advance of the
    /// invoice is used up: for the part it covers, that money was the first event.
    #[test]
    fn a_supply_for_an_invoice_takes_the_money_without_one() {
        let x = Id::new();
        let mut b = KeyedBalances {
            currency: Currency::UAH,
            keys: vec![(None, part("-1000")), (Some(x), part("-500"))],
        };
        assert_eq!(
            b.allocate(DealKey::Invoice(x), part("2400")).unwrap(),
            vec![(Some(x), part("1400")), (None, part("1000"))]
        );
        assert_eq!(b.part(Some(x)), part("900"));
    }
}
