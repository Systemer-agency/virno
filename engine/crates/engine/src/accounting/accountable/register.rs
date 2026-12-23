//! The core's `accountable` register: settlements with accountable persons per employee (the
//! analytics of 372 «Розрахунки з підзвітними особами», Інструкція № 291, рах. 37), and the
//! declaration of its mirror on the ledger ([`mirror`]): the register equals Дт − Кт of 372 per
//! employee. From the mirror follow the rule `engine.accountable_matches_ledger`, the month-end
//! rule and the register side of 372 in «Введення залишків», «Ручна операція» and the «Інша
//! операція» of a money document. So an accountable person's opening debt and a manual advance move
//! the register, where the НБУ148 розд. II п. 19 control and «Авансовий звіт» see them. The
//! register is kept in hryvnias: a currency advance (372 is a currency account) is compared by its
//! hryvnia amount.

use crate::accounting::invariants::{LEDGER_REDACTION, REDACTION_996};
use crate::accounting::people::EMPLOYEE;
use crate::kinds::Employee;
use crate::platform::integrity::mirror::From;
use crate::platform::integrity::{
    Basis, Cost, Gate, Level, Measure, Mirror, MirrorRule, Outcome, ResourceRule, RuleDecl,
    RuleMeta, SideRules,
};
use crate::platform::ledger::registers::RegisterDef;
use crate::typed::{Ref, RegisterRecord};
use kernel::Amount;

/// Code of the register.
pub const REGISTER: &str = AccountableRecord::CODE;

/// The account of the settlements with accountable persons (Інструкція № 291, субрах. 372).
pub const ACCOUNTABLE_ACCOUNTS: &[&str] = &[crate::acc::ACCOUNTABLE_PERSONS.code()];

/// A record of the `accountable` register: an accountable person's debt in hryvnias (a currency
/// advance is kept by its hryvnia amount). The register definition is generated from it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "accountable",
    label = "Розрахунки з підзвітними особами",
    balance
)]
pub struct AccountableRecord {
    #[dim(label = "Працівник")]
    pub employee: Ref<Employee>,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The definition of the `accountable` register (generated from [`AccountableRecord`]).
pub(crate) fn def() -> RegisterDef {
    AccountableRecord::register_def()
}

/// The rule of the amount: `engine.accountable_matches_ledger`.
pub const AMOUNT_RULE: RuleDecl = RuleDecl {
    code: "engine.accountable_matches_ledger",
    label: "Розрахунки з підзвітними особами відповідають рахунку 372",
    norm: "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 37, субрах. 372 (аналітика — за кожним дебітором, підзвітною особою); наказ № 356 п. 7",
    meta,
};

/// The compared amount of `accountable`.
pub const AMOUNT: ResourceRule = ResourceRule::new(
    AccountableRecord::F.amount.name(),
    Measure::Amount,
    AMOUNT_RULE,
);

/// The mirror of `accountable` on the ledger: 372 (Дт − Кт) per employee. A side can be typed in
/// any of these places: an accountable person's opening debt, a manual issue or return, an «Інша
/// операція» with 372 (every money document moves `accountable`).
pub fn mirror() -> Mirror {
    Mirror::on(REGISTER, ACCOUNTABLE_ACCOUNTS)
        .dim(
            AccountableRecord::F.employee.name(),
            From::Subconto(EMPLOYEE),
        )
        .compare(AMOUNT)
        .requires(&[EMPLOYEE])
        .side_rules(&AccountableSide)
}

/// `engine.accountable_matches_ledger` (derived from [`mirror`]).
pub fn accountable_matches_ledger() -> MirrorRule {
    mirror().rule_of(&AMOUNT)
}

/// The side rules of `accountable`: the reason of a required employee.
struct AccountableSide;

impl SideRules for AccountableSide {
    fn why(&self, kind: &str) -> &'static str {
        if kind == "employee" {
            " (Інструкція № 291, рах. 37: розрахунки з підзвітними особами ведуться за кожною особою; без працівника борг не побачать контроль видачі під звіт і «Авансовий звіт»)"
        } else {
            ""
        }
    }
}

/// The metadata of `engine.accountable_matches_ledger`.
pub(crate) fn meta(m: RuleMeta) -> RuleMeta {
    let (y, mo, d) = LEDGER_REDACTION;
    m.norm(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 3 абз. 2", y, mo, d))
        .also(Basis::verified(
            "Інструкція № 291",
            "рах. 37, субрах. 372",
            2025,
            12,
            23,
        ))
        .also(Basis::verified("Наказ Мінфіну № 356", "п. 7", 2023, 11, 6))
        .also({
            let (y, mo, d) = REDACTION_996;
            Basis::verified("Закон № 996-XIV", "ст. 9 ч. 1", y, mo, d)
        })
        .area("mirror")
        .level(Level::L2)
        .gate(Gate::Commit)
        // No accounting scenario and none of the 5 demo templates breaks this rule (checked as
        // Warn: 0 findings).
        .outcome(Outcome::Bug)
        .since(crate::accounting::invariants::SINCE)
        .cost(Cost::PerRecorder)
        .registers(&[REGISTER])
        .accounts(ACCOUNTABLE_ACCOUNTS)
        // The documents of the core; those of the modules (cash and bank documents, the advance
        // report, the payroll) are declared by their owners with `AppBuilder::legal_path`.
        .legal_paths(&["opening_balance", "manual_operation"])
        .violation_test(
            "engine/crates/engine/tests/it/integrity_mirrors.rs::an_entry_on_372_without_its_accountable_movement_is_rolled_back",
        )
}

#[cfg(test)]
mod tests {
    /// The fold of the balances of accountable persons (`platform::storage::tables`,
    /// `ACCOUNTABLE_BALANCES`) refers to this register by its code.
    #[test]
    fn the_fold_of_the_balances_names_this_register() {
        assert_eq!(super::REGISTER, "accountable");
    }
}
