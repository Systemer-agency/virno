//! When a «Ручна операція» moves an advance received from a buyer from one contract to another (Дт
//! 681 А Кт 681 Б: a supplementary agreement, a letter of the buyer; Дт 681 А Кт 361 Б: the advance
//! credited to the debt of another contract), the program books the consequences for VAT itself (a
//! temporary decision). A warning alone is not enough: the next sale under Б would close on 643 a
//! VAT never charged under Б, while the tax invoice of the shipment would double the liabilities.
//!
//! A contract's first-event mode ([`Regime`]): with VAT (a payment is a first event with VAT),
//! without VAT (an exempt supply: the tax invoice «Без ПДВ») or none (an export: п. 187.11 ПКУ; an
//! organization that is not a VAT payer).
//!
//! | the move | what the program books |
//! |---|---|
//! | to an advance of another buyer, the same mode | a replacement of the buyer («Підстави для РК за п. 192.1 ПКУ відсутні»): the first event moves with the advance; with VAT also Дт 643 Б Кт 643 А «ПДВ авансу» |
//! | to an advance of the same buyer, or of another mode | the advance leaves А as refunded (the tax invoice on the advance is adjusted on the date of the operation; with VAT Дт 643 «зменшення, що чекає реєстрації РК» Кт 643 «ПДВ авансу»); under Б it is a new payment, a first event with its tax invoice (with VAT Дт 643 Б Кт 641): of the same mode at the rates of the advance of А, of another mode at the basic rate |
//! | to a debt | the advance leaves А as refunded; under Б the debt of a supply is settled |
//! | between two contracts without an event (an export) | nothing for VAT |
//!
//! A move within the same mode is not a mere transfer: the tax authority holds that an advance
//! credited as payment under another contract is a new first event on the date of the crediting
//! document, and it allows the adjustment to the tax invoice on the advance (ІПК ДФС від 17.01.2018
//! № 196/6/99-99-15-03-02-15/ІПК, від 20.10.2017 № 2322/6/99-99-15-03-02-15/ІПК, ЗІР 101.04
//! № 40079, № 43980, ІПК ДПС від 28.05.2026 № 3092/ІПК/99-00-21-03-02). ЗІР 101.24 № 43102 (an
//! advance credited to the debt of another contract) and № 43216 (a prepayment for goods in Ukraine
//! turned into an export) give the date of the change as the date of the adjustment. These are
//! supporting positions, not norms (п. 187.1 «а», п. 192.1 ПКУ do not name the case, so the
//! question is open).

use std::collections::BTreeMap;

use kernel::{Amount, Id, MomentBound};

use super::{EntryLineDraft, EntrySide};
use crate::accounting::catalogs::contract::contract_vat_mode;
use crate::accounting::settlements::{ContractSide, SettlementAccounts, Side, contract_side};
use crate::accounting::vat::{self, Kind643, VatEvent, VatRates, balance_kind, liability};
use crate::document::{Document, MovementSet};
use crate::error::Result;
use crate::fields::Row;
use crate::gl::GlEntry;
use crate::posting::{BoundedReads, PostingCtx, PostingReads};
use crate::register_side::RegisterAccounts;

/// The attribute of a `settlements` movement of a «Ручна операція» that moves a buyer's advance
/// between contracts ([`crate::accounting::vat::cover::nettings`] reads it): [`TRANSFER`] means the
/// first event moves with the balance (to another buyer), [`SETTLE`] means the advance settles the
/// debt of a supply of another contract.
pub const ADVANCE_MOVE: &str = "advanceMove";
/// See [`ADVANCE_MOVE`].
pub const TRANSFER: &str = "TRANSFER";
/// See [`ADVANCE_MOVE`].
pub const SETTLE: &str = "SETTLE";

/// The mode of the first event of a contract of sale on a date (the module documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    WithVat,
    WithoutVat,
    NoEvent,
}

