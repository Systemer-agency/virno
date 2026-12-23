//! The recalculation of a money document (`recalc`): the defaults of the operation (the
//! contract of «Інша операція», the VAT rate by the contract, the acquiring figures), the step of
//! the type, the rate and the hryvnia amount of a currency holder, the VAT, the interest and the
//! principal of a payment under a financial contract and the totals of the settlement plan (the
//! debt, the advance, the exchange difference).

use engine::cash::Holder;
use engine::explain::Subject;
use engine::field_states::FieldState;
use engine::prelude::*;
use engine::register_side::{RegisterAccounts, fill_contract, fill_only_contract};
use engine::settlements::Side;
use engine::typed::{AnyDocRef, Ref, SubcontoValue, TypedRow};
use engine::vat::payment::RatePart;
use engine::vat::{PaymentVatRate, Treatment};
use kernel::trace::Source;
use kernel::{CurAmount, Currency, FxRate};

use super::model::{MoneyTail, MoneyTotals};
use super::paid_vat::PaidGoods;
use super::posting::{build_plan, contract_payment};
use super::shared::{MoneyShared, PaymentRate, amount_of, id_at};
use super::{MoneyDocSpec, dividends, holder_rate, row_subs_of, vat_fields};
use crate::documents::common::{key_balance_excluding, lower_first, preview_bound};
use crate::model::ops::Op;
use crate::ports::debt_settlement::finance_settlement;

/// The side of the VAT of an operation: for a payment from a customer or a refund to it the
/// organization is the seller, for any other operation the counterparty is.
fn vat_side(op: Option<Op>) -> Side {
    match op.and_then(Op::side) {
        Some(Side::Customer) => Side::Customer,
        _ => Side::Supplier,
    }
}

/// The VAT treatment of a payment (`engine::vat::vat_treatment`). A seller who is not a VAT payer
/// on the date of the payment (the organization for customer payments, the supplier for supplier
/// payments) gives `NON_PAYER` (ст. 180, п. 201.1 ПКУ); a contract without VAT gives `EXEMPT`
/// (ст. 197 ПКУ); an export contract gives `0_export` (a nonresident customer under a contract of
/// an ordinary mode pays at the rate like a resident); services supplied abroad give `NOT_OBJECT`
/// (п. 186.3 ПКУ); otherwise 20 %, which the user may change. A forced code leaves no choice: the
/// field is read-only ([`vat_rate_states`]).
///
/// «Інша операція» on the account of the settlements of a contract (tr-c-01) is the payment it
/// equals ([`contract_payment`]): the side and the contract come from the account, not from the
/// header.
pub(crate) fn payment_vat_treatment(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
) -> Result<Treatment> {
    let f = MoneyShared::F;
    if let Some((as_op, party)) = contract_payment(ctx, doc, op)? {
        let mut view = doc.clone();
        view.header
            .write(f.counterparty, Ref::new(party.counterparty));
        view.header.write(f.contract, Ref::new(party.contract));
        return engine::vat::vat_treatment(ctx, &view, vat_side(Some(as_op)), f.contract.name());
    }
    engine::vat::vat_treatment(ctx, doc, vat_side(op), f.contract.name())
}

/// The operation of a document as its VAT and settlements see it: for «Інша операція» on the
/// settlements of a contract, the settlement operation it equals ([`contract_payment`]).
fn settlement_op(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
) -> Result<Option<Op>> {
    Ok(contract_payment(ctx, doc, op)?
        .map(|(as_op, _)| as_op)
        .or(op))
}

/// What a payment or a refund pays for ([`PaidGoods`]: the goods of its base, or the refunded
/// advance), only while the program does not force the rate ([`payment_vat_treatment`]). «Інша
/// операція» on the settlements of a contract uses the counterparty and the contract of the
/// account.
fn paid_goods(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
    treatment: &Treatment,
) -> Result<Option<PaidGoods>> {
    if treatment.forced {
        return Ok(None);
    }
    let party = contract_payment(ctx, doc, op)?;
    let (as_op, counterparty, contract) = match party {
        Some((as_op, p)) => (Some(as_op), Some(p.counterparty), Some(p.contract)),
        None => (
            op,
            id_at(&doc.header, MoneyShared::F.counterparty)?,
            id_at(&doc.header, MoneyShared::F.contract)?,
        ),
    };
    match (as_op, counterparty) {
        (Some(op), Some(cp)) => PaidGoods::of(ctx, doc, op, Ref::new(cp), contract.map(Ref::new)),
        _ => Ok(None),
    }
}

