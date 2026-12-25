//! The history of the depreciation estimates that the card keeps (`estimateHistory`, see
//! [`crate::domain::estimates`]). A change of the useful life, the residual value or the method of
//! an asset with depreciation accrued is recorded with the first month it applies to, the month
//! after the month of the decision (НП(С)БО 7 п. 25, 28; НП(С)БО 8 п. 31; НП(С)БО 6 п. 6–8), and
//! checked to leave at least one month of the useful life.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::DataTables;

use super::AssetCard;
use super::{DepreciationFields, HISTORY_TABLE};
use crate::domain::accrual::months_used;
use crate::domain::estimates::{Estimates, Revision};
use crate::domain::method::Method;
use crate::domain::term::Months;
use crate::model::norms::ESTIMATES_REVIEWED_AT_YEAR_END;
use crate::queries::plan_bases::first_unaccrued_period;
use crate::queries::state;
use crate::rules::notices::AssetsNotice;

/// Keeps the history of the estimates when a card is saved (called by the `fill` of the extension
/// `crate::extensions::fixed_asset::DepreciationOfAsset`). The history always comes from the stored
/// card, so the client cannot rewrite it. If the asset has depreciation accrued, a change of an
/// estimate that matters for depreciation (the accounting estimates of an asset depreciated
/// monthly, the tax estimates of a tax group depreciated monthly) is recorded with the first month
/// it applies to. A change back to the estimates in effect before that month removes the entry.
///
/// The month:
/// * a change of the accounting estimates (the tax ones follow them in the same row) applies from
///   the month after the month of the decision `decided` (the date of the administrative act; a
///   save without it is rejected): «Амортизація … нараховується, виходячи з нового строку корисного
///   використання та ліквідаційної вартості, починаючи з місяця, наступного за місяцем зміни»
///   (НП(С)БО 7 п. 25), «… з місяця, наступного за місяцем прийняття рішення про зміну методу»
///   (п. 28; НП(С)БО 8 п. 31). If a month after the decision is already depreciated,
///   [`check_change`] rejects the change instead of silently starting it later;
/// * a correction of the tax estimates alone (a tax term or residual value written anew by the rule
///   of the card, a tax method) is not a change of an estimate, so it applies from the first month
///   not depreciated yet, but not before the last change.
///
/// A change of an asset without depreciation accrued replaces the original estimates (no row).
pub fn track(ctx: &dyn PostingReads, item: &mut CatalogItem, decided: Option<Date>) -> Result<()> {
    let stored = ctx
        .catalog_item_opt(&item.id)?
        .filter(|s| s.catalog_type == item.catalog_type);
    item.data
        .keep_table_of(stored.as_ref().map(|s| &s.data), HISTORY_TABLE);
    let Some(stored) = stored else {
        return Ok(());
    };
    let (Some(org), Ok(old), Ok(new)) =
        (item.org, AssetCard::parse(&stored), AssetCard::parse(item))
    else {
        return Ok(());
    };
    let (was, now) = (Estimates::of(&old), Estimates::of(&new));
    let accounting = !new.accounting_one_off() && was.accounting_differs(&now);
    let tax = !new.tax_one_off() && was.tax_differs(&now);
    if !accounting && !tax {
        // The months of a correction of the tax estimates reopened: it moves to the first one.
        move_correction(ctx, &org, &old, item)?;
        return Ok(());
    }
    let Some((first, _)) = first_unaccrued_period(ctx, &org, &old)? else {
        return Ok(());
    };
    let mut rows: Vec<Revision> = old.history.clone();
    if rows.is_empty() {
        rows.push(Revision {
            from: None,
            decided: None,
            estimates: was,
        });
    }
    let (from, decided) = if accounting {
        match decided {
            Some(on) => (Period::of(on).next(), Some(on)),
            // With no date, the rule of the card rejects the save (`new_change_errors`): a blank
            // date does not silently become the day of the edit.
            None => (first, None),
        }
    } else {
        // Not before the month of the last change.
        let from = match rows.last().and_then(|r| r.from) {
            Some(last) => first.max(last),
            None => first,
        };
        (from, None)
    };
    if rows.last().is_some_and(|r| r.from == Some(from)) {
        rows.pop();
    }
    let before = rows.last().map(|r| r.estimates);
    if before != Some(now) {
        rows.push(Revision {
            from: Some(from),
            decided,
            estimates: now,
        });
    }
    if rows.len() == 1 {
        item.data.unset_table(HISTORY_TABLE);
    } else {
        // The rows as `Estimates::to_row` builds them: the original estimates keep
        // `validFrom: null`.
        let table = rows
            .iter()
            .map(|r| r.estimates.to_row(r.from, r.decided))
            .collect();
        item.data.set_table_rows(HISTORY_TABLE, table);
    }
    Ok(())
}