/// The mode of the first event of the contract `contract` of the buyer `counterparty`.
pub fn regime(
    ctx: &dyn BoundedReads,
    org: &Id,
    date: kernel::Date,
    (counterparty, contract): (&Id, &Id),
) -> Result<Regime> {
    if vat::payment::payment_direction(
        ctx,
        org,
        date,
        Side::Customer,
        crate::typed::Ref::new(*counterparty),
        crate::typed::Ref::new(*contract),
    )?
    .is_none()
    {
        return Ok(Regime::NoEvent);
    }
    Ok(
        if contract_vat_mode(ctx, contract)?.is_some_and(|m| m.is_exempt()) {
            Regime::WithoutVat
        } else {
            Regime::WithVat
        },
    )
}

/// A row of the operation that moves an advance received from the buyer of `from` to `to`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    /// The index of the row.
    pub line: usize,
    pub from: ContractSide,
    pub to: ContractSide,
    /// The credit side is a debt account (361 / 362): the advance settles a debt of `to`.
    pub into_debt: bool,
    pub amount: Amount,
}

/// The rows of the operation that move a buyer's advance to another contract: a debit of a
/// contract's advance account against a buyer's settlement account under a different contract.
pub fn moves(
    ctx: &dyn BoundedReads,
    org: &Id,
    date: kernel::Date,
    accounts: &RegisterAccounts,
    lines: &[(&Row, EntryLineDraft)],
) -> Result<Vec<Move>> {
    use crate::accounting::policy::PolicyReadExt;
    let settlement = SettlementAccounts::from_policy(&ctx.policy(org, date)?)?;
    let advance = settlement.advance(Side::Customer);
    let mut out = Vec::new();
    for (i, (_, line)) in lines.iter().enumerate() {
        let Some(amount) = line.amount.filter(|a| a.is_positive()) else {
            continue;
        };
        let (dr, cr) = (EntrySide::Dr.account(line), EntrySide::Cr.account(line));
        if dr != advance {
            continue;
        }
        let (Some(from), Some(to)) = (
            contract_side(ctx, accounts, dr, &EntrySide::Dr.subs(line))?,
            contract_side(ctx, accounts, cr, &EntrySide::Cr.subs(line))?,
        ) else {
            continue;
        };
        if from.side != Side::Customer
            || to.side != Side::Customer
            || !to.in_register
            || (from.counterparty, from.contract) == (to.counterparty, to.contract)
        {
            continue;
        }
        out.push(Move {
            line: i,
            from,
            to,
            into_debt: cr != advance,
            amount,
        });
    }
    Ok(out)
}

/// The warning for a row that moves a buyer's advance to an advance under another contract of the
/// same buyer and mode: the tax authority's reading that the program follows, and what it costs
/// until the buyer registers the adjustment. `None` for any other move.
pub fn same_buyer_warning(
    ctx: &dyn BoundedReads,
    org: &Id,
    date: kernel::Date,
    m: &Move,
) -> Result<Option<String>> {
    let (a, b) = (
        (m.from.counterparty, m.from.contract),
        (m.to.counterparty, m.to.contract),
    );
    if m.into_debt || a.0 != b.0 {
        return Ok(None);
    }
    let from = regime(ctx, org, date, (&a.0, &a.1))?;
    let to = regime(ctx, org, date, (&b.0, &b.1))?;
    if from != to || from == Regime::NoEvent {
        return Ok(None);
    }
    let (ca, cb) = (ctx.repr(&a.1.to_string())?, ctx.repr(&b.1.to_string())?);
    Ok(Some(format!(
        "Рядок {}: аванс {} перенесено з договору «{ca}» на договір «{cb}» того самого покупця. За роз'ясненнями ДПС це повернення авансу за договором «{ca}» і нова оплата за договором «{cb}» датою операції: «Сформувати ПН» складе розрахунок коригування до податкової накладної на аванс (реєструє покупець) і нову податкову накладну за договором «{cb}». Доки покупець не зареєстрував розрахунок коригування, ПДВ авансу нараховано двічі. Податковий кодекс цього прямо не визначає (п. 187.1 «а», п. 192.1 ПКУ) — тимчасове рішення, правило уточнюється",
        m.line + 1,
        kernel::format_amount_ua(m.amount),
    )))
}