/// The hint of a forced rate whose treatment gives no reason.
const VAT_RATE_FORCED_HINT: &str =
    "Ставку ПДВ визначено статусом платника ПДВ сторони або договором";

/// `fieldStates` of the rate. While the treatment is forced it is read-only, with the reason of the
/// treatment (the VAT status of the seller, the exemption of the contract, with the norm) as the
/// hint (for an operation with counterparty settlements; the field is hidden for the others). There
/// is no warning: most suppliers of a small business are not VAT payers, and a warning on each of
/// their payments would be noise.
///
/// «Інша операція» on the settlements of a contract shows the rate and the VAT (which the metadata
/// hides for that operation), because its VAT is the first event of the payment (tr-c-01).
pub(super) fn vat_rate_states(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &Document,
) -> Result<Vec<(String, FieldState)>> {
    let op = s.op_of(doc)?;
    let other = contract_payment(ctx, doc, op)?.is_some();
    // «Ставка ПДВ авансу» has no condition of its own in the metadata
    // (`meta::advance_rate_by_states`), so for every operation the server says whether it is shown
    let hidden_advance = || {
        (
            MoneyShared::F.advance_vat_rate.name().to_string(),
            FieldState {
                visible: Some(false),
                ..FieldState::default()
            },
        )
    };
    if !other && op.and_then(Op::side).is_none() {
        return Ok(vec![hidden_advance()]);
    }
    let treatment = payment_vat_treatment(ctx, doc, op)?;
    let goods = paid_goods(ctx, doc, op, &treatment)?;
    let amount = doc
        .header
        .read(MoneyTail::F.amount_uah)?
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        .unwrap_or(Amount::ZERO);
    let mut out = Vec::new();
    let mut rate = FieldState::default();
    if other {
        rate.visible = Some(true);
        let mut vat = FieldState::read_only();
        vat.visible = Some(true);
        out.push((MoneyShared::F.vat_amount.name().to_string(), vat));
    }
    if treatment.forced {
        let hint = treatment
            .reason
            .unwrap_or_else(|| VAT_RATE_FORCED_HINT.to_string());
        rate = FieldState {
            visible: rate.visible,
            ..FieldState::read_only().with_hint(hint)
        };
    } else if let Some(goods) = &goods {
        // The rate of the goods paid for or of the advance refunded.
        rate = FieldState {
            visible: rate.visible,
            ..FieldState::read_only().with_hint(goods.hint(ctx, amount)?)
        };
    }
    if rate != FieldState::default() {
        out.insert(0, (MoneyShared::F.vat_rate.name().to_string(), rate));
    }
    // «Ставка ПДВ авансу» is shown only while the payment settles a debt and exceeds it, with the
    // amount, the rate and the VAT of the advance
    let advance = match goods.as_ref().filter(|g| g.settles_debt()) {
        Some(g) => match g.above_debt(amount) {
            Some(part) => (
                MoneyShared::F.advance_vat_rate.name().to_string(),
                FieldState {
                    visible: Some(true),
                    // «Без ПДВ» is the state of a seller, not a rate of an advance: it is shown but
                    // not offered, with the reason (posting rejects it, see `validate`)
                    options: Some(
                        engine::vat::PAYMENT_VAT_RATES
                            .iter()
                            .map(|(code, _)| *code)
                            .filter(|code| *code != PaymentVatRate::NonPayer.code())
                            .map(str::to_string)
                            .collect(),
                    ),
                    disabled_options: Some(
                        [(
                            PaymentVatRate::NonPayer.code().to_string(),
                            ADVANCE_NON_PAYER.to_string(),
                        )]
                        .into_iter()
                        .collect(),
                    ),
                    ..FieldState::default().with_hint(g.advance_hint(&part)?)
                },
            ),
            None => hidden_advance(),
        },
        None => hidden_advance(),
    };
    out.push(advance);
    Ok(out)
}

/// «Виплата дивідендів»: fills the sum left to pay to the participant before the document
/// ([`dividends::due`]), and the amount while it is blank. Other operations drop the field.
fn dividend_defaults(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
    op: Option<Op>,
) -> Result<()> {
    let f = MoneyShared::F;
    let participant = match op {
        Some(Op::DividendPayment) => id_at(&doc.header, f.counterparty)?,
        _ => None,
    };
    let Some(participant) = participant else {
        doc.header.unset(f.dividends_due);
        return Ok(());
    };
    let left = dividends::due(ctx, &doc.org, Ref::new(participant), preview_bound(doc))?;
    doc.header.write(f.dividends_due, left);
    let amount = amount_of(ctx, s, doc)?;
    if !amount.is_some_and(|a| a.is_positive()) && left.is_positive() {
        // The dividends are accrued in hryvnias (a currency holder is refused by the checks).
        doc.header
            .write_cur(s.amount_field(), CurAmount::new(left, Currency::UAH));
    }
    Ok(())
}