/// Checks a recorded change (paths `data.<field>`): at least one month of the useful life must
/// remain after the months already depreciated. For a change recorded by this save (the last row of
/// the history differs from the stored one), the decision is not later than today, and its month is
/// after the month of the change before it and not depreciated yet (НП(С)БО 7 п. 25, 28).
pub fn check_change(ctx: &dyn engine::BoundedReads, item: &CatalogItem) -> Result<Vec<FieldError>> {
    let mut errors = Vec::new();
    let Ok(card) = AssetCard::parse(item) else {
        return Ok(errors);
    };
    let (Some(org), Some(last)) = (item.org, card.history.last()) else {
        return Ok(errors);
    };
    let Some(from) = last.from else {
        return Ok(errors);
    };
    let usage = state::usage(ctx, &org, card.id, state::far_future())?;
    let Some(commissioned_on) = usage.commissioned_on else {
        return Ok(errors);
    };
    let f = DepreciationFields::F;
    if let Some(stored) = ctx
        .catalog_item_opt(&item.id)?
        .filter(|s| s.catalog_type == item.catalog_type)
        && let Ok(stored) = AssetCard::parse(&stored)
        && stored.history.last() != Some(last)
    {
        errors.extend(new_change_errors(ctx, &org, &stored, &card, *last, from)?);
    }
    let used = Months::new(months_used(commissioned_on, from.prev()));
    let month = from.label_ua();
    if !card.accounting_one_off() && card.method != Method::Production && card.life <= used {
        errors.push(FieldError::new(
            format!("data.{}", f.useful_life.name()),
            format!(
                "Новий строк корисного використання {} міс. не більший за {used} міс., за які вже нараховано амортизацію: строк діє з місяця «{month}» і має лишити хоча б один місяць (НП(С)БО 7 п. 25)",
                card.life
            ),
        ));
    }
    if !card.tax_one_off() && card.tax_life <= used {
        errors.push(FieldError::new(
            format!("data.{}", f.tax_useful_life.name()),
            format!(
                "Новий податковий строк корисного використання {} міс. не більший за {used} міс., за які вже нараховано амортизацію: строк діє з місяця «{month}» і має лишити хоча б один місяць",
                card.tax_life
            ),
        ));
    }
    Ok(errors)
}

