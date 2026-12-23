//! The legal norms the module owns: the module declares the 27 norms of wages and HR records (the
//! core declares none of them), its data file holds their built-in versions, and they are read as
//! the types of their keys.

use engine::kernel::{self as kernel, Amount, Currency, Days, Hours, Percent};
use engine::norms::BasisKind;
use engine::prelude::*;
use mod_payroll::hr::model::norms::keys as hr;
use mod_payroll::payroll::model::norms as payroll;
use rust_decimal_macros::dec;

use super::common::{TestApp, app, date};

/// The codes of the 27 wage and HR record norms of the module.
const MOVED: [&str; 27] = [
    "payroll.min_wage_hourly",
    "payroll.subsistence_min_child_0_6",
    "payroll.subsistence_min_child_6_18",
    "payroll.psp_amount",
    "payroll.psp_income_limit",
    "payroll.esv_rate_disabled",
    "payroll.indexation_threshold",
    "payroll.indexation_reset_month",
    "payroll.cpi_monthly",
    "payroll.maternity_days_normal",
    "payroll.maternity_days_complicated",
    "payroll.maternity_days_chornobyl",
    "payroll.alimony_min_share_of_pm",
    "payroll.deduction_limit_general",
    "payroll.deduction_limit_writs_total",
    "payroll.deduction_limit_alimony",
    "payroll.deduction_limit_damage",
    "hr.reservation_salary_mult",
    "hr.reservation_avg_salary_mult",
    "hr.tck_notice_days",
    "hr.vod_max_age_hours",
    "payroll.diia_pdfo_rate",
    "payroll.diia_pdfo_limit_eur",
    "payroll.diia_min_avg_pay_eur",
    "payroll.diia_min_specialists",
    "payroll.diia_min_qualified_share",
    "payroll.diia_indexation",
];

/// `norms.list` names the module as the owner of each of the 27 norms, and the core declares none
/// of them. The HR record norms, including е-ВОД, are in the payroll group.
#[test]
fn the_module_owns_the_norms_of_the_wages() {
    let mut t = app();
    let list = t.ok("norms.list", json!({}));
    let items = list.as_array().expect("a list");
    for code in MOVED {
        let item = items
            .iter()
            .find(|d| d["code"] == code)
            .unwrap_or_else(|| panic!("{code} is declared"));
        assert_eq!(item["owner"], "payroll", "{code}");
        assert!(
            engine::norms::NORM_DEFS.iter().all(|d| d.code != code),
            "the core declares {code}"
        );
    }
    let group = |code: &str| {
        items
            .iter()
            .find(|d| d["code"] == code)
            .map(|d| d["group"].clone())
            .unwrap_or_else(|| panic!("{code}"))
    };
    for code in [
        "hr.vod_max_age_hours",
        "hr.chornobyl_leave_days",
        "hr.veteran_leave_days",
        "hr.creative_activity_leave_max_days",
        "hr.military_registration_age_from",
        "hr.military_reserve_age_limit",
    ] {
        assert_eq!(group(code), "PAYROLL", "{code}");
    }
    assert_eq!(group("payroll.diia_pdfo_rate"), "DIIA_CITY");
}

