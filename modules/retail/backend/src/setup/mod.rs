//! What the module creates in a database: the seeder of its reference data ([`seed`]), the step of
//! the «Нове підприємство» wizard ([`wizard`]) and the builder of the print samples ([`samples`]).

pub mod demo;
pub mod samples;
pub mod seed;
pub mod wizard;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the setup step, the seeder and the builder of the print samples.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.setup_step(wizard::RetailSetup);
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("retail.defaults", seed::seed_defaults));
    m.seed(Seed::run(
        "retail.payment_agent_fee",
        seed::seed_payment_agent_fee,
    ));
    m.seed(Seed::run("retail.cash_rounding", seed::seed_cash_rounding));
    m.seed(Seed::run("retail.rule_start.markup_by_cover_date", |ctx| {
        engine::rule_start::adopt(
            ctx,
            &crate::calculators::retail_transfer_markup::MARKUP_BY_COVER_DATE,
            |_, _| Ok(None),
        )
    }));
    samples::register(m);
    demo::register(m);
}
