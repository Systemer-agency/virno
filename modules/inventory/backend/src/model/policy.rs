//! The `inventory` section of the accounting policy: how often inventories are tested for
//! impairment, i.e. on which balance sheet dates they are carried at the lower of cost and net
//! realisable value (`nrvTestPeriod`, П(С)БО 9 п. 24; the closing step `inventory.nrv_writedown`).
//! It also reads the inventory method of the core policy by month ([`MethodCache`], НП(С)БО 9
//! п. 16).

use engine::app::{Policy, PolicyEntry};
use engine::policy::PolicySection;
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum};

/// Title of the section on the policy form and in the printed order on the accounting policy.
pub const SECTION_LABEL: &str = "Склад і собівартість";

/// Section 4 of the accounting policy order; for an organization without inventories it reads «не
/// застосовується».
pub fn order_section() -> PolicyOrderSection {
    PolicyOrderSection::new(super::MODULE, 4, SECTION_LABEL)
        .applies(Visibility::flag(engine::ProfileFlag::HasInventory))
}

/// Clause 4.2 of the order: НП(С)БО 9 п. 7 lets an enterprise take the name of an inventory or a
/// homogeneous group (kind) as the unit of accounting; the module keeps inventories by name (the
/// dimension `item` of the register `stock`). The norm was checked against the version of
/// 01.01.2023.
pub fn register_statements(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::statement(
        super::MODULE,
        2,
        "accountingUnit",
        "Одиницею бухгалтерського обліку запасів вважати їх найменування",
        Some(engine::Basis::verified(
            "НП(С)БО 9 «Запаси»",
            "п. 7",
            2023,
            1,
            1,
        )),
    ));
    // Clause 4.3: НП(С)БО 9 п. 9 allows two ways to treat transport and procurement costs: include
    // them in the initial cost of the stock they belong to, or keep them on a separate sub-account
    // and allocate them monthly by the average percentage. The program uses the first (an amount
    // without quantity adds to the cost of the lot, `engine::docs::manual_operation`). The text is
    // that of the version of 01.01.2023.
    m.policy(Policy::statement(
        super::MODULE,
        3,
        "transportCosts",
        "Транспортно-заготівельні витрати включати до первісної вартості придбаних запасів, до яких вони належать; окремого субрахунку обліку транспортно-заготівельних витрат не вести",
        Some(engine::Basis::verified(
            "НП(С)БО 9 «Запаси»",
            "п. 9",
            2023,
            1,
            1,
        )),
    ));
}

/// The clause of the option `nrvTestPeriod`: 4.1 (a permanent number).
fn clauses(_: Option<&str>, f: FieldMeta) -> PolicyEntry {
    f.clause(1)
        // п. 24: the lower of the cost and the net realizable value; п. 25: «на дату балансу»
        // (redaction of 01.01.2023)
        .norm_verified("НП(С)БО 9 «Запаси»", "п. 24, 25", 2023, 1, 1)
        .into()
}

/// Option: the balance sheet dates on which inventories are tested for impairment.
pub const NRV_TEST_PERIOD_OPTION: &str = "inventory.nrvTestPeriod";

/// The refusal of «на кінець року» to an organization with the interim balance dates
/// (`engine::year_frame::category::annual_balance_only`).
pub const NRV_YEAR_REFUSED: &str = "Запаси на дату балансу оцінюються за найменшою з двох оцінок — собівартістю або чистою вартістю реалізації (НП(С)БО 9 п. 24, 25), а підприємство, крім мікропідприємства й непідприємницького товариства, складає баланс і на кінець I кварталу, півріччя, дев'яти місяців (Закон № 996-XIV ст. 13 ч. 1; НП(С)БО 1 розд. II п. 1). «На кінець року» — лише для того, хто складає тільки річну звітність (Порядок № 419 п. 2): оберіть «Щокварталу» чи «Щомісяця» або вкажіть у картці організації категорію «Мікропідприємство» чи склад звітності «Мікро»";

/// Registers the section's options on the policy form (`meta.policyOptions`) and the `policy.set`
/// check that rejects «на кінець року» for an organization with interim balance sheet dates,
/// because it is not a legal option for it.
pub fn register_options(m: &mut ModuleBuilder<'_>) {
    m.policy(Policy::typed::<InventoryPolicy>(clauses));
    m.contribute_arc::<engine::policy_checks::PolicyChecks>(std::sync::Arc::new(
        |ctx, req, issues| {
            let Ok(options) = InventoryPolicy::from_policy(req.policy) else {
                return Ok(());
            };
            if options.nrv_test_period == NrvTestPeriod::Year
                && !engine::year_frame::category::annual_balance_only(
                    ctx,
                    &req.org,
                    kernel::Year::of(req.valid_from),
                )?
            {
                issues.error(format!("policy.{NRV_TEST_PERIOD_OPTION}"), NRV_YEAR_REFUSED);
            }
            Ok(())
        },
    ));
}

