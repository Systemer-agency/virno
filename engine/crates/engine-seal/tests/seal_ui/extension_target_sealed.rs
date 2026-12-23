//! An extension targets a catalog of the core (`Of<K>`) or the documents of a capability
//! (`ByCap<C>`). The trait is sealed: a module cannot make its own target («every document type»,
//! `"*"`, or a type of another module by its code).
use engine::catalog::CatalogItem;
use engine::extension::{Target, TargetSpec};
use engine::prelude::*;

struct EveryDocument;

impl Target for EveryDocument {
    type Read = ();
    type Fields = engine::typed::NoFields;
    type Subject = CatalogItem;
    fn spec() -> TargetSpec {
        TargetSpec::Catalog {
            code: "trade.sales_invoice",
            owner: "mod_trade",
        }
    }
    fn read(_ctx: &ReadCtx<'_>, _s: &CatalogItem) -> Result<()> {
        Ok(())
    }
    fn lower<E: engine::extension::Extension<On = Self>>(
        _app: &mut engine::AppBuilder,
        _state: std::sync::Arc<engine::extension::hooks::HookState>,
        _module: &str,
    ) {
    }
}

fn main() {}
