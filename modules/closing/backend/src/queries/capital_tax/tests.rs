use super::*;

fn d(s: &str) -> NaiveDate {
    kernel::parse_date(s).unwrap()
}

#[test]
fn the_general_conditions_start_after_the_quarter_of_the_loss() {
    assert_eq!(after_quarter_of(d("2026-08-15")), d("2026-10-01"));
    assert_eq!(after_quarter_of(d("2026-07-01")), d("2026-10-01"));
    assert_eq!(after_quarter_of(d("2026-03-31")), d("2026-04-01"));
    assert_eq!(after_quarter_of(d("2026-12-01")), d("2027-01-01"));
}

#[test]
fn parts_of_a_year_with_both_regimes() {
    let special = RegimePeriod {
        from: d("2026-01-01"),
        to: d("2026-09-30"),
        special: true,
    };
    let general = RegimePeriod {
        from: d("2026-10-01"),
        to: d("2026-12-31"),
        special: false,
    };
    assert!(special.from_year_start() && !special.to_year_end() && !special.whole_year());
    assert!(!general.from_year_start() && general.to_year_end());
    let text = regime_change_text(2026, &[special, general], true);
    assert!(text.contains(
        "01.01.2026–30.09.2026 — особливі умови (податок на виведений капітал; річна декларація з додатком ДІЯ за період з 01.01.2026 по 30.09.2026"
    ));
    assert!(text.contains("01.10.2026–31.12.2026 — загальні умови"));
    assert!(text.contains("декларація за 2026 рік"));
    assert_eq!(
        period_text(d("2026-10-01"), d("2026-12-31")),
        "з 01.10.2026 по 31.12.2026"
    );
}

#[test]
fn appendix_elements_and_rows() {
    assert_eq!(DiaRow::element("1", 3), "R001G3");
    assert_eq!(DiaRow::element("2", 6), "R002G6");
    assert_eq!(DiaRow::element("14.4", 3), "R0144G3");
    assert_eq!(DiaRow::element("22.3", 3), "R0223G3");
    assert_eq!(DiaRow::element("46", 6), "R046G6");
    for kind in WithdrawalKind::ALL {
        let row = dia_row(*kind);
        assert_eq!(
            row.is_some(),
            !matches!(
                kind,
                WithdrawalKind::CfcAdjustedProfit | WithdrawalKind::Other
            ),
            "{kind:?}"
        );
        // The rate of the form's row follows the rate norm of the kind.
        if let Some(row) = row {
            let rates = DiaRates {
                standard: Percent::from_int(9),
                high: Percent::from_int(18),
            };
            assert_eq!(
                row.rate(&rates) == Percent::from_int(18),
                kind.high_rate(),
                "{kind:?}"
            );
        }
    }
    let code = |k: WithdrawalKind| k.rate_norm().code();
    assert_eq!(
        code(WithdrawalKind::RoyaltyExcess),
        "closing.diia_capital_tax_rate"
    );
    assert_eq!(
        code(WithdrawalKind::ArmLengthSale),
        "closing.diia_capital_tax_rate_high"
    );
    assert_eq!(
        code(WithdrawalKind::CfcAdjustedProfit),
        "closing.diia_capital_tax_rate_high"
    );
    assert_eq!(WithdrawalKind::Dividends.label(), "Виплата дивідендів");
    assert_eq!(
        CapitalTaxCharge::default()
            .account_for(WithdrawalKind::Dividends)
            .code(),
        engine::acc::INCOME_TAX_ORDINARY.code()
    );
    // «власний капітал» applies to the dividends only.
    let equity = CapitalTaxCharge::Equity;
    assert_eq!(
        equity.account_for(WithdrawalKind::Dividends).code(),
        engine::acc::PROFIT_USED.code()
    );
    for kind in WithdrawalKind::ALL {
        if *kind != WithdrawalKind::Dividends {
            assert_eq!(
                equity.account_for(*kind).code(),
                engine::acc::INCOME_TAX_ORDINARY.code(),
                "{kind:?}"
            );
            assert!(equity.overridden_for(*kind));
        }
    }
    assert!(!equity.overridden_for(WithdrawalKind::Dividends));
    assert!(!CapitalTaxCharge::Expense.overridden_for(WithdrawalKind::Other));
}
