//! `catalog.save {type, item: {id?, code?, name?, parent?, isGroup?, data?}}` — creates or
//! changes an item. The item is validated by the LIVR rules of the catalog type
//! ([`CatalogInput`]); the engine adds names, groups, codes, references and required data.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::{CatalogInput, Command};

pub struct CatalogSave;

impl Command for CatalogSave {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "catalog.save";
    /// `CREATE` of a new item, `EDIT` of a stored one (its stored type) (the baseline).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::catalog(
        crate::platform::access::CatAction::Edit,
        crate::usecase::Target::Param("type"),
    )
    .rule(crate::usecase::Rule::New("item"));
    const DESCRIPTION: &'static str = "Створення або зміна елемента довідника";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[
        crate::usecase::ErrorCode::NotFound,
        crate::usecase::ErrorCode::Conflict,
        crate::usecase::ErrorCode::Business,
    ];
    type Input = CatalogInput;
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
        input: CatalogInput,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<crate::usecase::CatalogReceipt> {
        input.run(ctx, |ctx, catalog_type, item| {
            // A classifier card that came with the reference data pack belongs to that data set;
            // seeding a demo database (a call in code) fills in its own cards.
            if let Some(id) = item.id
                && !crate::platform::api::call::in_code_call()
                && let Some(stored) = ctx.read().catalog_item_opt(&id)?
            {
                crate::platform::reference::guard::refuse_change(
                    ctx.app(),
                    &catalog_type,
                    &stored,
                    &item,
                )?;
            }
            let item = ctx.save_catalog_item(&catalog_type, item)?;
            // The answer gives the card state as `catalog.get` does, so the card keeps its
            // organization's options after a save, with the save warnings that read other objects.
            // An answer read by code (demo seeding, `in_code_call`) leaves those warnings out: it
            // shows no warnings, so it does not compute them.
            let warnings = if crate::platform::api::call::in_code_call() {
                Vec::new()
            } else {
                crate::catalog::save_warnings(&ctx.read(), &item)?
            };
            Ok(crate::usecase::CatalogReceipt::of(&item, warnings))
        })
    }
}
