//! Integrity rules of the personnel records, one file per concept:
//!
//! | file | rules | template |
//! |---|---|---|
//! | [`hire_notice`] | `payroll.hire_notice_submitted` | Т6 `CoverageByDeadline` |
//!
//! The «Перевірка зарплати» step (`payroll.check`) runs the closing gate rules through
//! `check_rules`; a diagnostic has the code of its rule.

pub mod hire_notice;
pub mod notices;

use engine::ModuleBuilder;

/// Registers the rules (after the documents and the closing steps they read).
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.rule(hire_notice::HIRE_NOTICE);
}
