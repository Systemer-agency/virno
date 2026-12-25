//! module-tree: only this area has the explanations of a calculation (`kernel::trace`) as a folder;
//! `explain/` becomes a standard folder when a second module explains its calculation in its own
//! folder.
//!
//! Explanations of the payroll calculation («Пояснення розрахунків»): the calculation rules of the
//! area and the traces of the numbers that the payroll documents compute.
//!
//! One file per area of the calculation, split like the rules of [`crate::payroll::domain::rules`]:
//! [`taxes`] (the bases, the social tax benefit, PDFO, the military levy, ESV, the net), [`salary`]
//! (the time-based pay, the top-up, the recalculation of past months, the other rows of the fill),
//! [`average`] (the averages and the payments based on them), [`indexation`], [`deductions`] and
//! [`payments`] (what the payment pays and withholds). Each file names the codes of its rules
//! ([`AREAS`]); whoever makes a calculation explainable registers and traces its rule.
//!
//! How a rule of an area becomes an explanation:
//!
//! * the area registers it with the builder of the engine, next to the other registries of the
//!   module, as a contribution to the point `engine::explain::CalcRules`:
//!   `m.contribute::<CalcRules>(CalcRule::new(taxes::PDFO,
//!   "…").norm(…).operand(…).reason(…).reads_norm(…).subject(ACCRUAL_DOC, "field:taxes/*/pdfo"))`;
//!   `App::build` rejects a rule whose parameters, policy options, document types or subject fields
//!   are unknown;
//! * the calculation takes its builder from the context (`ctx.explain().calc()`: on only in the
//!   recalculation of `doc.save`, off, and free, everywhere else), computes the number of the
//!   document from the same value and puts the trace at the address of that number
//!   (`ctx.explain().put(|| Subject::cell(T_TAXES, i, "pdfo"), c.finish(taxes::PDFO, &tax))`);
//! * the values that the fill sets (the accruals of `payroll.accrual`) are traced again on saving
//!   by `DocumentType::explain_filled` ([`salary::explain_filled`]) with the fill of one employee
//!   ([`crate::payroll::calc::MonthFill::employee`]).
//!
//! The arithmetic stays single: a rule of `domain::rules` gets a variant that builds the trace, and
//! the plain function calls it with the builder off.

pub mod average;
pub mod deductions;
pub mod indexation;
pub mod payments;
pub mod salary;
pub mod taxes;

/// Registers the calculation rules of the areas that explain their numbers: the taxes, the
/// averages, the time-based pay and the fill, the indexation, the deductions, the payments.
pub(crate) fn register(m: &mut engine::ModuleBuilder<'_>) {
    taxes::register(m);
    salary::register(m);
    average::register(m);
    // The indexation and the deductions.
    indexation::register(m);
    deductions::register(m);
    payments::register(m);
}

/// The rules whose numbers the fill of the payroll documents computes (`payroll.accrual`,
/// `payroll.salary_advance`), with the rules of their nested traces: the `x-calcRules` of
/// `payroll.calculate`, `payroll.preview` and `payroll.payrollAccrual.fill` (`Command::RULES`).
pub const ACCRUAL_RULES: &[&str] = &[
    salary::SALARY_BY_DAYS,
    salary::WORKED_DAYS,
    salary::MIN_WAGE_TOPUP,
    salary::RETRO_RECALC,
    salary::RETRO_RECALC_ABSENCE,
    salary::ADVANCE_OFFSET,
    salary::IDLE_PAY,
    salary::EXTRA_WORK,
    salary::ALLOWANCE,
    salary::ALLOWANCE_RECALC,
    salary::PLANNED_BONUS,
    salary::DELAY_COMPENSATION,
    average::SICK_PAY,
    average::MATERNITY_BENEFIT,
    average::AVERAGE_PAY,
    average::AVERAGE_1266,
    average::AVERAGE_100_OTHER,
    indexation::INDEXATION,
    deductions::DEDUCTION_BASE,
    deductions::ALIMONY,
    deductions::DEDUCTION_LIMITS,
    deductions::UNION_DUES,
    taxes::INCOME_BASES,
    taxes::PER_DIEM_EXCESS,
    taxes::PSP,
    taxes::PDFO,
    taxes::PDFO_DIIA_CITY,
    taxes::MILITARY_LEVY,
    taxes::ESV,
    taxes::ESV_DIIA_CITY,
    taxes::NET_PAY,
    taxes::INTERIM_WITHHOLDING,
];

/// The rules whose numbers «Заповнити» on a salary payment computes: the `x-calcRules` of
/// `payroll.salaryPayment.fill`.
pub const PAYMENT_RULES: &[&str] = &[
    payments::PAYMENT_DUE,
    payments::GPH_WITHHOLDING,
    taxes::NET_PAY,
    payments::PAYMENT_TOTAL,
];

/// The codes of the payroll's calculation rules by area, in the order of the areas.
pub const AREAS: &[(&str, &[&str])] = &[
    ("taxes", taxes::CODES),
    ("salary", salary::CODES),
    ("average", average::CODES),
    ("indexation", indexation::CODES),
    ("deductions", deductions::CODES),
    ("payments", payments::CODES),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn every_rule_of_the_design_has_one_area() {
        let codes: Vec<&str> = AREAS.iter().flat_map(|(_, c)| c.iter().copied()).collect();
        // 35 rules of the payroll and the total of the payment sheet, the compensation of the
        // delayed wages, the recalculation of a past month by a late absence, the regular allowance
        // of an order and its recalculation
        assert_eq!(codes.len(), 40);
        let unique: BTreeSet<&str> = codes.iter().copied().collect();
        assert_eq!(unique.len(), codes.len(), "a code is in two areas");
        for code in codes {
            let rule = code
                .strip_prefix("payroll.")
                .unwrap_or_else(|| panic!("{code}"));
            assert!(
                rule.starts_with(|c: char| c.is_ascii_lowercase())
                    && rule
                        .chars()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
                "{code}"
            );
        }
    }
}
