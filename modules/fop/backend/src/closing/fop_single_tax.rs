//! Step 64 `fop.single_tax` «Нарахування єдиного податку»: Дт 949 Кт 641. The fixed tax and the 15
//! % of groups 1–2 are accrued monthly, the tax of the 3rd group in the last month of the quarter.

use engine::acc;
use engine::format;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use kernel::OnDate;

use super::{accrual, date, ids, single_in};
use crate::domain::calendar;
use crate::domain::decl_period::DeclPeriod;
use crate::model::policy::{FopPolicy, SingleTaxExpenseAccount};
use crate::model::rates::YearRates;
use crate::model::status::{Group, ThirdGroupRate, Timeline};
use crate::model::taxes::{FopExpense, FopTax};
use crate::queries::{declaration, fixed_month, prior_refunds};

pub struct SingleTaxStep;

/// The tax code, the debit account and the expense item of the single tax: 949 (for a legal entity,
/// НП(С)БО 25 розд. II п. 5.8; Інструкція № 291 рах. 98 names no single tax).
fn expense_side(
    ctx: &ReadCtx<'_>,
    org: &Id,
    legal: bool,
    period: Period,
) -> Result<(FopTax, &'static str, Option<FopExpense>)> {
    Ok(if legal {
        let policy = FopPolicy::of(ctx, org, period.last_day())?;
        match policy.single_tax_expense_account {
            SingleTaxExpenseAccount::Other949 => {
                (FopTax::SingleTaxLegal, "949", Some(FopExpense::SingleTax))
            }
        }
    } else {
        (FopTax::SingleTaxFop, "949", Some(FopExpense::SingleTax))
    })
}

/// The tax of the 3rd group without the 15 % of groups 1–2 (those are accrued monthly):
/// `round(07 × 15 %) + 10 + 11`; for a legal entity, row 08 of J0103509 (06 + 07).
fn g3_tax(d: &declaration::Declaration, rates: &YearRates) -> Amount {
    d.g3_tax(rates)
}

