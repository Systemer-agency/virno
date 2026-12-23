//! The sign of the balances after the closing: declarations of the Т2 template `BalanceSign`
//! ([`crate::BalanceSign`]), judged at the end of every closed month (or year) and of the month
//! that the running closing closes. The step «Контрольні перевірки» (`final_checks`, 99) calls the
//! registry for them; `integrity.start` judges the closed months
//! ([`super::invariants::closing_months_in`]).
//!
//! | Code | What | Norm |
//! |---|---|---|
//! | `engine.closed_year_used_profit_zero` | 443 «Прибуток, використаний у звітному періоді» has no balance after the closing of the year | І291 субрах. 443 |
//! | `engine.class8_closed` | the accounts of class 8 (80–84) have no balance after the closing of the month (blocks it) | І291 клас 8 абз. 5 |
//! | `engine.wip_not_credit` | 23 «Виробництво» has no credit balance by division and product after the cost steps | І291 рах. 23; НП9 п. 6 абз. 3 |
//! | `engine.vacation_reserve_not_debit` | 471 «Забезпечення виплат відпусток» has no debit balance after the closing of the month | НП11 п. 4, 16, 17; І291 субрах. 471 |
//! | `engine.retail_markup_within_sale_value` | the trade markup of a store: 0 ≤ Кт 285 ≤ Дт 282 by warehouse after the closing of the month | НП9 п. 22; І291 субрах. 282, 285 |
//!
//! The accounts are those of the core chart (Наказ 291), not objects of the modules that post to
//! them, so the rules hold whichever module (or manual operation) wrote the entries.

use crate::accounting::format::{money, period_title};
use crate::invariants::{Allowed, BalanceSign, By, SignBreach, SignMoment};
use crate::prelude::*;
use crate::{Area, Basis, CheckCtx, Cost, Gate, Level, Outcome, RuleMeta};

use super::invariants::closing_months_in;

/// The edition of Інструкція № 291 against which the references were checked.
const R291: kernel::trace::Redaction = (2025, 12, 23);
/// The program version that introduced the rules.
const SINCE: &str = "0.5.0";

fn i291(article: &str) -> Basis {
    Basis::verified("Інструкція № 291", article, R291.0, R291.1, R291.2)
}

/// The end of every closed month of the area (and of the month being closed).
fn month_ends(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    Ok(closing_months_in(ctx, org, area)?
        .into_iter()
        .map(|(p, doc)| SignMoment {
            date: p.last_day(),
            document: doc,
            label: period_title(p),
        })
        .collect())
}