/// What one advance move books ([`effects`]): the settlements of both sides (their VAT and the VAT
/// of the first event they record, [`crate::accounting::settlements::FIRST_EVENT_VAT`]), the
/// entries of 643 / 641 and the VAT events of the first event.
#[derive(Debug, Clone)]
pub struct Effect {
    pub line: usize,
    /// The side of the contract the advance leaves.
    pub from: SideVat,
    /// The side of the contract that takes it.
    pub to: SideVat,
    /// The VAT of the moved advance taken off 643 «ПДВ авансу» of the contract it leaves.
    vat_part: Amount,
    from_regime: Regime,
    /// The parts by rate of the advance refunded under the contract it leaves.
    refunded: Vec<vat::payment::RatePart>,
    /// The new first event under the contract that takes it, by rate.
    paid: Vec<vat::payment::RatePart>,
    a: (Id, Id),
    b: (Id, Id),
}

/// The VAT carried by the `settlements` movement of one side of a move.
#[derive(Debug, Clone, Copy, Default)]
pub struct SideVat {
    /// [`ADVANCE_MOVE`] of the movement.
    pub move_kind: Option<&'static str>,
    /// `settlements.vatAmount`: the VAT inside the balance moved.
    pub vat: Amount,
    /// The VAT of the first event that the movement records.
    pub first_event: Amount,
}

