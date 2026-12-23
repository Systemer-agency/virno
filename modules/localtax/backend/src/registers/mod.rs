//! Registers of the module: one file per register (its code and `RegisterDef`, its mirror and
//! its rules).

pub mod localtax_settlements;

use engine::ModuleBuilder;

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.register(localtax_settlements::def())
        // Its mirror on 641 / 642 of a local tax.
        .mirror(localtax_settlements::mirror())
        // The payment of a local tax from a bank account (operation «Сплата податків і зборів»,
        // 641; п. 266.9.1, 287.3 ПКУ) is a document of another module, named by its capability.
        .legal_path_of(
            localtax_settlements::AMOUNT_RULE.code,
            engine::caps::Cap::MoneyPayment(engine::cash::HolderKind::Bank),
        );
    // The accruals only for the months the object is held (the closing step `localtax.local_taxes`
    // calls it).
    m.rule(localtax_settlements::ObjectHeld);
}
