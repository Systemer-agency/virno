//! The statement checks run at the year-end closing (`YearCloseCheck::check`) and by the method
//! `statements.check`: B1 (the balance sheet balances) and X2 (line 2350 equals the change of 44
//! with the distributions of the profit).

use chrono::NaiveDate;
use engine::closing::gl::{acc, net_or_zero};
use engine::format::money;
use engine::notice::Notice;
use engine::prelude::*;

use crate::model::forms::{bs, is};
use crate::queries::totals::{compute_balance_sheet, compute_income_statement};
use crate::rules::notices::StatementsNotice as N;

/// Control checks of the statements for `from..=to` used by the closing of the year:
/// * the balance sheet balances at the end of `to` (an imbalance explained by account 00 is a
///   warning about unbalanced opening entries; B1, B9);
/// * line 2350 equals the change of 44 for the period plus the distributions of the profit
///   (dividends, reserve capital: Дт 44 against accounts other than 44 and 79; X2), when the
///   result is fully closed to 44 at both ends of the period.
pub fn statement_checks(
    ctx: &dyn PostingReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Diagnostic>> {
    let mut out = Vec::new();
    let bs = compute_balance_sheet(ctx, org, to)?;
    let (assets, liabilities) = (bs.line(&bs::ASSETS), bs.line(&bs::EQUITY_AND_LIABILITIES));
    let bs_link = crate::reports::balance_sheet::link(org, to);
    if assets == liabilities {
        out.push(Diagnostic::from(
            Notice::new(
                N::BalanceOk,
                format!(
                    "Баланс на {}: актив = пасив = {}",
                    kernel::format_date_ua(to),
                    money(assets)
                ),
            )
            .link(bs_link),
        ));
    } else {
        // An imbalance other than the balance of 00 is unreachable: every entry is double, an
        // off-balance account never corresponds with a balance sheet account (the check of the
        // manual operation) and every account of the chart has a line of the balance sheet.
        if (assets - liabilities) != -bs.opening_account {
            return Err(Error::internal(format!(
                "баланс на {}: актив {} ≠ пасив {}, і сальдо рахунку 00 цього не пояснює",
                kernel::format_date_ua(to),
                money(assets),
                money(liabilities)
            )));
        }
        let d = Notice::new(
            N::BalanceOpeningUnbalanced,
            format!(
                "Баланс на {}: актив {} ≠ пасив {} через сальдо рахунку 00 ({})",
                kernel::format_date_ua(to),
                money(assets),
                money(liabilities),
                money(bs.opening_account)
            ),
        )
        .cause("Введені залишки не збалансовані: допоміжний рахунок 00 має сальдо");
        out.push(d.link(bs_link).into());
    }

    // saturate: the day before a period of the books exists
    let before = from.pred_opt().unwrap_or(from);
    let closed_at = |d: NaiveDate| -> Result<bool> {
        let at = MomentBound::end_of_day(d);
        let rows = ctx.account_balance(org, &AccountQuery::new(""), at)?;
        Ok(rows.iter().all(|r| {
            // saturate: an empty account code counts as class 0, off the balance sheet
            let c = r.account.chars().next().unwrap_or('0');
            r.net().is_zero() || !(c == '7' || c == '9')
        }))
    };
    let is = compute_income_statement(ctx, org, from, to)?;
    let profit = is.line(&is::NET_RESULT);
    if closed_at(before)? && closed_at(to)? {
        let start = net_or_zero(ctx, org, acc::RETAINED, MomentBound::end_of_day(before))?;
        let end = net_or_zero(ctx, org, acc::RETAINED, MomentBound::end_of_day(to))?;
        // Net = debit − credit; retained earnings grow on the credit side.
        let delta44 = start - end;
        // Distributions of the profit: Дт 44 against anything but 44 and 79 (X2).
        let distributed: Amount = if ctx.account(acc::RETAINED)?.is_some() {
            // The movements only: the opening balance of 44 (Дт / Кт 00) is the beginning of the
            // year, not a distribution.
            ctx.movement_turnovers(org, &engine::acc::RETAINED_EARNINGS.account(), from, to)?
                .iter()
                .filter(|r| {
                    !r.corr().starts_with(engine::acc::RETAINED_EARNINGS.code())
                        && !r.corr().starts_with(acc::RESULT)
                })
                .map(|r| r.dr() - r.cr())
                .sum()
        } else {
            Amount::ZERO
        };
        let link = Link::Report {
            code: engine::accounting::reports::AccountCard::CODE.into(),
            params: crate::reports::drill::account_card_params(
                org,
                from,
                to,
                &engine::acc::RETAINED_EARNINGS.account(),
            ),
        };
        if delta44 == profit || delta44 + distributed == profit {
            let note = if delta44 == profit {
                String::new()
            } else {
                format!(
                    " з урахуванням розподілу прибутку {} (дивіденди, резервний капітал)",
                    money(distributed)
                )
            };
            out.push(
                Notice::new(
                    N::Line2350Ok,
                    format!(
                        "Рядок 2350 «Чистий прибуток (збиток)» {} дорівнює зміні рахунку 44 за період{note}",
                        money(profit)
                    ),
                )
                .link(link)
                .into(),
            );
        } else {
            out.push(
                Notice::new(
                    N::Line2350Mismatch,
                    format!(
                        "Рядок 2350 «Чистий прибуток (збиток)» {} не дорівнює зміні рахунку 44 за період {} (різниця {})",
                        money(profit),
                        money(delta44),
                        money(profit - delta44)
                    ),
                )
                .cause("На рахунку 44 є операції, не пов'язані із закриттям фінансового результату й розподілом прибутку: виправлення помилок минулих років, інші зміни капіталу")
                .link(link)
                .into(),
            );
        }
    } else {
        out.push(
            Notice::new(
                N::Line2350NotApplicable,
                "Контроль «рядок 2350 = зміна рахунку 44» не застосовується: фінансовий результат періоду ще не закрито на рахунок 44",
            )
            .into(),
        );
    }
    Ok(out)
}
