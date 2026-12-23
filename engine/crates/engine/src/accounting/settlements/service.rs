//! Builds the settlements of a document: the register movement together with its entry
//! ([`SettlementMove`]), the accrual of a debt ([`accrue`]), the advance offset
//! ([`advance_offset`], [`offset_advance`]), the split of a payment into the debt and the advance
//! ([`split_valued`]), the netting of a receivable against a payable ([`net`]) and the part of a
//! return above the debt ([`return_excess`]).
//!
//! The register keeps one balance per counterparty, contract and side. A positive balance is a debt
//! (the customer owes us, we owe the supplier), a negative one an advance (received from the
//! customer, issued to the supplier). Its movement is `+` when the debt grows (a sale, a purchase,
//! a refund of an advance) and `−` when it is settled (a payment, a return, an offset).

use kernel::{Amount, CurAmount, Currency, FxRate, Id, Rounding, Valued};

use super::Side;
use super::accounts::SettlementAccounts;
use super::deal::Deal;
use super::register::SettlementRecord;
use crate::document::MovementSet;
use crate::error::{Error, Result};
use crate::gl::GlEntry;
use crate::kinds::{Contract, Counterparty};
use crate::registers::RegMovement;
use crate::typed::{Ref, RegisterRecord};

/// The balance of settlements under a contract just before the document: positive for a debt (the
/// customer owes us / we owe the supplier), negative for an advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Balance {
    /// UAH.
    pub amount: Amount,
    /// In the currency of the contract (the hryvnias themselves for a hryvnia contract).
    pub cur: CurAmount,
    /// The VAT inside the balance (`settlements.vatAmount`, signed like `amount`: of the debt or
    /// of the advance); zero when the reader did not take it.
    pub vat: Amount,
    /// Where the balance lies in the ledger ([`super::balance`] reads it). `None` means only the
    /// register is known, and the ledger is assumed to be split as the register says.
    pub ledger: Option<LedgerParts>,
}

/// The parts of the settlements of a contract on its debt account (361/362, 631/632) and its
/// advance account (681, 371) in the ledger just before a document, oriented by the side like
/// [`super::Position`]: the debt is positive when the counterparty owes us (customers) or we owe it
/// (suppliers), and the advance is positive for an advance received (customers) or issued
/// (suppliers); register = debt − advance.
///
/// An overpayment entered with the opening balances on the debt account (credit 361, debit 631; the
/// gross balance as BAS keeps it) is a negative debt, not an advance. The documents settle it by
/// the turnover of the debt account itself and offset through the advance account only what lies on
/// that account, so the migration does not change the economic content of the settlements
/// (Інструкція № 291: 681 — кредитовий, 371 — дебетовий).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LedgerParts {
    /// The debt account in hryvnias.
    pub debt_uah: Amount,
    /// The debt account in the contract currency (the hryvnias themselves for a hryvnia
    /// contract).
    pub debt_cur: CurAmount,
    /// The advance account in hryvnias (at the historical rate of the advances).
    pub advance_uah: Amount,
    /// The advance account in the contract currency: for a currency contract it is implied by
    /// the register (debt − register), the advance accounts keep no currency amount.
    pub advance_cur: CurAmount,
}

impl LedgerParts {
    /// Nothing on either account, in the contract currency.
    pub fn zero(currency: Currency) -> LedgerParts {
        LedgerParts {
            debt_uah: Amount::ZERO,
            debt_cur: CurAmount::zero(currency),
            advance_uah: Amount::ZERO,
            advance_cur: CurAmount::zero(currency),
        }
    }
}

impl Balance {
    /// A balance known only from the register: the hryvnias and the amount in the contract
    /// currency.
    pub fn of_register(amount: Amount, cur: CurAmount) -> Balance {
        Balance {
            amount,
            cur,
            vat: Amount::ZERO,
            ledger: None,
        }
    }

    /// A balance of a hryvnia contract known only from the register.
    pub fn uah(amount: Amount) -> Balance {
        Balance::of_register(amount, CurAmount::uah(amount))
    }

    /// No balance under a contract in `currency`.
    pub fn zero(currency: Currency) -> Balance {
        Balance::of_register(Amount::ZERO, CurAmount::zero(currency))
    }

    /// The contract currency.
    pub fn currency(&self) -> Currency {
        self.cur.currency()
    }

    /// The same balance with the VAT inside it.
    pub fn with_vat(self, vat: Amount) -> Balance {
        Balance { vat, ..self }
    }

    /// Returns the VAT inside the part `part` of the register debt that a document settles (a
    /// payment, a netting): the VAT of the debt in proportion to the part, or all of it when the
    /// whole debt is settled (the VAT inside a debt does not outlive the debt). Zero without a
    /// debt.
    pub fn debt_vat_share(&self, part: Amount) -> Amount {
        crate::accounting::vat::liability::share(self.vat, part, self.debt())
    }

    /// Returns the VAT inside the part `part` of the register advance that a document settles (a
    /// refund of the advance), as a positive number when the VAT of the advance is positive. Zero
    /// without an advance.
    pub fn advance_vat_share(&self, part: Amount) -> Amount {
        crate::accounting::vat::liability::share(-self.vat, part, self.advance())
    }

    /// The same balance as the register alone gives it, without the ledger. For the VAT first event
    /// (п. 187.1 ПКУ) the advance is the money received, wherever the ledger keeps it: the shipment
    /// closes on 643 an overpayment on credit 361 that bore VAT, just as it does an advance on 681.
    pub fn register_only(&self) -> Balance {
        Balance {
            ledger: None,
            ..*self
        }
    }

    /// The register debt (positive balance), in hryvnias.
    pub fn debt(&self) -> Amount {
        self.amount.max_of(Amount::ZERO)
    }

    /// The register advance (negative balance), in hryvnias.
    pub fn advance(&self) -> Amount {
        (-self.amount).max_of(Amount::ZERO)
    }

