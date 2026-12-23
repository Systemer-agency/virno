//! Step 67 `fop.general_pdfo` «ФОП на загальній системі: ПДФО і військовий збір»: Дт 949 Кт 641 /
//! 642, cumulative from 1 January, at the end of a quarter (п. 177.5 ПКУ). As the first step after
//! the accrual of the ESV for himself (66), it reports the findings of the month under the registry
//! rule `fop.esv_minimum`.

use crate::model::taxes::{FopExpense, FopTax};
use engine::acc;
use engine::format;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use engine::{Gate, RuleScope};

use super::{accrual, date, ids};
use crate::domain::calendar;
use crate::model::status::Timeline;
use crate::queries::general;

pub struct GeneralPdfoStep;

impl ClosingStep for GeneralPdfoStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "fop.general_pdfo"
    }
    fn label(&self) -> &str {
        "ФОП на загальній системі: ПДФО і військовий збір"
    }
    /// A ФОП only: a legal entity pays no ЄСВ за себе, files no ПДФО of an entrepreneur and is
    /// never of groups 1–2 (пп. 1–3 п. 291.4 ПКУ).
    fn applies(&self) -> Option<Visibility> {
        Some(crate::model::visibility::for_fop())
    }
    fn order(&self) -> u32 {
        67
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        const { &[acc::OTHER_OPERATING_EXPENSE_ITEMS.code()] }
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        // The ESV for himself accrued by the step 66 is at least the minimum contribution.
        let esv = cx.check_rules(
            org,
            period,
            &RuleScope::rules(&[crate::rules::ESV_MINIMUM_CODE]),
            Gate::Close,
        )?;
        let mut out = self.general(cx, org, period)?;
        if !esv.is_empty() {
            out.skipped = false;
            out.diagnostics.extend(esv);
        }
        Ok(out)
    }
}

impl GeneralPdfoStep {
    /// The PDFO and the military levy of the general system at the end of a quarter.
    fn general(&self, tx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = *tx;
        let t = Timeline::load(&ctx, org)?;
        if !period.is_quarter_end()
            || !general::general_in(&t, period)
            || crate::model::status::org_kind(&ctx, org)? == engine::core_catalogs::OrgKind::Legal
        {
            return Ok(StepOutcome::skipped());
        }
        let now = general::general_tax(&ctx, org, period.year_of(), period.last_day())?;
        let prev = if period.month() > 3 {
            let p = period.prev_quarter();
            Some(general::general_tax(
                &ctx,
                org,
                period.year_of(),
                p.last_day(),
            )?)
        } else {
            None
        };
        let (pdfo, ml) = match &prev {
            Some(p) => (now.pdfo - p.pdfo, now.military_levy - p.military_levy),
            None => (now.pdfo, now.military_levy),
        };
        let mut out = StepOutcome::default();
        let (pdfo_tax, pdfo_item) = ids(tx, FopTax::PdfoFop, FopExpense::PdfoFop)?;
        // ВЗ загальної системи — окремий податок з кодом 11011000: 11011700 — лише для ФОП на
        // спрощеній системі (Класифікація доходів бюджету, наказ Мінфіну № 11)
        let (ml_tax, ml_item) = ids(
            tx,
            FopTax::MilitaryLevyFopGeneral,
            FopExpense::FopMilitaryLevy,
        )?;
        let label = if period.is_year_end() {
            format!("{} рік", period.year())
        } else {
            format!("{} квартал {}", period.quarter(), period.year())
        };
        accrual(
            &mut out,
            acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
            Some(pdfo_item),
            &pdfo_tax,
            pdfo,
            format!("ПДФО ФОП (загальна система) за {label}"),
        );
        accrual(
            &mut out,
            acc::OTHER_OPERATING_EXPENSE_ITEMS.code(),
            Some(ml_item),
            &ml_tax,
            ml,
            format!("Військовий збір ФОП на загальній системі за {label}"),
        );
        let due = if period.is_year_end() {
            let count = crate::model::policy::payment_count(&ctx, org, period.last_day())?;
            let cal = engine::calendar::NormCalendar::load(&ctx)?;
            let d = calendar::general_annual(&cal, period.year_of(), count)?;
            format!(
                "декларацію про майновий стан і доходи подати до {}, сплатити до {}",
                date(d.submit),
                date(d.pay)
            )
        } else {
            let cal = engine::calendar::NormCalendar::load(&ctx)?;
            match crate::model::rates::FOP_GENERAL_ADVANCE_DAY
                .on(&ctx, period.next().first_day())?
            {
                Some(day) => format!(
                    "авансовий платіж сплатити до {}",
                    date(calendar::general_advance(&cal, day, period)?)
                ),
                // Before Закон № 909-VIII (01.01.2016) the advances were 25 % of the previous
                // year's tax by 15.03, 15.05, 15.08 and 15.11 (пп. 177.5.1 ПКУ as worded before
                // 01.01.2016). That is a different base, so they are not computed.
                None => crate::model::rates::GENERAL_ADVANCE_BEFORE_2016.to_string(),
            }
        };
        out.diagnostics.push(Diagnostic::from(Notice::new(
            FopNotice::GeneralDue,
            format!(
                "Чистий оподатковуваний дохід з початку року {} грн: ПДФО {} грн, ВЗ {} грн; {due} (п. 177.5 ПКУ)",
                format::amount(now.net_income),
                format::amount(pdfo),
                format::amount(ml)
            ),
        )));
        Ok(out)
    }
}
