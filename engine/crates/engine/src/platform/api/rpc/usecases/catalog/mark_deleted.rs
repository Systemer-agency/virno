//! `catalog.markDeleted {type, id, mark}` — sets or clears the deletion mark of an item.

use crate::usecase::Consent;
use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogMarkDeletedInput {
        "type": "string",
        id: ["required", "uuid"],
        mark: ["required", "boolean"],
    }
}

pub struct CatalogMarkDeleted;

impl Command for CatalogMarkDeleted {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "catalog.markDeleted";
    /// `MARK_DELETION` of the stored item's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::MarkDeletion,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str = "Позначка на вилучення елемента довідника";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Business,
    ];
    const CONSENT: Consent = Consent::Ask("Позначити елемент довідника на вилучення");
    type Input = CatalogMarkDeletedInput;
    type Output = crate::usecase::CatalogReceipt;

    /// The `CatalogItem` envelope of the OpenRPC document.
    fn result_schema() -> Option<serde_json::Value> {
        crate::platform::api::openrpc::result_component("CatalogItem")
    }

    fn respond(
        &self,
        done: &crate::usecase::CatalogReceipt,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<Value> {
        done.respond(ctx)
    }

    fn execute(
        &self,
        input: CatalogMarkDeletedInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::CatalogReceipt> {
        // saturate: an optional parameter: the type of an item is read from the item when not given
        let catalog_type = input.r#type.unwrap_or_default();
        let item = ctx.mark_catalog_deleted(&catalog_type, &input.id, input.mark)?;
        Ok(crate::usecase::CatalogReceipt::of(&item, Vec::new()))
    }
}
