//! Property tests of the payroll invariants.

use engine::prelude::*;
use mod_payroll::payroll::domain::rules;
use proptest::prelude::*;
use rust_decimal_macros::dec;

use super::common::*;

fn amount_strategy(min: i64, max: i64) -> impl Strategy<Value = Amount> {
    (min..=max).prop_map(Amount::from_scaled)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Withholdings never exceed the income; the net is exactly income − PDFO − military levy.
    #[test]
    fn taxes_are_consistent(income in amount_strategy(1, 50_000_000), applied in any::<bool>()) {
        let psp = rules::psp(income, applied, a("1664"), a("4660"));
        prop_assert!(psp <= income);
        prop_assert!(!psp.is_negative());
        let pdfo = rules::pdfo(income, psp, dec!(0.18));
        let ml = rules::military_levy(income, dec!(0.05));
        prop_assert!(pdfo <= income.mul_dec(dec!(0.18)));
        let net = income - pdfo - ml;
        prop_assert!(net.is_positive());
        prop_assert_eq!(net + pdfo + ml, income);
    }

    /// The ESV base is within [min wage (full month), max base] for any positive accrual.
    #[test]
    fn esv_base_is_bounded(accrued in amount_strategy(1, 100_000_000), full in any::<bool>()) {
        let (mzp, max) = (a("8647"), a("172940"));
        let base = rules::esv_base(accrued, full, mzp, max);
        prop_assert!(base <= max);
        prop_assert!(base <= accrued.max_of(mzp));
        if full {
            prop_assert!(base >= mzp.min_of(max));
        } else {
            prop_assert_eq!(base, accrued.min_of(max));
        }
    }

    /// Salary for worked days is monotonic and equals the salary for a full month.
    #[test]
    fn salary_by_days_is_monotonic(salary in amount_strategy(100_000, 50_000_000), norm in 15u32..24, worked in 0u32..24) {
        let worked = worked.min(norm);
        let s = rules::salary_for_days(salary, dec!(1), worked, norm);
        prop_assert!(s <= salary);
        prop_assert_eq!(rules::salary_for_days(salary, dec!(1), norm, norm), salary);
        if worked > 0 {
            prop_assert!(rules::salary_for_days(salary, dec!(1), worked - 1, norm) <= s);
        }
    }

    /// Salary plus the top-up is never below the minimum wage for the worked time.
    #[test]
    fn top_up_reaches_the_minimum(salary in amount_strategy(0, 2_000_000), norm in 15u32..24, worked in 1u32..24) {
        let worked = worked.min(norm);
        let share = rules::time_share(dec!(1), i64::from(worked), i64::from(norm));
        let earned = rules::salary_for_days(salary, dec!(1), worked, norm);
        let topup = rules::min_wage_topup(a("8647"), share, earned);
        prop_assert!(!topup.is_negative());
        prop_assert!(earned + topup >= Amount::new(a("8647").decimal() * share));
    }

    /// Withholding split always sums up exactly.
    #[test]
    fn split_sums_up(total in amount_strategy(-1_000_000, 1_000_000), w1 in amount_strategy(0, 10_000_000), w2 in amount_strategy(0, 10_000_000)) {
        let parts = rules::split_by_weights(total, &[w1, w2]);
        prop_assert_eq!(parts.iter().copied().sum::<Amount>(), total);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// A posted payroll keeps the ledger consistent: 661 = net pay, 641/642/651 = taxes, and the
    /// trial balance is balanced; retroactive raises bring the month to the new salary.
    #[test]
    fn posted_payroll_matches_the_ledger(
        salary in 5_000i64..250_000,
        raise in 0i64..20_000,
        part_time in any::<bool>(),
        psp in any::<bool>(),
    ) {
        let mut t = app();
        let org = t.org("ТОВ «Властивості»");
        let rate = if part_time { "0.5" } else { "1" };
        let emp = employee(&mut t, org, "Випадковий В.", &salary.to_string(),
            json!({"hireDate": "2025-01-01", "workRate": rate, "psp": psp}));
        let feb = calculate_post(&mut t, org, "2026-02");
        post_hr(&mut t, "hr.transfer", org, "2026-03-02",
            json!({"employee": emp, "effectiveDate": "2026-02-01", "salary": (salary + raise).to_string(), "workRate": rate}));
        let march = calculate_post(&mut t, org, "2026-03");
        let mut to_pay = Amount::ZERO;
        let mut pdfo = Amount::ZERO;
        let mut ml = Amount::ZERO;
        let mut esv = Amount::ZERO;
        for doc in [&feb, &march] {
            let tx = taxes(doc, emp);
            to_pay += amt(&tx["toPay"]);
            pdfo += amt(&tx["pdfo"]);
            ml += amt(&tx["militaryLevy"]);
            esv += amt(&tx["esv"]);
            prop_assert_eq!(amt(&tx["accrued"]), amt(&tx["toPay"]) + amt(&tx["pdfo"]) + amt(&tx["militaryLevy"]));
        }
        prop_assert_eq!(t.net(org, "661", "2026-03-31"), -to_pay);
        prop_assert_eq!(t.net(org, "641", "2026-03-31"), -pdfo);
        prop_assert_eq!(t.net(org, "642", "2026-03-31"), -ml);
        prop_assert_eq!(t.net(org, "651", "2026-03-31"), -esv);
        let tb = t.trial_balance(org, "2026-02-01", "2026-03-31");
        prop_assert_eq!(tb.total("closeDr"), tb.total("closeCr"));
        // February after the retro: salary + top-up + recalc = what is due for the new salary
        let new_salary = Amount::from_int(salary + raise)
            .mul_dec(if part_time { dec!(0.5) } else { dec!(1) });
        let min_share = a("8647").mul_dec(if part_time { dec!(0.5) } else { dec!(1) });
        let due = new_salary.max_of(min_share);
        let feb_total = sum_kind(&t, &feb, emp, "salary") + sum_kind(&t, &feb, emp, "min_wage_topup")
            + sum_kind(&t, &march, emp, "recalc");
        prop_assert_eq!(feb_total, due);
        // ESV: February keeps its own base. The addition for February counts as March wages (Наказ
        // МФУ № 4, Д1 графа 09), so March ESV is 22% of the March base within the limits, and no
        // March line charges February.
        let feb_due = sum_kind(&t, &feb, emp, "salary") + sum_kind(&t, &feb, emp, "min_wage_topup");
        let feb_base = rules::esv_base(feb_due, true, a("8647"), a("172940"));
        prop_assert_eq!(amt(&esv_line(&feb, emp, "2026-02")["esv"]), feb_base.mul_dec(dec!(0.22)));
        let march_due = sum_kind(&t, &march, emp, "salary")
            + sum_kind(&t, &march, emp, "min_wage_topup")
            + sum_kind(&t, &march, emp, "recalc");
        let march_base = rules::esv_base(march_due, true, a("8647"), a("172940"));
        prop_assert_eq!(amt(&esv_line(&march, emp, "2026-03")["esv"]), march_base.mul_dec(dec!(0.22)));
        prop_assert!(march["tables"]["esv"].as_array().unwrap().iter().all(|l| l["actionPeriod"] != "2026-02"));
    }
}
