//! The appendices АВ (J0111630, the advance payment of the profit tax on dividends paid, line 20
//! АВ) and ЗП (J0111430, the decrease of the tax, line 16 ЗП) of the profit tax return J0100130
//! (ПКУ пп. 57.1-1.2; наказ № 897 у ред. № 101). Their values come from the dividends paid (the
//! port `DividendPayments`) and the register `closing.dividend_advance`; their forms are in the
//! package of the return ([`crate::regforms::j0100130`]).

use crate::rules::notices::ClosingFormNotice;
use engine::notice::Notice;
use engine::prelude::*;
use kernel::Percent;
use regforms::forms::{self as form, Dec0, Fixed};
use regforms::{Check, FieldSpec, Filled, FormPackage};
use serde::Serialize;

use crate::extensions::dividend_payment::{Payment, not_computed};
use crate::regforms::j0100130::{ReturnValues, rate_percent};
use crate::registers::dividend_advance::{AdvanceOp, Turnovers, turnovers};

/// Code of the appendix АВ (the advance payment of the profit tax on the dividends paid, line
/// 20 АВ; ПКУ пп. 57.1-1.2).
pub const J0111630: &str = "J0111630";
/// Code of the appendix ЗП (the decrease of the tax, line 16 ЗП: the advance payments credited,
/// абз. 4, 5 пп. 57.1-1.2).
pub const J0111430: &str = "J0111430";

/// The appendix АВ in whole hryvnias (наказ № 897, додаток АВ): line 1 — the dividends paid in the
/// period (from 1 January), 1.1 — those of them paid to individuals (пп. 57.1-1.3), 4 — the excess
/// of the dividends over the object of taxation of the year they are paid for (all the dividends
/// when its tax is not paid, виноска 1), 5 = min(1 − 1.1; 4), 6 = 5 × the rate (into line 20 АВ).
/// The program does not keep lines 1.2–1.5, 2, 3 (ІСІ, the exempt profit, the state enterprises, a
/// parent company; `engine/docs/help/13-profit-tax.md`, «Обмеження»).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AvValues {
    pub r1: Dec0,
    pub r11: Dec0,
    pub r4: Dec0,
    pub r5: Dec0,
    pub r6: Dec0,
    /// The dividends paid to the participants the advance is levied from by payments without the
    /// object of the year of the profit (a payment with the field blank, a manual operation) or
    /// without a decision when the debt on 671 does not tell its dividends: no advance can be computed from them — the warning of the appendix, not a line of it.
    #[serde(skip)]
    pub without_object: Amount,
}

/// The appendix ЗП in whole hryvnias (наказ № 897, додаток ЗП): 16.2 — the advance of the period
/// (line 6 АВ), 16.3 — the advances of past years not yet credited (16.4.2 of the return of the
/// previous year), 16.4 = 16.2 + 16.3, 16.4.1 — credited against the tax of the period (not above
/// it: абз. 4, 5 пп. 57.1-1.2; примітка 2 до рядка 16.5 — 06 + 06.1 КІК), 16.4.2 = 16.4 − 16.4.1 —
/// carried to the next periods; 16 = 16.1 + 16.4.1 + 16.5 (16.1, the tax paid abroad, and 16.5, the
/// advances of п. 141.13, 141.14, are not kept).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZpValues {
    pub r0162: Dec0,
    pub r0163: Dec0,
    pub r0164: Dec0,
    pub r01641: Dec0,
    pub r01642: Dec0,
    pub r016: Dec0,
}

