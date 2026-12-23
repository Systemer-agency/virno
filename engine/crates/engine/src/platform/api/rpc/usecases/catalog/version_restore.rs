//! `catalog.version.restore {id, version, expectedVersion}` — creates a new version of a catalog
//! item with the code, name, group and data of an old one. The deletion mark is not restored.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;

crate::input! {
    #[derive(Debug)]
    pub struct CatalogRestoreVersionInput {
        id: ["required", "uuid"],
        version: ["required", "positive_integer"],
        expectedVersion: ["required", "positive_integer"],
    }
}

pub struct CatalogVersionRestore;

impl Command for CatalogVersionRestore {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "catalog.version.restore";
    /// `EDIT` of the item's type.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Edit,
        crate::usecase::Target::Id("id"),
    );
    const DESCRIPTION: &'static str =
        "Відновлення попередньої версії елемента довідника як нової версії";
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        requires: &["catalog.version.list"],
        preview: Some("catalog.version.diff"),
        ..crate::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("id", "Елемент довідника"),
        ("version", "Версія"),
        ("expectedVersion", "Версія у формі"),
    ];
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Catalog);
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = CatalogRestoreVersionInput;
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
        input: CatalogRestoreVersionInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::CatalogReceipt> {
        let item = ctx.restore_catalog_version(&input.id, input.version, input.expected_version)?;
        Ok(crate::usecase::CatalogReceipt::of(&item, Vec::new()))
    }
}
