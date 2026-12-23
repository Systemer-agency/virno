//! Where the module appears in the client's sections: its documents and its report in «Склад»,
//! after the warehouse documents and reports (the numbers set the order inside a group).

use engine::app::{ItemRef, Menu};
use engine::{ModuleBuilder, Placement};

use crate::documents::codes::{
    AgentStockWriteoff, ConsignmentReport, ConsignmentReturn, ConsignmentTransfer,
    ProcessingReceipt, ProcessingReturn, ProcessingTransfer,
};
use crate::model::SECTION;
use crate::reports::agent_stock_balance::AgentStockBalance;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |o: u32| Placement::new(SECTION, "documents", o);
    for (item, placement) in [
        (ItemRef::of::<ConsignmentTransfer>(), doc(60)),
        (ItemRef::of::<ConsignmentReport>(), doc(61)),
        (ItemRef::of::<ConsignmentReturn>(), doc(62)),
        (ItemRef::of::<ProcessingTransfer>(), doc(63)),
        (ItemRef::of::<ProcessingReceipt>(), doc(64)),
        (ItemRef::of::<ProcessingReturn>(), doc(65)),
        (ItemRef::of::<AgentStockWriteoff>(), doc(66)),
        (
            ItemRef::report(AgentStockBalance::CODE),
            Placement::new(SECTION, "reports", 40),
        ),
    ] {
        m.menu(Menu::place(item, placement));
    }
}

#[cfg(test)]
mod tests {
    use crate::ConsignmentModule;

    #[test]
    fn every_type_of_the_module_has_a_place_in_the_menu() {
        let app = engine::testing::TestApp::builder()
            .module(ConsignmentModule)
            .configure(|m| {
                // Stubs the valuation provider that the module requires, because the module is here
                // alone.
                m.contribute::<dyn engine::stock::CostingProvider>(NoCosting);
            })
            .build();
        assert!(
            app.app.unplaced_types().is_empty(),
            "{:?}",
            app.app.unplaced_types()
        );
    }

    struct NoCosting;

    impl engine::stock::CostingProvider for NoCosting {
        fn preview_issues(
            &self,
            _ctx: &dyn engine::BoundedReads,
            _org: &kernel::Id,
            _at: kernel::Moment,
            lines: &[(engine::stock::StockKey, kernel::Qty)],
            _exclude: Option<&engine::typed::AnyDocRef>,
        ) -> engine::Result<Vec<kernel::Amount>> {
            Ok(vec![kernel::Amount::ZERO; lines.len()])
        }
    }
}
