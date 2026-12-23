//! Section `trade` of the accounting policy: section 3 «Продаж і закупівля» of the order on the
//! accounting policy. The accounts of trade postings are the policy key `trade_accounts`
//! ([`super::accounts`]).
//!
//! **The minimum VAT base is not an option.** ПКУ п. 188.1 абз. 2: the base of a supply
//! «не може бути нижче ціни придбання таких товарів/послуг… за винятком» three cases (prices
//! under state regulation, gas for the population, electricity priced on the market), and a row
//! of the document claims its exemption itself (`minBaseExempt`). The law has no general switch,
//! so the policy has none either: the minimum base applies to every VAT payer
//! (`engine::vat::min_base::enabled`). Checked against the redaction of 01.11.2026.

//!
//!
//! **A supplier's discount on goods already sold follows a rule, not a choice:** the storno of the
//! cost of sales. The key `trade.purchaseAdjustmentSoldPart` (clause 3.2, numbered and not printed)
//! keeps its one value ([`SoldPart`]); `OTHER_INCOME` is retired ([`RETIRED`]).
//!
//! **How the limitation period is counted is an option:** `trade.limitationCounting`, clause 3.1,
//! numbered and not printed. It decides only the warning of the rule
//! `trade.offset_within_limitation` and is not an element of the accounting policy (Закон № 996-XIV
//! ст. 1). П. 12 and п. 19 of the Прикінцеві та перехідні положення ЦКУ say «продовжуються» up to
//! 29.01.2024 and «зупиняється» from 30.01.2024 and do not say how the rest of the period is
//! counted ([`LimitationCounting`]).

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};

/// Option of how the limitation period of a debt is counted after the quarantine and the
/// martial law ([`LimitationCounting`]).
pub const LIMITATION_COUNTING_OPTION: &str = TradePolicy::F.limitation_counting.name();

/// How the rule `trade.offset_within_limitation` counts the limitation period over the interval
/// 02.04.2020–03.09.2025 (policy option `trade.limitationCounting`). No default of the
/// type: the default is the metadata of the option ([`TradePolicy`]).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitationCounting {
    /// The default: the whole interval does not count, because «продовження» is a suspension, as
    /// the Supreme Court reads it (КГС ВС, 01.12.2025, справа № 906/1674/23, п. 136–139; Велика
    /// Палата, 02.07.2025, справа № 903/602/24, п. 96–97: the same chronology).
    #[value(code = "SUSPENSION", label = "Як Верховний Суд")]
    Suspension,
    /// The strict counting: up to 29.01.2024 the period was only extended (it could not end), and
    /// it stood still only from 30.01.2024 to 03.09.2025. A stricter control for an enterprise that
    /// wants it; the warning says that the Supreme Court counts otherwise.
    #[value(code = "STRICT", label = "Суворий")]
    Strict,
}

impl LimitationCounting {
    /// The value of the option in `policy` (the typed section [`TradePolicy`]).
    pub fn of(policy: &AccountingPolicy) -> Result<Self> {
        Ok(TradePolicy::from_policy(policy)?.limitation_counting)
    }
}

/// Option for where the price change of the goods already gone is booked ([`SoldPart`]).
pub const SOLD_PART_OPTION: &str = TradePolicy::F.purchase_adjustment_sold_part.name();

/// Where «Коригування надходження» books the price change of the receipt's goods that were already
/// gone in the year of the adjustment (the discount «зменшує собівартість реалізації червоним
/// сторно (Дт 902 Кт 631), а не визнається іншим операційним доходом»). For goods gone in an
/// earlier year it is always other income / expenses. It has one value, the rule; the key is kept
/// for the policy of old databases.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoldPart {
    /// The change follows the cost: a red storno of the cost of sales (Dt 902 Ct 631 −…) for the
    /// goods sold, or of the issue account for the goods issued otherwise (the checks agree to the
    /// kopeck).
    #[value(code = "COST_STORNO", label = "Сторно собівартості реалізації")]
    CostStorno,
}

/// The values removed from the options of the section: a stored record reads the legal code,
/// `policy.set` writes it with a warning.
pub const RETIRED: &[engine::policy::RetiredValue] = &[engine::policy::RetiredValue {
    path: "purchaseAdjustmentSoldPart",
    from: "OTHER_INCOME",
    to: "COST_STORNO",
    why: "зміна ціни вже проданого товару зменшує собівартість реалізації червоним сторно, а не визнається іншим операційним доходом (НП(С)БО 9 п. 9)",
}];

