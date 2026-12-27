//! The signal of the module on the workplace of «Склад»: «Подорожні листи без акта списання ПММ»,
//! the posted waybills of the past months that no posted write-off act lists yet.
//!
//! No accounting rule requires the act: the waybill writes the fuel off itself (it is the primary
//! document and has the entries), while the act makes no entries. It is a summary accounting
//! document an enterprise «may» draw up (Закон № 996-XIV ст. 9 ч. 1), not a duty. So the signal
//! addresses only an organization that draws up the write-off by acts (it has a posted act), and
//! starts from the month of the period of its first act. It counts the past months only (an act is
//! drawn up at the end of a month, so a missing act in the middle of the month is not pending
//! work), and its text orders nothing. The tone is `INFO`, the work of the area.

use engine::access::Perm;
use engine::closing::Severity;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use serde_json::json;

use crate::queries::waybills::{without_writeoff_act, writeoff_acts_since};
use crate::reports::fuel_waybill_journal;

/// The code of the signal.
pub const WAYBILLS_WITHOUT_ACT: &str = "fuel.waybills_without_act";

/// Its place on the panel of «Склад»: after «Непроведені документи» (10) of the core, leaving the
/// places 20–40 to the signals of the stock with an accounting substance.
const ORDER: u32 = 50;

/// Who sees it: whoever may run the journal of the waybills it leads to.
const SUBJECTS: &[Perm] = &[Perm::report(fuel_waybill_journal::CODE)];

/// The signal «Подорожні листи без акта списання ПММ».
pub struct WaybillsWithoutAct;

impl SignalSource for WaybillsWithoutAct {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            WAYBILLS_WITHOUT_ACT,
            "Подорожні листи без акта списання ПММ",
            "Проведені подорожні листи минулих місяців, яких немає в жодному проведеному акті \
             списання паливно-мастильних матеріалів, — для підприємства, яке оформлює списання \
             актами (є хоч один проведений акт), з місяця першого акта. Пальне списує сам \
             подорожній лист, акт проводок не дає: це зведений обліковий документ (Закон \
             № 996-XIV ст. 9 ч. 1)",
            SUBJECTS,
        )
        .task("Скласти акт списання ПММ")
        .place(Section::Inventory, ORDER)
        .today()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let journal = |from: Date, to: Date| Target::Report {
            code: fuel_waybill_journal::CODE.to_string(),
            params: Some(
                [
                    ("from".to_string(), json!(from)),
                    ("to".to_string(), json!(to)),
                    ("withoutAct".to_string(), json!(true)),
                ]
                .into_iter()
                .collect(),
            ),
            run: true,
        };
        // The past months: up to the last day of the month before today.
        let to = Period::of(scope.today).prev().last_day();
        let since = match writeoff_acts_since(&read, &scope.org)? {
            // The months of the acts: from the first day of the month of the first one.
            Some(d) if Period::of(d).first_day() <= to => Period::of(d).first_day(),
            Some(_) | None => {
                return Ok(SignalValue::new(
                    0,
                    "",
                    Severity::Info,
                    journal(Period::of(scope.today).first_day(), scope.today),
                ));
            }
        };
        let docs = without_writeoff_act(&read, &scope.org, (since, to))?;
        let count = u32::try_from(docs.len()).map_err(Error::internal)?;
        let oldest = docs.iter().map(|d| d.date).min();
        let text = match oldest {
            Some(d) => format!(
                "Минулих місяців — {count}, найдавніший — від {}",
                kernel::format_date_ua(d)
            ),
            None => String::new(),
        };
        let value = SignalValue::new(count, text, Severity::Info, journal(since, to));
        Ok(match oldest {
            Some(d) => value.date(d),
            None => value,
        })
    }
}

/// Registers the signal.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.signals(WaybillsWithoutAct);
}