    /// Returns the parts on the debt and advance accounts, `(debt, advance)`, in hryvnias: as the
    /// ledger holds them, or, when the ledger is unknown, as the register splits them (debt =
    /// max(b, 0), advance = max(−b, 0)).
    pub fn ledger_split_uah(&self) -> (Amount, Amount) {
        match &self.ledger {
            Some(l) => (l.debt_uah, l.advance_uah),
            None => (self.debt(), self.advance()),
        }
    }

    /// [`Balance::ledger_split_uah`] in the contract currency.
    pub fn ledger_split_cur(&self) -> (CurAmount, CurAmount) {
        match &self.ledger {
            Some(l) => (l.debt_cur, l.advance_cur),
            None => {
                let c = self.currency();
                let b = self.cur.amount();
                (
                    CurAmount::new(b.max_of(Amount::ZERO), c),
                    CurAmount::new((-b).max_of(Amount::ZERO), c),
                )
            }
        }
    }

    /// The debt a document may settle on the debt account (361/362, 631/632), in the currency of
    /// the contract: the debit (customers) or credit (suppliers) balance of the account. An
    /// overpayment entered on it is not a debt.
    pub fn settleable_debt(&self) -> CurAmount {
        let debt = self.ledger_split_cur().0;
        CurAmount::new(debt.amount().max_of(Amount::ZERO), debt.currency())
    }

    /// A balance known only from the register: the amount in the currency of the contract with
    /// its hryvnias.
    pub fn of_valued(balance: Valued) -> Balance {
        Balance::of_register(balance.uah(), balance.cur())
    }

    /// The advance a document may offset or refund through the advance account (681 / 371): what
    /// lies on that account ([`Balance::ledger_split_cur`]), never the overpayment kept on the debt
    /// account. It is in the currency of the contract, with its hryvnias at the historical rate of
    /// the advances.
    pub fn offsettable_advance(&self) -> Valued {
        let uah = self.ledger_split_uah().1.max_of(Amount::ZERO);
        let cur = self.ledger_split_cur().1;
        valued_of(
            CurAmount::new(cur.amount().max_of(Amount::ZERO), cur.currency()),
            uah,
        )
    }
}

/// An amount in a currency whose hryvnias are known separately. For the hryvnia, the hryvnias are
/// the amount, whatever the number «in the currency» is (the convention «for the hryvnia `cur` =
/// `uah`»: the hryvnia functions that came before it took the hryvnias).
fn valued_of(cur: CurAmount, uah: Amount) -> Valued {
    if cur.currency().is_uah() {
        return Valued::in_uah(uah);
    }
    Valued::new(cur, uah).unwrap_or_else(|| Valued::zero(cur.currency()))
}

/// Returns the change that a register movement `m` makes to the debt account (contract currency)
/// when the ledger holds `debt` on the debt account and `advance` on the advance account just
/// before it (one rule for the documents and the calculator `settlement_split`):
///
/// * the debt grows (`m > 0`: a sale, a purchase, a refund of an advance): it first takes the
///   advance that lies on the advance account, `m − min(advance⁺, m)` (the offset Дт 681 Кт 361, Дт
///   631 Кт 371, or the refund Дт 681 Кт 311 of the advance);
/// * the debt is settled (`m < 0`: a payment, a return, a netting): it first closes the debt on the
///   debt account, `−min(debt⁺, |m|)`, and the rest becomes an advance.
///
/// An overpayment entered on the debt account (credit 361, debit 631 of the opening balances) is
/// neither: the turnover of the debt account itself settles it. When the ledger is split as the
/// register says (debt = max(b, 0), advance = max(−b, 0)), this is `max(b + m, 0) − max(b, 0)`.
pub fn debt_change(debt: Amount, advance: Amount, m: Amount) -> Amount {
    if m.is_positive() {
        m - advance.max_of(Amount::ZERO).min_of(m)
    } else {
        -debt.max_of(Amount::ZERO).min_of(-m)
    }
}

/// One change of the settlements of a contract: the movement of the `settlements` register and,
/// when one entry books it, that entry. They are one fact (Закон № 996-XIV ст. 9 ч. 3 абз. 2; the
/// rule `engine.settlements_match_ledger`).
#[derive(Debug, Clone, PartialEq)]
pub struct SettlementMove {
    record: SettlementRecord,
    sign: i8,
    first_event_vat: Option<Amount>,
    keep_on_debt: bool,
    into_advance: bool,
    entry: Option<GlEntry>,
}

/// The attribute of a debt-settling `settlements` movement (a payment, a netting) that holds the
/// VAT of the first event it records (п. 187.1, 198.2 ПКУ: the whole payment at the rate of the
/// document, as in its `vat_events` movement; zero for a netting). The `vatAmount` of the movement
/// is the VAT inside the debts it settles, and `engine.settlements_vat_matches_events` compares
/// this attribute.
pub const FIRST_EVENT_VAT: &str = "firstEventVat";

/// [`FIRST_EVENT_VAT`] as its typed attribute: an amount as text (`"20.00"`), as the writers put
/// it. One that is not an amount fails to read (the error 1008); it is never taken as «the VAT of
/// the movement itself».
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct FirstEventVat(pub Amount);

impl crate::platform::ledger::attrs::Attr for FirstEventVat {
    const KEY: &'static str = FIRST_EVENT_VAT;
}

/// The attribute of a `settlements` movement that settles a debt and leaves what it settles above
/// the debt on the debt account (credit 361, debit 631) instead of making it an advance. This is a
/// decrease of the price of a paid sale that is not credited as an advance: «До моменту повернення
/// або документально оформленого зарахування в рахунок іншого постачання переплата є кредиторською
/// заборгованістю продавця перед покупцем … Автоматичне перенесення суми на рахунок авансів без ПН
/// є ризиковим». The calculator `settlement_split` keeps the split of such a document as it is; the
/// debt account itself then settles the overpayment (a refund Дт 361 Кт 311, a later sale on 361),
/// like one entered with the opening balances.
pub const KEEP_ON_DEBT: &str = "keepOnDebt";

