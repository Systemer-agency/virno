//! The marker, not the consumer, chooses the view of another module's document: `ByCap<C>` reads
//! `C::View`, so a consumer cannot pair a capability with a view whose fields `App::build` does not
//! check in the types with the capability.
use engine::caps::refs::SupplySupplierDeal;
use engine::cash::PaidDealView;
use engine::typed::ByCap;

type Purchase = ByCap<SupplySupplierDeal, PaidDealView>;

fn main() {
    let _ = std::mem::size_of::<Purchase>();
}
