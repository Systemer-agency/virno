//! The module's closing steps:
//!
//! | order | code | what |
//! |---:|---|---|
//! | 26 | `retail.checks` | Z-reports and stores: drafts, duplicate fiscal numbers, days without a Z-report, `retail.stock` = 282, negative 282, sales below the purchase price (п. 188.1 ПКУ), documents valued at an outdated average percentage, Z-reports valued at an outdated accounting price |
//! | 42 | `retail.markup` | the average trade markup percentage and the write-off of the markup on goods sold (П(С)БО 9 п. 22); runs after production (32–39) and overhead (40), so the cost of goods transferred into the stores is final, and before step 70 (which closes 902 to 79) |
//! | 62 | `retail.transit_check` | card payments and collected cash on 333 that the bank has not credited within N days |
//!
//! There is one step per file; this module registers them in closing order.

mod retail_checks;
mod retail_markup;
mod retail_transit_check;

pub use retail_checks::{CHECKS_STEP, RetailChecks};
pub use retail_markup::{MARKUP_STEP, RetailMarkup};
pub use retail_transit_check::{RetailTransitCheck, TRANSIT_STEP};

use engine::prelude::*;

/// Registers the closing steps in the order of the closing.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(RetailChecks)
        .closing_step(RetailMarkup)
        .closing_step(RetailTransitCheck);
}

fn doc_link(id: Id) -> Link {
    Link::Document { id }
}
