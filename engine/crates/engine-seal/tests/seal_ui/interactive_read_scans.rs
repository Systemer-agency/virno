//! The class of the reads of a read use case is its type. An interactive use case (a form, a list,
//! a card, a light signal) reads through `&dyn InteractiveReads` (the bounded reads of the books
//! and the reads of the platform), so a scan does not compile in it: every document of a filter
//! without a page, every item of a catalog, the entries of an account. A form helper that gets
//! `&dyn BoundedReads` cannot scan either. A scan belongs in a computation
//! (`type Speed = SlowOnLargeData`, `&ReadCtx`) or becomes a read by a key.
use engine::prelude::*;
use engine::usecase::Access;

struct Journal;

impl Query for Journal {
    const NAME: &'static str = "shop.journal";
    const DESCRIPTION: &'static str = "Журнал";
    const ACCESS: Access = Access::Public;
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = usize;

    fn execute(&self, _input: NoInput, ctx: &dyn engine::InteractiveReads) -> Result<usize> {
        // Every document of the filter, without a page.
        let docs = ctx.all_documents(&engine::DocFilter::default())?;
        // Every item of a catalog.
        let items = ctx.catalog_items("shop.item", None)?;
        Ok(docs.len() + items.len())
    }
}

/// A warning of a form, with the bounded reads only.
fn form_warning(r: &dyn engine::BoundedReads) -> Result<usize> {
    Ok(r.all_documents(&engine::DocFilter::default())?.len())
}

fn main() {
    let _ = form_warning;
}
