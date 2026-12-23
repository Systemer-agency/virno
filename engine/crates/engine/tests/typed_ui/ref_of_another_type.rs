//! A reference to an item where a counterparty is expected.
use engine::typed::Ref;

engine::catalog_kind!(Counterparty = "counterparty");
engine::catalog_kind!(Item = "item");

fn pay(_to: Ref<Counterparty>) {}

fn main() {
    let item: Ref<Item> = Ref::new(engine::kernel::Id::new());
    pay(item);
}