/// The effects of the operation's moves, in order: the advance and VAT that earlier rows moved off
/// a contract are no longer there for later rows.
pub fn effects(ctx: &PostingCtx<'_>, doc: &Document, moves: &[Move]) -> Result<Vec<Effect>> {
    let mut out = Vec::new();
    if moves.is_empty() {
        return Ok(out);
    }
    let before = MomentBound::Before(doc.moment());
    let rates = VatRates::on(ctx, doc.date)?;
    let mut moved: BTreeMap<(Id, Id), (Amount, Amount)> = BTreeMap::new();
    for m in moves {
        let a = (m.from.counterparty, m.from.contract);
        let b = (m.to.counterparty, m.to.contract);
        let from_regime = regime(ctx, &doc.org, doc.date, (&a.0, &a.1))?;
        let to_regime = if m.into_debt {
            None
        } else {
            Some(regime(ctx, &doc.org, doc.date, (&b.0, &b.1))?)
        };
        // The advance of А before the row, and its VAT on 643 «ПДВ авансу».
        let done = *moved.entry(a).or_default();
        let balance = crate::accounting::settlements::balance(
            ctx,
            crate::typed::Ref::new(a.0),
            crate::typed::Ref::new(a.1),
            Side::Customer,
        )?;
        let advance = balance.advance() - done.0;
        let held = balance_kind::kind_balance(
            ctx,
            &doc.org,
            &a.0.to_string(),
            &a.1.to_string(),
            Kind643::Advance,
            before,
        )? - done.1;
        // The part above the advance of А bears no VAT (the sign of 681 warns of it).
        let part = m.amount.min_of(advance.max_of(Amount::ZERO));
        let vat_part = if !part.is_positive() || !held.is_positive() {
            Amount::ZERO
        } else if part >= advance {
            held
        } else {
            liability::share(held, part, advance)
        };
        let entry = moved.entry(a).or_default();
        entry.0 += part;
        entry.1 += vat_part;
        let mut e = Effect {
            line: m.line,
            from: SideVat::default(),
            to: SideVat::default(),
            vat_part,
            from_regime,
            refunded: Vec::new(),
            paid: Vec::new(),
            a,
            b,
        };
        if to_regime == Some(from_regime) {
            match from_regime {
                // Between two contracts without an event (an export), there is no VAT to move.
                Regime::NoEvent => {
                    out.push(e);
                    continue;
                }
                // Another buyer takes the advance: a replacement of the buyer, so the first event
                // and the VAT follow the advance.
                Regime::WithVat | Regime::WithoutVat if a.0 != b.0 => {
                    let vat = if from_regime == Regime::WithVat {
                        vat_part
                    } else {
                        Amount::ZERO
                    };
                    let side = SideVat {
                        move_kind: Some(TRANSFER),
                        vat,
                        first_event: Amount::ZERO,
                    };
                    e.from = side;
                    e.to = side;
                    out.push(e);
                    continue;
                }
                // The same buyer: a refund under А and a new payment under Б.
                Regime::WithVat | Regime::WithoutVat => {}
            }
        }
        // The advance leaves А as refunded.
        match from_regime {
            Regime::WithVat => {
                e.refunded = refunded_by_rate(ctx, &rates, doc, a, part, before)?;
                let refunded: Amount = e.refunded.iter().map(|p| p.vat).sum();
                e.from = SideVat {
                    move_kind: None,
                    vat: vat_part,
                    first_event: refunded,
                };
            }
            Regime::WithoutVat => {
                e.refunded = vec![vat::payment::RatePart {
                    rate: vat::PaymentVatRate::Exempt.code().to_string(),
                    gross: part,
                    vat: Amount::ZERO,
                }];
            }
            Regime::NoEvent => {}
        }
        match to_regime {
            // A payment of an advance under Б is a first event on the date of the operation: with
            // the same mode, at the rates of the advance of А (the goods are those it was paid
            // for); the amount above that advance, and any other mode, at the basic rate.
            Some(Regime::WithVat) => {
                let code = rates.standard()?.code().to_string();
                let mut paid: Vec<vat::payment::RatePart> = if from_regime == Regime::WithVat {
                    e.refunded.clone()
                } else {
                    Vec::new()
                };
                let carried: Amount = paid.iter().map(|p| p.gross).sum();
                let rest = m.amount - carried;
                if rest.is_positive() {
                    paid.push(vat::payment::RatePart {
                        vat: vat::math::in_gross(&rates, rest, &code),
                        rate: code,
                        gross: rest,
                    });
                }
                let vat: Amount = paid.iter().map(|p| p.vat).sum();
                e.paid = paid;
                e.to = SideVat {
                    move_kind: None,
                    vat,
                    first_event: vat,
                };
            }
            Some(Regime::WithoutVat) => {
                e.paid = vec![vat::payment::RatePart {
                    rate: vat::PaymentVatRate::Exempt.code().to_string(),
                    gross: m.amount,
                    vat: Amount::ZERO,
                }];
            }
            Some(Regime::NoEvent) => {}
            // The debt of a supply under Б is settled: the VAT inside the part of the debt.
            None => {
                let debt = crate::accounting::settlements::balance(
                    ctx,
                    crate::typed::Ref::new(b.0),
                    crate::typed::Ref::new(b.1),
                    Side::Customer,
                )?;
                let vat = if regime(ctx, &doc.org, doc.date, (&b.0, &b.1))? == Regime::NoEvent {
                    Amount::ZERO
                } else {
                    debt.debt_vat_share(m.amount.min_of(debt.debt()))
                };
                e.to = SideVat {
                    move_kind: Some(SETTLE),
                    vat,
                    first_event: Amount::ZERO,
                };
            }
        }
        out.push(e);
    }
    Ok(out)
}

