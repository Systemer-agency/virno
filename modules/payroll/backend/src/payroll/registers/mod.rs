//! The payroll registers: the turnovers of accruals, taxes and deductions, the balance of
//! settlements with employees on 661 / 663 (with its ledger mirror), and the information registers
//! of a Дія Сіті resident's requirements and surcharges. Each register has its own file with its
//! code, definition and typed reads of its movements.

pub mod diia_city_compliance;
pub mod diia_city_surcharge;
pub mod diia_city_tax_debt;
pub(crate) mod ledger_rules;
pub mod payroll_accruals;
pub mod payroll_deductions;
pub mod payroll_settlements;
pub mod payroll_taxes;

use engine::ModuleBuilder;
use engine::info_meta::InfoRegisterDef;
use engine::prelude::*;

/// Reads a flag (`avgPayOk`, `manual`, `taxDebt`…) of a record of the information register `def`
/// strictly ([`engine::fields::value::boolean`]): `None` if blank; a value that is not a flag is an
/// error that names it by its label in the register, not «ні».
pub fn info_mark(def: &InfoRegisterDef, value: &Value, key: &str) -> Result<Option<bool>> {
    let Some(meta) = def.values.iter().find(|f| f.name == key) else {
        return Err(Error::internal(format!(
            "Регістр «{}» не має значення «{key}»",
            def.label
        )));
    };
    engine::fields::value::boolean(key, &meta.label, value.get(key))
}

/// Registers the information registers, then the accumulation registers and the mirror of the
/// settlements on 661 / 663.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.register(diia_city_compliance::def());
    m.register(diia_city_surcharge::def());
    m.register(diia_city_tax_debt::def());
    m.register(payroll_accruals::def());
    m.register(payroll_taxes::def());
    m.register(payroll_deductions::def());
    // Wage payments and overpayment returns by another module's money document (operation «Виплата
    // зарплати», «Інша операція»: 661, 663 per employee; ст. 24 Закону «Про оплату праці»),
    // referred to by its capability.
    let settlements = m
        .register(payroll_settlements::def())
        .mirror(payroll_settlements::mirror());
    {
        use engine::caps::Cap;
        use engine::cash::HolderKind;
        settlements
            .legal_path_of(
                payroll_settlements::AMOUNT_RULE.code,
                Cap::MoneyPayment(HolderKind::Bank),
            )
            .legal_path_of(
                payroll_settlements::AMOUNT_RULE.code,
                Cap::MoneyPayment(HolderKind::Cash),
            )
            .legal_path_of(
                payroll_settlements::AMOUNT_RULE.code,
                Cap::MoneyReceipt(HolderKind::Bank),
            )
            .legal_path_of(
                payroll_settlements::AMOUNT_RULE.code,
                Cap::MoneyReceipt(HolderKind::Cash),
            );
    }
    // The rules of the turnover registers and of the settlements balance.
    m.rule(payroll_accruals::AccrualsMatchLedger);
    m.rule(payroll_taxes::TaxesMatchLedger);
    m.rule(payroll_deductions::DeductionsMatchLedger);
    m.rule(payroll_deductions::DeductionLimits);
    m.rule(payroll_settlements::NoOverpayment);
}