/// The errors of the change this save records (the row `last`, in effect from `from`): the date
/// of the decision is not in the future and is the end of a reporting year, the change starts after
/// the change before it, and no month from `from` on is depreciated yet (by the stored card: the
/// depreciation accrued so far).
fn new_change_errors(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    stored: &AssetCard,
    card: &AssetCard,
    last: Revision,
    from: Period,
) -> Result<Vec<FieldError>> {
    let mut errors = Vec::new();
    let path = format!(
        "data.{}",
        DepreciationFields::F.estimate_decision_date.name()
    );
    // A change of the accounting estimates needs the date of its decision, because the new
    // estimates apply from the month after it (НП(С)БО 7 п. 23, 25, 28). A correction of the tax
    // estimates has no decision date.
    let accounting = card
        .history
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|prev| prev.estimates.accounting_differs(&last.estimates));
    if accounting && last.decided.is_none() {
        errors.push(FieldError::new(
            path,
            "Вкажіть дату рішення (розпорядчого акта) про зміну оцінок: новий строк, ліквідаційна вартість, метод чи обсяг продукції об'єкта, за яким уже нараховано амортизацію, діють з місяця, наступного за місяцем рішення (НП(С)БО 7 п. 23, 25, 28)".to_string(),
        ));
        return Ok(errors);
    }
    let today = ctx.app().today();
    if let Some(decided) = last.decided
        && decided > today
    {
        errors.push(FieldError::new(
            path.clone(),
            format!(
                "Дата рішення про зміну оцінок {} пізніша за сьогодні ({}): рішення вже має бути прийнято",
                kernel::format_date_ua(decided),
                kernel::format_date_ua(today)
            ),
        ));
        return Ok(errors);
    }
    if let Some(error) = not_at_year_end(ctx, stored, card, last)? {
        errors.push(error);
        return Ok(errors);
    }
    let previous = card.history.iter().rev().skip(1).find_map(|r| r.from);
    if let Some(previous) = previous
        && previous > from
    {
        errors.push(FieldError::new(
            path,
            format!(
                "Зміна оцінок діяла б з місяця «{}», а попередня зміна діє з місяця «{}»: рішення не може бути раніше за попереднє. Перевірте дату рішення",
                from.label_ua(),
                previous.label_ua()
            ),
        ));
        return Ok(errors);
    }
    if let Some(decided) = last.decided
        && let Some((first, _)) = first_unaccrued_period(ctx, org, stored)?
        && from < first
    {
        errors.push(FieldError::new(
            path,
            format!(
                "Рішення від {} змінює оцінки з місяця «{}» — наступного за місяцем рішення (НП(С)БО 7 п. 25, 28), а амортизацію за «{}» уже нараховано за попередніми оцінками. Перевідкрийте місяці з «{}» і запишіть картку знову або перевірте дату рішення",
                kernel::format_date_ua(decided),
                from.label_ua(),
                if first.prev() == from {
                    from.label_ua()
                } else {
                    format!("{} – {}", from.label_ua(), first.prev().label_ua())
                },
                from.label_ua()
            ),
        ));
    }
    Ok(errors)
}

/// The refusal of a new change of the useful life, the residual value or the method decided not on
/// the last day of a reporting year (an answer of the expert): НП(С)БО 7 п. 25,
/// 28 since 29.07.2022 ([`ESTIMATES_REVIEWED_AT_YEAR_END`]) and НП(С)БО 8 п. 31 (the intangible
/// assets) say that they «переглядаються на кінець звітного року»; the general rule of НП(С)БО 6
/// п. 6 does not cancel the special one. The expected output of the production method is not named
/// there: its decision may have any date. A change recorded before this rule stays in the history.
fn not_at_year_end(
    ctx: &dyn engine::BoundedReads,
    stored: &AssetCard,
    card: &AssetCard,
    last: Revision,
) -> Result<Option<FieldError>> {
    if stored.history.contains(&last) {
        return Ok(None);
    }
    let Some((decided, norm)) = decided_mid_year(ctx, card, last)? else {
        return Ok(None);
    };
    let year_end = kernel::dates::last_day_of_year(decided);
    let error = FieldError::new(
        format!(
            "data.{}",
            DepreciationFields::F.estimate_decision_date.name()
        ),
        format!(
            "Рішення від {} прийнято не на кінець звітного року, а строк корисного використання, ліквідаційну вартість і метод амортизації переглядають на кінець звітного року ({norm}). До кінця року амортизація йде за чинними оцінками; запишіть рішення від {} — нові оцінки діятимуть із січня",
            kernel::format_date_ua(decided),
            kernel::format_date_ua(year_end)
        ),
    );
    Ok(Some(
        Notice::on(AssetsNotice::EstimateDecisionMidYear, error).into(),
    ))
}