/// The attribute of a `settlements` movement of a netting against a future supply
/// ([`net_into_advance`]): what it settles above the unpaid shipments is an advance received
/// without a first event, that is, the seller's debt to the buyer. The next shipment settles it as
/// the first event of its whole amount (`crate::vat::cover::Cover::owed`).
pub const INTO_ADVANCE: &str = "intoAdvance";

/// Whether a stored `settlements` movement carries [`INTO_ADVANCE`].
pub fn nets_into_advance(m: &crate::registers::StoredMovement) -> Result<bool> {
    let v = m.attrs.as_ref().and_then(|a| a.get(INTO_ADVANCE));
    Ok(
        crate::fields::value::boolean(INTO_ADVANCE, "Залік у рахунок майбутнього постачання", v)?
            // saturate: a movement without the mark is not a netting into an advance
            .unwrap_or(false),
    )
}

/// Whether a stored `settlements` movement carries [`KEEP_ON_DEBT`].
pub fn keeps_on_debt(m: &crate::registers::StoredMovement) -> Result<bool> {
    let v = m.attrs.as_ref().and_then(|a| a.get(KEEP_ON_DEBT));
    Ok(
        crate::fields::value::boolean(KEEP_ON_DEBT, "Переплата лишається заборгованістю", v)?
            // saturate: a movement without the mark does not keep the debt
            .unwrap_or(false),
    )
}

/// The VAT of the first event a stored `settlements` movement tells ([`FIRST_EVENT_VAT`], else
/// its `vatAmount`).
pub fn first_event_vat(m: &crate::registers::StoredMovement) -> Result<Amount> {
    match m.attr::<FirstEventVat>()? {
        Some(v) => Ok(v.0),
        None => m.row.amount(SettlementRecord::F.vat_amount.name()),
    }
}

impl SettlementMove {
    /// A change of the settlements of `side` under a contract (`+`, zero amounts).
    pub fn new(side: Side, counterparty: impl Into<Id>, contract: impl Into<Id>) -> Self {
        Self::typed(
            side,
            Some(Ref::new(counterparty.into())),
            Some(Ref::new(contract.into())),
        )
    }

    /// A change of the settlements of a deal.
    pub fn of(deal: &Deal, side: Side) -> Self {
        Self::typed(
            side,
            Some(Ref::new(deal.counterparty)),
            Some(Ref::new(deal.contract)),
        )
    }

    /// A change of the settlements of `side` by its typed key.
    pub fn typed(
        side: Side,
        counterparty: Option<Ref<Counterparty>>,
        contract: Option<Ref<Contract>>,
    ) -> Self {
        SettlementMove {
            record: SettlementRecord::of(side, counterparty, contract),
            sign: 1,
            first_event_vat: None,
            keep_on_debt: false,
            into_advance: false,
            entry: None,
        }
    }

    /// `+1` means the debt grows (or the advance decreases), `−1` that it is settled.
    pub fn sign(mut self, sign: i8) -> Self {
        self.sign = if sign < 0 { -1 } else { 1 };
        self
    }

    /// The amount in the currency of the contract with its hryvnias.
    pub fn valued(mut self, valued: Valued) -> Self {
        self.record = self.record.valued(valued);
        self
    }

    /// VAT inside the amount (the base of the VAT events of a payment).
    pub fn vat(mut self, vat: Amount) -> Self {
        self.record.vat_amount = vat;
        self
    }

    /// A settlement of debts: `vat` (the VAT inside the debts settled) differs from the VAT of
    /// the first event the movement tells ([`FIRST_EVENT_VAT`]).
    pub fn settles(mut self, first_event_vat: Amount) -> Self {
        self.first_event_vat = Some(first_event_vat);
        self
    }

    /// A settlement whose part above the debt stays on the debt account ([`KEEP_ON_DEBT`]).
    pub fn keep_on_debt(mut self, keep: bool) -> Self {
        self.keep_on_debt = keep;
        self
    }

    /// A netting against a future supply ([`INTO_ADVANCE`]).
    pub fn into_advance(mut self, into: bool) -> Self {
        self.into_advance = into;
        self
    }

    /// The entry that books the change.
    pub fn entry(mut self, entry: GlEntry) -> Self {
        self.entry = Some(entry);
        self
    }

    /// The movement of the register `settlements`.
    pub fn movement(&self) -> RegMovement {
        let m = self.record.movement(self.sign);
        let mut attrs = serde_json::Map::new();
        if let Some(v) = self
            .first_event_vat
            .filter(|v| *v != self.record.vat_amount)
        {
            attrs.insert(
                FIRST_EVENT_VAT.into(),
                crate::platform::ledger::attrs::to_value(&FirstEventVat(v)),
            );
        }
        if self.keep_on_debt {
            attrs.insert(KEEP_ON_DEBT.into(), serde_json::json!(true));
        }
        if self.into_advance {
            attrs.insert(INTO_ADVANCE.into(), serde_json::json!(true));
        }
        if attrs.is_empty() {
            m
        } else {
            m.attrs(serde_json::Value::Object(attrs))
        }
    }

    /// Adds the entry (when there is one) and then the movement to a posting.
    pub fn post(&self, set: &mut MovementSet) {
        if let Some(e) = &self.entry {
            set.entry(e.clone());
        }
        set.movement(self.movement());
    }
}

/// Accrues a debt of `side` under a deal (a sale, a purchase, a disposal of an asset): the movement
/// `+` of an amount in the currency of the contract with its hryvnias and the VAT inside it. The
/// module itself adds the entries of the accrual (revenue, cost, VAT) from its rows.
pub fn accrue_valued(deal: &Deal, side: Side, amount: Valued, vat: Amount) -> SettlementMove {
    SettlementMove::of(deal, side)
        .sign(1)
        .valued(amount)
        .vat(vat)
}