/// The appendices АВ and ЗП of the return for the period ending with `period` (ПКУ пп. 57.1-1.2;
/// наказ № 897): the dividends paid from 1 January, from the port `DividendPayments` (line 1, of
/// them to individuals — 1.1), the excess and the base of the advances accrued by the payments (the
/// register `closing.dividend_advance`, lines 4, 5 — not above 1 − 1.1), line 6 = 5 × the rate; ЗП:
/// 16.2 = 6 АВ, 16.3 — the advances accrued before the year less those credited (`CREDITED` of the
/// closing of the previous years), 16.4.1 — not above `tax` (06 + 06.1 КІК). `None` for АВ if there
/// are no dividends paid and no advance (the appendix АВ is not filed), for ЗП if there is no
/// advance to credit.
pub fn dividend_advance_values(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    tax: Dec0,
    rate: Percent,
) -> Result<(Option<AvValues>, Option<ZpValues>)> {
    let from = period.year_start().first_day();
    let to = period.last_day();
    let (mut paid, mut individuals) = (Amount::ZERO, Amount::ZERO);
    let mut without_object = Amount::ZERO;
    if let Some(port) = ctx.port::<dyn engine::ports::DividendPayments>() {
        let object = crate::extensions::dividend_payment::DividendAdvanceFields::F
            .profit_tax_object
            .name();
        for p in port.payments(ctx, org, from, to)? {
            paid += p.gross;
            if let Some(cp) = p.counterparty
                && crate::extensions::dividend_payment::natural_person(ctx, &cp)?
            {
                individuals += p.gross;
            } else {
                let blank = ctx
                    .document(&p.payment)?
                    .header
                    .get(object)
                    .is_none_or(Value::is_null);
                // Paid with the object, but the debt on 671 does not tell the dividends of the
                // decision.
                let unknown = match p.counterparty {
                    Some(counterparty) if !blank => not_computed(
                        ctx,
                        &Payment {
                            id: p.payment,
                            org: *org,
                            date: p.date,
                            counterparty,
                        },
                    )?
                    .is_some(),
                    _ => false,
                };
                if blank || unknown {
                    without_object += p.gross;
                }
            }
        }
    }
    let year = turnovers(ctx, org, Some(from), to)?;
    let of = |m: &Turnovers, op: AdvanceOp| match m.get(op.code()) {
        Some(t) => *t,
        // No movement of the operation.
        None => (Amount::ZERO, Amount::ZERO, Amount::ZERO),
    };
    let (_, excess, _) = of(&year, AdvanceOp::Accrued);
    let av = if paid.is_zero() && excess.is_zero() {
        None
    } else {
        let r1 = Dec0::round_uah(paid.decimal());
        let r11 = Dec0::round_uah(individuals.decimal());
        let r4 = Dec0::round_uah(excess.decimal());
        let r5 = (r1 - r11).max(Dec0::ZERO).min(r4);
        Some(AvValues {
            r1,
            r11,
            r4,
            r5,
            r6: Dec0::round_uah(r5.decimal() * rate.fraction()),
            without_object,
        })
    };
    // The advances of the past years not credited yet (16.3 = 16.4.2 of the previous year).
    let before = match from.pred_opt() {
        Some(last) => turnovers(ctx, org, None, last)?,
        None => Turnovers::new(),
    };
    let carried = Dec0::round_uah(
        (of(&before, AdvanceOp::Accrued).0 - of(&before, AdvanceOp::Credited).0)
            .max_of(Amount::ZERO)
            .decimal(),
    );
    let r0162 = match &av {
        Some(a) => a.r6,
        None => Dec0::ZERO,
    };
    let r0164 = r0162 + carried;
    let zp = if r0164.is_zero() {
        None
    } else {
        let r01641 = r0164.min(tax.max(Dec0::ZERO));
        Some(ZpValues {
            r0162,
            r0163: carried,
            r0164,
            r01641,
            r01642: r0164 - r01641,
            r016: r01641,
        })
    };
    Ok((av, zp))
}

