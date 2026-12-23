//! Typed exchange rates (`ReadCtx::rates`): a currency amount converts to hryvnias only at the rate
//! of its own currency, and a rate record without a positive rate is an error, not a zero rate that
//! yields zero hryvnias (НП(С)БО 21 п. 5: hryvnias are the currency amount times the rate).

use engine::testing::{TestApp, amount, date};
use kernel::{CurAmount, Currency};
use pretty_assertions::assert_eq;

fn usd(s: &str) -> CurAmount {
    CurAmount::new(amount(s), Currency::USD)
}

/// Writes directly, bypassing the write API, to produce the data of a damaged database.
fn damage(t: &mut TestApp, sql: &str) {
    t.write(|ctx| {
        engine::testing::unguarded(|| ctx.test_conn().execute_batch(sql))?;
        Ok(())
    });
}

#[test]
fn an_amount_in_a_currency_is_converted_at_the_rate_of_its_currency() {
    let mut t = TestApp::new();
    t.set_rate("USD", "2026-03-01", "41.2500");
    t.read(|ctx| {
        let on = date("2026-03-05");
        // 1 000,50 × 41,25 = 41 270,625 → 41 270,63 (to the kopeck, half away from zero)
        assert_eq!(ctx.rates().to_uah(usd("1000.50"), on)?, amount("41270.63"));
        assert_eq!(
            ctx.to_uah("USD", amount("1000.50"), on)?,
            amount("41270.63")
        );
        // The hryvnia as it is.
        assert_eq!(
            ctx.rates().to_uah(CurAmount::uah(amount("10.00")), on)?,
            amount("10.00")
        );
        let rate = ctx.rates().on(Currency::USD, on)?;
        assert_eq!(rate.valid_from(), Some(date("2026-03-01")));
        // No rate of the euro.
        let err = ctx
            .rates()
            .to_uah(CurAmount::new(amount("1"), Currency::EUR), on)
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Курс валюти EUR на 05.03.2026 не встановлено"
        );
        assert_eq!(ctx.rates().opt(Currency::EUR, on)?, None);
        Ok(())
    });
}

#[test]
fn a_record_of_a_rate_without_a_positive_rate_is_an_error_not_zero_hryvnias() {
    let mut t = TestApp::new();
    t.set_rate("USD", "2026-03-01", "41.2500");
    // A record damaged in the database (the write API never stores one: `set_rate` rejects a rate
    // that is not positive).
    damage(
        &mut t,
        "UPDATE pri_core_info_records SET value = '{}' WHERE register = 'exchange_rate'",
    );
    t.read(|ctx| {
        let on = date("2026-03-05");
        let text = "Запис курсу валюти USD від 01.03.2026 не має додатного курсу («»): \
                    встановіть курс на цю дату";
        assert_eq!(ctx.rate_opt("USD", on).unwrap_err().to_string(), text);
        assert_eq!(
            ctx.to_uah("USD", amount("100"), on)
                .unwrap_err()
                .to_string(),
            text
        );
        assert_eq!(
            ctx.rates().to_uah(usd("100"), on).unwrap_err().to_string(),
            text
        );
        Ok(())
    });
    damage(
        &mut t,
        "UPDATE pri_core_info_records SET value = '{\"rate\": \"0\"}' WHERE register = 'exchange_rate'",
    );
    t.read(|ctx| {
        let err = ctx
            .rate_opt("USD", date("2026-03-05"))
            .unwrap_err()
            .to_string();
        assert!(err.contains("не має додатного курсу («0»)"), "{err}");
        Ok(())
    });
}

/// An information record value that is not JSON (a damaged database) is a read error, never a
/// record without a value: a norm, a price or a policy would read as blank.
#[test]
fn a_record_whose_value_is_not_json_is_an_error_of_the_read() {
    let mut t = TestApp::new();
    t.set_rate("USD", "2026-03-01", "41.2500");
    damage(
        &mut t,
        "UPDATE pri_core_info_records SET value = '{\"rate\": ' WHERE register = 'exchange_rate'",
    );
    t.read(|ctx| {
        let err = ctx.rate_opt("USD", date("2026-03-05")).unwrap_err();
        assert_eq!(err.code(), -32603, "{err:?}");
        Ok(())
    });
}
