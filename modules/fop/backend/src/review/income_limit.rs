//! `fop.income_limit_use`: the use of the single tax income limit, a review in the light set and on
//! the «Потребує уваги» panel. It shows the state of the limit at the end of the period
//! (`LimitState`, the same as `fop.incomeLimit.get` and the report «Контроль ліміту доходу»).
//! Exceeding the limit is not a violation but an event the law gives time for: it is a warning
//! until the day of the application (п. 293.8 ПКУ, the 20th of the month after the quarter of the
//! excess), after which the core makes it an error; once the transition is registered there is no
//! remark. Using up the share of the limit set in `fop.income_limit_warning_percent` gives a
//! warning. The condition and the texts are those of the rule `fop.income_limit`
//! ([`limit::verdict`]). The thresholds are program settings, taken as they are.
//!
//! Its code is not `fop.income_limit`, because that is the code of the rule on the books that
//! reports the same state to the closing and to `integrity.start` (rules and reviews share one
//! namespace of codes, D02). The rule is seen with `special:audit`, the review with the report
//! «Контроль ліміту доходу».

use engine::access::Perm;
use engine::invariants::Basis;
use engine::prelude::*;
use engine::review::{
    Identity, MarkRule, Remark, RemarkObject, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};
use kernel::Percent;
use serde_json::json;

use crate::model::settings::INCOME_LIMIT_WARNING_PERCENT;
use crate::model::status::Timeline;
use crate::queries::limit::{self, CurrentFacts, LimitFacts, LimitState};

/// The code of the review.
pub const CODE: &str = "fop.income_limit_use";

/// Who sees it: the report «Контроль ліміту доходу».
const SUBJECTS: &[Perm] = &[Perm::report("fop.limit_monitor")];

/// The remark on the facts of the limit on `to`, if the verdict says anything ([`limit::verdict`]:
/// the one condition and the texts of the rule `fop.income_limit`; every field of the state goes
/// into the details). An excess is a warning with the deadline of the application (п. 293.8 ПКУ),
/// after which the core makes it an error; once the transition is registered there is no remark.
pub fn remark_of(f: &LimitFacts, warn_from: Percent, to: Date) -> Option<Remark> {
    remark_of_current(
        &CurrentFacts {
            facts: f.clone(),
            carried_from: None,
        },
        warn_from,
        to,
    )
}

/// The remark on the state of the limit on `to` ([`limit::current_facts`]): the previous year's
/// excess that was not followed by the transition names that year and is keyed by it.
pub fn remark_of_current(c: &CurrentFacts, warn_from: Percent, to: Date) -> Option<Remark> {
    let f = &c.facts;
    let v = limit::verdict(f, warn_from)?;
    let LimitState {
        group,
        limit,
        income,
        remaining,
        share,
        exceeded_on,
        transition_on,
        mobilized_excess,
        // The step `fop.limit_check` and the report say it: it is not a remark on the books.
        platform_income_note: _,
    } = &f.state;
    let details = json!({
        "group": group,
        "limit": limit,
        "income": income,
        "remaining": remaining,
        "share": share,
        "exceededOn": exceeded_on,
        "transitionOn": transition_on,
        "mobilizedExcess": mobilized_excess,
        "warningPercent": warn_from.value(),
        "applyBy": f.apply_by,
        "excessTax": f.excess_tax,
        "mobilized": f.mobilized,
    });
    let year = c.year(to);
    let mut r = Remark::warning(CODE, c.what(&v))
        .why(v.why())
        .fix(v.fix())
        .key(json!({"year": year}))
        .magnitude(v.magnitude().decimal())
        .at(to)
        .details(details)
        .norm("ПКУ п. 291.4 (граничний обсяг доходу групи), п. 293.4, 293.5, 293.8, пп. 298.2.3")
        .essence(json!({"year": year, "group": group, "exceededOn": exceeded_on}));
    if let Some(d) = v.deadline() {
        r = r.until(d);
    }
    Some(r)
}

/// The review `fop.income_limit_use`.
pub struct IncomeLimitUse;

