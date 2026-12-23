//! The `finance` section of the accounting policy: section 15 «Фінансові інструменти» of the order
//! on the accounting policy (its clause numbers are permanent), held in one typed structure
//! [`FinancePolicy`].
//!
//! | Key | Values | Default | Meaning |
//! |---|---|---|---|
//! | `finance.feeRecognition` | `AMORTIZED` / `IMMEDIATE` | `AMORTIZED` | the one-off fee for granting a loan ([`FeeRecognition`]) |
//! | `finance.cashEquivalentMonths` | 1–12 | 3 (its declaration) | the longest term of a deposit that is a cash equivalent ([`cash_equivalent_months`]) |

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};

/// How the one-off fee of a bank for granting a loan is recognised (policy option
/// `finance.feeRecognition`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeeRecognition {
    /// The default: the fee is part of the financial liability's first measurement (НП(С)БО 13
    /// п. 29: «витрат, які безпосередньо пов'язані з придбанням або вибуттям фінансового
    /// інструмента (комісійні …)») and is amortised over the term at the effective interest rate
    /// (п. 31: amortised cost; НП(С)БО 12 п. 3: the effective rate method, not equal parts).
    /// Entries: Дт 50/60 Кт 311 on payment, Дт 952 Кт 50/60 at every month end.
    #[value(code = "AMORTIZED", label = "За ефективною ставкою")]
    Amortized,
    /// The option: expensed immediately in the month the bank charged it (Дт 952 Кт 311). An
    /// enterprise may choose this for an immaterial fee (НП(С)БО 1 розд. I п. 3: management sets
    /// materiality; НП(С)БО 31 п. 4).
    #[value(code = "IMMEDIATE", label = "Одразу на витрати")]
    Immediate,
}

impl FeeRecognition {
    /// The option's value in `policy`, or its metadata default if not set.
    pub fn of(policy: &AccountingPolicy) -> Result<Self> {
        Ok(FinancePolicy::from_policy(policy)?.fee_recognition)
    }
}

/// The `finance` section of the accounting policy: every field is an option on the policy form and
/// a printed clause in section 15 of the order ([`clauses`]).
#[derive(DocFields, PolicySection, Debug, Clone, Copy, PartialEq, Eq)]
#[policy(section = "finance")]
pub struct FinancePolicy {
    /// How the one-off fee for granting a loan is recognised ([`FeeRecognition`]).
    #[field(
        label = "Комісія за кредитом",
        default_value(json!(FeeRecognition::Amortized.code()))
    )]
    #[option(element)]
    pub fee_recognition: FeeRecognition,
    /// The longest term, in months, of a deposit kept as a cash equivalent. This is the only place
    /// the number is defined: it is an accounting policy criterion, not a norm (НП(С)БО 1 розд. I
    /// п. 3 defines a cash equivalent, «короткострокові високоліквідні фінансові інвестиції … з
    /// незначним ризиком зміни вартості», without a term; three months is МСБО 7 п. 7 practice).
    /// `policy.set` checks the limits from the metadata.
    #[field(
        label = "Депозит — еквівалент грошових коштів: строк до, місяців",
        default_value(json!(3)),
        range(1, 12),
        hint = "Депозит до цього строку — еквівалент грошових коштів (313/314)"
    )]
    #[option(element)]
    pub cash_equivalent_months: i64,
}

impl FinancePolicy {
    /// Reads the options from an accounting policy through the only reader,
    /// `AccountingPolicy::section`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<FinancePolicy>()
    }

    /// The term of a cash equivalent as a whole number of months from 1 to 12; another value
    /// (stored before the check of `policy.set`) is the error of the option.
    fn months(&self) -> Result<u32> {
        u32::try_from(self.cash_equivalent_months)
            // saturate: a negative number of months is the error of the option (the doc comment above)
            .ok()
            .filter(|m| (1..=12).contains(m))
            .ok_or_else(|| {
                Error::field(
                    format!(
                        "policy.{}.{}",
                        FinancePolicy::KEY,
                        FinancePolicy::F.cash_equivalent_months.name()
                    ),
                    "Строк депозиту — еквівалента грошових коштів: ціле число місяців від 1 до 12",
                )
            })
    }
}