/// The appendices АВ (J0111630) and ЗП (J0111430) of the advance payment on the dividends (gap
/// А3).
pub(crate) fn with_advance_annexes(mut filled: Filled, v: &ReturnValues, rate: Percent) -> Filled {
    if let Some(a) = &v.av {
        // Warns when participants on whose dividends the advance is levied were paid, no advance is
        // accrued, and some of those dividends were paid without the object of the year or by a
        // manual operation: then the excess over the object is unknown. For dividends paid with the
        // object and within it, line 4 is rightly zero (абз. 2 пп. 57.1-1.2), so there is no
        // warning.
        if a.r4.is_zero() && a.without_object.is_positive() {
            filled = filled.notice(Notice::new(ClosingFormNotice::AdvanceWithoutAdvance, format!(
                "Додаток АВ: у періоді виплачено дивіденди {} (крім фізичних осіб), але авансового внеску з них не нараховано — виплата без «Об'єкта оподаткування року прибутку», без проведеного рішення про дивіденди чи ручною операцією. Перевірте рядки 4–6 додатка АВ (пп. 57.1-1.2 ПКУ)",
                crate::domain::format::money(a.without_object)
            )));
        }
        filled = filled.annex(form::J0111630 {
            R001G3: uah(a.r1),
            R011G3: uah(a.r11),
            R004G3: uah(a.r4),
            R005G3: uah(a.r5),
            R006G1: Fixed::exact(rate_percent(rate)),
            R006G3: uah(a.r6),
            ..Default::default()
        });
    }
    if let Some(z) = &v.zp {
        filled = filled.annex(form::J0111430 {
            R016G3: uah(z.r016),
            R0162G3: uah(z.r0162),
            R0163G3: uah(z.r0163),
            R0164G3: uah(z.r0164),
            R01641G3: uah(z.r01641),
            R01642G3: uah(z.r01642),
            ..Default::default()
        });
    }
    filled
}

/// A line in whole hryvnias (`DGdecimal0`; the values are whole hryvnias already).
fn uah(v: Dec0) -> Option<Dec0> {
    Some(v)
}

/// The package of the return with the appendices АВ and ЗП: their forms, the lines 16 ЗП, 20 АВ,
/// 21, 22 in the view and the control ratios of the form.
pub(crate) fn with_advance_package(p: FormPackage) -> FormPackage {
    p.annex(J0111630)
        .annex(J0111430)
        .field(FieldSpec::new(
            "R016G3",
            "16 ЗП",
            "Зменшення нарахованої суми податку (авансові внески при виплаті дивідендів)",
        ))
        .field(FieldSpec::new(
            "R020G3",
            "20 АВ",
            "Авансовий внесок при виплаті дивідендів за звітний період",
        ))
        .field(FieldSpec::new(
            "R021G3",
            "21",
            "Авансовий внесок попереднього звітного періоду",
        ))
        .field(FieldSpec::new(
            "R022G3",
            "22",
            "Авансовий внесок, нарахований за останній звітний період",
        ))
        .check(Check::new(
            "R016G3 = J0111430.R016G3",
            "Рядок 16 ЗП = рядок 16 додатка ЗП",
        ))
        .check(Check::new(
            "J0111430.R0164G3 = J0111430.R0162G3 + J0111430.R0163G3",
            "Рядок 16.4 ЗП = рядок 16.2 + рядок 16.3",
        ))
        .check(Check::new(
            "J0111430.R01642G3 = J0111430.R0164G3 - J0111430.R01641G3",
            "Рядок 16.4.2 ЗП = рядок 16.4 − рядок 16.4.1",
        ))
        .check(Check::new(
            "J0111430.R0162G3 = J0111630.R006G3",
            "Рядок 16.2 ЗП = рядок 6 додатка АВ",
        ))
        .check(Check::new(
            "R020G3 = J0111630.R006G3",
            "Рядок 20 АВ = рядок 6 додатка АВ",
        ))
        .check(Check::new(
            "R022G3 = R020G3 - R021G3",
            "Рядок 22 = рядок 20 АВ − рядок 21",
        ))
        .check(Check::new(
            "J0111630.R006G3 = round(J0111630.R005G3 * J0111630.R006G1 / 100, 0)",
            "Рядок 6 додатка АВ = рядок 5 × ставка / 100",
        ))
}