/// [`advance_offset`] for a document total in the currency of the contract: the part covered by the
/// advance in that currency, with its hryvnias at the historical rate of the advance (for the
/// hryvnia, the hryvnias themselves). A total in a foreign currency with a balance of a contract in
/// another currency is an error (a hryvnia total takes the hryvnias of the advance).
pub fn advance_offset_in(balance: Balance, total: CurAmount) -> Result<Valued> {
    let currency = total.currency();
    if !total.is_positive() {
        return Ok(Valued::zero(currency));
    }
    let advance = balance.offsettable_advance();
    if currency.is_uah() {
        return Ok(Valued::in_uah(advance.uah().min_of(total.amount())));
    }
    let adv_cur = advance.cur();
    let cur = adv_cur.min_of(total)?;
    if !adv_cur.is_positive() {
        return Ok(Valued::zero(currency));
    }
    let uah = if cur == adv_cur {
        advance.uah()
    } else {
        // Take a proportional share of the advance's hryvnias (П(С)БО 21 п. 6: an advance keeps its
        // rate). The advance is positive and in the currency of `cur`, so the share exists.
        match cur.ratio(adv_cur)? {
            Some(share) => advance.uah().pro_rata(share, Rounding::Kopeck),
            None => {
                return Err(Error::internal("залік авансу: нульовий аванс у валюті"));
            }
        }
    };
    Ok(valued_of(cur, uah))
}

/// [`offset_advance`] of an offset in the currency of the contract with its hryvnias at the rate
/// of the advance ([`advance_offset_in`]).
pub fn offset_advance_valued(
    side: Side,
    accounts: &SettlementAccounts,
    deal: &Deal,
    offset: Valued,
    content: impl Into<String>,
) -> Option<GlEntry> {
    if !offset.uah().is_positive() && !offset.cur().is_positive() {
        return None;
    }
    let e = offset_entry(side, accounts, deal, offset.uah(), content);
    Some(with_cur(e, side == Side::Supplier, offset.cur()))
}

/// The entry of an advance offset in hryvnias: customers Дт 681 Кт 361 (362), suppliers Дт 631
/// (632) Кт 371, the subconto `[counterparty, contract]` on both sides.
fn offset_entry(
    side: Side,
    accounts: &SettlementAccounts,
    deal: &Deal,
    uah: Amount,
    content: impl Into<String>,
) -> GlEntry {
    let parties = deal.parties();
    let debt = accounts.debt(side, deal.foreign_accounts());
    let advance = accounts.advance(side);
    let (dr, cr) = match side {
        Side::Customer => (advance, debt),
        Side::Supplier => (debt, advance),
    };
    GlEntry::between(
        crate::typed::Account::stored(dr),
        crate::typed::Account::stored(cr),
        uah,
    )
    .dr_subs(parties)
    .cr_subs(parties)
    .content(content)
}

/// Returns the UAH value of a document total in the contract currency when an advance covers
/// `offset` of it: the advanced part `offset` at the rate of the advance, the rest at `rate`
/// (П(С)БО 21 п. 5, 6). The total, the offset and the rate are of one currency, else an error.
pub fn total_in_uah_at(total: CurAmount, offset: Valued, rate: &FxRate) -> Result<Amount> {
    if let Some(uah) = total.as_uah() {
        return Ok(uah);
    }
    Ok(offset.uah() + FxRate::convert(*rate, total.checked_sub(offset.cur())?)?)
}

/// Part of a decrease of debt (a return) that exceeds the current debt and therefore becomes
/// an advance (overpayment): `max(0, total − max(balance, 0))`.
pub fn excess_over_debt(balance_amount: Amount, total: Amount) -> Amount {
    (total - balance_amount.max_of(Amount::ZERO)).max_of(Amount::ZERO)
}

/// [`return_excess`] for a return in the currency of the contract with its hryvnias at the return
/// rate: the part above the debt, compared in that currency, with its share of the return's
/// hryvnias. A return in a foreign currency with a balance of a contract in another currency is an
/// error.
pub fn return_excess_in(balance: Balance, total: Valued) -> Result<Valued> {
    let currency = total.currency();
    let debt = balance.settleable_debt();
    if currency.is_uah() {
        return Ok(Valued::in_uah(excess_over_debt(debt.amount(), total.uah())));
    }
    let total_cur = total.cur();
    debt.checked_cmp(total_cur)?;
    let cur = CurAmount::new(
        excess_over_debt(debt.amount(), total_cur.amount()),
        currency,
    );
    if !cur.is_positive() || !total_cur.is_positive() {
        return Ok(Valued::zero(currency));
    }
    let uah = if cur.amount() >= total_cur.amount() {
        total.uah()
    } else {
        // Take a proportional share of the return's hryvnias: the total is positive and in the
        // currency of `cur`, so the share exists.
        match cur.ratio(total_cur)? {
            Some(share) => total.uah().pro_rata(share, Rounding::Kopeck),
            None => {
                return Err(Error::internal("повернення: нульова сума у валюті"));
            }
        }
    };
    Ok(valued_of(cur, uah))
}

/// [`with_currency`] for an amount that carries its currency: the debit (`debit`) or credit side of
/// a settlements account carries it when the currency is foreign; a hryvnia amount leaves the entry
/// unchanged.
pub fn with_cur(e: GlEntry, debit: bool, cur: CurAmount) -> GlEntry {
    if cur.currency().is_uah() {
        return e;
    }
    if debit { e.dr_cur(cur) } else { e.cr_cur(cur) }
}

/// Division of a payment into the part that settles an existing balance and the rest, in the
/// currency of the holder ([`split_valued`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SplitValued {
    /// Part that covers the existing debt (or advance, for refunds).
    pub covered: Valued,
    /// The remainder: a new advance (or a new debt, for refunds).
    pub rest: Valued,
}

