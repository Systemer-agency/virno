//! An entry on 361 with an item in the place of the counterparty: the position of the analytics
//! is typed by its kind, so the side does not compile.
use engine::acc;
use engine::typed::Ref;

fn main() {
    let item: Ref<acc::Item> = Ref::new(engine::kernel::Id::new());
    let _ = acc::DOMESTIC_CUSTOMERS.with((item, None));
}
