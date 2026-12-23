//! `inventory.nrv_writedown` (order 43): on a balance sheet date (month, quarter or year, according
//! to the policy `inventory.nrvTestPeriod`), reports the write-downs of the period to net
//! realisable value (П(С)БО 9 п. 24–28) once the cost is final (after production 32–39, before 70),
//! and gives a reminder when the stock was not tested.

use crate::rules::notices::InventoryNotice;
use engine::closing::StepKind;
use engine::notice::Notice;
use engine::prelude::*;
use engine::report::std_params;
use engine::stock::register::StockRecord;
use engine::typed::Kind;

use crate::documents::{InventoryWritedown, WRITEDOWN_ACCOUNT};
use crate::domain::costing::SOURCE;
use crate::model::policy::NrvTestPeriod;
use crate::reports::WRITEDOWNS_REPORT;

pub struct NrvWritedownStep;

engine::closing_step_kind!(
    /// The step «Уцінка запасів до чистої вартості реалізації».
    pub NrvWritedown = "inventory.nrv_writedown"
);

/// Code of the step.
pub const NRV_STEP: &str = NrvWritedown::CODE;

/// The class of other operating income a restoration is credited to (П(С)БО 9 п. 28).
const INCOME_CLASS: &str = "71";

impl ClosingStep for NrvWritedownStep {
    fn version(&self) -> u32 {
        1
    }
    /// The accounting of a legal entity (Закон № 996-XIV ст. 2 ч. 1): not applicable to a ФОП.
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn code(&self) -> &str {
        NRV_STEP
    }

    fn label(&self) -> &str {
        "Уцінка запасів до чистої вартості реалізації"
    }

    fn order(&self) -> u32 {
        43
    }

    fn scope(&self) -> StepScope {
        // The balance dates come from the policy and are checked inside.
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let policy = cx.policy(org, period.last_day())?;
        let test = NrvTestPeriod::of(&policy)?;
        let Some(first) = test.interval(period) else {
            let mut out = StepOutcome::skipped();
            // A value stored before `policy.set` refused it: an interim balance date passed over is
            // never silent.
            if test == NrvTestPeriod::Year
                && period.is_quarter_end()
                && !engine::year_frame::category::annual_balance_only(
                    &cx.read(),
                    org,
                    kernel::Year::of(period.last_day()),
                )?
            {
                out.diagnostics.push(
                    Notice::new(
                        InventoryNotice::NrvYearWithoutRight,
                        "Запаси на квартальну дату балансу не перевірено на знецінення: в обліковій політиці — «На кінець року», а підприємство складає проміжний баланс",
                    )
                    .cause(crate::model::policy::NRV_YEAR_REFUSED)
                    .link(Link::Policy {
                        option: crate::model::policy::NRV_TEST_PERIOD_OPTION.to_string(),
                    })
                    .into(),
                );
            }
            return Ok(out);
        };
        let from = first.first_day();
        let to = period.last_day();
        let end = MomentBound::end_of_day(to);
        let s = StockRecord::F;
        let stock = cx.balance(
            StockRecord::CODE,
            org,
            end,
            &DimFilter::new(),
            &[s.warehouse.name(), s.item.name()],
        )?;
        let mut carried = Amount::ZERO;
        for r in &stock {
            if r.qty(s.qty.name())?.is_positive() {
                carried += r.amount(s.amount.name())?;
            }
        }
        let docs = cx.all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![InventoryWritedown::CODE.to_string()]),
            from: Some(from),
            to: Some(to),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        let mut out = StepOutcome::default();
        let (mut down, mut up) = (Amount::ZERO, Amount::ZERO);
        let mut posted = 0;
        for d in &docs {
            if !d.is_posted() {
                out.diagnostics.push(
                    Notice::new(
                        InventoryNotice::NrvWritedownNotPosted,
                        format!("Уцінку запасів {} не проведено", d.number),
                    )
                    .cause("Документ збережено як чернетку: запаси на дату балансу показано за собівартістю, хоча комісія визначила нижчу чисту вартість реалізації")
                    .link(Link::Document { id: d.id })
                    .into(),
                );
                continue;
            }
            posted += 1;
            for e in cx.recorder_entries(&d.id)? {
                if e.source != SOURCE {
                    continue;
                }
                if e.entry.dr == WRITEDOWN_ACCOUNT {
                    down += e.entry.amount;
                } else if e.entry.cr.starts_with(INCOME_CLASS) {
                    up += e.entry.amount;
                }
            }
        }
        let on = kernel::format_date_ua(to);
        let report = Link::Report {
            code: WRITEDOWNS_REPORT.into(),
            params: std_params(org, from, to, Value::Null),
        };
        if posted > 0 {
            out.diagnostics.push(
                Notice::new(
                    InventoryNotice::NrvWritedownDone,
                    format!(
                        "Запаси на {on} оцінено за чистою вартістю реалізації: уцінка {} грн, відновлення {} грн",
                        kernel::format_amount_ua(down),
                        kernel::format_amount_ua(up)
                    ),
                )
                .link(report)
                .into(),
            );
        } else if carried.is_positive() {
            out.diagnostics.push(
                Notice::new(
                    InventoryNotice::NrvTestReminder,
                    format!(
                        "Дата балансу {on}: запаси на {} грн. Якщо чиста вартість реалізації якихось запасів нижча за собівартість (псування, застарілість, падіння цін), оформіть «Уцінку запасів до чистої вартості реалізації» (НП(С)БО 9 п. 24–26)",
                        kernel::format_amount_ua(carried)
                    ),
                )
                .into(),
            );
        } else {
            return Ok(StepOutcome::skipped());
        }
        Ok(out)
    }
}
