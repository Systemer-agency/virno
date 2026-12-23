//! `engine.rate_for_currency_operation`: a currency operation is valued at the NBU rate of its date
//! (НП(С)БО 21 п. 5: за валютним курсом на початок дня дати операції; ред. наказу Мінфіну № 460 від
//! 24.09.2024). A missing rate is an error of the posting itself (`ReadCtx::rate`: «Курс валюти …
//! не встановлено»). This rule warns when the rate the program found is stale: the last loaded rate
//! is older than the last working day before the operation, so the rate of the date was not loaded
//! and an earlier one was used. The NBU sets the official rate every working day, and it is in
//! force from the next working day; a rate set before days off is in force during them (постанова
//! Правління НБУ від 10.12.2019 № 148 on the official rate of the hryvnia, розд. III п. 10; it
//! replaced Положення № 496 of 12.11.2003; the text of п. 10 was read in the version of 02.09.2022,
//! and the current one is that of 31.03.2025 **(unverified)**). A rate record may be dated by the
//! day the rate was set or the day it takes effect, so a rate from the previous working day is not
//! a finding.

use serde::Serialize;

use super::links::value;
use chrono::NaiveDate;
use serde_json::{Value, json};

use super::SINCE_WAVE8;
use crate::accounting::fx::rate_on;
use crate::accounting::norms::keys::FX_RATE_ON_OPERATION_DATE;
use crate::error::Result;
use crate::platform::integrity::{
    ANY_ACCOUNT, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome,
    RecorderData, RuleMeta,
};

/// The code of `engine.rate_for_currency_operation`.
pub const RATE_FOR_CURRENCY_OPERATION: &str = "engine.rate_for_currency_operation";

/// The date from which the rate of `currency` in force on `date` was set, looked up once per check
/// run; `None` if there is no rate.
fn rate_date(ctx: &CheckCtx<'_>, currency: &str, date: NaiveDate) -> Result<Option<NaiveDate>> {
    let v = ctx.shared(&format!("rate_date:{currency}:{date}"), || {
        Ok(match rate_on(&ctx.read, currency, date)? {
            Some(r) => json!(r.valid_from),
            None => Value::Null,
        })
    })?;
    Ok(serde_json::from_value(v)?)
}

/// `engine.rate_for_currency_operation`.
pub struct RateForCurrencyOperation;

impl Invariant for RateForCurrencyOperation {
    fn code(&self) -> &str {
        RATE_FOR_CURRENCY_OPERATION
    }

    fn label(&self) -> &str {
        "Валютну операцію оцінено за курсом НБУ її дати"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 21 «Вплив змін валютних курсів» п. 5 (курс на початок дня дати операції)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 21 «Вплив змін валютних курсів»",
                "п. 5",
                2024,
                11,
                5,
            ))
            .also(Basis::new(
                "Постанова Правління НБУ від 10.12.2019 № 148 (офіційний курс гривні)",
                "розд. III п. 10 (дата дії курсу)",
            ))
            .area("fx")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since(SINCE_WAVE8)
            .cost(Cost::PerRecorder)
            .accounts(&[ANY_ACCOUNT])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // The rule «курс на початок дня дати операції» is in force from the date of its version
        // (НП(С)БО 21 п. 5, ред. наказу Мінфіну № 754, з 19.08.2014; наказ № 460 від 24.09.2024 did
        // not change it), so it is a switch of the engine, not a date here.
        if !FX_RATE_ON_OPERATION_DATE.in_force(&ctx.read, doc.date)? {
            return Ok(());
        }
        let mut seen: Vec<(String, NaiveDate)> = Vec::new();
        let cal = crate::calendar::NormCalendar::load(&ctx.read)?;
        for e in &doc.entries {
            let sides = [
                (&e.entry.dr_currency_code(), e.entry.dr_cur_amount()),
                (&e.entry.cr_currency_code(), e.entry.cr_cur_amount()),
            ];
            for (currency, cur) in sides {
                let Some(currency) = currency.as_deref().filter(|c| !c.is_empty() && *c != "UAH")
                else {
                    continue;
                };
                // A revaluation moves no currency.
                if cur.is_none_or(|c| c.is_zero()) {
                    continue;
                }
                let date = e.moment.date;
                let key = (currency.to_string(), date);
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let Some(set) = rate_date(ctx, currency, date)? else {
                    continue;
                };
                // One rule with the revaluation at the balance date.
                if !crate::accounting::fx::BalanceRate::is_stale(set, &cal, date) {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "Курс {currency} на {} не завантажено: операцію оцінено за курсом від {}",
                        kernel::format_date_ua(date),
                        kernel::format_date_ua(set)
                    ))
                    .key(value(&RateKey {
                        currency: &currency,
                        date,
                    }))
                    .at(date)
                    .details(value(&RateFigures {
                        currency: &currency,
                        date,
                        rate_date: set,
                    }))
                    .cause("Валютну операцію оцінюють за курсом НБУ на дату операції; курс цієї дати в базі відсутній")
                    // The rates screen is in «Банк і каса» (`cash.rates`); the program does not
                    // load NBU rates, so they are entered by hand.
                    .fix("Задайте курс НБУ на дату операції («Банк і каса» → «Курси валют») і перепроведіть документ"),
                );
            }
        }
        Ok(())
    }
}

/// The key of `engine.rate_for_currency_operation`.
#[derive(Serialize)]
struct RateKey<'a, C: Serialize + ?Sized> {
    currency: &'a C,
    date: chrono::NaiveDate,
}

/// The details of an `engine.rate_for_currency_operation` finding.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RateFigures<'a, C: Serialize + ?Sized> {
    currency: &'a C,
    date: chrono::NaiveDate,
    rate_date: chrono::NaiveDate,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    use crate::calendar::NormCalendar;

    fn fresh_rate_since(date: NaiveDate) -> NaiveDate {
        crate::accounting::fx::fresh_rate_since(&NormCalendar::builtin(), date)
    }

    fn previous_working_day(date: NaiveDate) -> NaiveDate {
        NormCalendar::builtin().previous_working_day(date)
    }

    #[test]
    fn a_rate_is_fresh_from_the_last_working_day_before() {
        // For an operation on Tuesday 03.03.2026, the rate of Monday 02.03; for Saturday 07.03, the
        // rate of Friday 06.03 (the working day before Monday 09.03).
        assert_eq!(fresh_rate_since(d(2026, 3, 3)), d(2026, 3, 2));
        assert_eq!(fresh_rate_since(d(2026, 3, 7)), d(2026, 3, 6));
        assert_eq!(fresh_rate_since(d(2026, 3, 9)), d(2026, 3, 6));
    }

    #[test]
    fn the_previous_working_day_skips_the_weekend() {
        // Monday 09.03.2026 → Friday 06.03.2026
        assert_eq!(previous_working_day(d(2026, 3, 9)), d(2026, 3, 6));
        assert_eq!(previous_working_day(d(2026, 3, 11)), d(2026, 3, 10));
        // Sunday 08.03.2026 → Friday 06.03.2026
        assert_eq!(previous_working_day(d(2026, 3, 8)), d(2026, 3, 6));
    }
}