/// The VAT inside `amount` of a document whose (settlement) operation is `as_op`. While the rate is
/// a rate with VAT, it is computed by the rates of the goods paid for (the refunded advance);
/// otherwise at the rate of the header (п. 193.1 ПКУ: `amount × rate / (100 + rate)`). `None` for
/// an operation without counterparty settlements or a rate without a VAT fraction.
fn vat_of(
    rates: &engine::vat::VatRates,
    doc: &Document,
    as_op: Option<Op>,
    goods: Option<&PaidGoods>,
    amount: Amount,
) -> Result<Option<Amount>> {
    if as_op.and_then(Op::side).is_none() {
        return Ok(None);
    }
    let Some((rate, _)) = vat_fields(rates, doc)? else {
        return Ok(None);
    };
    let taxed = PaymentRate::taxed_in(doc)?;
    Ok(Some(match goods {
        Some(g) if taxed => g.vat(amount),
        _ => kernel::GrossAmount::from_amount(amount)
            .split_vat(rate, kernel::Rounding::Kopeck)
            .vat(),
    }))
}

/// The VAT inside `amount` of a money document by the same rule as its `vatAmount` ([`recalc`]).
/// The forms of a currency holder print the VAT of the amount in the currency of the document, so
/// the amount on the form and the VAT inside it are in one currency (otherwise 1 200 USD at 41,25
/// would print «у т. ч. ПДВ 8 250 USD», the hryvnia `vatAmount` with the code of the currency,
/// instead of 200,00 USD); the tax in hryvnias stays in the entries. Zero for an operation without
/// VAT. `op` is the operation of the document.
pub(crate) fn vat_in_amount(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
    amount: CurAmount,
) -> Result<CurAmount> {
    let treatment = payment_vat_treatment(ctx, doc, op)?;
    let goods = paid_goods(ctx, doc, op, &treatment)?;
    let as_op = settlement_op(ctx, doc, op)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    // saturate: no VAT for the operation (vat_of gives none) — zero VAT
    let vat = vat_of(&rates, doc, as_op, goods.as_ref(), amount.amount())?.unwrap_or(Amount::ZERO);
    Ok(CurAmount::new(vat, amount.currency()))
}

/// The VAT inside `amount` split by rate, when the goods paid for (the refunded advance) bear
/// several rates ([`PaidGoods::mixed`]) and the rate of the document is a rate with VAT. The VAT of
/// these parts sums to [`vat_in_amount`], which is the `vatAmount` of a hryvnia document (п. 193.1
/// ПКУ, п. 16 Порядку № 1307: the VAT of each rate). Empty for one rate, a forced rate or an
/// operation without counterparty settlements, and then the VAT of the amount is one sum at the
/// rate of the header. The purpose of a payment instruction names these parts.
pub(crate) fn vat_parts_in_amount(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
    amount: CurAmount,
) -> Result<Vec<RatePart>> {
    let treatment = payment_vat_treatment(ctx, doc, op)?;
    let Some(goods) = paid_goods(ctx, doc, op, &treatment)? else {
        return Ok(Vec::new());
    };
    let as_op = settlement_op(ctx, doc, op)?;
    // The same conditions as `vat_of`: the VAT by the goods only for a rate with VAT.
    let by_goods = as_op.and_then(Op::side).is_some()
        && vat_fields(goods.rates(), doc)?.is_some()
        && PaymentRate::taxed_in(doc)?
        && goods.mixed(amount.amount());
    Ok(if by_goods {
        goods.parts(amount.amount())
    } else {
        Vec::new()
    })
}

/// The code of the rule that derives «Ставка ПДВ» of a money document
/// ([`derive_payment_vat_rate`]).
pub(crate) const PAYMENT_VAT_RATE_RULE: &str = "cash.paymentVatRate";

