//! The closing step `template.closed_places` «Цінності на закритих місцях зберігання»: at the end
//! of every month it warns about every storage place that is closed by then («Закрито з» on its
//! card) and still holds values. The rule `template.place_open_for_receipts` stops new values from
//! arriving at a closed place, but what was accepted earlier stays there until it returns to its
//! owner or is moved. The custodian is liable for it (ЦКУ ст. 942 ч. 1), so month closing reminds
//! of it. It is only a check: it posts nothing and does not stop the closing.
//!
//! **Why `StepCtx`**: a step reads (the context derefs to `ReadCtx`) and returns its
//! [`StepOutcome`]; the connection is read-only for the whole run, and the core writes the outcome.
//! **Why `after` / `before` and no number**: a module names what it depends on (the general steps
//! of the core), and `build` gives it the first free number, so the module never needs to know the
//! step numbers of other modules.

use std::collections::BTreeMap;

use engine::closing::StepKind;
use engine::closing::steps::code::{CLOSE_INCOME_EXPENSE, PERIOD_CHECKS};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{Kind, Ref, TypedRow};

use crate::model::catalogs::{TemplateItem, TemplateItemData};
use crate::registers::TemplatePlaceRecord;
use crate::rules::notices::TemplateNotice;

engine::closing_step_kind!(
    /// The marker of the step: `ClosedPlacesStep::CODE` wherever its code is needed.
    pub ClosedPlacesStep = "template.closed_places"
);

/// The step.
pub struct ClosedPlaces;

impl ClosingStep for ClosedPlaces {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        ClosedPlacesStep::CODE
    }

    fn label(&self) -> &str {
        "Цінності на закритих місцях зберігання"
    }

    fn after(&self) -> &[&str] {
        &[PERIOD_CHECKS]
    }

    fn before(&self) -> &[&str] {
        &[CLOSE_INCOME_EXPENSE]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    /// The balances by place at the end of the month (the register the calculator keeps) and
    /// the cards of their places.
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let end = period.last_day();
        let mut held: BTreeMap<Ref<TemplateItem>, Vec<String>> = BTreeMap::new();
        let names = cx.names();
        for r in cx.balance_of::<TemplatePlaceRecord>(
            org,
            MomentBound::end_of_day(end),
            &DimFilter::new(),
        )? {
            let (Some(place), Some(item)) = (r.place, r.item) else {
                continue;
            };
            if r.qty.is_positive() {
                held.entry(place).or_default().push(format!(
                    "{} — {}",
                    names.get(&item.id().to_string()),
                    kernel::format_qty_ua(r.qty)
                ));
            }
        }
        let mut out = StepOutcome::default();
        for (place, mut items) in held {
            items.sort();
            let card = cx.catalog_item(&place.id())?;
            let Some(closed) = card.data.read(TemplateItemData::F.closed_from)? else {
                continue;
            };
            if closed > end {
                continue;
            }
            out.diagnostics.push(
                Diagnostic::from(
                    Notice::new(
                        TemplateNotice::ClosedPlaceHoldsValues,
                        format!(
                            "Місце зберігання «{}» закрито з {}, а на {} на ньому лишаються цінності: {}",
                            card.name,
                            kernel::format_date_ua(closed),
                            kernel::format_date_ua(end),
                            items.join("; ")
                        ),
                    )
                    .cause("Цінності, прийняті до закриття місця, не повернули поклажодавцям і не перемістили")
                    .link(Link::Catalog {
                        catalog_type: TemplateItem::CODE.to_string(),
                        id: place.id(),
                    }),
                ),
            );
        }
        out.skipped = out.diagnostics.is_empty();
        Ok(out)
    }
}
