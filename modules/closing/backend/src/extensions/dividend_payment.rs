//! The advance payment of the profit tax on a payment of dividends (ПКУ пп. 57.1-1.2–57.1-1.8): the
//! extension of every payment of dividends from a bank account and from the cash desk
//! (`ByCap<DividendPaymentBank>`, `ByCap<DividendPaymentCash>`).
//!
//! * The issuer, a payer of the profit tax that decides to pay dividends, «нараховує та вносить до
//!   бюджету авансовий внесок із податку на прибуток» before or with the payment (абз. 1, 3
//!   пп. 57.1-1.2). A payer of the single tax (абз. 7) and a resident of Дія Сіті on the special
//!   conditions (пп. 57.1-1.8) do not pay it, and there is no advance from the dividends to
//!   individuals (пп. 57.1-1.3).
//! * The base: the excess of the dividends «що підлягають виплаті» over the object of the year
//!   whose profit is distributed, if the tax of that year is paid; otherwise the whole dividends
//!   (абз. 2). It is taken within the dividends to the participants on whose dividends the advance
//!   is levied (додаток АВ, рядки 4, 5). The rate is the base rate of ст. 136
//!   (`closing.profit_tax_rate`; Закон № 3474-IX from 08.12.2023 changed only the words, 18 % for a
//!   non-financial company).
//! * A provisional decision: the excess is computed per decision, and the whole advance of the
//!   decision falls on the first payment to a participant on whose dividends it is levied, never
//!   later than the form requires.
//! * The object of the year is a field of the payment (line 04 of the return of that year); the tax
//!   of the year counts as paid when no profit tax is owed on 641 at the start of the day of the
//!   payment.
//! * The advance appears as a warning on the payment (the amount, how it is made up, the norm): an
//!   extension writes no computed field into a document (`fill` is for cards only), and the advance
//!   itself is paid by the document «Сплата податків і зборів» of the kind
//!   [`super::tax_payment::TaxPaymentKind::DividendAdvance`]. Posting the payment of dividends
//!   records the accrued advance in the register `closing.dividend_advance` (the appendices АВ and
//!   ЗП of the return, the rule of the payment on time).

use engine::meta::Condition;
use std::marker::PhantomData;

use crate::rules::notices::ClosingDocNotice;
use engine::extension::{Anchor, Checks, Draft, Extension, Moves, Phase, Read, RegisterKey};
use engine::kinds::Tax;
use engine::notice::Notice;
use engine::ports::{DividendPaymentOp, DividendPaymentView};
use engine::prelude::*;
use engine::typed::{ByCap, CapKind, CapSource, DocFields, Kind, NoTables, RegisterRecord};
use kernel::{Percent, Rounding};

use crate::domain::format::money;
use crate::model::norms::PROFIT_TAX_RATE;
use crate::registers::dividend_advance::{AdvanceOp, DividendAdvanceRecord};

/// The extension on the payments of dividends of the capability `C` (a bank account, the cash
/// desk): its fields are [`DividendAdvanceFields`].
pub struct DividendAdvanceOnPayment<C>(PhantomData<fn() -> C>);

/// The module's fields on a payment of dividends.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DividendAdvanceFields {
    #[field(
        label = "Об'єкт оподаткування року прибутку",
        hint = "Рядок 04 декларації з податку на прибуток за рік, прибуток якого розподіляють (пп. 57.1-1.2 ПКУ)",
        visible_when(Condition::field_in(
            DividendPaymentView::F.operation,
            &[DividendPaymentOp::DividendPayment.code()]
        ))
    )]
    pub profit_tax_object: Option<Amount>,
}

/// The advance of a payment and how it is made up.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Advance {
    /// The dividends of the decision.
    dividends: Amount,
    /// The part of them that goes to the participants on whose dividends the advance is levied.
    levied: Amount,
    object: Amount,
    paid: bool,
    rate: Percent,
    /// The excess of the decision's dividends over the object (all the dividends when the year's
    /// tax is not paid; line 4 АВ).
    excess: Amount,
    /// The dividends the advance is levied from (line 5 АВ).
    base: Amount,
    /// The advance of the decision.
    of_decision: Amount,
    /// The part of it that falls on this payment.
    amount: Amount,
}

/// Whether a counterparty is a natural person (a ФОП or an individual: пп. 57.1-1.3 «фізичним
/// особам»).
pub(crate) fn natural_person(r: &dyn engine::BoundedReads, cp: &Id) -> Result<bool> {
    let Some(c) = r.catalog_item_opt(cp)? else {
        return Ok(false);
    };
    Ok(c.data_draft::<engine::core_catalogs::CounterpartyData>()
        .strict()?
        .kind
        .is_some_and(|k| k.is_natural_person()))
}