/// Splits a payment in a currency against `open`, the outstanding amount in that currency (≤ 0
/// means there is nothing to cover; for a refund, it is the advance). The covered part is taken at
/// `rate` (the rate of the payment) and the rest gets the remaining hryvnias, so the parts add up
/// exactly. The currency tells whether it is the hryvnia. The payment, the open amount and the rate
/// are of one currency, else an error.
///
/// ```
/// use kernel::{Amount, CurAmount, Currency, FxRate, Rate, Valued};
/// use engine::settlements::split_valued;
/// let usd = |s: &str| CurAmount::parse_in(s, Currency::USD).unwrap();
/// let rate = FxRate::entered(Currency::USD, "41.25".parse::<Rate>().unwrap()).unwrap();
/// let pay = Valued::at(usd("100"), &rate).unwrap();
/// let s = split_valued(pay, usd("60"), &rate).unwrap();
/// assert_eq!(s.covered.uah(), "2475.00".parse::<Amount>().unwrap());
/// assert_eq!(s.rest.uah(), "1650.00".parse::<Amount>().unwrap());
/// ```
pub fn split_valued(pay: Valued, open: CurAmount, rate: &FxRate) -> Result<SplitValued> {
    let currency = pay.currency();
    let nothing = Valued::zero(currency);
    if !open.is_positive() || !pay.cur().is_positive() {
        open.checked_cmp(pay.cur())?;
        return Ok(SplitValued {
            covered: nothing,
            rest: pay,
        });
    }
    if open.checked_cmp(pay.cur())?.is_ge() {
        return Ok(SplitValued {
            covered: pay,
            rest: nothing,
        });
    }
    let covered = Valued::at(open, rate)?;
    Ok(SplitValued {
        covered,
        rest: pay.checked_sub(covered)?,
    })
}

/// Nets a receivable of a customer contract against a payable of a supplier contract (взаємозалік,
/// ЦКУ ст. 601): Дт 631 Кт 361 (632 / 362 for a nonresident) on `amount` with the subconto of both
/// deals and the `−` movements of both sides, in this order. For hryvnia contracts. `vat` is the
/// VAT inside the settled part of the receivable and of the payable ([`Balance::debt_vat_share`]):
/// the netting settles the debts with the VAT they hold.
pub fn net(
    accounts: &SettlementAccounts,
    customer: &Deal,
    supplier: &Deal,
    amount: Amount,
    vat: [Amount; 2],
    content: impl Into<String>,
) -> (GlEntry, [RegMovement; 2]) {
    let entry = GlEntry::between(
        crate::typed::Account::stored(accounts.supplier_account(supplier.foreign_accounts())),
        crate::typed::Account::stored(accounts.customer_account(customer.foreign_accounts())),
        amount,
    )
    .dr_subs(supplier.parties())
    .cr_subs(customer.parties())
    .content(content);
    let settle = |deal: &Deal, side: Side, vat: Amount| {
        SettlementMove::of(deal, side)
            .sign(-1)
            .valued(Valued::in_uah(amount))
            .vat(vat)
            .settles(Amount::ZERO)
            .movement()
    };
    (
        entry,
        [
            settle(customer, Side::Customer, vat[0]),
            settle(supplier, Side::Supplier, vat[1]),
        ],
    )
}

/// Nets a payable of a supplier contract against a future supply to the same party under a customer
/// contract (залік у рахунок майбутньої поставки, ЦКУ ст. 601). The part up to the customer's debt
/// `debt` settles it as [`net`] does (Дт 631 Кт 361), and the rest becomes an advance received (Дт
/// 631 Кт 681). The `−amount` movement of the customer makes its balance an advance. The VAT inside
/// it is only that of the settled debt (`vat[0]`). The advance of a netting holds no VAT, because a
/// netting is not a first event (п. 187.1 ПКУ: only the money received or the shipment is;
/// [`SettlementMove::settles`] with zero), and the shipment that later takes the advance books its
/// whole VAT on 641. For hryvnia contracts.
pub fn net_into_advance(
    accounts: &SettlementAccounts,
    customer: &Deal,
    supplier: &Deal,
    amount: Amount,
    debt: Amount,
    vat: [Amount; 2],
    content: impl Into<String>,
) -> (Vec<GlEntry>, [RegMovement; 2]) {
    let content = content.into();
    let settled = debt.max_of(Amount::ZERO).min_of(amount);
    let advance = amount - settled;
    let side = |cr: &str, part: Amount| {
        GlEntry::between(
            crate::typed::Account::stored(accounts.supplier_account(supplier.foreign_accounts())),
            crate::typed::Account::stored(cr),
            part,
        )
        .dr_subs(supplier.parties())
        .cr_subs(customer.parties())
        .content(content.clone())
    };
    let entries = [
        (
            accounts.customer_account(customer.foreign_accounts()),
            settled,
        ),
        (accounts.advance(Side::Customer), advance),
    ]
    .into_iter()
    .filter(|(_, part)| part.is_positive())
    .map(|(cr, part)| side(cr, part))
    .collect();
    let settle = |deal: &Deal, side: Side, vat: Amount| {
        SettlementMove::of(deal, side)
            .sign(-1)
            .valued(Valued::in_uah(amount))
            .vat(vat)
            .settles(Amount::ZERO)
            .into_advance(side == Side::Customer)
            .movement()
    };
    (
        entries,
        [
            settle(customer, Side::Customer, vat[0]),
            settle(supplier, Side::Supplier, vat[1]),
        ],
    )
}

/// What a replacement of a party moves between two contracts of one side ([`transfer`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    /// The debt: of the buyer (361 / 362) or ours to the supplier (631 / 632).
    Debt,
    /// The advance: received from the buyer (681) or issued to the supplier (371).
    Advance,
}