/// The section `inventory` of the accounting policy: its one option is clause 4.1 of
/// the order, an element of the accounting policy.
#[derive(DocFields, PolicySection, Debug, Clone, PartialEq)]
#[policy(section = "inventory")]
pub struct InventoryPolicy {
    #[field(
        label = "Перевірка запасів на знецінення (уцінка до ЧВР)",
        default_value(json!(NrvTestPeriod::Quarter.code())),
        hint = "Дата балансу, на яку запаси оцінюються за чистою вартістю реалізації (НП(С)БО 9 п. 24)"
    )]
    #[option(element)]
    pub nrv_test_period: NrvTestPeriod,
}

impl InventoryPolicy {
    /// Reads the section from a policy, through the only reader, `AccountingPolicy::section`.
    pub fn from_policy(policy: &AccountingPolicy) -> Result<Self> {
        policy.section::<InventoryPolicy>()
    }
}

/// How often inventories are tested for impairment (`inventory.nrvTestPeriod`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum NrvTestPeriod {
    #[value(code = "MONTH", label = "Щомісяця")]
    Month,
    #[value(code = "QUARTER", label = "Щокварталу")]
    Quarter,
    #[value(code = "YEAR", label = "На кінець року")]
    Year,
}

impl NrvTestPeriod {
    /// The option's value in a policy. The default (from the option's metadata) is quarterly: the
    /// balance sheet dates of interim (quarterly) statements (НП(С)БО 1 п. 4; П(С)БО 9 п. 24 «на
    /// дату балансу»).
    pub fn of(policy: &AccountingPolicy) -> Result<Self> {
        Ok(InventoryPolicy::from_policy(policy)?.nrv_test_period)
    }

    /// Whether the end of `period` is a balance date to test, and the first month tested.
    pub fn interval(self, period: Period) -> Option<Period> {
        match self {
            NrvTestPeriod::Month => Some(period),
            NrvTestPeriod::Quarter => period.is_quarter_end().then(|| period.quarter_start()),
            NrvTestPeriod::Year => period.is_year_end().then(|| period.year_start()),
        }
    }
}

/// An organization's inventory method by month (a policy change takes effect only on the 1st): the
/// calculator `inventory.costing` and the replay of a key apply it to every event.
pub struct MethodCache {
    org: Id,
    by_month: std::collections::HashMap<Period, engine::InventoryMethod>,
}

impl MethodCache {
    pub fn new(org: Id) -> Self {
        MethodCache {
            org,
            by_month: std::collections::HashMap::new(),
        }
    }

    pub fn get(
        &mut self,
        ctx: &dyn engine::BoundedReads,
        date: Date,
    ) -> Result<engine::InventoryMethod> {
        let period = Period::of(date);
        if let Some(m) = self.by_month.get(&period) {
            return Ok(*m);
        }
        let m = ctx.policy(&self.org, period.first_day())?.inventory_method;
        self.by_month.insert(period, m);
        Ok(m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn balance_dates_by_policy() {
        let p = |s: &str| -> Period { s.parse().unwrap() };
        let q = NrvTestPeriod::of(&AccountingPolicy::default()).unwrap();
        assert_eq!(q, NrvTestPeriod::Quarter);
        assert_eq!(q.interval(p("2026-03")), Some(p("2026-01")));
        assert_eq!(q.interval(p("2026-02")), None);
        assert_eq!(
            NrvTestPeriod::Year.interval(p("2026-12")),
            Some(p("2026-01"))
        );
        assert_eq!(NrvTestPeriod::Year.interval(p("2026-09")), None);
        assert_eq!(
            NrvTestPeriod::Month.interval(p("2026-02")),
            Some(p("2026-02"))
        );
        let with = |code: &str| -> AccountingPolicy {
            let mut policy = AccountingPolicy::default();
            // The stored value as it is, an unknown one too.
            let mut section = Row::new();
            section.insert(
                InventoryPolicy::F.nrv_test_period.name().to_string(),
                Value::from(code),
            );
            policy.merge_json(InventoryPolicy::KEY, Value::Object(section));
            policy
        };
        assert_eq!(
            NrvTestPeriod::of(&with(NrvTestPeriod::Year.code())).unwrap(),
            NrvTestPeriod::Year
        );
        match NrvTestPeriod::of(&with("week")).unwrap_err() {
            Error::Validation { messages } => {
                assert_eq!(messages[0].field, "policy.inventory.nrvTestPeriod");
            }
            e => panic!("{e}"),
        }
    }
}