/// Derives «Ставка ПДВ» of a money document: the code of [`payment_vat_treatment`] (a seller who is
/// not a VAT payer on the date, a contract without VAT, an export, services supplied abroad,
/// otherwise the basic rate of the date), applied to the document as its recalculation sees it
/// ([`prepare`]). The accountant may choose another rate while the treatment is not forced; the
/// recalculation ([`recalc`]) writes the rate of the goods paid for.
pub(crate) fn derive_payment_vat_rate(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(s) = super::spec_of(scope.form) else {
        return Ok(None);
    };
    let (Some(org), Some(date)) = (scope.org, scope.date) else {
        return Ok(None);
    };
    let mut view = Document::new(scope.form, org, date);
    if let Some(id) = scope.id {
        view.id = id;
    }
    view.header = scope.header.clone();
    let op = prepare(ctx, s, &mut view)?;
    let treatment = payment_vat_treatment(ctx, &view, op)?;
    Ok(Some(rate_value(rate_of(&treatment.code)?)))
}

/// The code of the rule that derives «Видати» of a cash order ([`derive_issued_to`]).
pub(crate) const ISSUED_TO_RULE: &str = "cash.issuedTo";

/// Derives «Видати» of «Видатковий касовий ордер»: the participant that a payment of dividends pays
/// («Виплата дивідендів»), until the accountant types in whoever receives the cash (Положення НБУ
/// № 148 розд. III п. 25). Another operation has none, so a typed name stays.
pub(crate) fn derive_issued_to(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let Some(s) = super::spec_of(scope.form) else {
        return Ok(None);
    };
    let op = (s.op.read)(scope.header)?;
    if op != Some(Op::DividendPayment) {
        return Ok(None);
    }
    let Some(participant) = scope.id(MoneyShared::F.counterparty.name()) else {
        return Ok(None);
    };
    let reads: &dyn engine::BoundedReads = ctx;
    Ok(Some(Value::String(reads.repr(&participant.to_string())?)))
}

/// The stored value of a rate (as the field «Ставка ПДВ» keeps it).
fn rate_value(rate: PaymentRate) -> Value {
    engine::typed::FieldValue::write_value(&rate)
}

/// Writes, with the manual mark, a rate that the recalculation takes on purpose: the forced rate of
/// the treatment over a rate the accountant chose before the seller or the contract changed, the
/// rate of the goods paid for, or the rate of the advance that the accountant entered. A derived
/// field is written only by its rule or in this way (`engine::meta::derived::set_manual_value`).
fn take_rate(doc: &mut Document, rate: PaymentRate) {
    let f = MoneyShared::F.vat_rate;
    // saturate(input): a blank or malformed rate of a draft counts as none; the field check reports
    // it
    if doc.header.read(f).ok().flatten() == Some(rate) {
        return;
    }
    engine::meta::derived::set_manual_value(&mut doc.header, f.name(), rate_value(rate));
}

/// Fills the defaults of a money document that its VAT reads: the operation of a document saved
/// without one, and the contract of «Інша операція» on a settlement account. Returns the operation.
fn prepare(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
) -> Result<Option<Op>> {
    let f = MoneyShared::F;
    // Documents saved through the API without `doc.new` get the same defaults.
    if s.op_blank(doc) {
        s.set_op(doc, s.ops[0]);
    }
    let op = s.op_of(doc)?;
    // The contract of a payment that refers to an invoice for payment is derived from the invoice
    // ([`INVOICE_CONTRACT_RULE`]). «Інша операція» on a settlement account: a blank contract gets
    // the only contract of the counterparty (the register needs it)
    if matches!(op, Some(Op::OtherIncome | Op::OtherExpense))
        && let Some(code) = doc.header.read(f.corr_account)?
    {
        let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
        let mut subs = row_subs_of(doc)?;
        // On a settlement account, the program fills in the contract of its side; on another
        // account kept by counterparty and contract (377, 685…), the only contract of the
        // counterparty.
        let code = code.code();
        let filled = fill_contract(ctx, &doc.org, &registers, code, &mut subs)?
            || fill_only_contract(ctx, &doc.org, &registers, code, &mut subs)?;
        if filled {
            for (field, v) in [f.corr_sub1, f.corr_sub2, f.corr_sub3]
                .into_iter()
                .zip(subs)
            {
                if let Some(v) = v {
                    // The stored text of the subconto (an id, or a code of a kind without a
                    // catalog) as the register sides give it.
                    let value = match Id::parse(&v) {
                        Ok(id) => SubcontoValue::Ref(id),
                        Err(_) => SubcontoValue::Code(v),
                    };
                    doc.header.write(field, value);
                }
            }
        }
    }
    Ok(op)
}

