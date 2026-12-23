use super::*;
use rust_decimal_macros::dec;

#[test]
fn units_and_thousands() {
    assert_eq!(units_decimal(2038, 100), dec!(203.8));
    assert_eq!(units_decimal(204, 1000), dec!(204));
    assert_eq!(units_decimal(-420, 100), dec!(-42.0));
    let th = |d| Thousands::as_filed(d);
    assert_eq!(thousands_to_units(th(dec!(42.5)), 100), 425);
    assert_eq!(thousands_to_units(th(dec!(204)), 1000), 204);
    assert_eq!(thousands_to_units(th(dec!(1200.5)), 1000), 1201);
}

#[test]
fn presented_sums_in_thousands() {
    assert_eq!(presented_sum_text(1120, 1000), "1 120");
    assert_eq!(presented_sum_text(11210, 100), "1 121,0");
    assert_eq!(presented_sum_text(-4, 100), "−0,4");
    assert_eq!(presented_sum_text(0, 1000), "0");
}

#[test]
fn periods() {
    let d = |s: &str| kernel::parse_date(s).unwrap();
    let p = StatementPeriod::year_to(d("2026-09-30"));
    assert_eq!(p.from, d("2026-01-01"));
    assert_eq!(p.begin_date(), d("2025-12-31"));
    assert_eq!(p.previous().to, d("2025-09-30"));
    assert_eq!(year_earlier(d("2028-02-29")), d("2027-02-28"));
    assert_eq!(tax_period_of(d("2026-09-30")).kind().code(), 4);
    assert_eq!(tax_period_of(d("2026-12-31")).kind().code(), 5);
    assert_eq!(tax_period_of(d("2026-03-31")).kind().code(), 2);
    assert_eq!(tax_period_of(d("2026-05-31")).kind().code(), 1);
}

#[test]
fn year_earlier_handles_leap_day() {
    let d = |s: &str| kernel::parse_date(s).unwrap();
    assert_eq!(year_earlier(d("2026-03-31")), d("2025-03-31"));
    assert_eq!(year_earlier(d("2028-02-29")), d("2027-02-28"));
    assert_eq!(year_earlier(d("2029-02-28")), d("2028-02-29"));
    assert_eq!(year_earlier(d("2028-02-28")), d("2027-02-28"));
    assert_eq!(year_earlier(d("2026-09-30")), d("2025-09-30"));
}
