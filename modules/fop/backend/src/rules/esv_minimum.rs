//! `fop.esv_minimum` (template Т4 `Bounded`): the ESV that an entrepreneur on the simplified system
//! accrues for himself for a month (Кт − Дт 651, subconto «Податок» = ЄСВ за себе) is at least the
//! minimum contribution. The minimum is the minimum wage of the month × `esv_rate`, for every month
//! with at least one day on which he is an entrepreneur and not exempt. The basis is Закон
//! № 2464-VI: ст. 8 ч. 5 абз. 2 (the minimum contribution), п. 5 ч. 1 ст. 1 («на місяць») and п. 3
//! ч. 1 ст. 7. The exemptions are in ст. 4 ч. 4 (a pensioner, a person with a disability), п. 9-19
//! розд. VIII (the martial law exemption, suspended for 2025 and 2026) and п. 9-2 розд. VIII
//! (military service). The month of registration or termination is not prorated by days (Інструкція
//! № 449 розд. IV п. 2 пп. 9 абз. 4, LAW); a month of partial military service follows the accepted
//! variant (`domain::esv::PARTIAL_SERVICE_MONTH`). On the general system the contribution is 22 %
//! of net income and is not due without it (ст. 7), so it is not judged; a legal entity has no ESV
//! for itself.
//!
//! Judged for the closed months and the month being closed. The level is `Cl·Warn`: the step
//! «Нарахування ЄСВ за себе» itself accrues at least the minimum, and the rule warns about a manual
//! reversal or a changed parameter. The step «Нарахування ПДФО і ВЗ ФОП на загальній системі» (67,
//! after the accrual of 66) asks the registry for the month.

use engine::acc;
use std::collections::BTreeMap;

use engine::invariants::templates::bounded::{Key, Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use super::SINCE;
use crate::model::rates::EsvRates;
use crate::model::status::{System, Timeline};

/// Code of the rule.
pub const ESV_MINIMUM_CODE: &str = "fop.esv_minimum";

/// The money accounts.
const MONEY: &[&str] = &[
    acc::CASH.code(),
    acc::BANK_ACCOUNTS.code(),
    acc::OTHER_FUNDS.code(),
];

fn months(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Vec<(Id, Period)>> {
    let Scope::Moment { org, area, .. } = scope else {
        return Ok(Vec::new());
    };
    Ok(engine::closing::closing_months_in(ctx, org, area)?
        .into_iter()
        .map(|(p, _)| (**org, p))
        .collect())
}

/// Кт − Дт of the account in the card «ЄСВ за себе» (651 as seeded) for every closing month,
/// against any account except money accounts.
fn accrued(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let mut out = BTreeMap::new();
    let Some(esv) = engine::core_catalogs::tax_settlement(
        &ctx.read,
        crate::model::taxes::FopTax::EsvSelf.code(),
    )?
    else {
        return Ok(out);
    };
    let item = esv.id().to_string();
    for (org, p) in months(ctx, scope)? {
        let mut sum = Amount::ZERO;
        for e in ctx.read.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(p.first_day()),
            to: Some(p.last_day()),
            account: Some(esv.account().into()),
            ..Default::default()
        })? {
            let g = &e.entry;
            for (acc, subs, other, credit) in [
                (&g.cr, &g.cr_sub, &g.dr, true),
                (&g.dr, &g.dr_sub, &g.cr, false),
            ] {
                // Paying the contribution (Дт 651 Кт 31) is not an accrual.
                if !esv.holds(&ctx.chart, acc) || MONEY.iter().any(|m| ctx.chart.is_under(other, m))
                {
                    continue;
                }
                let of = ctx
                    .chart
                    .get(acc)
                    .and_then(|a| a.subconto_index("tax"))
                    .and_then(|i| subs[i].clone());
                if of.as_deref() == Some(item.as_str()) {
                    sum = if credit {
                        sum + g.amount
                    } else {
                        sum - g.amount
                    };
                }
            }
        }
        out.insert(vec![p.to_string()], sum.decimal());
    }
    Ok(out)
}