/// The defaults and the figures of a money document.
pub(super) fn recalc(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
) -> Result<()> {
    let f = MoneyShared::F;
    let t = MoneyTail::F;
    let op = prepare(ctx, s, doc)?;
    // The rate is derived ([`derive_payment_vat_rate`]) until the accountant changes it. A seller
    // who is not a VAT payer, export, non-residents and contracts without VAT allow no other rate,
    // even over a rate chosen before. `NON_PAYER` is never the choice of the user: a seller who is
    // a payer on the date gets the rate of the treatment back.
    let treatment = payment_vat_treatment(ctx, doc, op)?;
    let entered = doc.header.read(f.vat_rate)?;
    if engine::meta::derived::is_manual(&doc.header, f.vat_rate.name())
        && (treatment.forced || entered == Some(PaymentRate::One(PaymentVatRate::NonPayer)))
    {
        take_rate(doc, rate_of(&treatment.code)?);
    }
    // A payment for the goods of an invoice, a sale or a receipt shows the rate of the goods, a
    // refund the rate of the advance refunded.
    let mut goods = paid_goods(ctx, doc, op, &treatment)?;
    // The rate of the advance part of a debt payment is kept apart from the rate the header shows,
    // before the header takes the rate of the debt.
    if keep_advance_rate(ctx, doc, goods.as_ref(), treatment.forced)? {
        goods = paid_goods(ctx, doc, op, &treatment)?;
    }
    if let Some(g) = &goods {
        // saturate: no amount is entered yet, so this gives the rate of an empty payment (the basic
        // rate of the date)
        let amount = amount_of(ctx, s, doc)?.map_or(Amount::ZERO, |a| a.amount());
        take_rate(doc, rate_of(&g.rate(amount)?)?);
    }
    if op == Some(Op::AcquiringSettlement) {
        // The amount credited = card operations − commission, on a hryvnia account (the checks
        // reject a currency one)
        // saturate: a blank field of a draft is zero, as the form and the recalculation show it.
        let gross = doc.header.read(f.gross_amount)?.unwrap_or(Amount::ZERO);
        // saturate: a blank field of a draft counts as zero, as in the form and in the
        // recalculation
        let fee = doc.header.read(f.fee)?.unwrap_or(Amount::ZERO);
        let amount = amount_of(ctx, s, doc)?;
        if gross.is_positive() {
            // saturate: a draft without an amount is in hryvnias
            let currency = amount.map_or(Currency::UAH, |a| a.currency());
            doc.header
                .write_cur(s.amount_field(), CurAmount::new(gross - fee, currency));
        } else if let Some(a) = amount.filter(|a| a.is_positive()) {
            doc.header.write(f.gross_amount, a.amount() + fee);
        }
    } else {
        doc.header.unset(f.gross_amount);
        doc.header.unset(f.fee);
        doc.header.unset(f.period_from);
        doc.header.unset(f.period_to);
    }
    dividend_defaults(ctx, s, doc, op)?;
    // The step of the type (the purpose of a payment instruction).
    if let Some(step) = s.recalc {
        step(ctx, doc, s.op_of(doc)?)?;
    }
    // saturate: a blank field of a draft counts as zero, as in the form and in the
    // recalculation
    let amount = amount_of(ctx, s, doc)?.map_or(Amount::ZERO, |a| a.amount());
    let totals = MoneyTotals::F;
    doc.totals = Row::new();
    doc.totals.write(totals.total, amount);
    let holder = match s.holder_of(doc)? {
        Some(id) => {
            // A draft whose holder is rejected recalculates without it; posting rejects the draft.
            engine::unless_refused(Holder::load(
                ctx,
                s.holder,
                &doc.org,
                engine::cash::HolderRef::new(id),
            ))?
        }
        None => None,
    };
    // The flag is always stored, `false` too: a blank flag marks a document saved before the flag,
    // whose rate and hryvnia amount the form shows (`MoneyTail::foreign_holder`); the typed writing
    // of a `bool` leaves a blank key blank for `false`.
    doc.header.write_explicit(
        t.foreign_holder,
        holder.as_ref().is_some_and(Holder::is_foreign),
    );
    let Some(holder) = holder else {
        doc.header.unset(t.rate);
        doc.header.unset(t.amount_uah);
        doc.header.unset(f.vat_amount);
        return Ok(());
    };
    let rate = if holder.is_foreign() {
        holder_rate(ctx, &holder, doc.date)?
    } else {
        Some(Rate::from_int(1))
    };
    match rate {
        Some(r) if holder.is_foreign() => {
            // The hryvnia value of the amount in the currency of the holder at its НБУ rate (П(С)БО
            // 21 п. 5).
            let currency = holder.currency_code().ok_or_else(|| {
                Error::validation(format!("Код валюти «{}» не за ISO 4217", holder.currency))
            })?;
            let fx = FxRate::entered(currency, r).map_err(|e| Error::validation(e.to_string()))?;
            doc.header.write(t.rate, r);
            // The formula of `FxRate::convert`, which also leaves its explanation («100,00 USD ×
            // 41,25 = 4 125,00 грн», `cash.amount_uah`).
            let mut c = ctx.explain().calc();
            let cur = c.cur_amount("amount", CurAmount::new(amount, currency), || {
                Source::field(s.amount_field().name())
            });
            let rate = c.fx_rate("rate", fx, || Source::field(t.rate.name()));
            let uah = c.to_uah(&cur, &rate);
            doc.header.write(t.amount_uah, uah.amount());
            ctx.explain().put(
                || Subject::field(t.amount_uah.name()),
                c.finish(super::explain::AMOUNT_UAH, &uah),
            );
        }
        // A currency holder without the НБУ rate on the date: the hryvnia amount (and its VAT) is
        // unknown (П(С)БО 21 п. 5), and the currency amount is not taken for hryvnias; validation
        // rejects the posting.
        None => {
            doc.header.unset(t.rate);
            doc.header.unset(t.amount_uah);
            doc.header.unset(f.vat_amount);
            doc.header.unset(f.interest_amount);
            doc.header.unset(f.principal_amount);
            return Ok(());
        }
        Some(_) => {
            doc.header.unset(t.rate);
            doc.header.write(t.amount_uah, amount);
        }
    }
    let op = s.op_of(doc)?;
    // «Інша операція» on the settlements of a contract counts as the payment it equals (tr-c-01)
    let as_op = settlement_op(ctx, doc, op)?;
    // saturate: a blank field of a draft counts as zero, as in the form and in the
    // recalculation
    let uah = doc.header.read(t.amount_uah)?.unwrap_or(Amount::ZERO);
    // `vatAmount` is the VAT of the hryvnia amount, the tax figure the posting books (Порядок
    // № 1307 п. 4: the tax in hryvnias); the forms print the VAT of the amount in the currency of
    // the document ([`vat_in_amount`]). The totals are in the currency of the document, like
    // `total`: `vat` is the VAT of the amount, and next to it `vatUah` is the tax in hryvnias
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let vat_uah = vat_of(&rates, doc, as_op, goods.as_ref(), uah)?;
    let vat_cur = vat_of(&rates, doc, as_op, goods.as_ref(), amount)?;
    match (vat_uah, vat_cur) {
        (Some(vat), Some(cur)) => {
            doc.header.write(f.vat_amount, vat);
            if holder.is_foreign() {
                doc.totals.write(totals.vat, cur);
                doc.totals.write(totals.vat_uah, vat);
            } else {
                doc.totals.write(totals.vat, vat);
            }
        }
        _ => {
            doc.header.unset(f.vat_amount);
        }
    }
    doc.totals.write(totals.amount_uah, uah);
    // The interest and the principal of a payment under a financial contract, as the finance module
    // splits it.
    let mut finance_parts = None;
    if let (Some(rate), Some(op)) = (rate, op)
        && op.uses_finance()
        && amount.is_positive()
        && let Some(Some(settled)) = engine::unless_refused(finance_settlement(
            ctx,
            doc,
            op,
            amount,
            &holder,
            rate,
            Some(preview_bound(doc)),
        ))?
    {
        finance_parts = Some((settled.interest.amount(), settled.principal.amount()));
    }
    match finance_parts {
        Some((interest, principal)) => {
            doc.header.write(f.interest_amount, interest);
            doc.header.write(f.principal_amount, principal);
        }
        None => {
            doc.header.unset(f.interest_amount);
            doc.header.unset(f.principal_amount);
        }
    }
    if let (Some(rate), Some(op)) = (rate, as_op)
        && op.side().is_some()
    {
        let bound = preview_bound(doc);
        let org = doc.org;
        let id = doc.id;
        let reader = |f: &DimFilter| {
            key_balance_excluding(
                ctx,
                engine::settlements::REGISTER,
                &org,
                bound,
                f,
                AnyDocRef(id),
            )
        };
        let plan = build_plan(ctx, doc, s, rate, &reader, Some(bound), true);
        if let Some(plan) = engine::unless_refused(plan)? {
            doc.totals.write(totals.debt, plan.debt.uah());
            doc.totals.write(totals.advance, plan.advance.uah());
            if let Some(fx) = &plan.fx {
                doc.totals.write(totals.fx_difference, fx.amount);
            }
        }
    }
    Ok(())
}