/// The date of the decision of the change `last` (the last row of the history of `card`) and the
/// norm, when the change is of an estimate reviewed at the end of a reporting year and the date is
/// another day.
fn decided_mid_year(
    ctx: &dyn engine::BoundedReads,
    card: &AssetCard,
    last: Revision,
) -> Result<Option<(Date, &'static str)>> {
    let Some(decided) = last.decided else {
        return Ok(None);
    };
    let reviewed = card
        .history
        .iter()
        .rev()
        .nth(1)
        .is_some_and(|prev| prev.estimates.reviewed_at_year_end_differs(&last.estimates));
    if !reviewed || decided == kernel::dates::last_day_of_year(decided) {
        return Ok(None);
    }
    if card.is_intangible() {
        return Ok(Some((decided, "НП(С)БО 8 п. 31")));
    }
    Ok(ESTIMATES_REVIEWED_AT_YEAR_END
        .in_force(ctx, decided)?
        .then_some((decided, "НП(С)БО 7 п. 25, 28")))
}

/// The warning of a card whose last change of the estimates was recorded before the rule of
/// [`not_at_year_end`] with a decision of another day than the end of a reporting year.
/// The change stays: the depreciation goes on by it, the months reopened are closed with the same
/// amounts, and only a new decision is refused.
pub fn recorded_mid_year_note(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let Ok(card) = AssetCard::parse(item) else {
        return Ok(None);
    };
    let Some(last) = card.history.last().copied() else {
        return Ok(None);
    };
    let Some(from) = last.from else {
        return Ok(None);
    };
    let recorded = match ctx
        .catalog_item_opt(&item.id)?
        .filter(|s| s.catalog_type == item.catalog_type)
    {
        Some(stored) => {
            AssetCard::parse(&stored).is_ok_and(|stored| stored.history.contains(&last))
        }
        None => false,
    };
    if !recorded {
        return Ok(None);
    }
    Ok(decided_mid_year(ctx, &card, last)?.map(|(decided, norm)| {
        format!(
            "Рішення від {} прийнято не на кінець звітного року, а строк корисного використання, ліквідаційну вартість і метод амортизації переглядають на кінець звітного року ({norm}). Його записано раніше, тож воно діє й далі — з місяця «{}», суми амортизації не змінюються; наступне рішення датуйте 31 грудня",
            kernel::format_date_ua(decided),
            from.label_ua()
        )
    }))
}

/// What a correction of the tax estimates of a card corrected ([`correction_of`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correction {
    /// The tax residual value was not the accounting one.
    Residual,
    /// The tax useful life was not the one of ПКУ пп. 138.3.3.
    Term,
}

impl Correction {
    /// The warning of the card and the advice of the closing and of the rule (a provisional
    /// decision): the months closed before are not recalculated. The accountant either corrects the
    /// returns filed (ПКУ п. 50.1) or reopens the months, saves the card and closes them again.
    pub fn advice(self) -> &'static str {
        match self {
            Correction::Residual => {
                "Податкова ліквідаційна вартість цього об'єкта відрізнялася від бухгалтерської, тому податкову амортизацію за закриті місяці нараховано не в тій сумі, що за пп. 138.3.1 ПКУ; програма ці місяці не перераховує, а з місяця виправлення нараховує місячну суму за планом — якщо вони ввійшли до поданої декларації з податку на прибуток, виправте різниці самостійно за п. 50.1 ПКУ (уточнюючим розрахунком або в наступній декларації) і приведіть податковий знос об'єкта у відповідність, а якщо декларацію ще не подано — відкрийте ці місяці, запишіть картку знову й закрийте їх повторно"
            }
            Correction::Term => {
                "Податковий строк цього об'єкта не відповідав пп. 138.3.3 ПКУ, тому податкову амортизацію за закриті місяці нараховано не в тій сумі; програма ці місяці не перераховує, а з місяця виправлення нараховує місячну суму за планом — якщо вони ввійшли до поданої декларації з податку на прибуток, виправте різниці самостійно за п. 50.1 ПКУ (уточнюючим розрахунком або в наступній декларації) і приведіть податковий знос об'єкта у відповідність, а якщо декларацію ще не подано — відкрийте ці місяці, запишіть картку знову й закрийте їх повторно"
            }
        }
    }
}

