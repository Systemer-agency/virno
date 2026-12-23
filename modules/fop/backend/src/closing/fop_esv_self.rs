//! Step 66 `fop.esv_self` «Нарахування ЄСВ за себе»: Дт 949 Кт 651 by month (ст. 7, 8, 9
//! Закону № 2464-VI).

use crate::model::taxes::{FopExpense, FopTax};
use engine::acc;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;

use super::{accrual, date, ids};
use crate::domain::calendar;
use crate::model::status::{EsvExemption, System, Timeline};
use crate::queries::esv;

pub struct EsvSelfStep;

impl ClosingStep for EsvSelfStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.esv_self"
    }
    fn label(&self) -> &str {
        "Нарахування ЄСВ за себе"
    }
    /// A ФОП only: a legal entity pays no ЄСВ за себе, files no ПДФО of an entrepreneur and is
    /// never of groups 1–2 (пп. 1–3 п. 291.4 ПКУ).
    fn applies(&self) -> Option<Visibility> {
        Some(crate::model::visibility::for_fop())
    }
    fn order(&self) -> u32 {
        66
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        const { &[acc::OTHER_OPERATING_EXPENSE_ITEMS.code()] }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        if crate::model::status::org_kind(&ctx, org)? == engine::core_catalogs::OrgKind::Legal {
            return Ok(StepOutcome::skipped());
        }
        let t = Timeline::load(&ctx, org)?;
        let Some(m) = esv::esv_month(&ctx, org, &t, period)? else {
            return Ok(StepOutcome::skipped());
        };
        let mut out = StepOutcome::default();
        if m.exempt.as_deref() == Some(crate::domain::esv::REGISTRATION_MONTH) {
            // пп. 298.1.2 абз. 1 ПКУ, п. 2 ч. 1 ст. 7 Закону № 2464-VI
            out.diagnostics.push(Diagnostic::from(Notice::new(
                FopNotice::EsvExempt,
                format!(
                    "{}: ЄСВ за себе не нараховано — місяць державної реєстрації: платник єдиного податку груп 1–2 — з наступного місяця (пп. 298.1.2 ПКУ), а на загальній системі ЄСВ — лише за місяць, у якому був дохід (п. 2 ч. 1 ст. 7 Закону № 2464-VI). Якщо дохід був, уведіть базу документом «База ЄСВ за себе» (не менше мінімальної заробітної плати)",
                    period.label_ua()
                ),
            )));
        } else if let Some(e) = &m.exempt {
            let text = match EsvExemption::parse(e) {
                Some(EsvExemption::Martial) => {
                    "звільнення на період воєнного стану (п. 9-19 розд. VIII Закону № 2464-VI)"
                }
                // The months of the call-up and of the demobilization are exempt entirely (ЗІР
                // 201.04 № 43355).
                Some(EsvExemption::Mobilized) => {
                    "військова служба під час мобілізації: звільнено з першого дня місяця призову до останнього дня місяця демобілізації (п. 9-2 розд. VIII Закону № 2464-VI; так само ДПС — ЗІР, категорія 201.04, № 43355)"
                }
                Some(EsvExemption::Pensioner) => {
                    "пенсіонер або особа з інвалідністю (ч. 4 ст. 4 Закону № 2464-VI)"
                }
                Some(EsvExemption::Employed) => "роботодавець сплачує ЄСВ не менше мінімального",
                Some(EsvExemption::NotExempt | EsvExemption::Occupied) | None => {
                    "звільнення від сплати ЄСВ"
                }
            };
            // The minimum contribution of a month is not shared by days.
            let part = if m.days == 0 {
                "внесок не нараховано"
            } else if !m.share.is_whole() {
                "внесок нараховано за інші дні"
            } else {
                "звільнення діяло не весь місяць — мінімальний внесок за місяць не ділиться за днями, нараховано за весь місяць (п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7 Закону № 2464-VI)"
            };
            out.diagnostics.push(Diagnostic::from(Notice::new(
                FopNotice::EsvExempt,
                format!("{}: {text} — {part}", period.label_ua()),
            )));
        }
        if t.periods(period.first_day(), period.last_day())
            .iter()
            .any(|(_, _, s)| s.system == System::General)
            && m.esv.is_zero()
            && m.exempt.is_none()
        {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                FopNotice::EsvNoIncome,
                format!(
                    "{}: чистого доходу немає — ЄСВ за себе не нараховано (ст. 7 Закону № 2464-VI)",
                    period.label_ua()
                ),
            )));
        }
        let (tax_id, item) = ids(cx, FopTax::EsvSelf, FopExpense::EsvSelf)?;
        // Only a month of partial military service under the variant «за днями» takes a share of
        // the month (the accepted variant exempts such a month); the month of registration or
        // termination is paid in full.
        let partial = if !m.share.is_whole() && !m.esv.is_zero() {
            format!(
                " ({} з {})",
                m.days,
                kernel::words::counted(u64::from(m.days_in_month), ["дня", "днів", "днів"])
            )
        } else {
            String::new()
        };
        accrual(
            &mut out,
            acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
            Some(item),
            &tax_id,
            m.esv,
            format!("ЄСВ за себе за {}{partial}", period.label_ua()),
        );
        // «до 20 числа» read as «not later than the 19th» (unverified)
        if period.is_quarter_end() {
            let cal = engine::calendar::NormCalendar::load(&ctx)?;
            let due = calendar::esv_quarter(&cal, period)?;
            out.diagnostics.push(Diagnostic::from(Notice::new(
                FopNotice::EsvDue,
                format!(
                    "ЄСВ за себе за {} квартал {} сплатити не пізніше {} (ч. 8 ст. 9 Закону № 2464-VI: «до 20 числа» місяця після кварталу — останній день 19-те, з вихідного — наступний робочий день)",
                    period.quarter(),
                    period.year(),
                    date(due)
                ),
            )));
        }
        Ok(out)
    }
}