/// Why «Без ПДВ» is not a rate of «Ставка ПДВ авансу»: the reason on the disabled option of the
/// field ([`vat_rate_states`]) and in the rejection of the posting (`validate`). A seller who is
/// not a VAT payer has no advance part to tax at all: the program then forces «Без ПДВ» on the
/// whole payment ([`payment_vat_treatment`]) and shows no such field.
pub(super) const ADVANCE_NON_PAYER: &str = "«Без ПДВ» — стан продавця, а не ставка авансу: продавець — платник ПДВ, аванс понад борг оподатковується за ставкою товарів, що будуть поставлені (ст. 180, п. 187.1, 193.1 ПКУ)";

/// «Ставка ПДВ авансу»: the rate of the part of a payment above the debt of the contract, which is
/// an advance for the goods to be supplied (п. 187.1 «а», 201.1 «е», «ж» ПКУ), never the rate of
/// the debt settled. It is a separate field because the recalculation writes the rate of the
/// largest part to «Ставка ПДВ»: with one field for both, a debt of 10 700,00 at 7 % would turn the
/// advance of 6 000,00 into 7 % on the next save (392,52 instead of 1 000,00), and the 7 % that the
/// accountant chose for an advance above a debt at 20 % would become 20 %.
///
/// * the payment settles a debt ([`PaidGoods::settles_debt`]): a blank rate of the advance takes
///   the rate the payment was entered with (for a new payment, the default of «Ставка ПДВ», the
///   basic rate; temporary); a rate already there stays, so the accountant's choice holds through
///   later saves. «Без ПДВ» entered there is not replaced either: the field does not offer it, and
///   posting rejects it with its reason ([`ADVANCE_NON_PAYER`]; a choice that is silently replaced
///   does not hold);
/// * otherwise the money has no part above a debt: the rate of the advance returns to «Ставка ПДВ»
///   while the program does not decide that rate (no goods paid for, no forced rate), and the field
///   is cleared.
///
/// `true` means the rate of the advance differs from the one that `goods` were resolved with:
/// resolve them again.
fn keep_advance_rate(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    goods: Option<&PaidGoods>,
    forced: bool,
) -> Result<bool> {
    let f = MoneyShared::F;
    let used = PaymentRate::advance_code(doc)?;
    let entered = doc.header.read(f.advance_vat_rate)?;
    if goods.is_some_and(PaidGoods::settles_debt) {
        let rate = match entered {
            Some(r) => r,
            None => match PaymentRate::of_doc(doc)?.and_then(PaymentRate::one) {
                Some(r) if r != PaymentVatRate::NonPayer => r,
                // «Кілька ставок» or «Без ПДВ» of a previous save: the basic rate of the date
                _ => {
                    let code = engine::vat::VatRates::on(ctx, doc.date)?.standard()?.code();
                    PaymentVatRate::parse(code).ok_or_else(|| {
                        Error::internal(format!("«{code}» is not a code of a VAT rate"))
                    })?
                }
            },
        };
        doc.header.write(f.advance_vat_rate, rate);
        return Ok(rate.code() != used);
    }
    if let Some(rate) = entered
        && rate != PaymentVatRate::NonPayer
        && goods.is_none()
        && !forced
    {
        take_rate(doc, PaymentRate::One(rate));
    }
    doc.header.unset(f.advance_vat_rate);
    Ok(false)
}

