//! The core closing in the client's «Закриття» section: the closing document and the processors for
//! closing months and for the impact of corrections, which run the orchestrator's methods
//! (`closing.month.list`, `closing.impact.start`). The numbers give the order within a group
//! (`meta.sections` sorts by them); the processors and places of mod-closing (the tax on withdrawn
//! capital, the screen of its DPS forms, the closing journal) keep theirs.

use super::MONTH_CLOSING;
use crate::accounting::sections::standard_processor;
use crate::app::CoreBuilder;
use crate::platform::meta::sections::ItemKind;
use crate::{Placement, ProcessorMeta};

/// The code of the processor «Закриття місяця і року»: its methods name it in their `ACCESS`
/// (`processor:closing.month:VIEW` / `RUN`), and the brick `period_closing` grants its `RUN`.
pub const MONTH_PROCESSOR: &str = "closing.month";

/// The processors of the core closing (`closing.month`, `closing.impact.start`).
pub fn processors() -> Vec<ProcessorMeta> {
    vec![
        standard_processor(MONTH_PROCESSOR, "Закриття місяця і року", "closing", 10)
            .route("/closing")
            .method("closing.month.list")
            // Anyone who sees «Закриття» (`closing_view`) gets the state of the months; only the
            // brick `period_closing` can close and reopen.
            .restricted_run(),
        standard_processor(
            "closing.impact.start",
            "Вплив виправлень минулих періодів",
            "closing",
            20,
        )
        .route("/closing?tab=impact")
        .method("closing.impact.start"),
    ]
}

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.place(
        ItemKind::Document,
        MONTH_CLOSING,
        Placement::new("closing", "documents", 10),
    );
    for p in processors() {
        app.menu(crate::app::Menu::processor(p));
    }
}