/// Moves a balance of `side` from the deal `from` to the deal `to` when a party of the obligation
/// is replaced (`Cap::PartyChange`: правонаступництво, відступлення права вимоги, переведення боргу
/// — ЦКУ ст. 104, 512, 520). The obligation stays the same, so its account stays too (Інструкція
/// № 291: аналітичний облік рахунків 36, 63, 371, 681 — за кожним покупцем, постачальником і
/// договором), and only the counterparty and the contract of its analytics change:
///
/// | side, balance | entry | `from` | `to` |
/// |---|---|---|---|
/// | buyer, debt | Дт 361 `to` Кт 361 `from` | − | + |
/// | supplier, debt | Дт 631 `from` Кт 631 `to` | − | + |
/// | buyer, advance | Дт 681 `from` Кт 681 `to` | + | − |
/// | supplier, advance | Дт 371 `to` Кт 371 `from` | + | − |
///
/// (362 / 632 for a foreign party, by each deal.) The VAT inside the balance (`vat`, positive)
/// moves with it: the first event of the obligation was the original party's and stays with it
/// (`crate::vat::cover::Cover::transfer`). Nothing is settled, so no first event is recorded.
pub fn transfer(
    accounts: &SettlementAccounts,
    t: &Transfer<'_>,
    content: impl Into<String>,
) -> (GlEntry, [RegMovement; 2]) {
    let account = |deal: &Deal| -> String {
        match t.moved {
            Moved::Debt => accounts.debt(t.side, deal.foreign_accounts()).to_string(),
            Moved::Advance => accounts.advance(t.side).to_string(),
        }
    };
    // The debit side of the entry goes to the party whose balance grows on the debit.
    let debit_to = matches!(
        (t.side, t.moved),
        (Side::Customer, Moved::Debt) | (Side::Supplier, Moved::Advance)
    );
    let (dr, cr) = if debit_to {
        (t.to, t.from)
    } else {
        (t.from, t.to)
    };
    let entry = GlEntry::between(
        crate::typed::Account::stored(account(dr)),
        crate::typed::Account::stored(account(cr)),
        t.amount,
    )
    .dr_subs(dr.parties())
    .cr_subs(cr.parties())
    .content(content);
    // The register grows (`+`) where the debt grows or the advance falls.
    let (sign_from, sign_to) = match t.moved {
        Moved::Debt => (-1, 1),
        Moved::Advance => (1, -1),
    };
    let movement = |deal: &Deal, sign: i8| {
        SettlementMove::of(deal, t.side)
            .sign(sign)
            .valued(Valued::in_uah(t.amount))
            .vat(t.vat)
            .movement()
    };
    (
        entry,
        [movement(t.from, sign_from), movement(t.to, sign_to)],
    )
}

/// One balance that a replacement of a party moves ([`transfer`]), in hryvnias: both contracts are
/// hryvnia contracts (a currency debt keeps its rate and its exchange differences by contract,
/// П(С)БО 21; the module rejects a currency contract).
#[derive(Debug, Clone, Copy)]
pub struct Transfer<'a> {
    pub side: Side,
    pub moved: Moved,
    pub from: &'a Deal,
    pub to: &'a Deal,
    /// The amount with VAT, hryvnias.
    pub amount: Amount,
    /// The VAT inside the amount (positive).
    pub vat: Amount,
}

/// The most a receivable and a payable can be netted by: the smaller of the two debts.
pub fn nettable(receivable: Balance, payable: Balance) -> Amount {
    receivable.debt().min_of(payable.debt())
}

