//! Step 65 `fop.military_levy` «Нарахування військового збору (ЄП)»: Дт 949 Кт 642. The ВЗ of
//! groups 1–2 is accrued monthly; the 1 % of the 3rd group's income (a FOP and a legal entity) is
//! accrued in the last month of the quarter (п. 16¹ підрозд. 10 розд. XX ПКУ).

use crate::model::taxes::{FopExpense, FopTax};
use engine::acc;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;

use super::{accrual, ids, single_in};
use crate::domain::decl_period::DeclPeriod;
use crate::model::status::{Group, Timeline};
use crate::queries::fixed_month::LevyExempt;
use crate::queries::{declaration, fixed_month, prior_refunds};
use crate::registers::fop_holiday::HolidayKind;

pub struct MilitaryLevyStep;

impl ClosingStep for MilitaryLevyStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.military_levy"
    }
    fn label(&self) -> &str {
        "Нарахування військового збору (ЄП)"
    }
    fn order(&self) -> u32 {
        65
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
        // A refund of an advance of an earlier tax period changes the 3rd group's levy of that
        // period (the message is in the single tax step).
        let prior = prior_refunds::prior_adjustments(&ctx, org, &t, period)?;
        let prior_levy = prior.iter().any(|a| !a.military_levy.is_zero());
        if !single_in(&t, period) && !prior_levy {
            return Ok(StepOutcome::skipped());
        }
        // юрособа 3 групи — платник ВЗ з 01.01.2025 (пп. 3 пп. 1.1 п. 16¹ підрозд. 10 розд. XX
        // ПКУ); 1–2 груп і фіксованого ВЗ у неї немає
        let legal =
            crate::model::status::org_kind(&ctx, org)? == engine::core_catalogs::OrgKind::Legal;
        let (tax_id, item) = if legal {
            ids(cx, FopTax::MilitaryLevyLegal, FopExpense::LegalMilitaryLevy)?
        } else {
            ids(cx, FopTax::MilitaryLevyFop, FopExpense::FopMilitaryLevy)?
        };
        let mut out = StepOutcome::default();
        for a in prior.iter().filter(|a| !a.military_levy.is_zero()) {
            accrual(
                &mut out,
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                Some(item),
                &tax_id,
                a.military_levy,
                format!(
                    "Зміна військового збору за {} — повернення авансу покупцю (уточнююча декларація)",
                    a.declarations.join(", ")
                ),
            );
        }
        if !single_in(&t, period) {
            return Ok(out);
        }
        if !legal
            && let Some(f) = fixed_month::fixed_month(&ctx, org, &t, period)?
                // A month the closing closes is kept by the books: never before their start.
                .or_before_start(|_| None)
        {
            if let Some(why) = f.levy_exempt {
                let text = match why {
                    LevyExempt::Mobilized => "військова служба",
                    LevyExempt::CombatTerritory => "територія бойових дій або тимчасової окупації",
                    LevyExempt::Holiday(HolidayKind::Illness) => "звільнення за хворобою",
                    LevyExempt::Holiday(HolidayKind::Vacation) => "звільнення на час відпустки",
                };
                out.diagnostics.push(
                    Notice::new(
                        FopNotice::MilitaryLevyExempt,
                        format!("{} — {text}: військовий збір не нараховано (п. 16¹ підрозд. 10 розд. XX ПКУ)", period.label_ua()),
                    )
                    .into(),
                );
            }
            accrual(
                &mut out,
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                Some(item),
                &tax_id,
                f.military_levy,
                format!(
                    "Військовий збір ФОП групи {} за {}",
                    f.group,
                    period.label_ua()
                ),
            );
        }
        let in_g3 = t
            .periods(period.quarter_start().first_day(), period.last_day())
            .iter()
            .any(|(_, _, s)| s.group == Some(Group::G3));
        if let Some(dp) = DeclPeriod::of_month(period.month()).filter(|_| in_g3) {
            // Reads the data as of the month: refunds recorded later go to their own months.
            let known = period.last_day();
            let now = declaration::declaration_as_of(&ctx, org, period.year_of(), dp, known)?;
            let prev = match dp.prev() {
                Some(p) => declaration::declaration_as_of(&ctx, org, period.year_of(), p, known)?
                    .levy_accrued(),
                None => Amount::ZERO,
            };
            accrual(
                &mut out,
                acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
                Some(item),
                &tax_id,
                // The levy for the months of the starting quarter before the start is already in
                // the opening balance of 642, so it is not accrued again.
                now.levy_accrued()
                    - prev
                    - crate::queries::opening::of_year(&ctx, org, period.year_of())?
                        // saturate: no opening data — nothing accrued before the start
                        .map_or(Amount::ZERO, |o| o.accrued_before_start(period).1),
                format!(
                    "Військовий збір 1 % {} групи 3 за {}",
                    if legal {
                        "юридичної особи"
                    } else {
                        "ФОП"
                    },
                    dp.quarter_label(period.year_of())
                ),
            );
        }
        if out.movements.is_empty() && out.diagnostics.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        Ok(out)
    }
}
