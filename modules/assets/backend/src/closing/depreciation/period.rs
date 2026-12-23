//! The depreciation of all assets in use for a month, as the closing step accrues it and the
//! preview (`assets.depreciation.preview`) shows it: the amounts by the plans of the cards
//! ([`crate::domain::accrual::monthly_amounts`]), the diagnostics of the month (an invalid card, no
//! output for the production method, capital investments not commissioned yet) and the movements of
//! the step. The rules of the registry (`crate::rules::ledger_state`) cover the balances entered
//! without the module's documents and the costs of an improvement left on 15; the step asks for
//! them.

use crate::rules::notices::AssetsNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::Ref;

use super::STEP_CODE;
use super::accrual::{depreciation_address, push_accrual};
use crate::domain::accrual::{Balances, monthly_amounts, opening_gap_of, tax_opening_gap_of};
use crate::domain::method::Method;
use crate::domain::term::Months;
use crate::domain::text::fmt_uah;
use crate::model::accounts::DEPRECIATION_ROOT;
use crate::model::catalogs::fixed_asset::estimate_history::Correction;
use crate::model::catalogs::fixed_asset::{TermProblem, residual_problem, tax_term_problem};
use crate::model::policy::AssetsPolicy;
use crate::model::{AssetCard, CATALOG};
use crate::queries::plan_bases::plan_bases;
use crate::queries::state;
use crate::registers::TaxRecord;

/// Depreciation of one asset for one month.
#[derive(Debug, Clone, PartialEq)]
pub struct Accrual {
    pub card: AssetCard,
    pub commissioned_on: Date,
    /// Months of depreciation including this one.
    pub months: u32,
    /// Cumulative output through the end of the month (production method).
    pub cumulative_output: Qty,
    /// Balances before this month's depreciation.
    pub before: Balances,
    pub accounting: Amount,
    pub tax: Amount,
}

/// Text of a depreciation entry.
pub fn accrual_content(card: &AssetCard, period: Period) -> String {
    let what = if card.is_intangible() {
        "Амортизація НМА"
    } else {
        "Амортизація"
    };
    format!("{what} {} за {}", card.title(), period.label_ua())
}

/// Result of the depreciation calculation for a period.
#[derive(Debug, Clone, Default)]
pub struct PeriodAccruals {
    pub rows: Vec<Accrual>,
    pub diagnostics: Vec<Diagnostic>,
}

impl PeriodAccruals {
    pub fn total_accounting(&self) -> Amount {
        self.rows.iter().map(|r| r.accounting).sum()
    }
    pub fn total_tax(&self) -> Amount {
        self.rows.iter().map(|r| r.tax).sum()
    }

    /// Movements of the closing step.
    pub fn movements(&self, ctx: &ReadCtx<'_>, period: Period) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let chart = ctx.chart()?;
        for r in &self.rows {
            let address = depreciation_address(ctx, &r.card, period)?;
            push_accrual(
                &mut set,
                &chart,
                &r.card,
                &address,
                r.accounting,
                r.tax,
                &accrual_content(&r.card, period),
            );
        }
        Ok(set)
    }
}

fn catalog_link(asset: Ref<FixedAsset>) -> Link {
    Link::Catalog {
        catalog_type: CATALOG.to_string(),
        id: asset.id(),
    }
}

