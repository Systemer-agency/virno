//! An entry on 631 «Розрахунки з вітчизняними постачальниками» without its counterparty. The
//! analytics the law names for this account (Інструкція № 291, рах. 63: «за кожним постачальником»;
//! `engine.entry_required_subconto`) are a required position of the account type, so this side does
//! not compile.
use engine::acc;
use engine::kinds::Contract;
use engine::typed::Ref;

fn main() {
    let contract: Ref<Contract> = Ref::new(engine::kernel::Id::new());
    let _ = acc::SUPPLIERS.with((None, Some(contract)));
}