/// Returns the `settlements` movement of a payment or a refund `sign` of an amount in the currency
/// of the contract with its hryvnias: it settles debts with the VAT `vat` inside them and records
/// the first event with the VAT `first_event_vat` ([`SettlementMove::settles`]).
pub fn settling_movement_valued(
    side: Side,
    counterparty: Ref<Counterparty>,
    contract: Ref<Contract>,
    sign: i8,
    amount: Valued,
    vat: Amount,
    first_event_vat: Amount,
) -> RegMovement {
    SettlementMove::typed(side, Some(counterparty), Some(contract))
        .sign(sign)
        .valued(amount)
        .vat(vat)
        .settles(first_event_vat)
        .movement()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// The offset of a total under a hryvnia contract (a USD one if `foreign`), as (in the
    /// currency, uah).
    fn offset(b: Balance, total: Amount, foreign: bool) -> (Amount, Amount) {
        let c = if foreign {
            Currency::USD
        } else {
            Currency::UAH
        };
        let v = advance_offset_in(b, CurAmount::new(total, c)).unwrap();
        (v.cur().amount(), v.uah())
    }

    /// The excess of a return over the debt: (uah, in the currency).
    fn excess(b: Balance, uah: Amount, cur: Amount, foreign: bool) -> (Amount, Amount) {
        let total = if foreign {
            Valued::new(CurAmount::new(cur, Currency::USD), uah).unwrap()
        } else {
            Valued::in_uah(uah)
        };
        let e = return_excess_in(b, total).unwrap();
        (e.uah(), e.cur().amount())
    }

    /// A balance of a contract in one currency and a document amount in another are an error, never
    /// a silent zero of hryvnias or a difference of two currencies.
    #[test]
    fn amounts_of_two_currencies_are_not_mixed() {
        let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
        let eur = |s: &str| CurAmount::new(a(s), Currency::EUR);
        // An advance of 1 000 USD (41 000,00) is set against a total of 400 EUR.
        let advance = Balance::of_register(a("-41000"), usd("-1000"));
        assert!(advance_offset_in(advance, eur("400")).is_err());
        // A debt of 500 USD (20 500,00) is set against a return of 600 EUR.
        let debt = Balance::of_register(a("20500"), usd("500"));
        let back = Valued::new(eur("600"), a("27000")).unwrap();
        assert!(return_excess_in(debt, back).is_err());
        // A payment in EUR against the debt of a USD contract.
        let rate = FxRate::entered(Currency::EUR, "45".parse().unwrap()).unwrap();
        let pay = Valued::at(eur("100"), &rate).unwrap();
        assert!(split_valued(pay, usd("50"), &rate).is_err());
        // A hryvnia total takes the hryvnias of the advance: 400,00 of 41 000,00.
        assert_eq!(
            advance_offset_in(advance, CurAmount::uah(a("400"))).unwrap(),
            Valued::in_uah(a("400"))
        );
    }

    #[test]
    fn offset_in_uah() {
        let adv = Balance::uah(a("-1000"));
        // Advance 1000 ≥ total 600 → 600.
        assert_eq!(offset(adv, a("600"), false), (a("600"), a("600")));
        // Advance 1000 < total 1500 → 1000.
        assert_eq!(offset(adv, a("1500"), false).1, a("1000.00"));
        // debt, no advance
        let debt = Balance::uah(a("200"));
        assert_eq!(offset(debt, a("600"), false), (Amount::ZERO, Amount::ZERO));
        assert_eq!(
            offset(adv, Amount::ZERO, false),
            (Amount::ZERO, Amount::ZERO)
        );
    }

    #[test]
    fn offset_in_currency_keeps_advance_rate() {
        // Advance 1000 USD booked as 41 000 UAH (rate 41); invoice 400 USD.
        let adv = Balance::of_register(a("-41000"), CurAmount::new(a("-1000"), Currency::USD));
        let off = offset(adv, a("400"), true);
        // 41 000 × 400 / 1000 = 16 400
        assert_eq!(off, (a("400"), a("16400.00")));
        // Invoice 1200 USD at the current rate 42: 41 000 + 200 × 42 = 49 400.
        let off = offset(adv, a("1200"), true);
        assert_eq!(off, (a("1000"), a("41000")));
        let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
        let rate = FxRate::entered(Currency::USD, "42".parse().unwrap()).unwrap();
        let advanced = Valued::new(CurAmount::new(off.0, Currency::USD), off.1).unwrap();
        assert_eq!(
            total_in_uah_at(usd("1200"), advanced, &rate).unwrap(),
            a("49400.00")
        );
        assert_eq!(
            total_in_uah_at(
                CurAmount::uah(a("1200")),
                Valued::in_uah(Amount::ZERO),
                &FxRate::uah()
            )
            .unwrap(),
            a("1200")
        );
    }

    #[test]
    fn offset_entries_by_side() {
        let deal = Deal {
            counterparty: Id::new(),
            contract: Id::new(),
            currency: "UAH".into(),
            payment_days: 0,
            kind: "OTHER".into(),
            vat_mode: String::new(),
            nonresident: false,
        };
        let acc = SettlementAccounts::default();
        let off = Valued::in_uah(a("100"));
        let c = offset_advance_valued(Side::Customer, &acc, &deal, off, "x").unwrap();
        assert_eq!((c.dr.as_str(), c.cr.as_str()), ("681", "361"));
        let s = offset_advance_valued(Side::Supplier, &acc, &deal, off, "x").unwrap();
        assert_eq!((s.dr.as_str(), s.cr.as_str()), ("631", "371"));
        assert!(
            offset_advance_valued(
                Side::Supplier,
                &acc,
                &deal,
                Valued::in_uah(Amount::ZERO),
                "x"
            )
            .is_none()
        );
        // A nonresident under a hryvnia contract goes to 362 / 632.
        let foreign = Deal {
            nonresident: true,
            ..deal.clone()
        };
        let c = offset_advance_valued(Side::Customer, &acc, &foreign, off, "x").unwrap();
        assert_eq!(
            (c.dr.as_str(), c.cr.as_str(), c.cr_cur),
            ("681", "362", None)
        );
        let s = offset_advance_valued(Side::Supplier, &acc, &foreign, off, "x").unwrap();
        assert_eq!((s.dr.as_str(), s.cr.as_str()), ("632", "371"));
        let (e, _) = net(&acc, &foreign, &foreign, a("50"), [a("0"), a("0")], "net");
        assert_eq!((e.dr.as_str(), e.cr.as_str()), ("632", "362"));
        let (e, [m1, m2]) = net(&acc, &deal, &deal, a("50"), [a("5"), a("0")], "net");
        assert_eq!((e.dr.as_str(), e.cr.as_str()), ("631", "361"));
        assert_eq!((m1.sign, m2.sign), (-1, -1));
        let vat_of = |m: &RegMovement| {
            m.values
                .iter()
                .find(|(k, _)| k == SettlementRecord::F.vat_amount.name())
                .map(|(_, v)| *v)
        };
        assert_eq!(
            (vat_of(&m1), vat_of(&m2)),
            (
                Some(crate::registers::ResValue::Amount(a("5"))),
                Some(crate::registers::ResValue::Amount(a("0")))
            )
        );
        assert_eq!(
            nettable(Balance::uah(a("70")), Balance::uah(a("40"))),
            a("40")
        );
    }

    #[test]
    fn overpayment_on_the_debt_account_is_not_offset() {
        // With an overpayment of 15 000.00 on credit 361 (register −15 000) and nothing on 681, a
        // sale of 30 000.00 offsets nothing: 361 = −15 000 + 30 000 = 15 000.00.
        let b = Balance {
            ledger: Some(LedgerParts {
                debt_uah: a("-15000"),
                debt_cur: CurAmount::uah(a("-15000")),
                ..LedgerParts::zero(Currency::UAH)
            }),
            ..Balance::uah(a("-15000"))
        };
        assert_eq!(offset(b, a("30000"), false), (Amount::ZERO, Amount::ZERO));
        // 5 000.00 on credit 361 and an advance 3 000.00 on 681 (register −8 000): a sale of
        // 4 000.00 offsets min(3 000; 4 000) = 3 000.00 through 681
        let b = Balance {
            ledger: Some(LedgerParts {
                debt_uah: a("-5000"),
                debt_cur: CurAmount::uah(a("-5000")),
                advance_uah: a("3000"),
                advance_cur: CurAmount::uah(a("3000")),
            }),
            ..Balance::uah(a("-8000"))
        };
        assert_eq!(offset(b, a("4000"), false).1, a("3000"));
        // A return of 1 000.00 settles no debt (none on 361): all of it is an advance.
        assert_eq!(
            excess(b, a("1000"), a("1000"), false),
            (a("1000"), a("1000"))
        );
        assert_eq!(b.settleable_debt(), CurAmount::uah(Amount::ZERO));
    }

    #[test]
    fn debt_change_by_the_ledger() {
        // A sale 4 000 over an advance 3 000 on 681: the debt grows by 1 000.
        assert_eq!(debt_change(a("-5000"), a("3000"), a("4000")), a("1000"));
        // A sale over an overpayment on 361 only: the whole sale is on 361.
        assert_eq!(
            debt_change(a("-15000"), Amount::ZERO, a("30000")),
            a("30000")
        );
        // A payment of 500 against a debt of 1 000 on 361 (681 holds 3 000) settles the debt.
        assert_eq!(debt_change(a("1000"), a("3000"), a("-500")), a("-500"));
        // A payment with an overpayment on 361: no debt to settle, all of it is an advance.
        assert_eq!(
            debt_change(a("-5000"), Amount::ZERO, a("-3000")),
            Amount::ZERO
        );
    }

    #[test]
    fn excess_of_returns_over_debt() {
        // Debt 300, return 500 → 200 becomes an advance.
        assert_eq!(excess_over_debt(a("300"), a("500")), a("200"));
        // A return of 500 against a debt of 800 leaves no excess.
        assert_eq!(excess_over_debt(a("800"), a("500")), Amount::ZERO);
        // Existing advance 100, return 500 → the whole return.
        assert_eq!(excess_over_debt(a("-100"), a("500")), a("500"));
    }

    #[test]
    fn currency_return_excess_is_measured_in_currency() {
        let bal = |uah: &str, cur: &str| {
            let c = if uah == cur {
                Currency::UAH
            } else {
                Currency::USD
            };
            Balance::of_register(a(uah), CurAmount::new(a(cur), c))
        };
        // 500 USD booked at 20 850.00 returned at 42.30 = 21 150.00: no overpayment, the 300.00
        // is an exchange difference left on 362
        assert_eq!(
            excess(bal("20850", "500"), a("21150"), a("500"), true),
            (Amount::ZERO, Amount::ZERO)
        );
        // The same in hryvnias would make a «phantom» advance of 300.00 at 0 USD.
        assert_eq!(
            excess(bal("20850", "20850"), a("21150"), a("21150"), false),
            (a("300"), a("300"))
        );
        // Advance of 200 USD on the contract: the whole return of 100 USD at 41.70 is an advance.
        assert_eq!(
            excess(bal("-8340", "-200"), a("4170"), a("100"), true),
            (a("4170"), a("100"))
        );
        // Debt 50 USD, return 100 USD = 4 170.00: 50 USD over the debt, at the return's rate.
        assert_eq!(
            excess(bal("2090", "50"), a("4170"), a("100"), true),
            (a("2085"), a("50"))
        );
    }

    #[test]
    fn split_in_hryvnia() {
        let uah = |s: &str| Valued::in_uah(a(s));
        let pay = uah("1500.00");
        let rate = FxRate::uah();
        // Debt 1000 → 1000 covers the debt, 500 is an advance.
        let s = split_valued(pay, CurAmount::uah(a("1000.00")), &rate).unwrap();
        assert_eq!((s.covered, s.rest), (uah("1000.00"), uah("500.00")));
        // Debt larger than the payment → everything covers the debt.
        let s = split_valued(pay, CurAmount::uah(a("2000.00")), &rate).unwrap();
        assert_eq!(s.covered, pay);
        assert!(s.rest.is_zero());
        // No debt (or an advance already) → everything is an advance.
        let s = split_valued(pay, CurAmount::uah(a("-300.00")), &rate).unwrap();
        assert!(s.covered.is_zero());
        assert_eq!(s.rest, pay);
    }

    #[test]
    fn split_in_currency_keeps_hryvnia_total() {
        // 100.00 USD at 41.2500 = 4125.00 UAH; open debt 60.00 USD
        let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
        let rate = FxRate::entered(Currency::USD, "41.25".parse().unwrap()).unwrap();
        let pay = Valued::at(usd("100.00"), &rate).unwrap();
        assert_eq!(pay.uah(), a("4125.00"));
        let s = split_valued(pay, usd("60.00"), &rate).unwrap();
        // 60 × 41.25 = 2475.00; the rest 4125.00 − 2475.00 = 1650.00
        assert_eq!(
            (s.covered.cur(), s.covered.uah()),
            (usd("60.00"), a("2475.00"))
        );
        assert_eq!((s.rest.cur(), s.rest.uah()), (usd("40.00"), a("1650.00")));
    }

    #[test]
    fn movement_of_a_change() {
        let cp = Id::new();
        let m = SettlementMove::typed(Side::Supplier, Some(Ref::new(cp)), None)
            .sign(-1)
            .valued(Valued::in_uah(a("10")))
            .movement();
        let f = SettlementRecord::F;
        assert_eq!(m.register, SettlementRecord::CODE);
        assert_eq!(m.sign, -1);
        assert!(m.dims.iter().all(|(n, _)| n != f.contract.name()));
        assert!(
            m.dims
                .iter()
                .any(|(n, v)| n == f.counterparty.name() && *v == cp.to_string())
        );
    }

    proptest! {
        #[test]
        fn offset_never_exceeds_advance_or_total(bal in -1_000_000i64..1_000_000, total in 0i64..1_000_000) {
            let b = Balance::uah(Amount::from_scaled(bal));
            let t = Amount::from_scaled(total);
            let off = offset(b, t, false);
            prop_assert!(!off.1.is_negative());
            prop_assert!(off.1 <= t);
            prop_assert!(off.1 <= b.advance());
            // Either the advance or the total is exhausted.
            prop_assert!(off.1 == t || off.1 == b.advance());
        }

        /// A ledger split as the register says gives the change of the positive part of the
        /// balance.
        #[test]
        fn debt_change_of_a_canonical_ledger(bal in -1_000_000i64..1_000_000, m in -1_000_000i64..1_000_000) {
            let (b, m) = (Amount::from_scaled(bal), Amount::from_scaled(m));
            let debt = b.max_of(Amount::ZERO);
            let advance = (-b).max_of(Amount::ZERO);
            prop_assert_eq!(
                debt_change(debt, advance, m),
                (b + m).max_of(Amount::ZERO) - b.max_of(Amount::ZERO)
            );
        }
    }
}
