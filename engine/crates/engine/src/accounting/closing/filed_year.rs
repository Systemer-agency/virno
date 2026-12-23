//! A year whose annual financial statements are filed is conditionally closed: an error of that
//! year is corrected in the period in which it is found, by a bookkeeping note («Ручна операція»)
//! through account 44 with the comparatives restated (НП(С)БО 6 п. 4, 5; Положення № 88 п. 4.6,
//! 4.11). The documents of the year may still change when the enterprise files amended statements
//! (Закон № 996-XIV ч. 6 ст. 14: a right, not a duty), but only deliberately: reopening a month of
//! such a year (`closing.month.reopen`) and moving the lock date into it (`period.lock.set`,
//! through the platform port [`PeriodOpenGuard`] provided by [`FiledYearGuard`]) need a reason,
//! which the journal records. The boundary is the filed annual statements, not a filed monthly VAT
//! return (VAT is corrected by an amending return, п. 50.1 ПКУ).
//!
//! The port [`super::hooks::FiledStatements`] says which years are filed (mod-statements: an
//! approved annual snapshot marked «Подано»). The position of the ДПС (ЗІР 102.20.02, № 35255, an
//! auxiliary source): when the error changes the profit tax return, the amending return is filed
//! together with amended financial statements of that period, and the error text says so.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::Id;

use super::hooks::FiledStatements;
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::integrity::{GuardedOpening, PeriodOpenGuard};

/// A filed year an operation changes, with the reason given for it.
pub type FiledYear = GuardedOpening;

/// The guard of `period.lock.set` (the platform port [`PeriodOpenGuard`]).
pub struct FiledYearGuard;

impl PeriodOpenGuard for FiledYearGuard {
    fn check(
        &self,
        ctx: &ReadCtx<'_>,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        reason: Option<&str>,
    ) -> Result<Option<GuardedOpening>> {
        filed_year_reason(ctx, org, from, to, reason)
    }
}

/// The years of `org` whose annual statements are filed (empty without a provider).
fn filed_years(ctx: &ReadCtx<'_>, org: &Id) -> Result<BTreeSet<i32>> {
    match ctx.port::<dyn FiledStatements>() {
        Some(port) => port.filed_years(ctx, org),
        None => Ok(BTreeSet::new()),
    }
}

/// The text of the field `reason` when a filed year `year` would change without a reason.
fn reason_required(year: i32) -> String {
    format!(
        "Фінансову звітність за {year} рік подано: рік умовно закрито. Помилку минулого року виправте в поточному періоді — бухгалтерською довідкою («Ручна операція») через рахунок 44 «Нерозподілені прибутки (непокриті збитки)» з перерахунком порівняльних показників (НП(С)БО 6 п. 4, 5; Положення № 88 п. 4.6, 4.11). Змінювати документи {year} року варто, лише якщо підприємство подаватиме уточнену фінансову звітність (ч. 6 ст. 14 Закону № 996-XIV): тоді вкажіть причину — її запише журнал. Якщо помилка змінює декларацію з податку на прибуток, ДПС чекає з уточнюючою декларацією й уточнену фінансову звітність за той рік (ЗІР 102.20.02, № 35255)"
    )
}

/// Why reopening the days `from..=to` of `org` needs a reason (`closing.month.reopen {reason}`):
/// the text for the field `reason` when the days touch a filed year, `None` otherwise. The plan of
/// a closing ([`super::plan`]) reports it before its reopening runs.
pub fn reason_needed(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Option<String>> {
    use chrono::Datelike;
    if to < from {
        return Ok(None);
    }
    Ok(filed_years(ctx, org)?
        .into_iter()
        .find(|y| (from.year()..=to.year()).contains(y))
        .map(reason_required))
}

/// Checks `reason` against the earliest filed year among the days `from..=to` that an operation
/// opens to changes. `Ok(None)`: no filed year is touched. `Ok(Some(..))`: one is touched with a
/// reason (to write to the journal). An error of the field `reason` (1001): one is touched without
/// a reason.
pub fn filed_year_reason(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    reason: Option<&str>,
) -> Result<Option<FiledYear>> {
    use chrono::Datelike;
    if to < from {
        return Ok(None);
    }
    let Some(year) = filed_years(ctx, org)?
        .into_iter()
        .find(|y| (from.year()..=to.year()).contains(y))
    else {
        return Ok(None);
    };
    match reason.map(str::trim).filter(|r| !r.is_empty()) {
        Some(r) => Ok(Some(FiledYear {
            year,
            reason: r.to_string(),
        })),
        None => Err(Error::field("reason", reason_required(year))),
    }
}