impl ClosingStep for SingleTaxStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.single_tax"
    }
    fn label(&self) -> &str {
        "Нарахування єдиного податку"
    }
    fn order(&self) -> u32 {
        64
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        const { &[acc::OTHER_OPERATING_EXPENSE_ITEMS.code()] }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        let t = Timeline::load(&ctx, org)?;
        // A refund of an advance of an earlier tax period changes the tax of that period, whatever
        // the status of this month.
        let prior = prior_refunds::prior_adjustments(&ctx, org, &t, period)?;
        if !single_in(&t, period) && prior.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let legal =
            crate::model::status::org_kind(&ctx, org)? == engine::core_catalogs::OrgKind::Legal;
        let mut out = StepOutcome::default();
        if !prior.is_empty() {
            let (tax_code, dr, item) = expense_side(&ctx, org, legal, period)?;
            let (tax_id, item_id) = ids(cx, tax_code, FopExpense::SingleTax)?;
            for a in &prior {
                out.diagnostics.push(
                    Notice::new(FopNotice::RefundPriorPeriod, prior_refunds::message(a)).into(),
                );
                if !a.single_tax.is_zero() {
                    accrual(
                        &mut out,
                        dr,
                        item.map(|_| item_id),
                        &tax_id,
                        a.single_tax,
                        format!(
                            "Зміна єдиного податку за {} — повернення авансу покупцю (уточнююча декларація)",
                            a.declarations.join(", ")
                        ),
                    );
                }
            }
        }
        if !single_in(&t, period) {
            return Ok(out);
        }
        // 3 % without VAT is in force beyond the window of its cancellation: the payer had to move
        // to 5 % or to the general system (пп. 5 п. 293.8 ПКУ).
        if let Some(o) = engine::tax_profile::status_doc::overdue_rate3(
            &ctx,
            org,
            period.first_day(),
            period.last_day(),
        )? {
            out.diagnostics.push(o.notice(&ctx)?.into());
        }
        // A repeated run of this month's closing sees the data of the month: refunds recorded later
        // go to their own months.
        let known = period.last_day();
        if !legal
            && let Some(f) = fixed_month::fixed_month_as_of(&ctx, org, &t, period, Some(known))?
                // A month the closing closes is kept by the books: never before their start.
                .or_before_start(|_| None)
        {
            let (tax_id, item) = ids(cx, FopTax::SingleTaxFop, FopExpense::SingleTax)?;
            if let Some(h) = &f.holiday {
                let why = if h == "ILLNESS" {
                    "звільнення за хворобою"
                } else {
                    "звільнення на час відпустки"
                };
                out.diagnostics.push(
                    Notice::new(
                        FopNotice::TaxHolidayMonth,
                        format!(
                            "{} — {why} (п. 295.5 ПКУ): єдиний податок не нараховано",
                            period.label_ua()
                        ),
                    )
                    .into(),
                );
            }
            if let Some(e) = &f.tax_exempt {
                let why = match e {
                    fixed_month::TaxExempt::Mobilized => {
                        "військова служба під час мобілізації (п. 25 підрозд. 10 розд. XX ПКУ)"
                    }
                    fixed_month::TaxExempt::CombatTerritory => {
                        "територія бойових дій або тимчасової окупації (п. 11 підрозд. 8 розд. XX ПКУ)"
                    }
                    fixed_month::TaxExempt::FirstPeriod => {
                        "місяць державної реєстрації, перший податковий період — з наступного місяця (п. 294.4 ПКУ)"
                    }
                };
                out.diagnostics.push(
                    Notice::new(
                        FopNotice::SingleTaxExempt,
                        format!(
                            "{} — {why}: єдиний податок не нараховано",
                            period.label_ua()
                        ),
                    )
                    .into(),
                );
            }
            accrual(
                &mut out,
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                Some(item),
                &tax_id,
                f.single_tax,
                format!("Єдиний податок групи {} за {}", f.group, period.label_ua()),
            );
            accrual(
                &mut out,
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                Some(item),
                &tax_id,
                f.excess_tax,
                format!(
                    "Єдиний податок 15 % з доходу понад ліміт за {}",
                    period.label_ua()
                ),
            );
        }
        // п. 9 підрозд. 8 розд. XX ПКУ: a month of the 2 % regime is a separate tax period
        // (пп. 9.6), so the tax is for the month, not for the quarter.
        let martial_now = t
            .single_on(period.last_day())
            .map(OnDate::into_value)
            .is_some_and(|s| s.rate == Some(ThirdGroupRate::Two));
        if martial_now
            && let Some((income, rate, tax)) = declaration::martial_month(&ctx, org, &t, period)?
        {
            let (tax_code, dr, item) = expense_side(&ctx, org, legal, period)?;
            let (tax_id, item_id) = ids(cx, tax_code, FopExpense::SingleTax)?;
            accrual(
                &mut out,
                dr,
                item.map(|_| item_id),
                &tax_id,
                tax,
                format!(
                    "Єдиний податок третьої групи за ставкою {} (п. 9 підрозд. 8 розд. XX ПКУ) за {}: дохід {} грн",
                    rate.format_ua(),
                    period.label_ua(),
                    format::amount(income)
                ),
            );
        }
        let quarter = t.periods(period.quarter_start().first_day(), period.last_day());
        let in_g3 = quarter.iter().any(|(_, _, s)| s.group == Some(Group::G3));
        // A quarter wholly under the 2 % regime has no quarterly declaration.
        let all_martial = quarter
            .iter()
            .all(|(_, _, s)| s.rate == Some(ThirdGroupRate::Two));
        if let Some(dp) = DeclPeriod::of_month(period.month()).filter(|_| in_g3 && !all_martial) {
            let rates = YearRates::load(&ctx, period.year_of())?;
            let now = declaration::declaration_as_of(&ctx, org, period.year_of(), dp, known)?;
            let prev = match dp.prev() {
                Some(p) => g3_tax(
                    &declaration::declaration_as_of(&ctx, org, period.year_of(), p, known)?,
                    &rates,
                ),
                None => Amount::ZERO,
            };
            // The tax that the previous program accrued for the months of the starting quarter
            // before the start (the opening balance of 641) is not accrued again.
            let before = crate::queries::opening::of_year(&ctx, org, period.year_of())?
                // saturate: no opening data — nothing accrued before the start
                .map_or(Amount::ZERO, |o| o.accrued_before_start(period).0);
            let amount = g3_tax(&now, &rates) - prev - before;
            let (tax_code, dr, item) = expense_side(&ctx, org, legal, period)?;
            let (tax_id, item_id) = ids(cx, tax_code, FopExpense::SingleTax)?;
            accrual(
                &mut out,
                dr,
                item.map(|_| item_id),
                &tax_id,
                amount,
                format!(
                    "Єдиний податок групи 3 за {}",
                    dp.quarter_label(period.year_of())
                ),
            );
            let count = crate::model::policy::payment_count(&ctx, org, period.last_day())?;
            let cal = engine::calendar::NormCalendar::load(&ctx)?;
            let dl = calendar::quarterly(&cal, period.last_day(), count)?;
            out.diagnostics.push(Diagnostic::from(Notice::new(
                FopNotice::SingleTaxDue,
                format!(
                    "Єдиний податок до сплати за {}: {} грн. Декларацію подати до {}, податок сплатити до {}",
                    dp.quarter_label(period.year_of()),
                    format::amount(amount),
                    date(dl.submit),
                    date(dl.pay)
                ),
            )));
        }
        if out.movements.is_empty() && out.diagnostics.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        Ok(out)
    }
}
