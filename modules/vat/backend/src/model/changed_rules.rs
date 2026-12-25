//! The rules of the VAT that a release changed and that a database of an earlier release takes up
//! from the first period not closed and not filed ([`engine::rule_start`]).

use engine::app::Seed;
use engine::prelude::*;
use engine::rule_start::{ChangedRule, adopt};

/// Line 15 for a decrease of the price in the month of the decrease. Formerly only a
/// return of goods and a refund of a prepayment gave line 15, and a decrease of the price was line
/// 14 of the month the supplier's adjustment was registered in.
pub const PRICE_DECREASE_LINE_15: ChangedRule = ChangedRule {
    code: "vat.price_decrease_line_15",
};

/// The liabilities of ст. 199 ПКУ on a non-current asset in its cost (НП(С)БО 7 п. 8).
/// Formerly they were always Дт 949.
pub const ASSET_LIABILITY_IN_COST: ChangedRule = ChangedRule {
    code: "vat.asset_liability_in_cost",
};

/// Registers the seeders that record the start of the rules in a database of an earlier release.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.seed(Seed::run("vat.rule_start.price_decrease_line_15", |ctx| {
        adopt(ctx, &PRICE_DECREASE_LINE_15, filed_through)
    }));
    m.seed(Seed::run("vat.rule_start.asset_liability_in_cost", |ctx| {
        adopt(ctx, &ASSET_LIABILITY_IN_COST, filed_through)
    }));
    m.seed(Seed::run("vat.rule_start.goods_vat_by_rows", |ctx| {
        adopt(
            ctx,
            &engine::vat::goods_vat::GOODS_VAT_BY_ROWS,
            filed_through,
        )
    }));
}

/// The last day of the VAT returns already given to the tax office.
fn filed_through(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<Date>> {
    if !regforms::in_app(ctx.app()) {
        return Ok(None);
    }
    regforms::filing::last_period_given(
        ctx,
        org,
        crate::vat_return::queries::filed::DECLARATION_FORMS,
    )
}