impl Review for IncomeLimitUse {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Ліміт доходу ФОП",
            "Скільки ліміту доходу групи єдиного податку використано з 1 січня і чи перевищено його",
            Identity::AcrossPeriods,
            MarkRule::Grows,
            // The source: `fop.incomeLimit.get` (the report of the limit).
            Source::any_of(SUBJECTS),
        )
        .area("ФОП")
        .norm(Basis::verified("ПКУ", "п. 291.4", 2026, 11, 1))
        .also(Basis::new("ПКУ", "пп. 298.2.3"))
        .since("0.18.0")
        .default_on(true)
        .on_panel(true)
        // The fact of the rule is shown once. The rule remains the definition and the gate of the
        // closing, and a caller who sees this review does not see the rule's remark again.
        .shows_rule(crate::registers::fop_income::INCOME_LIMIT)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let t = Timeline::load(&read, &scope.org)?;
        // The previous year's excess not followed by the transition remains the current state (the
        // same reading as the signal «Ліміт доходу», `limit::current_facts`).
        let c = limit::current_facts(&read, &scope.org, &t, scope.to)?;
        let warn_from = INCOME_LIMIT_WARNING_PERCENT.get(&read)?;
        if let Some(mut r) = remark_of_current(&c, warn_from, scope.to) {
            let label = match read.org_profile(&scope.org)? {
                Some(_) => read.names().get(&scope.org.to_string()),
                None => scope.org.to_string(),
            };
            r = r.object(RemarkObject::organization(scope.org, label)).link(
                crate::registers::fop_income::report_link(
                    "fop.limit_monitor",
                    &scope.org,
                    // The report covers the year of the excess shown.
                    match c.carried_from {
                        Some(end) => Period::of(end),
                        None => Period::of(scope.to),
                    },
                ),
            );
            out.push(r);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(y: i32, m: u32, d: u32) -> Date {
        Date::from_ymd_opt(y, m, d).unwrap()
    }

    fn state(exceeded: bool) -> LimitState {
        LimitState {
            group: Some(3),
            limit: Some(Amount::from_int(10_091_049)),
            income: Amount::from_int(10_200_000),
            remaining: Some(Amount::from_int(-108_951)),
            share: Some("101.08".parse().unwrap()),
            exceeded_on: exceeded.then(|| day(2026, 11, 15)),
            transition_on: exceeded.then(|| day(2027, 1, 1)),
            mobilized_excess: Amount::from_int(5_000),
            platform_income_note: None,
        }
    }

    fn facts(st: LimitState, mobilized: Option<String>) -> LimitFacts {
        LimitFacts {
            apply_by: st.exceeded_on.map(|_| day(2027, 1, 20)),
            state: st,
            legal: false,
            rate_text: "за ставкою 15 % (п. 293.4 ПКУ)",
            excess_tax: Some(Amount::new("16342.65".parse().unwrap())),
            mobilized,
            transition_registered: false,
        }
    }

    /// `review_sources_complete`: every field of the state is in the remark.
    #[test]
    fn every_field_of_the_state_of_the_limit_is_in_the_remark() {
        let f = facts(state(true), Some("Дохід місяців військової служби".into()));
        let r = remark_of(&f, Percent::new(80.into()), day(2026, 11, 30)).unwrap();
        let v = serde_json::to_value(&r).unwrap().to_string();
        for needle in [
            "10091049",
            "10200000",
            "-108951",
            "101.08",
            "2026-11-15",
            "2027-01-01",
            "2027-01-20",
            "16342.65",
            "5000",
            "Дохід місяців військової служби",
            "\"group\":3",
            "\"warningPercent\":\"80\"",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        // An event with the deadline of the application, not an error of the books.
        assert_eq!(r.severity(), engine::closing::Severity::Warning);
        assert_eq!(r.deadline(), Some(day(2027, 1, 20)));
        assert_eq!(r.blocks(), None);
        // The years are two subjects.
        let next = remark_of(
            &facts(state(true), None),
            Percent::new(80.into()),
            day(2027, 1, 31),
        )
        .unwrap();
        assert_ne!(r.key_value(), next.key_value());
    }

    #[test]
    fn the_share_below_the_setting_and_a_registered_transition_say_nothing() {
        let mut st = state(false);
        st.share = Some("79.99".parse().unwrap());
        let warn = Percent::new(80.into());
        assert!(remark_of(&facts(st.clone(), None), warn, day(2026, 5, 31)).is_none());
        st.share = Some("80.00".parse().unwrap());
        let r = remark_of(&facts(st, None), warn, day(2026, 5, 31)).unwrap();
        assert_eq!(r.severity(), engine::closing::Severity::Warning);
        assert_eq!(r.deadline(), None);
        let mut done = facts(state(true), None);
        done.transition_registered = true;
        assert!(remark_of(&done, warn, day(2026, 12, 31)).is_none());
    }

    /// Checks the texts of the verdict: the excess, 15 % of it, the date of the application and the
    /// advice by group (group 3 does not change group); the share with a decimal comma and the name
    /// of the setting.
    #[test]
    fn the_texts_of_the_verdict() {
        let warn = Percent::new(80.into());
        let v = limit::verdict(&facts(state(true), None), warn).unwrap();
        assert_eq!(
            v.what(),
            "Дохід з початку року 10 200 000,00 грн перевищив ліміт групи 3 10 091 049,00 грн 15.11.2026 на 108 951,00 грн"
        );
        assert_eq!(
            v.why(),
            "Сума перевищення 108 951,00 грн оподатковується за ставкою 15 % (п. 293.4 ПКУ): 16 342,65 грн. З 01.01.2027 ви зобов'язані перейти на загальну систему оподаткування (пп. 3 пп. 298.2.3 ПКУ)"
        );
        assert_eq!(
            v.fix(),
            "Не пізніше 20.01.2027 подайте заяву про відмову від спрощеної системи оподаткування (п. 293.8 ПКУ) і оформіть документ «Податковий статус» з переходом на загальну систему з 01.01.2027"
        );
        assert!(!v.fix().contains("групи"));
        assert_eq!(v.magnitude(), Amount::from_int(108_951));
        let mut g1 = facts(state(true), None);
        g1.state.group = Some(1);
        assert!(
            limit::verdict(&g1, warn)
                .unwrap()
                .fix()
                .starts_with("Не пізніше 20.01.2027 подайте заяву про перехід до групи 2 чи 3 або про відмову від спрощеної системи оподаткування")
        );
        let mut near = state(false);
        near.income = Amount::from_int(9_900_000);
        near.share = Some("98.11".parse().unwrap());
        let n = limit::verdict(&facts(near, None), warn).unwrap();
        assert_eq!(
            n.what(),
            "Використано 98,11 % ліміту доходу групи 3: 9 900 000,00 грн з 10 091 049,00 грн, залишок 191 049,00 грн"
        );
        assert_eq!(
            n.why(),
            "Наростаючий дохід з початку року — 98,11 % граничного обсягу групи (п. 291.4 ПКУ); попередження — з 80 % (налаштування «Попереджати про наближення до ліміту доходу»)"
        );
    }
}