/// The rate for a code from the treatment or from the goods paid for (`""` means several rates).
fn rate_of(code: &str) -> Result<PaymentRate> {
    PaymentRate::of_code(code)
        .ok_or_else(|| Error::internal(format!("«{code}» is not a code of a VAT rate")))
}

/// `fieldStates.cashFlowItem` of a blank «Стаття руху грошових коштів». Posting classifies the
/// money by the operation, the contract and the split of the payment (`posting::cash_flow`, НП(С)БО
/// 1 дод. 3), so the hint says which items it takes, and the empty field does not read as «без
/// статті». The hint names the item of the operation: the plan of the posting ([`build_plan`])
/// reads the settlements beyond one key and is not computed for the form. A chosen item has no
/// hint: it is posted as chosen.
pub(super) fn cash_flow_states(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &Document,
) -> Result<Vec<(String, FieldState)>> {
    let t = MoneyTail::F;
    if !doc.header.blank_at(t.cash_flow_item) {
        return Ok(Vec::new());
    }
    let Some(op) = s.op_of(doc)? else {
        return Ok(Vec::new());
    };
    // The items of the posting plan (the split of the payment by the settlements, a financial
    // contract) need the reads of the posting (the port `DebtSettlement` scans). For an operation
    // with settlements or a financial contract the item of the operation may not be the one the
    // posting takes, and a wrong hint is worse than none, so there is no hint until the totals are
    // read; the posting classifies as before.
    if op.side().is_some() || op.uses_finance() {
        return Ok(Vec::new());
    }
    let mut items: Vec<(Id, String)> = Vec::new();
    if items.is_empty()
        && let Some(item) = crate::documents::common::seeded_ref::<engine::kinds::CashFlowItem>(
            ctx,
            op.cash_flow(),
        )?
    {
        items.push((item.id(), String::new()));
    }
    let names = items
        .iter()
        .map(|(id, content)| {
            let name = ctx.repr(&id.to_string())?;
            Ok(if items.len() > 1 && !content.is_empty() {
                format!("«{name}» ({})", lower_first(content))
            } else {
                format!("«{name}»")
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let hint = match names.as_slice() {
        [] => return Ok(Vec::new()),
        [one] => format!("Не обрано — проведення візьме статтю за видом операції: {one}"),
        many => format!(
            "Не обрано — проведення візьме статті за видом операції і договором: {}",
            many.join(", ")
        ),
    };
    Ok(vec![(
        t.cash_flow_item.name().to_string(),
        FieldState::default().with_hint(hint),
    )])
}

/// Makes the cash-flow item follow the operation the accountant chooses. An item that the operation
/// alone decides ([`Op::fixed_cash_flow`]) is filled in. An item that the form filled for the
/// previous operation (the default item of any operation of the type) gives way to the new one, or
/// to a blank field where the posting decides. An item the accountant chose stays.
pub(super) fn follow_operation_item(
    ctx: &dyn engine::BoundedReads,
    s: &MoneyDocSpec,
    doc: &mut Document,
    changed: &[String],
) -> Result<()> {
    let t = MoneyTail::F;
    if !changed.iter().any(|c| c == "operation") {
        return Ok(());
    }
    let Some(op) = s.op_of(doc)? else {
        return Ok(());
    };
    let current: Option<Ref<engine::kinds::CashFlowItem>> = doc.header.read(t.cash_flow_item)?;
    if let Some(current) = current {
        let code = ctx.catalog_item_opt(&current.id())?.map(|i| i.code);
        let filled_by_form = code.is_some_and(|code| {
            s.ops
                .iter()
                .any(|o| o.cash_flow() == code || o.advance_cash_flow() == code)
        });
        if !filled_by_form {
            return Ok(());
        }
    }
    match op.fixed_cash_flow() {
        Some(_) => fill_fixed_item(ctx, doc, op)?,
        None => doc.header.unset(t.cash_flow_item),
    }
    Ok(())
}

/// Puts the item that the operation alone decides ([`Op::fixed_cash_flow`]) into «Стаття руху
/// грошових коштів», as choosing the operation on the form does ([`follow_operation_item`]). The
/// factories «на підставі» that set such an operation call it too: a payment of dividends on a
/// decision of the participants, an issue or a return of money on an advance report. For another
/// operation the field stays.
pub(super) fn fill_fixed_item(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    op: Op,
) -> Result<()> {
    let t = MoneyTail::F;
    let Some(code) = op.fixed_cash_flow() else {
        return Ok(());
    };
    match crate::documents::common::seeded_ref::<engine::kinds::CashFlowItem>(ctx, code)? {
        Some(item) => doc.header.write(t.cash_flow_item, item),
        None => doc.header.unset(t.cash_flow_item),
    }
    Ok(())
}

/// The rule for «Договір» of a payment that refers to an invoice for payment: the contract of the
/// invoice of the same buyer (the deal of the payment is that of the invoice), until the accountant
/// chooses another (a payment of the invoice under a commission contract).
pub const INVOICE_CONTRACT_RULE: &str = "cash.invoiceContract";

/// [`INVOICE_CONTRACT_RULE`] for the form of `scope`.
pub(crate) fn derive_invoice_contract(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let f = MoneyShared::F;
    let Some(invoice) = scope.id(super::INVOICE_FIELD) else {
        return Ok(None);
    };
    let Some(invoice) = ctx.document_opt(&invoice)? else {
        return Ok(None);
    };
    let deal = engine::cash::PaidDealView::F;
    let counterparty = scope.value(f.counterparty).and_then(Value::as_str);
    // The invoice is a stored document: a damaged value is an error naming it.
    let of_invoice = invoice.header.read(deal.counterparty)?;
    if of_invoice.map(|c| c.id().to_string()).as_deref() != counterparty {
        return Ok(None);
    }
    Ok(invoice
        .header
        .read(deal.contract)?
        .map(|c| engine::typed::FieldValue::write_value(&c)))
}
