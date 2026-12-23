//! The registrar of an over-ledger module has no ledger verbs: no closing step, no posting
//! document, no accounting policy section, no rule over the entries and no calculator of register
//! movements.
use module_sdk::ExtensionRegistrar;

fn register(r: &mut ExtensionRegistrar) {
    r.closing_step(());
    r.document(());
    r.policy(());
    r.rule(());
    r.calculator(());
}

fn main() {
    let _ = register;
}