/// The advance of the payment. `None` if none is due (another operation, an exception) or the
/// object of the year is not entered.
fn advance(
    r: &dyn PostingReads,
    on: &CapSource<DividendPaymentView>,
    object: Option<Amount>,
) -> Result<Option<Advance>> {
    if on.view.operation != Some(DividendPaymentOp::DividendPayment) {
        return Ok(None);
    }
    let Some(cp) = on.view.counterparty else {
        return Ok(None);
    };
    let (org, date) = (on.doc.org, on.doc.date);
    let profile = r.tax_profile(&org, date)?;
    // абз. 7 пп. 57.1-1.2: not a payer of the single tax; пп. 57.1-1.8: Дія Сіті special
    if !profile.tax_system.is_general() || profile.regime.special_resident() {
        return Ok(None);
    }
    let Some(port) = r.port::<dyn engine::ports::DividendPayments>() else {
        return Ok(None);
    };
    let rows = port.decisions(r, &org, date)?;
    // The decision: the latest posted one that names the participant.
    let Some((decision, decided)) = rows
        .iter()
        .filter(|d| d.counterparty == cp.id())
        .max_by_key(|d| d.date)
        .map(|d| (d.decision, d.date))
    else {
        return Ok(None);
    };
    let mut dividends = Amount::ZERO;
    let mut levied = Amount::ZERO;
    let mut legal: Vec<Id> = Vec::new();
    for d in rows.iter().filter(|d| d.decision == decision) {
        dividends += d.amount;
        if !natural_person(r, &d.counterparty)? {
            levied += d.amount;
            legal.push(d.counterparty);
        }
    }
    // пп. 57.1-1.3: not from the dividends to individuals
    if !legal.contains(&cp.id()) {
        return Ok(Some(Advance {
            dividends,
            levied,
            object: Amount::ZERO,
            paid: false,
            rate: Percent::ZERO,
            excess: Amount::ZERO,
            base: Amount::ZERO,
            of_decision: Amount::ZERO,
            amount: Amount::ZERO,
        }));
    }
    let Some(object) = object else {
        return Ok(None);
    };
    // Reads the profit tax owed on 641 at the start of the payment day.
    let tax = r.require_catalog_by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
    let owed = -r.account_net(
        &org,
        &AccountQuery::new(engine::acc::TAXES.code()).sub(0, tax.id),
        MomentBound::start_of_day(date),
    )?;
    let paid = !owed.is_positive();
    let excess = if paid {
        (dividends - object).max_of(Amount::ZERO)
    } else {
        dividends
    };
    let rate = PROFIT_TAX_RATE.on(r, date)?;
    let base = excess.min_of(levied);
    let of_decision = base.percent(rate, Rounding::Kopeck);
    // TEMPORARY: the whole advance on the first payment to a participant it is levied from
    let earlier = port
        .payments(r, &org, decided, date)?
        .into_iter()
        .any(|p| p.payment != on.doc.id && p.counterparty.is_some_and(|c| legal.contains(&c)));
    Ok(Some(Advance {
        dividends,
        levied,
        object,
        paid,
        rate,
        excess,
        base,
        of_decision,
        amount: if earlier { Amount::ZERO } else { of_decision },
    }))
}

impl<C: CapKind<View = DividendPaymentView>> Extension for DividendAdvanceOnPayment<C> {
    type On = ByCap<C>;
    type Fields = DividendAdvanceFields;
    type Tables = NoTables;
    const ANCHOR: Anchor = Anchor::After(DividendPaymentView::F.amount.name());
    const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<DividendAdvanceRecord>()];

    /// Warns that the object is not entered (reads the payment and the card of its counterparty
    /// alone). With the object entered, [`advance`] is `None` for a legal person on the general
    /// system only if no posted decision names the participant, so the warning reads no decision.
    fn check(
        r: &dyn engine::BoundedReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Edit || on.view.operation != Some(DividendPaymentOp::DividendPayment) {
            return Ok(());
        }
        let f = DividendAdvanceFields::F;
        if ext.profit_tax_object.is_none()
            && let Some(cp) = on.view.counterparty
            && !natural_person(r, &cp.id())?
        {
            let profile = r.tax_profile(&on.doc.org, on.doc.date)?;
            if profile.tax_system.is_general() && !profile.regime.special_resident() {
                out.notice(Notice::new(
                    ClosingDocNotice::DividendProfitObjectMissing,
                    "Вкажіть об'єкт оподаткування року, прибуток якого розподіляють (рядок 04 декларації): з перевищення над ним рахують авансовий внесок з податку на прибуток (пп. 57.1-1.2 ПКУ)",
                ).at(f.profit_tax_object.name()));
            }
        }
        Ok(())
    }

    /// Warns that the advance is due. It reads the decisions and the earlier payments of the
    /// dividends (other documents), so the warning appears on posting, not in the form.
    fn check_books(
        r: &dyn PostingReads,
        on: &Read<Self>,
        ext: &Draft<Self>,
        phase: Phase,
        out: &mut Checks<Self>,
    ) -> Result<()> {
        if phase != Phase::Commit
            || on.view.operation != Some(DividendPaymentOp::DividendPayment)
            || ext.profit_tax_object.is_none()
        {
            return Ok(());
        }
        let f = DividendAdvanceFields::F;
        if let Some(a) = advance(r, on, ext.profit_tax_object)?
            && a.amount.is_positive()
        {
            let base = if a.paid {
                format!(
                    "(дивіденди {} − об'єкт оподаткування року {})",
                    money(a.dividends),
                    money(a.object)
                )
            } else {
                format!(
                    "(податок за рік не сплачено — уся сума дивідендів {})",
                    money(a.dividends)
                )
            };
            out.notice(Notice::new(
                ClosingDocNotice::DividendAdvanceDue,
                format!(
                    "Авансовий внесок з податку на прибуток при виплаті дивідендів — {}: {base} × {}, у межах дивідендів юридичним особам {}. Сплатіть до або одночасно з виплатою (пп. 57.1-1.2 ПКУ)",
                    money(a.amount),
                    a.rate.format_ua(),
                    money(a.levied)
                ),
            ).at(f.profit_tax_object.name()));
        }
        Ok(())
    }

    /// Posting: records in the register the advance accrued by this payment (the appendix АВ, the
    /// rule of the payment on time).
    fn contribute(
        r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        if let Some(a) = advance(r, on, ext.profit_tax_object)?
            && a.amount.is_positive()
        {
            out.movement(
                DividendAdvanceRecord {
                    operation: AdvanceOp::Accrued,
                    amount: a.amount,
                    excess: a.excess,
                    base: a.base,
                }
                .receipt(),
            )?;
        }
        Ok(())
    }
}