/// The entries of 643 / 641 and the events of the first event of the moves, into `set`.
pub fn post(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    effects: &[Effect],
    set: &mut MovementSet,
) -> Result<()> {
    if effects.is_empty() {
        return Ok(());
    }
    let rates = VatRates::on(ctx, doc.date)?;
    let tax = liability::vat_tax_id(ctx)?;
    let advance_kind = balance_kind::kind_id(ctx, Kind643::Advance)?;
    for e in effects {
        let (a, b) = (e.a, e.b);
        if e.from.move_kind == Some(TRANSFER) {
            if e.vat_part.is_positive() && e.from_regime == Regime::WithVat {
                set.entry(
                    GlEntry::between(
                        crate::acc::TAX_LIABILITIES.account(),
                        crate::acc::TAX_LIABILITIES.account(),
                        e.vat_part,
                    )
                    .dr_subs(balance_kind::subs(b.0, b.1, &advance_kind))
                    .cr_subs(balance_kind::subs(a.0, a.1, &advance_kind))
                    .content(format!(
                        "ПДВ авансу, перенесеного на іншого покупця, {}",
                        doc.number
                    )),
                );
            }
            continue;
        }
        if e.from_regime == Regime::WithVat
            && let Some(entry) = balance_kind::transition(
                ctx,
                [Some(a.0.to_string()), Some(a.1.to_string())],
                Kind643::Advance,
                Kind643::PendingAdjustment,
                e.vat_part,
                format!(
                    "ПДВ авансу, перенесеного на інший договір, чекає реєстрації розрахунку коригування (пп. 192.1.1 ПКУ), {}",
                    doc.number
                ),
            )?
        {
            set.entry(entry);
        }
        for p in &e.refunded {
            set.movement(
                VatEvent::out("PAYMENT")
                    .sign(-1)
                    .party(a.0, a.1)
                    .amounts(p.gross, p.vat)
                    .rate(&rates, &p.rate)
                    .movement(),
            );
        }
        for p in &e.paid {
            set.movement(
                VatEvent::out("PAYMENT")
                    .party(b.0, b.1)
                    .amounts(p.gross, p.vat)
                    .rate(&rates, &p.rate)
                    .movement(),
            );
        }
        let vat: Amount = e.paid.iter().map(|p| p.vat).sum();
        if let Some(entry) = liability::advance(
            balance_kind::subs(b.0, b.1, &advance_kind),
            vat,
            tax.as_deref(),
            format!(
                "Податкові зобов'язання з ПДВ з авансу, перенесеного з іншого договору, {}",
                doc.number
            ),
        ) {
            set.entry(entry);
        }
    }
    Ok(())
}

/// A `settlements` movement of one side of a moved advance with the VAT it carries ([`SideVat`]):
/// `vatAmount`, the VAT of the first event it records and its kind of move.
pub fn stamp(mut m: crate::registers::RegMovement, v: SideVat) -> crate::registers::RegMovement {
    use crate::registers::ResValue;
    let vat_name = crate::accounting::settlements::SettlementRecord::F
        .vat_amount
        .name();
    match m.values.iter_mut().find(|(n, _)| n == vat_name) {
        Some((_, value)) => *value = ResValue::Amount(v.vat),
        None => m
            .values
            .push((vat_name.to_string(), ResValue::Amount(v.vat))),
    }
    let mut attrs = match m.attrs.take() {
        Some(serde_json::Value::Object(map)) => map,
        _ => serde_json::Map::new(),
    };
    attrs.insert(
        crate::accounting::settlements::FIRST_EVENT_VAT.into(),
        crate::platform::ledger::attrs::to_value(&crate::accounting::settlements::FirstEventVat(
            v.first_event,
        )),
    );
    if let Some(kind) = v.move_kind {
        attrs.insert(ADVANCE_MOVE.into(), kind.into());
    }
    m.attrs = Some(serde_json::Value::Object(attrs));
    m
}

/// The rate parts of `part` of the advance of `deal` before the operation, using the rates of the
/// advance as its first event records them (a refund adjusts the tax invoice on the advance by its
/// rates); the basic rate if none is known.
fn refunded_by_rate(
    ctx: &dyn PostingReads,
    rates: &VatRates,
    doc: &Document,
    (counterparty, contract): (Id, Id),
    part: Amount,
    before: MomentBound,
) -> Result<Vec<vat::payment::RatePart>> {
    let code = rates.standard()?.code().to_string();
    let q = vat::payment::PaymentQuery {
        payment: doc,
        side: Side::Customer,
        counterparty,
        contract: Some(contract),
        refund: true,
        before,
        rate: &code,
        foreign_holder: false,
    };
    let lines = vat::payment::advance_lines(ctx, rates, &q, &contract)?;
    if lines.is_empty() {
        return Ok(vec![vat::payment::RatePart {
            vat: vat::math::in_gross(rates, part, &code),
            rate: code,
            gross: part,
        }]);
    }
    Ok(vat::payment::vat_by_rates(rates, &lines, part))
}
