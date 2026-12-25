//! Setting the module up: the step `fop.setup` of the wizard «Нове підприємство» (`org.create`), the
//! seeder of the taxes and the expense items, the norms of the legislation of the module and their
//! built-in versions, the builder of print samples.

pub mod demo;
pub mod samples;
pub mod seed;
pub mod wizard;

use engine::ModuleBuilder;
use engine::app::Seed;

/// Registers the wizard step, the seeder and the print-sample builder.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // «Нове підприємство»: the first «Податковий статус» from `draft.modules.fop`
    m.setup_step(wizard::FopSetup);
    // The difference of the opening balances of a ФОП is the own funds of the entrepreneur.
    m.setup_step(wizard::FopOwnFundsSetup);
    for (catalog, code) in seed::predefined() {
        m.predefined(catalog, [code]);
    }
    m.seed(Seed::run("fop.catalogs", seed::seed));
    crate::model::changed_rules::register(m);
    m.norms(crate::model::rates::NORM_DEFS);
    // Their built-in versions, compiled in.
    m.norm_data(engine::norm_data!("norms/fop.yaml"));
    samples::register(m);
    demo::register(m);
}

/// The body of the status «3 група, 5 %» with one main kind of activity, which the demo template
/// and the print samples give a payer at the start: the header and the tables of a document, as
/// `doc.save` takes them.
pub(crate) fn status_body(
    kved: engine::typed::Ref<engine::kinds::Kved>,
) -> (serde_json::Value, serde_json::Value) {
    use crate::documents::fop_tax_status::{KvedLine, TaxStatusHeader, TaxStatusTables};
    use crate::model::status::{Group, StatusReason, System, ThirdGroupRate};
    use engine::typed::TypedRow;
    let f = TaxStatusHeader::F;
    let mut h = engine::Row::new();
    h.write(f.reason, StatusReason::Initial);
    h.write(f.system, System::Single);
    h.write(f.group, Group::G3);
    h.write(f.rate, ThirdGroupRate::Five);
    let mut line = engine::Row::new();
    line.write(KvedLine::F.kved, kved);
    line.write(KvedLine::F.main, true);
    let mut tables = engine::Row::new();
    tables.insert(
        TaxStatusTables::F.kveds.name().to_string(),
        serde_json::Value::Array(vec![serde_json::Value::Object(line)]),
    );
    (
        serde_json::Value::Object(h),
        serde_json::Value::Object(tables),
    )
}