/// Computes the depreciation of all assets in use for a period, as of the end of the period.
/// Amounts already written by a previous run of the closing step for the same period do not count
/// as accumulated, because the step replaces them.
pub fn compute_period(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<PeriodAccruals> {
    let at = MomentBound::end_of_day(period.last_day());
    let own = step_amounts(ctx, org, period)?;
    let mut out = PeriodAccruals::default();
    let basis = AssetsPolicy::for_org(ctx, org, period.last_day())?.year_basis;
    let in_use = state::assets_in_use(ctx, org, at)?;
    for &asset in &in_use {
        let item = ctx.catalog_item_of(CATALOG, &asset.id())?;
        let card = match AssetCard::parse(&item) {
            Ok(c) => c,
            Err(e) => {
                out.diagnostics.push(
                    Notice::new(
                        AssetsNotice::CardInvalid,
                        format!("Амортизацію «{}» не нараховано: {e}", item.name),
                    )
                    .cause("Картка необоротного активу заповнена не повністю або некоректно")
                    .link(catalog_link(asset))
                    .into(),
                );
                continue;
            }
        };
        if card.fully_one_off() {
            continue;
        }
        // Natural resources (114) are not depreciated (НП(С)БО 7 п. 22). This is kept for a new
        // database on purpose: opening balances or a manual entry give the same state, so the
        // closing warns about accumulated depreciation on 114.
        if crate::model::groups::not_depreciated(card.account.code()) {
            let mut before = state::balances(ctx, org, &card, at)?;
            if let Some((acc, _)) = own.get(&asset) {
                before.accumulated -= *acc;
            }
            if before.accumulated > Amount::ZERO {
                out.diagnostics.push(
                    Notice::new(
                        AssetsNotice::NotDepreciableAccumulated,
                        format!(
                            "{}: на субрахунку 114 «Природні ресурси» накопичено знос {}, хоча вартість природних ресурсів не амортизується (НП(С)БО 7 «Основні засоби», п. 22); нового зносу не нараховано",
                            card.title(),
                            fmt_uah(before.accumulated)
                        ),
                    )
                    .cause("Знос введено залишками або ручною операцією: програма природні ресурси не амортизує")
                    .link(catalog_link(asset))
                    .into(),
                );
            }
            continue;
        }
        let usage = state::usage(ctx, org, asset, at)?;
        let Some(commissioned_on) = usage.commissioned_on else {
            continue;
        };
        let mut before = state::balances(ctx, org, &card, at)?;
        if let Some((acc, tax)) = own.get(&asset) {
            before.accumulated -= *acc;
            before.tax_accumulated -= *tax;
        }
        let cumulative_output = state::cumulative_output(ctx, org, asset, at)?;
        let bases = plan_bases(ctx, org, &card, commissioned_on, period, at)?;
        // Put to a reconstruction or a conservation before the month: no depreciation and no
        // warnings of it (НП(С)БО 7 п. 29 абз. 4).
        if bases.paused {
            continue;
        }
        let (months, accounting, tax) = monthly_amounts(
            &card,
            commissioned_on,
            period,
            &before,
            cumulative_output,
            basis,
            &bases,
        );
        // The month of the commissioning has zero months of use: only the production method
        // depreciates it, by the output after the commissioning (НП(С)БО 7 п. 29 абз. 3).
        if months == 0 && accounting.is_zero() && tax.is_zero() {
            continue;
        }
        // The card and the commissioning reject a tax useful life that is not the lawful one of
        // пп. 138.3.3 (below the minimum of its group, or other than the accounting one when that
        // one is not shorter). One can still be left by a value of the minimum entered backdated
        // after the commissioning, or by a card stored before this rule. Tax depreciation by it
        // would be wrong, so the month is not closed until the card is corrected (the same state
        // can arise in a new database).
        //
        // The current card is checked, not the revision of the month: saving the card corrects its
        // tax estimates from the first month not depreciated yet and keeps the old ones in its
        // history for the months closed before. Those months reclose by the old ones (a backdated
        // correction, the dry run of `integrity.start`) and must not be rejected again.
        let effective = card.for_period(period);
        if !bases.tax_follows_accounting
            && before.tax_book_value() > effective.tax_residual
            && let Some(problem) = tax_term_problem(ctx, &card, commissioned_on)?
        {
            let (code, cause, fix) = match problem {
                TermProblem::BelowMinimum(years) => (
                    AssetsNotice::TaxTermBelowMinimum,
                    "Податковий строк корисного використання не може бути меншим за мінімально допустимий строк податкової групи на дату введення в експлуатацію — і для об'єктів, введених на особливих умовах Дія Сіті (пп. 138.3.3 ПКУ)",
                    format!(
                        "Відкрийте картку і вкажіть податковий строк не менший за {} міс.: зміна діє з першого ненарахованого місяця. Потім повторіть закриття. {}",
                        Months::of_years(years),
                        Correction::Term.advice()
                    ),
                ),
                TermProblem::NotLawful(l) => (
                    AssetsNotice::TaxTermNotLawful,
                    "Податковий строк основного засобу визначає пп. 138.3.3 ПКУ: бухгалтерський строк, якщо він не менший за мінімально допустимий строк податкової групи на дату введення в експлуатацію, інакше — мінімальний",
                    format!(
                        "Відкрийте картку і запишіть її: податковий строк заповниться за нормою ({} міс.), зміна діє з першого ненарахованого місяця. Потім повторіть закриття. {}",
                        l.months,
                        Correction::Term.advice()
                    ),
                ),
            };
            out.diagnostics.push(
                Notice::new(
                    code,
                    format!(
                        "Амортизацію {} за {} не нараховано: {}",
                        card.title(),
                        period.label_ua(),
                        problem.text_on(&card, commissioned_on)
                    ),
                )
                .cause(format!("{cause}. {fix}"))
                .link(catalog_link(asset))
                .into(),
            );
            continue;
        }
        // The tax residual value is the accounting one (ПКУ пп. 138.3.1), but a card stored before
        // this rule may keep another. Tax depreciation by it would be wrong, so the month is not
        // closed until the card is saved again. This checks the current card, as for the tax term
        // above.
        if !bases.tax_follows_accounting
            && let Some(problem) = residual_problem(&card)
        {
            out.diagnostics.push(
                Notice::new(
                    AssetsNotice::TaxResidualNotLawful,
                    format!(
                        "Амортизацію {} за {} не нараховано: {}. {}",
                        card.title(),
                        period.label_ua(),
                        problem.text_on(&card),
                        Correction::Residual.advice()
                    ),
                )
                .cause("Окремої податкової ліквідаційної вартості Податковий кодекс не встановлює: податкову амортизацію розраховують за НП(С)БО з тією самою ліквідаційною вартістю, що в бухгалтерському обліку (пп. 138.3.1 ПКУ, НП(С)БО 7 п. 4)")
                .link(catalog_link(asset))
                .into(),
            );
            continue;
        }
        // The first month after the opening balances: what their accumulated depreciation differs
        // from the accounting plan by is a historical fact, not caught up.
        if let Some(o) = bases.opening
            && months == o.months + 1
        {
            let gap = opening_gap_of(&card, commissioned_on, period, &before, basis, &bases);
            if !gap.is_zero() {
                out.diagnostics.push(opening_gap_warning(
                    &card,
                    asset,
                    period,
                    (o.accumulated, o.accumulated + o.corrections + gap),
                    gap,
                ));
            }
        }
        // In the first month after the opening balances, the difference between their accumulated
        // tax depreciation and the tax plan stays in the tax carrying amount.
        if let Some((covered, entered)) = bases.tax_opening
            && months == covered + 1
        {
            let gap = tax_opening_gap_of(&card, commissioned_on, period, &before, basis, &bases);
            if !gap.is_zero() {
                out.diagnostics.push(
                    Notice::new(
                        AssetsNotice::TaxOpeningGap,
                        format!(
                            "{}: податковий знос у вступних залишках {} — {} за плановий на дату залишків {}; податкову амортизацію за {} нараховано лише за місяць, різниця {} лишається в податковій залишковій вартості",
                            card.title(),
                            fmt_uah(entered),
                            if gap.is_positive() { "менший" } else { "більший" },
                            fmt_uah(entered + gap),
                            period.label_ua(),
                            fmt_uah(gap.abs()),
                        ),
                    )
                    .cause("Податкова амортизація місяця — це сума за місяць за податковим планом картки: амортизація податкових періодів до початку обліку в програмі належить тим періодам (ПКУ пп. 138.3.1, п. 50.1); недонараховану амортизацію минулих періодів відображають уточнюючим розрахунком (п. 50.1 ПКУ)")
                    .link(catalog_link(asset))
                    .into(),
                );
            }
        }
        // A card on 113–117 with a method that НП(С)БО 7 п. 27 does not allow. Saving rejects a new
        // one; this guard stays for a card that reaches the database another way (an import, a
        // direct change). Depreciation continues by its method, with a warning.
        if let Some(problem) =
            crate::model::groups::method_problem(card.account.code(), effective.method)
        {
            out.diagnostics.push(
                Notice::new(
                    AssetsNotice::MethodNotAllowed,
                    format!("{}: {problem}", card.title()),
                )
                .cause("Картку записано до перевірки методу амортизації інших необоротних матеріальних активів")
                .link(catalog_link(asset))
                .into(),
            );
        }
        if effective.method == Method::Production
            && before.book_value() > effective.residual
            && state::period_output(ctx, org, asset, period)?.is_zero()
        {
            out.diagnostics.push(
                Notice::new(
                    AssetsNotice::ProductionNoOutput,
                    format!(
                        "{}: за {} не введено виробіток, амортизацію виробничим методом не нараховано",
                        card.title(),
                        period.label_ua()
                    ),
                )
                .cause("Для виробничого методу сума амортизації залежить від фактичного обсягу продукції (робіт) за місяць")
                .link(catalog_link(asset))
                .into(),
            );
        }
        if accounting.is_zero() && tax.is_zero() {
            continue;
        }
        out.rows.push(Accrual {
            card,
            commissioned_on,
            months,
            cumulative_output,
            before,
            accounting,
            tax,
        });
    }
    out.rows.sort_by_cached_key(|r| {
        (
            r.card.inventory_number.clone(),
            engine::catalog::uk_sort_key(&r.card.name),
            r.card.id,
        )
    });
    // Under НП(С)БО 27 розд. II п. 9, assets held for sale are valued at the balance sheet date:
    // the end of the year (the date of the annual statements, НП(С)БО 1) and, for an enterprise
    // that compiles the interim statements, the end of a quarter. This is a reminder, not a rule.
    if period.next().year() != period.year()
        || (period.month().is_multiple_of(3) && interim_statements(ctx, org, period.last_day())?)
    {
        out.diagnostics
            .extend(not_valued(ctx, org, period.last_day())?);
    }
    // Capital investments waiting for the commissioning: a reminder, not a rule.
    out.diagnostics
        .extend(crate::rules::ledger_state::not_commissioned(ctx, org, at)?);
    if !out.rows.is_empty() {
        let n = out.rows.len();
        out.diagnostics.push(Diagnostic::from(Notice::new(
            AssetsNotice::DepreciationAccrued,
            format!(
                "Нараховано амортизацію за {}: {n} {}, {} (податкова — {})",
                period.label_ua(),
                objects_word(n),
                fmt_uah(out.total_accounting()),
                fmt_uah(out.total_tax())
            ),
        )));
    }
    Ok(out)
}

/// Whether the organization compiles the interim (quarterly) financial statements: «Проміжна
/// фінансова звітність складається за результатами першого кварталу, першого півріччя, дев’яти
/// місяців» (Закон № 996-XIV ст. 13 ч. 1, ред. Закону № 2164-VIII від 05.10.2017), but a micro
/// enterprise files the annual statements only (Порядок № 419 п. 2 абз. 16) and an individual
/// entrepreneur compiles none (ст. 2 Закону № 996-XIV). The category is that of the year
/// (`engine::year_frame::category`); if it is unknown, the statements take the small enterprise by
/// default, so the quarter ends remind.
fn interim_statements(ctx: &ReadCtx<'_>, org: &Id, date: chrono::NaiveDate) -> Result<bool> {
    use engine::core_catalogs::OrgKind;
    use engine::typed::Kind;
    let item = ctx.catalog_item_of(engine::kinds::Organization::CODE, org)?;
    if OrgKind::of(&item)? != OrgKind::Legal {
        return Ok(false);
    }
    // The category of the year comes from its single provider.
    Ok(!engine::year_frame::category::of_year(ctx, org, kernel::Year::of(date))?.micro())
}

/// The assets held for sale at the balance sheet date `date` without «Оцінка утримуваних для
/// продажу» on it (НП(С)БО 27 розд. II п. 9).
fn not_valued(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Vec<Diagnostic>> {
    let at = MomentBound::end_of_day(date);
    let held = state::assets_held_for_sale(ctx, org, at)?;
    if held.is_empty() {
        return Ok(Vec::new());
    }
    let valued = crate::documents::asset_held_for_sale_valuation::valued_on(ctx, org, date)?;
    let mut out = Vec::new();
    for asset in held {
        if valued.contains(&asset) {
            continue;
        }
        let card = AssetCard::load(ctx, org, asset)?;
        let b = state::balances(ctx, org, &card, at)?;
        out.push(
            Notice::new(
                AssetsNotice::HeldForSaleNotValued,
                format!(
                    "{} (286, {}): на дату балансу {} немає оцінки за меншою з балансової вартості й чистої вартості реалізації (НП(С)БО 27 розд. II п. 9). Створіть документ «Оцінка утримуваних для продажу» на {}",
                    card.title(),
                    fmt_uah(b.held_for_sale),
                    kernel::format_date_ua(date),
                    kernel::format_date_ua(date)
                ),
            )
            .cause("Необоротні активи, утримувані для продажу, на дату балансу відображаються за найменшою з двох величин: балансовою вартістю або чистою вартістю реалізації. Дата балансу — кінець року, а для підприємства, що складає проміжну фінансову звітність, — і кінець кварталу; мікропідприємству, яке подає лише річну звітність, укажіть категорію «Мікропідприємство» в картці організації")
            .link(catalog_link(asset))
            .into(),
        );
    }
    Ok(out)
}

/// The warning of the first closing after opening balances whose accumulated depreciation (with the
/// corrections made since) differs from the accounting plan by `gap`.
fn opening_gap_warning(
    card: &AssetCard,
    asset: Ref<FixedAsset>,
    period: Period,
    (entered, planned): (Amount, Amount),
    gap: Amount,
) -> Diagnostic {
    let rest = if gap.is_positive() {
        "не донараховується: після строку корисного використання нарахування триває тією самою місячною сумою, доки залишкова вартість не дорівнюватиме ліквідаційній"
    } else {
        "не сторнується: нарахування завершиться раніше, щойно залишкова вартість дорівнюватиме ліквідаційній"
    };
    Notice::new(
        AssetsNotice::OpeningGap,
        format!(
            "{}: знос у вступних залишках {} — {} за плановий на дату залишків {}; амортизацію за {} нараховано лише за місяць за первісними параметрами картки, різниця {} {rest}",
            card.title(),
            fmt_uah(entered),
            if entered < planned { "менший" } else { "більший" },
            fmt_uah(planned),
            period.label_ua(),
            fmt_uah(gap.abs()),
        ),
    )
    .cause(format!(
        "Накопичений знос у вступних залишках — історичний факт: програма не донараховує пропущену амортизацію і не перераховує місячну суму (НП(С)БО 7 «Основні засоби», п. 26, 29). Помилку минулих років виправляють окремою операцією через нерозподілений прибуток (Дт 441 Кт {} за об'єктом, НП(С)БО 6 п. 4); якщо змінився очікуваний строк використання — перегляньте строк у картці (НП(С)БО 7 п. 25)",
        card.class.depreciation_account
    ))
    .link(catalog_link(asset))
    .into()
}

fn objects_word(n: usize) -> &'static str {
    kernel::words::plural(n, ["об'єкт", "об'єкти", "об'єктів"])
}

/// Amounts that the closing step `assets.depreciation` has already written within a period, per
/// asset: `(accounting, tax)`. A repeated closing replaces them, so they are left out of the
/// accumulated depreciation that the step starts from.
///
/// Only the step's movements *of this period* are subtracted: excluding the source from the balance
/// altogether (`AccountQuery::exclude_source`) would also drop the depreciation of the previous
/// months, which the same step writes on behalf of their closing documents.
pub fn step_amounts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<BTreeMap<Ref<FixedAsset>, (Amount, Amount)>> {
    let mut out: BTreeMap<Ref<FixedAsset>, (Amount, Amount)> = BTreeMap::new();
    let entries = ctx.gl_entries(&EntryQuery {
        org: Some(*org),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        cr: Some(DEPRECIATION_ROOT.to_string()),
        source: Some(STEP_CODE.into()),
        ..Default::default()
    })?;
    for e in &entries {
        // The step writes each of its entries on the card of the asset (the first subconto of the
        // credit), so an entry without one means a damaged database and must not be skipped.
        let sub = e.entry.cr_sub[0].as_deref();
        let asset = match sub.map(Id::parse) {
            Some(Ok(id)) => id,
            _ => {
                return Err(Error::internal(format!(
                    "проводка кроку амортизації Дт {} Кт {} на {} за {} без картки необоротного активу в першій аналітиці кредиту ({})",
                    e.entry.dr,
                    e.entry.cr,
                    e.entry.amount,
                    period.label_ua(),
                    sub.map_or_else(|| "порожньо".to_string(), |s| format!("«{s}»"))
                )));
            }
        };
        out.entry(Ref::new(asset)).or_default().0 += e.entry.amount;
    }
    let moves = ctx.movements(
        &MovementQuery::new(TaxRecord::CODE, *org)
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day()))
            .source(STEP_CODE),
    )?;
    for m in moves {
        let r = TaxRecord::of(&m)?;
        let a = r.amount;
        out.entry(r.asset).or_default().1 += if m.sign < 0 { -a } else { a };
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plural_forms() {
        assert_eq!(objects_word(1), "об'єкт");
        assert_eq!(objects_word(3), "об'єкти");
        assert_eq!(objects_word(5), "об'єктів");
        assert_eq!(objects_word(11), "об'єктів");
        assert_eq!(objects_word(12), "об'єктів");
        assert_eq!(objects_word(21), "об'єкт");
        assert_eq!(objects_word(22), "об'єкти");
    }
}