/// The minimum contribution for every closing month of an entrepreneur on the simplified system.
fn minimum(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let mut out = BTreeMap::new();
    let list = months(ctx, scope)?;
    let Some((org, _)) = list.first().copied() else {
        return Ok(out);
    };
    if crate::model::status::org_kind(&ctx.read, &org)? == engine::core_catalogs::OrgKind::Legal {
        return Ok(out);
    }
    let t = Timeline::load(&ctx.read, &org)?;
    for (org, p) in list {
        if t.periods(p.first_day(), p.last_day())
            .iter()
            .any(|(_, _, s)| s.system == System::General)
        {
            continue;
        }
        let Some(m) = crate::queries::esv::esv_month(&ctx.read, &org, &t, p)? else {
            continue;
        };
        if m.days == 0 {
            continue;
        }
        // The rates of the month through the check: a month without them is the finding «Норму … не
        // задано», not judged.
        let Some(rates) = EsvRates::read(ctx, p)?.in_force_value() else {
            continue;
        };
        out.insert(
            vec![p.to_string()],
            crate::domain::esv::minimum_for(m.share, &rates).1.decimal(),
        );
    }
    Ok(out)
}

fn message(b: &BoundBreach<'_>) -> String {
    // The key is the month this rule writes (`accrued`); the message names it when it reads.
    let month = b
        .key
        .first()
        // saturate: a part of the key that is not a month names none
        .and_then(|k| k.value.parse::<Period>().ok())
        .map_or_else(String::new, |p| p.label_ua());
    format!(
        "ЄСВ за себе за {month} — {} грн, менше за мінімальний страховий внесок {} грн",
        engine::format::amount(Amount::new(b.subject.decimal())),
        engine::format::amount(Amount::new(b.limit.decimal())),
    )
}

fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: a part of the key that the breakdown does not have is blank
    let month = b.key.first().map(|k| k.value.clone()).unwrap_or_default();
    let mut f = f.key(json!({"month": month})).details(json!({
        "month": month,
        "accrued": b.subject,
        "minimum": b.limit,
        "shortfall": b.excess,
    }));
    if let Ok(p) = month.parse::<Period>() {
        f = f.at(p.last_day());
    }
    f
}

/// `fop.esv_minimum`.
pub const ESV_MINIMUM: Bounded = Bounded::state(
    ESV_MINIMUM_CODE,
    "ЄСВ ФОП за себе за місяць не менший за мінімальний страховий внесок",
    "Закон № 2464-VI ст. 8 ч. 5 абз. 2 (мінімальний страховий внесок — МЗП × 22 %), п. 5 ч. 1 ст. 1 (мінімальний внесок — «на місяць»), п. 3 ч. 1 ст. 7 (ФОП на спрощеній системі — не менше мінімального), ст. 4 ч. 4 (звільнення пенсіонерів і осіб з інвалідністю), ст. 9 ч. 8 (строк сплати); Інструкція № 449 розд. IV п. 2 пп. 9 абз. 4 (місяць реєстрації припинення — включно, повний внесок)",
    area_end,
)
.bounds(&[Bound::at_least(Aggregate::Custom(accrued), Aggregate::Custom(minimum))
    .named("ЄСВ за себе", "мінімальний страховий внесок")])
.message(message)
.cause("ЄСВ за себе нараховує закриття місяця щонайменше в мінімальному розмірі: нарахування сторновано вручну або норму мінімальної зарплати чи ставки змінено після закриття")
.fix("Перезакрийте місяць: крок «Нарахування ЄСВ за себе» нарахує внесок")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("Закон № 2464-VI", "ст. 8 ч. 5 абз. 2", 2026, 11, 1))
        .also(Basis::verified("Закон № 2464-VI", "ст. 4 ч. 4", 2026, 11, 1))
        // Verified: the Закон as of 26.01.2026, the Інструкція as of 30.01.2026.
        .also(Basis::verified(
            "Закон № 2464-VI",
            "п. 5 ч. 1 ст. 1, п. 3 ч. 1 ст. 7",
            2026,
            1,
            26,
        ))
        .also(Basis::verified(
            "Інструкція № 449 (наказ Мінфіну від 20.04.2015 № 449)",
            "розд. IV п. 2 пп. 9 абз. 4",
            2026,
            1,
            30,
        ))
        .area("fop")
        .reads_norms(&EsvRates::NORMS)
        .level(Level::L3)
        // The rule is a closing warning, because the step itself accrues at least the minimum. It
        // was triaged on every accounting scenario and the 5 demo templates.
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .accounts(&engine::core_catalogs::tax_account_scope(&[]))
});