/// Whether the change of the history in effect from `from` is a correction of the tax estimates of
/// a card from a database that predates their rules: only the tax estimates changed (there is no
/// accounting decision) and the previous ones were not lawful, that is, on the date of
/// commissioning the tax residual value was not the accounting one
/// ([`super::validate::residual_problem`]) or the tax term was not the one of пп. 138.3.3
/// ([`super::validate::tax_term_problem`]).
pub fn correction_of(
    ctx: &dyn engine::BoundedReads,
    card: &AssetCard,
    commissioned_on: Date,
    from: Period,
) -> Result<Option<Correction>> {
    let Some(i) = card.history.iter().position(|r| r.from == Some(from)) else {
        return Ok(None);
    };
    let (Some(prev), Some(next)) = (
        i.checked_sub(1).and_then(|j| card.history.get(j)),
        card.history.get(i),
    ) else {
        return Ok(None);
    };
    if next.decided.is_some()
        || prev.estimates.accounting_differs(&next.estimates)
        || !prev.estimates.tax_differs(&next.estimates)
    {
        return Ok(None);
    }
    let before = card.for_period(from.prev());
    if super::validate::residual_problem(&before).is_some() {
        return Ok(Some(Correction::Residual));
    }
    if super::validate::tax_term_problem(ctx, &before, commissioned_on)?.is_some() {
        return Ok(Some(Correction::Term));
    }
    Ok(None)
}

/// The warning for a card whose last change is a correction of its tax estimates that is not
/// depreciated yet: the months closed before are not recalculated ([`Correction::advice`]).
pub fn correction_note(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let Ok(card) = AssetCard::parse(item) else {
        return Ok(None);
    };
    let (Some(org), Some(from)) = (item.org, card.history.last().and_then(|r| r.from)) else {
        return Ok(None);
    };
    let Some(commissioned_on) =
        state::usage(ctx, &org, card.id, state::far_future())?.commissioned_on
    else {
        return Ok(None);
    };
    if let Some((first, _)) = first_unaccrued_period(ctx, &org, &card)?
        && first > from
    {
        return Ok(None);
    }
    Ok(correction_of(ctx, &card, commissioned_on, from)?.map(|c| {
        format!(
            "Податкові оцінки виправлено з місяця «{}». {}",
            from.label_ua(),
            c.advice()
        )
    }))
}

/// When the months of a correction of the tax estimates have been reopened, saving the card again
/// moves the correction to the first month not depreciated yet, so the reopened months are closed
/// by the lawful estimates, as the advice says. `true` if the history was rewritten.
fn move_correction(
    ctx: &dyn PostingReads,
    org: &Id,
    old: &AssetCard,
    item: &mut CatalogItem,
) -> Result<bool> {
    let Some(from) = old.history.last().and_then(|r| r.from) else {
        return Ok(false);
    };
    let Some((first, _)) = first_unaccrued_period(ctx, org, old)? else {
        return Ok(false);
    };
    let previous = old.history.iter().rev().nth(1).and_then(|r| r.from);
    if first >= from || previous.is_some_and(|p| first <= p) {
        return Ok(false);
    }
    let Some(commissioned_on) =
        state::usage(ctx, org, old.id, state::far_future())?.commissioned_on
    else {
        return Ok(false);
    };
    if correction_of(ctx, old, commissioned_on, from)?.is_none() {
        return Ok(false);
    }
    let table = old
        .history
        .iter()
        .map(|r| {
            let at = if r.from == Some(from) {
                Some(first)
            } else {
                r.from
            };
            r.estimates.to_row(at, r.decided)
        })
        .collect();
    item.data.set_table_rows(HISTORY_TABLE, table);
    Ok(true)
}
