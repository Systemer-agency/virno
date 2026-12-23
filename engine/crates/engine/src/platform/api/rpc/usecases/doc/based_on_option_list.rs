//! `doc.basedOnOption.list {id}` — the «Ввести на підставі» menu of a document: every type that can
//! be entered on it, with whether it is available now and why not (`DocumentType::based_on_check`).
//! Available items first, then the unavailable ones, each group in the order of
//! `meta.documentTypes`.

use super::DocIdInput;
use crate::error::Result;
use crate::usecase::Query;

pub use crate::posting::BasedOnOption;

pub struct DocBasedOnOptionList;

impl Query for DocBasedOnOptionList {
    const NAME: &'static str = "doc.basedOnOption.list";
    /// `READ` of the source; the items are filtered by the permissions of their types (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str =
        "Пункти «Ввести на підставі» документа з доступністю і причиною";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = DocIdInput;
    type Output = Vec<BasedOnOption>;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DocIdInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Vec<BasedOnOption>> {
        ctx.based_on_options(&input.id)
    }
}