/// The end of every closed year of the area (December closed, or being closed).
fn year_ends(ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<SignMoment>> {
    Ok(month_ends(ctx, org, area)?
        .into_iter()
        .filter(|m| Period::of(m.date).is_year_end())
        .collect())
}

/// The account card of a breach's account for its month (the link of the step «Контрольні
/// перевірки»).
fn account_card(org: &Id, b: &SignBreach<'_>) -> Link {
    let period = Period::of(b.moment.date);
    crate::accounting::invariants::links::account_card(
        org,
        Some(period.first_day()),
        Some(period.last_day()),
        // saturate: a balance without accounts gets a blank name
        b.account.split(", ").next().unwrap_or_default(),
    )
}

fn key_text(b: &SignBreach<'_>) -> String {
    b.key
        .iter()
        .filter(|(_, name)| !name.is_empty())
        .map(|(_, name)| format!("«{name}»"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `engine.closed_year_used_profit_zero` (Т8): 443 is closed to 441 / 442 at the end of the
/// year (step `closing.close_443_to_441`, 95).
pub const USED_PROFIT: BalanceSign = BalanceSign {
    code: "engine.closed_year_used_profit_zero",
    label: "Після закриття року субрахунок 443 не має сальдо",
    norm: "Інструкція № 291 субрах. 443 (у кінці року закривається із субрахунками 441 та/або 442)",
    accounts: &[crate::acc::PROFIT_USED.code()],
    allowed: Allowed::Zero,
    by: By::Group,
    at_most: &[],
    moments: year_ends,
    message: |b| {
        format!(
            "{}: після закриття року субрахунок 443 «Прибуток, використаний у звітному періоді» має сальдо {}",
            b.moment.label,
            money(b.balance)
        )
    },
    cause: "Прибуток, використаний у звітному році (дивіденди, відрахування до резервного капіталу), наприкінці року переноситься на 441 «Прибуток нерозподілений» або 442 «Непокриті збитки»",
    fix: "Перевірте крок «Списання використаного прибутку (443 → 441, 442)» закриття грудня і перезакрийте місяць",
    link: Some(account_card),
    meta: |m: RuleMeta| {
        m.norm(i291("субрах. 443"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .violation_test("engine/crates/engine/src/accounting/closing/sign_rules.rs::used_profit_left_after_the_year_stops_december")
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    },
};

/// `engine.class8_closed` (Т8): expenses by element (class 8, 80–84) are written off monthly to 23
/// and 91–94 (Інструкція № 291 клас 8 абз. 5 «з щомісячним списанням сальдо»; the step
/// `class8_writeoff`, 8). A balance left after the closing is an expense that the step could not
/// attribute to a function account (no expense item, division or mapping): «Якщо рахунки 80–85 не
/// дорівнюють нулю, то помилка, закриття неможливе». The zero balance is the norm, so the block
/// holds under either scheme of the policy (85 is excluded from the chart of accounts by the order
/// № 148 of 26.05.2022).
pub const CLASS8: BalanceSign = BalanceSign {
    code: "engine.class8_closed",
    label: "Після закриття місяця рахунки класу 8 не мають сальдо",
    norm: "Інструкція № 291 клас 8 абз. 5 (щомісячне списання сальдо рахунків 80–84 у кореспонденції з рахунком 23 і рахунками класу 9)",
    // 89 is the technical account 899 of the write-off.
    accounts: &[
        crate::acc::MATERIAL_COSTS.code(),
        crate::acc::LABOR_COSTS.code(),
        crate::acc::SOCIAL_CONTRIBUTIONS.code(),
        crate::acc::AMORTIZATION.code(),
        crate::acc::OTHER_OPERATING_COSTS.code(),
        crate::acc::ELEMENT_COSTS_TRANSIT.code(),
    ],
    allowed: Allowed::Zero,
    by: By::Account,
    at_most: &[],
    moments: month_ends,
    message: |b| {
        format!(
            "Рахунок {} «{}» класу 8 має сальдо {} після закриття місяця",
            b.account,
            b.account_name,
            money(b.balance)
        )
    },
    cause: "Крок «Списання рахунків класу 8» не визначив, на який рахунок витрат (23, 91–94) списати витрати: проводка не має рахунку витрат документа, а стаття витрат і підрозділ — відповідності",
    fix: "Вкажіть статтю витрат або рядок довідника «Відповідність витрат класу 8» (стаття, підрозділ → 23, 91–94) і закрийте місяць ще раз",
    link: Some(account_card),
    meta: |m: RuleMeta| {
        m.norm(i291("клас 8 абз. 5"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    },
};

/// `engine.wip_not_credit`: after the month's cost steps (32–39) the work in progress of a division
/// and product is not negative; a credit balance on 23 means that the output was credited for more
/// than the actual costs.
pub const WIP: BalanceSign = BalanceSign {
    code: "engine.wip_not_credit",
    label: "Після закриття місяця рахунок 23 не має кредитового сальдо за підрозділом і продукцією",
    norm: "Інструкція № 291 рах. 23 (незавершене виробництво — дебетове сальдо); НП(С)БО 9 п. 6 абз. 3 (незавершене виробництво — запаси) (норму ще звіряємо: прямої норми про знак немає)",
    accounts: &[crate::acc::PRODUCTION.code()],
    allowed: Allowed::DebitOrZero,
    by: By::Kinds(&["division", "item"]),
    at_most: &[],
    moments: month_ends,
    message: |b| {
        let key = key_text(b);
        format!(
            "{}: після закриття рахунок 23 «Виробництво»{} має кредитове сальдо {}",
            b.moment.label,
            if key.is_empty() {
                String::new()
            } else {
                format!(" ({key})")
            },
            money(-b.balance)
        )
    },
    cause: "Випуск продукції списано з рахунку 23 на суму, більшу за фактичні витрати підрозділу: незавершене виробництво не може бути від'ємним",
    fix: "Перевірте документи випуску продукції і витрати підрозділу за місяць (планову собівартість, звіт «Калькуляція»), виправте їх і перезакрийте місяць",
    link: Some(account_card),
    meta: |m: RuleMeta| {
        m.norm(i291("рах. 23"))
            .also(Basis::new("НП(С)БО 9", "п. 6 абз. 3"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    },
};

/// `engine.vacation_reserve_not_debit`: a provision is a liability and is used only within its
/// credit balance: «На рахунку 471 залишається нульове, але не дебетове сальдо» (НП(С)БО 11 п. 4,
/// 16; п. 17: reviewed on every balance sheet date, the interim ones too). The reserve's closing
/// step moves the uses above the balance to the expenses of the month, so after a month closing 471
/// has no debit balance.
pub const VACATION_RESERVE: BalanceSign = BalanceSign {
    code: "engine.vacation_reserve_not_debit",
    label: "Після закриття місяця субрахунок 471 не має дебетового сальдо",
    norm: "НП(С)БО 11 п. 4 (забезпечення — зобов'язання), п. 16 (використовується лише для витрат, для яких створено), п. 17 (залишок переглядається на кожну дату балансу); Інструкція № 291 субрах. 471",
    accounts: &[crate::acc::VACATION_PROVISION.code()],
    allowed: Allowed::CreditOrZero,
    by: By::Group,
    at_most: &[],
    moments: month_ends,
    message: |b| {
        format!(
            "{}: на кінець місяця субрахунок 471 «Забезпечення виплат відпусток» має дебетове сальдо {}",
            b.moment.label,
            money(b.balance)
        )
    },
    cause: "На рахунок 471 списано більше, ніж на ньому було: забезпечення використовується лише в межах кредитового залишку, перевищення — витрати місяця",
    fix: "Перевірте записи на 471 за місяць (ручні операції, вступні залишки) і крок «Забезпечення виплат відпусток» закриття: відпускні понад залишок він сам відносить на витрати місяця; виправте і перезакрийте місяць",
    link: Some(account_card),
    meta: |m: RuleMeta| {
        m.norm(Basis::new("НП(С)БО 11", "п. 4, 16, 17"))
            .also(i291("субрах. 471"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    },
};

/// `engine.retail_markup_within_sale_value`: after the month's markup write-off (by the average
/// percentage, НП9 п. 22) the markup of a shop is a credit balance and at most the sale value of
/// its goods. It is checked per shop, not per item: after the write-off by the average percentage
/// individual items can legally have a «negative» markup.
pub const RETAIL_MARKUP: BalanceSign = BalanceSign {
    code: "engine.retail_markup_within_sale_value",
    label: "Торгова націнка магазину (285) після закриття місяця не від'ємна і не більша за вартість товарів у цінах продажу (282)",
    norm: "НП(С)БО 9 п. 22 (ціни продажу: середній відсоток торгової націнки); Інструкція № 291 субрах. 282, 285",
    accounts: &[crate::acc::TRADE_MARKUP.code()],
    allowed: Allowed::CreditOrZero,
    by: By::Kinds(&["warehouse"]),
    at_most: &["282"],
    moments: month_ends,
    message: |b| {
        let shop = key_text(b);
        let shop = if shop.is_empty() {
            String::new()
        } else {
            format!(" магазину {shop}")
        };
        match b.bound {
            Some(bound) if !b.balance.is_positive() => format!(
                "{}: після закриття торгова націнка{shop} (Кт 285) {} більша за вартість товарів у цінах продажу (Дт 282) {}",
                b.moment.label,
                money(-b.balance),
                money(bound.max_of(Amount::ZERO))
            ),
            _ => format!(
                "{}: після закриття торгова націнка{shop} (285) має дебетове сальдо {}",
                b.moment.label,
                money(b.balance)
            ),
        }
    },
    cause: "Націнку списано або оприбутковано не за тим магазином, або товари магазину в цінах продажу списано без націнки",
    fix: "Перевірте документи магазину за місяць і крок «Розрахунок і списання торгової націнки», виправте документи й перезакрийте місяць",
    link: Some(account_card),
    meta: |m: RuleMeta| {
        m.norm(Basis::verified("НП(С)БО 9", "п. 22", 2023, 1, 1))
            .also(i291("субрах. 282, 285"))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Warn)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
    },
};

/// The codes that the step «Контрольні перевірки» asks the registry for, in this order.
pub const CODES: [&str; 5] = [
    CLASS8.code,
    USED_PROFIT.code,
    WIP.code,
    VACATION_RESERVE.code,
    RETAIL_MARKUP.code,
];

pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    for rule in [CLASS8, USED_PROFIT, WIP, VACATION_RESERVE, RETAIL_MARKUP] {
        app.rule(rule);
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;
    use crate::testing::TestApp;

    /// The violation case of `engine.closed_year_used_profit_zero`: dividends declared in March (Дт
    /// 443 Кт 685 1 000,00) in an application without the step that closes 443 to 441
    /// (`closing.close_443_to_441` of mod-closing). The December closing stops with the rule's
    /// error, because 443 still has a balance of 1 000,00 after the year.
    #[test]
    fn used_profit_left_after_the_year_stops_december() {
        let mut t = TestApp::builder()
            .today(kernel::parse_date("2027-01-20").unwrap())
            .build();
        let org = t.org("ТОВ «Дивіденди»");
        t.manual(org, "2026-03-10", &[("443", "685", "1000")]);
        for m in 1..=11 {
            let period = format!("2026-{m:02}");
            let r = t.close_month(json!({"org": org, "period": period}));
            assert_eq!(r["closed"], true, "{r:#}");
        }
        let r = t.close_month(json!({"org": org, "period": "2026-12"}));
        assert_eq!(r["closed"], false, "{r:#}");
        let step = r["steps"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["code"] == "final_checks")
            .unwrap();
        let d = step["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == super::USED_PROFIT.code)
            .unwrap_or_else(|| panic!("{step:#}"));
        assert_eq!(d["severity"], "ERROR");
        assert_eq!(
            d["message"],
            "Грудень 2026: після закриття року субрахунок 443 «Прибуток, використаний у звітному періоді» має сальдо 1 000,00 грн"
        );
    }
}