/// The built-in values, read through the module's keys.
#[test]
fn the_built_in_values_read_as_the_types_of_the_keys() {
    let t = app();
    let d = date("2026-03-01");
    t.read(|ctx| {
        assert_eq!(
            payroll::MIN_WAGE_HOURLY
                .on(ctx, d)?
                .round(kernel::Rounding::Kopeck),
            Amount::new(dec!(52.00))
        );
        assert_eq!(
            payroll::SUBSISTENCE_MIN_CHILD_6_18.on(ctx, d)?,
            Amount::new(dec!(3512.00))
        );
        assert_eq!(
            payroll::PSP_INCOME_LIMIT.on(ctx, d)?,
            Amount::new(dec!(4660))
        );
        assert_eq!(
            payroll::DEDUCTION_LIMIT_ALIMONY.on(ctx, d)?.value(),
            dec!(0.70)
        );
        assert_eq!(
            payroll::DEDUCTION_LIMIT_GENERAL.on(ctx, d)?.value(),
            dec!(0.20)
        );
        assert_eq!(payroll::MATERNITY_DAYS_NORMAL.on(ctx, d)?, Days::new(126));
        assert_eq!(
            payroll::INDEXATION_THRESHOLD.on(ctx, d)?,
            Percent::from_int(103)
        );
        assert_eq!(
            payroll::INDEXATION_RESET_MONTH.on(ctx, d)?,
            Some("2026-01".parse::<Period>().unwrap())
        );
        assert_eq!(
            payroll::CPI_MONTHLY.month(ctx, "2026-03".parse().unwrap())?,
            Some(Percent::new(dec!(101.7)))
        );
        let limit = payroll::DIIA_PDFO_LIMIT_EUR.on(ctx, d)?.unwrap();
        assert_eq!(
            (limit.amount(), limit.currency()),
            (Amount::from_int(240_000), Currency::EUR)
        );
        assert_eq!(
            payroll::DIIA_INDEXATION.on(ctx, d)?,
            Some(mod_payroll::payroll::domain::rules::DiiaIndexation::ExceptStartup)
        );
        // Before the regime of Дія Сіті (01.01.2022) the norms are not in force.
        assert_eq!(
            payroll::DIIA_PDFO_LIMIT_EUR.on(ctx, date("2021-12-31"))?,
            None
        );
        assert_eq!(payroll::DIIA_INDEXATION.on(ctx, date("2021-12-31"))?, None);
        assert_eq!(
            hr::RESERVATION_SALARY_MULT
                .on(ctx, date("2026-08-31"))?
                .map(|m| m.exact())
                .unwrap()
                .decimal(),
            dec!(2.5)
        );
        assert_eq!(
            hr::RESERVATION_SALARY_MULT
                .on(ctx, date("2026-09-01"))?
                .map(|m| m.exact())
                .unwrap()
                .decimal(),
            dec!(3.0)
        );
        assert_eq!(hr::TCK_NOTICE_DAYS.on(ctx, d)?, Days::new(7));
        // In force from 27.06.2026 (Порядок № 1487 зі змінами постанови № 812). Before that the
        // norm is «не діє»: there is no requirement on the age of the document.
        assert_eq!(hr::VOD_MAX_AGE_HOURS.on(ctx, d)?, None);
        assert_eq!(
            hr::VOD_MAX_AGE_HOURS.on(ctx, date("2026-07-01"))?,
            Some(Hours::from_int(72))
        );
        Ok(())
    });
}

/// The values of 2027 follow Закон № 5119-IX (Держбюджет-2027, ст. 6: прожитковий мінімум для
/// працездатних осіб 3 691 грн) and ПКУ: пп. 169.1.1 — 3 691 × 50 % = 1 845,50; пп. 169.4.1 —
/// 3 691 × 1,4 = 5 167,40, rounded to the nearest 10 hryvnias — 5 170. The calculations of 2027
/// read them.
#[test]
fn the_values_of_2027_are_enacted() {
    let t = app();
    for (code, value) in [
        ("payroll.psp_amount", "1845.50"),
        ("payroll.psp_income_limit", "5170"),
    ] {
        let list = t.read(|ctx| {
            if code == payroll::PSP_AMOUNT.code() {
                payroll::PSP_AMOUNT.versions(ctx)
            } else {
                payroll::PSP_INCOME_LIMIT.versions(ctx)
            }
        });
        let p = list
            .iter()
            .find(|p| p.valid_from == date("2027-01-01"))
            .unwrap_or_else(|| panic!("{code}"));
        assert_eq!((p.status, p.value.as_str()), (BasisKind::Enacted, value));
    }
    // 2026: 3 328 × 50 % = 1 664,00 (Закон № 4695-IX, ст. 7)
    assert_eq!(
        t.read(|ctx| payroll::PSP_AMOUNT.on(ctx, date("2026-12-31"))),
        Amount::new(dec!(1664.00))
    );
    assert_eq!(
        t.read(|ctx| payroll::PSP_AMOUNT.on(ctx, date("2027-02-01"))),
        Amount::new(dec!(1845.50))
    );
}

/// A version of a module norm is checked against the module's declared description: a fraction of
/// days for `hr.tck_notice_days` and a series value on a day other than the first are rejected
/// (1001), naming the field.
#[test]
fn a_version_is_checked_by_the_description_of_the_module() {
    let mut t: TestApp = app();
    let err = t.err(
        "norms.versions.set",
        json!({"code": "hr.tck_notice_days", "validFrom": "2028-01-01", "value": "7.5"}),
    );
    assert_eq!(err.code, 1001);
    let err = t.err(
        "norms.versions.set",
        json!({"code": "payroll.cpi_monthly", "validFrom": "2026-09-15", "value": "100.5"}),
    );
    assert_eq!(err.code, 1001);
}