/// The declared default of the option `finance.cashEquivalentMonths`.
pub fn cash_equivalent_months_default() -> Result<u32> {
    FinancePolicy::from_policy(&AccountingPolicy::default())?.months()
}

/// The longest term, in months, of a deposit kept as a cash equivalent (313 / 314, row 1165): the
/// option `finance.cashEquivalentMonths` of `policy`, or its declared default if blank.
pub fn cash_equivalent_months(policy: &AccountingPolicy) -> Result<u32> {
    FinancePolicy::from_policy(policy)?.months()
}

/// The clauses of section 15 of the order.
pub fn clauses(_group: Option<&str>, o: FieldMeta) -> PolicyEntry {
    if o.name == FinancePolicy::F.fee_recognition.name() {
        // Amortisation is the default for every enterprise (НП(С)БО 13 п. 2 has no exception for
        // small ones); immediate expensing is a policy option justified by materiality.
        o.clause(1)
            .norm_verified(
                "НП(С)БО 13 «Фінансові інструменти»",
                "п. 29, 31",
                2024,
                1,
                3,
            )
            .into()
    } else {
        // Three months is a criterion of the policy, the norm is the definition of НП(С)БО 1 (an
        // option, not a norm).
        o.clause(2)
            .norm_verified(
                "НП(С)БО 1 «Загальні вимоги до фінансової звітності»",
                "розд. I п. 3",
                2025,
                12,
                23,
            )
            .into()
    }
}

/// Registers section 15 of the order on the accounting policy and its typed options (`policy.set`
/// rejects whatever their reader rejects, with paths `policy.finance.…`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::section(PolicyOrderSection::new(
        super::MODULE,
        15,
        "Фінансові інструменти",
    )));
    m.policy(Policy::typed::<FinancePolicy>(clauses));
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::{FieldId, FieldSet, FieldValue, TypedRow};

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(FinancePolicy::KEY, section);
        p
    }

    /// A policy whose section sets one option.
    fn with<T: FieldValue>(field: FieldId<T, FinancePolicy>, value: T) -> AccountingPolicy {
        let mut section = Row::new();
        section.write_explicit(field, value);
        policy(Value::Object(section))
    }

    /// The fee is amortised by default and expensed immediately with the option.
    #[test]
    fn the_recognition_of_the_fee() {
        assert_eq!(
            FeeRecognition::of(&AccountingPolicy::default()).unwrap(),
            FeeRecognition::Amortized
        );
        assert_eq!(
            FeeRecognition::of(&with(
                FinancePolicy::F.fee_recognition,
                FeeRecognition::Immediate
            ))
            .unwrap(),
            FeeRecognition::Immediate
        );
        // An unknown value is the error of the option, not the default.
        let mut section = Row::new();
        section.insert(
            FinancePolicy::F.fee_recognition.name().to_string(),
            Value::from("LATER"),
        );
        assert!(FeeRecognition::of(&policy(Value::Object(section))).is_err());
    }

    /// Three months by the declaration, the option otherwise.
    #[test]
    fn the_term_of_a_cash_equivalent() {
        assert_eq!(cash_equivalent_months_default().unwrap(), 3);
        assert_eq!(
            cash_equivalent_months(&AccountingPolicy::default()).unwrap(),
            3
        );
        let months = FinancePolicy::F.cash_equivalent_months;
        assert_eq!(cash_equivalent_months(&with(months, 6)).unwrap(), 6);
        assert!(cash_equivalent_months(&with(months, 13)).is_err());
    }

    #[test]
    fn the_clauses_of_the_section() {
        let clauses: Vec<(String, u16)> = FinancePolicy::field_metas()
            .into_iter()
            .filter_map(|o| match clauses(None, o) {
                PolicyEntry::Numbered(n) => Some((n.field.name, n.no)),
                PolicyEntry::Plain(_) => None,
            })
            .collect();
        assert_eq!(
            clauses,
            [
                ("feeRecognition".to_string(), 1),
                ("cashEquivalentMonths".to_string(), 2)
            ]
        );
    }
}
