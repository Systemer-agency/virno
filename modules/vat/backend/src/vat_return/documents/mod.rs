//! The documents of the area with their print forms: `vat.correction` «Уточнюючий розрахунок з
//! ПДВ», `vat.share_recalculation` «Річний перерахунок частки ПДВ (п. 199.4)» ([`share_recalc`])
//! and `vat.complaint` «Заява зі скаргою (Д6)» ([`complaint`]).

pub mod complaint;
pub mod share_recalc;
pub mod vat_correction;

use engine::ModuleBuilder;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    vat_correction::register(m);
    share_recalc::register(m);
    complaint::register(m);
}