/// The `trade` section of the accounting policy: its options are clauses 3.1 and 3.2 of the order,
/// numbered and not printed (settings of the organization, not elements of the accounting policy,
/// Закон № 996-XIV ст. 1).
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "trade", retired = RETIRED)]
pub struct TradePolicy {
    /// The counting of the limitation period ([`LimitationCounting`]). No hint: the discovery of `policy.set` has a budget of
    /// 24 KiB (the norms are in the rule `trade.offset_within_limitation`).
    #[field(
        label = "Відлік позовної давності",
        default_value(json!(LimitationCounting::Suspension.code()))
    )]
    #[option(org_setting, no_amounts)]
    pub limitation_counting: LimitationCounting,
    /// Where the price change of goods already sold goes ([`SoldPart`]): one value, the rule. There
    /// is no hint because the discovery of `policy.set` has a budget (`server/tests/api_docs.rs`).
    #[field(
        label = "Знижка постачальника на продані товари",
        default_value(json!(SoldPart::CostStorno.code()))
    )]
    #[option(org_setting, amounts)]
    pub purchase_adjustment_sold_part: SoldPart,
}

impl TradePolicy {
    /// The section of a policy, read by the only reader, `AccountingPolicy::section`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<TradePolicy>()
    }
}

/// The clauses of section 3 of the order: 3.1 `limitationCounting`, 3.2
/// `purchaseAdjustmentSoldPart` (permanent numbers).
///
/// 3.1: by default the limitation period is counted by the Supreme Court's conclusion (КГС ВС,
/// 01.12.2025, № 906/1674/23); the strict counting is a value of the option. It is not an element
/// of the accounting policy (a warning of the program). No norm: the order does not print the
/// clause.
///
/// 3.2: the storno of the cost of sales; other income is retired. The element of the accounting
/// policy is the method of the issues (НП(С)БО 9 п. 16), not this.
fn clauses(_: Option<&str>, o: FieldMeta) -> PolicyEntry {
    let f = TradePolicy::F;
    if o.name == f.limitation_counting.name() {
        o.clause(1).into()
    } else {
        o.clause(2).into()
    }
}

/// Registers section 3 of the order on the accounting policy (its clause numbers are permanent).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // Nothing in the section is printed: its clauses are not elements of the accounting policy, so
    // the section is left out of the order. A printed clause added later will print it.
    m.policy(Policy::section(
        PolicyOrderSection::new(TradePolicy::KEY, 3, "Продаж і закупівля").printed(false),
    ));
    m.policy(Policy::typed::<TradePolicy>(clauses));
    // Registers the accounts of trade postings: the section `trade_accounts`.
    super::accounts::register(m);
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::typed::FieldSet;

    fn policy(section: Value) -> AccountingPolicy {
        let mut p = AccountingPolicy::default();
        p.merge_json(TradePolicy::KEY, section);
        p
    }

    /// The Supreme Court's counting by default, the strict one by the option; a value the option does not offer is an
    /// error of the section, not the default.
    #[test]
    fn the_counting_of_the_limitation_period() {
        assert_eq!(
            LimitationCounting::of(&AccountingPolicy::default()).unwrap(),
            LimitationCounting::Suspension
        );
        assert_eq!(
            LimitationCounting::of(&policy(json!({"limitationCounting": "STRICT"}))).unwrap(),
            LimitationCounting::Strict
        );
        match LimitationCounting::of(&policy(json!({"limitationCounting": "x"}))).unwrap_err() {
            Error::Validation { messages } => {
                assert_eq!(messages[0].field, "policy.trade.limitationCounting");
            }
            e => panic!("{e}"),
        }
    }

    /// The storno of the cost of sales; a stored `OTHER_INCOME` (retired) reads as the storno.
    #[test]
    fn the_sold_part_of_a_purchase_adjustment() {
        let of = |p: &AccountingPolicy| {
            TradePolicy::from_policy(p)
                .unwrap()
                .purchase_adjustment_sold_part
        };
        assert_eq!(of(&AccountingPolicy::default()), SoldPart::CostStorno);
        assert_eq!(
            of(&policy(
                json!({"purchaseAdjustmentSoldPart": "OTHER_INCOME"})
            )),
            SoldPart::CostStorno
        );
    }

    /// Both options of the section are on the form, settings of the organization.
    #[test]
    fn every_option_of_the_section_is_on_the_form() {
        let uses = TradePolicy::options();
        assert_eq!(uses.len(), TradePolicy::field_metas().len());
        let names: Vec<&str> = uses.iter().map(|(f, _)| f.name.as_str()).collect();
        assert_eq!(names, [LIMITATION_COUNTING_OPTION, SOLD_PART_OPTION]);
        assert!(uses.iter().all(|(_, u)| matches!(
            u,
            engine::policy::OptionUse::Form {
                class: engine::policy::OptionClass::OrgSetting,
                setup: false,
                group: false,
                ..
            }
        )));
    }
}
