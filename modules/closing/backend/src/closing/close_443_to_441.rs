//! `closing.close_443_to_441` (95): at the year end, the profit used in the reporting period (443:
//! dividends, reserve capital and other uses of the profit) is closed to the retained earnings,
//! leaving the balance of 44 on one sub-account (Інструкція № 291, субрахунок 443 «Прибуток,
//! використаний у звітному періоді»: «Сальдо на цьому субрахунку у кінці року закривається у
//! кореспонденції із субрахунками 441 та/або 442 з виведенням сальдо на одному з цих субрахунків»).
//! The step runs after the result of the year is closed to 44 (90):
//!
//! 1. 443 is closed to 441 up to the credit balance of 441 (Дт 441 Кт 443), and the rest to 442 (Дт
//!    442 Кт 443);
//! 2. if 441 still has a credit balance and 442 a debit balance, they are netted by the smaller of
//!    the two (Дт 441 Кт 442), so 44 keeps its balance on one sub-account.
//!
//! A year without a balance of 443 is skipped: the norm ties the single sub-account to the closing
//! of 443.
//!
//! The entries of 443 carry the equity movement of each part on both sides; the netting of 441 and
//! 442 carries «Чистий прибуток (збиток) за звітний період» on both sides. All these entries stay
//! within the column «Нерозподілений прибуток» of form № 4 and net to zero there.

use crate::rules::notices::ClosingNotice;
use engine::notice::Notice;
use engine::prelude::*;

use crate::domain::format::money;
use engine::closing::gl::{acc, end_of, net_by_side, net_or_zero, subs};
use engine::closing::steps::NET_PROFIT_MOVEMENT;
use engine::platform::closing::StepKind;

/// Profit used in the reporting period.
pub const USED_PROFIT: &str = engine::acc::PROFIT_USED.code();

/// Subconto kind of the equity movements.
const EQUITY_MOVEMENT: &str = "equity_movement";

pub struct Close443;

engine::closing_step_kind!(
    /// The step `closing.close_443_to_441` (95).
    pub Close443Step = "closing.close_443_to_441"
);

impl ClosingStep for Close443 {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        Close443Step::CODE
    }

    fn label(&self) -> &str {
        "Списання використаного прибутку (443 → 441, 442)"
    }

    fn order(&self) -> u32 {
        95
    }

    fn posts_to(&self) -> &[&str] {
        &[acc::RETAINED_PROFIT, acc::RETAINED_LOSS, USED_PROFIT]
    }

    fn scope(&self) -> StepScope {
        StepScope::YearEnd
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let at = end_of(period);
        let balances = if read.account(USED_PROFIT)?.is_some() {
            net_by_side(&read, org, USED_PROFIT, at)?
        } else {
            Default::default()
        };
        let total: Amount = balances.values().copied().sum();
        // The netting of 441 and 442 is a part of the closing of 443 («з виведенням сальдо на
        // одному з цих субрахунків»): a year without used profit stays unchanged, because the norm
        // of 443 does not cover it (Реалізація; unverified).
        if balances.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let mut out = StepOutcome::default();
        if total.is_negative() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::UsedProfitCredit,
                    format!(
                        "Рахунок 443 має кредитове сальдо {}: використаний прибуток не може бути від'ємним",
                        money(-total)
                    )))
                .cause("Сторно нарахування дивідендів або відрахувань більше, ніж нараховано в році"),
            );
            return Ok(out);
        }
        // Credit balance of 441 and debit balance of 442 after the result of the year (90).
        let mut retained = -net_or_zero(&read, org, acc::RETAINED_PROFIT, at)?;
        let mut loss = net_or_zero(&read, org, acc::RETAINED_LOSS, at)?;
        let chart = read.chart()?;
        let content = |target: &str| {
            format!(
                "Списання прибутку, використаного у {} році, {}",
                period.year(),
                if target == acc::RETAINED_LOSS {
                    "на непокриті збитки"
                } else {
                    "на нерозподілений прибуток"
                }
            )
        };
        // A credit part of 443 (a storno) returns to 441 first and widens its credit balance.
        let (negative, positive): (Vec<_>, Vec<_>) =
            balances.iter().partition(|(_, net)| net.is_negative());
        let (mut to_441, mut to_442) = (Amount::ZERO, Amount::ZERO);
        for ((account, sub), net) in negative.into_iter().chain(positive) {
            let net = *net;
            let on_441 = if net.is_negative() {
                net
            } else {
                net.min(retained.max(Amount::ZERO))
            };
            let on_442 = net - on_441;
            for (target, amount) in [
                (engine::acc::RETAINED_PROFIT.any(), on_441),
                (engine::acc::UNCOVERED_LOSSES.any(), on_442),
            ] {
                if amount.is_zero() {
                    continue;
                }
                out.movements.entry(
                    GlEntry::between(
                        target.account(),
                        engine::typed::Account::parse(account, &chart)?,
                        amount,
                    )
                    .dr_subs(subs(&sub.sub))
                    .cr_carried(sub)
                    .content(content(target.code())),
                );
            }
            retained -= on_441;
            loss += on_442;
            to_441 += on_441;
            to_442 += on_442;
        }
        out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::UsedProfitClosed,
            if to_442.is_zero() {
                format!(
                    "Прибуток, використаний у {} році, {} списано на рахунок 441",
                    period.year(),
                    money(total)
                )
            } else {
                format!(
                    "Прибуток, використаний у {} році, {} списано: {} на рахунок 441 у межах нерозподіленого прибутку, {} на рахунок 442",
                    period.year(),
                    money(total),
                    money(to_441),
                    money(to_442)
                )
            })));
        let netting = retained.min(loss);
        if netting.is_positive() {
            let chart = read.chart()?;
            let mut e = GlEntry::between(
                engine::acc::RETAINED_PROFIT.account(),
                engine::acc::UNCOVERED_LOSSES.account(),
                netting,
            )
            .content(format!(
                "Покриття непокритих збитків нерозподіленим прибутком на кінець {} року",
                period.year()
            ));
            if let Some(m) = read.catalog_by_code(EQUITY_MOVEMENT, NET_PROFIT_MOVEMENT)? {
                let kinds = [(EQUITY_MOVEMENT, m.id)];
                e = e.dr_by_kind(&chart, kinds).cr_by_kind(&chart, kinds);
            }
            out.movements.entry(e);
            out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::RetainedNetted,
                format!(
                    "Сальдо рахунку 44 виведено на один субрахунок: {} непокритих збитків покрито нерозподіленим прибутком (Дт 441 Кт 442)",
                    money(netting)
                ))));
        }
        Ok(out)
    }
}
