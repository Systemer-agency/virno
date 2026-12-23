//! `doc.get {id}` — a document.

use serde_json::Value;

use super::DocIdInput;
use crate::error::Result;
use crate::usecase::Query;

pub struct DocGet;

impl Query for DocGet {
    const NAME: &'static str = "doc.get";
    /// `READ` of the stored document's type: for a document of a type without it, the answer is
    /// 1007, without the number and date.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::document(
        crate::platform::access::DocAction::Read,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Документ";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::NotFound];
    type Speed = crate::usecase::FastOrComputes;
    type Input = DocIdInput;
    type Output = Value;

    /// The `Document` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("Document")
    }

    /// The form reads the remembered judgement of the document; a computation only when it must
    /// be judged again.
    fn execute<'c>(
        &self,
        input: DocIdInput,
        phase: &'c crate::usecase::Phase<'c>,
    ) -> Result<crate::usecase::FastOrComputesAnswer<Value>> {
        crate::platform::verdict::escalation::fast_or_computes(phase, |ctx| {
            let d = ctx.document(&input.id)?;
            crate::actions::document_response(ctx, &d)
        })
    }
}
