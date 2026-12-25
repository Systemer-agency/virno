//! `retail.markup` (order 42): the average trade markup percentage and the write-off of the markup
//! on goods sold (П(С)БО 9 п. 22). It runs after production (32–39) and overhead (40), so the cost
//! of goods transferred into the stores is final, and before step 70 (which closes 902 to 79).

use engine::acc;
use engine::gl::{CarriedSide, split_by_rows};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::Ref;

use crate::documents::common::{cost_of_sales_of, s282, s285};
use crate::model::catalogs::Store;
use crate::model::policy::{RetailPolicy, WriteoffStyle};
use crate::model::scope::Scope;
use crate::queries::markup::own_entries;
use crate::queries::month_markup::{ScopeCalc, month_calc, store_scopes};
use crate::reports::MARKUP_CALC;
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::closing_step_kind!(
    /// `retail.markup`: the write-off of the markup on goods sold.
    pub RetailMarkupStep = "retail.markup"
);

/// Code (and `source`) of the closing step that writes off the markup of the goods sold.
pub const MARKUP_STEP: &str = <RetailMarkupStep as engine::platform::closing::StepKind>::CODE;

/// `retail.markup` (order 42): the markup of the goods sold.
pub struct RetailMarkup;

impl ClosingStep for RetailMarkup {
    // Version 2: the storno on 902 goes to the same sides as the item's sales (the point of sale,
    // the set).
    fn version(&self) -> u32 {
        2
    }
    fn code(&self) -> &str {
        MARKUP_STEP
    }

    fn label(&self) -> &str {
        "Розрахунок і списання торгової націнки (НП(С)БО 9 п. 22)"
    }

    fn order(&self) -> u32 {
        42
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn posts_to(&self) -> &[&str] {
        const ACCOUNTS: &[&str] = &[
            acc::GOODS_IN_RETAIL.code(),
            acc::TRADE_MARKUP.code(),
            acc::COST_OF_GOODS_SOLD.code(),
            // Own products of a store (`documents::common::cost_of_sales`).
            acc::COST_OF_FINISHED_GOODS_SOLD.code(),
        ];
        ACCOUNTS
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let stores: Vec<Store> = Store::of_org(&read, org)?
            .into_iter()
            .filter(|s| s.at_sale_prices)
            .collect();
        if stores.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let policy = RetailPolicy::for_org(&read, org, period.last_day())?;
        let own = own_entries(&read, org, period)?;
        let end = MomentBound::end_of_day(period.last_day());
        let mut out = StepOutcome::default();
        let mut any = false;
        for store in &stores {
            if policy.per_item(store.item_accounting) {
                // 285 kept per item: a remainder without an item cannot be attributed to the goods sold
                let rows = read.account_balance(
                    org,
                    &Scope::store(store.warehouse).markup_query().by_subconto(2),
                    end,
                )?;
                let unassigned: Amount = rows
                    .iter()
                    .filter(|r| r.sub[1].is_none())
                    .map(|r| -r.net())
                    .sum();
                if !unassigned.is_zero() {
                    out.diagnostics.push(
                        Diagnostic::from(Notice::new(RetailNotice::MarkupUnassigned, format!(
                                "Магазин «{}»: торгова націнка {} на 285 не розподілена за товарами, а облікова політика веде націнку за кожним товаром",
                                store.name,
                                kernel::format_amount_ua(unassigned)
                            ),
                        )
                        .cause("Спосіб розрахунку середньої націнки змінено на «за товарами», а залишок 285 лишився загальним")),
                    );
                    continue;
                }
            }
            for scope in store_scopes(&read, org, store, &policy, period)? {
                let calc = month_calc(&read, org, &scope, &policy, period, &own)?;
                if calc.realized_total.is_zero() {
                    continue;
                }
                let Some(m) = calc.written_off else {
                    out.diagnostics.push(
                        Diagnostic::from(Notice::new(RetailNotice::MarkupNoBase, format!(
                                "Немає продажної вартості для розрахунку середньої націнки: перевірте залишки 282 магазину «{}»",
                                store.name
                            ),
                        )
                        .cause("Сума залишку рахунку 282 і реалізації за місяць не більша за нуль")),
                    );
                    continue;
                };
                any = true;
                let item_name = match scope.item {
                    Some(i) => format!(", товар «{}»", read.repr(&i.to_string())?),
                    None => String::new(),
                };
                let params = json!({"org": org, "period": period.to_string(), "store": store.id});
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(RetailNotice::MarkupCalc, format!(
                            "Розрахунок торгової націнки: магазин «{}»{item_name}, K = {}, ТН реалізації = {}",
                            store.name,
                            calc.rate.map(|k| k.text()).unwrap_or_else(|| "—".into()),
                            kernel::format_amount_ua(m)
                        ),
                    )
                    .link(Link::Report { code: MARKUP_CALC.into(), params })),
                );
                if (calc.markup - m).is_negative() {
                    out.diagnostics.push(
                        Diagnostic::from(Notice::new(RetailNotice::MarkupNegative, format!(
                                "Магазин «{}»{item_name}: після списання націнки сальдо 285 стане дебетовим ({})",
                                store.name,
                                kernel::format_amount_ua(calc.markup - m)
                            ),
                        )
                        .cause("Торгова націнка на 285 менша за націнку реалізованих товарів: ціни продажу нижчі за собівартість або залишки 282/285 введено з помилкою")),
                    );
                    continue;
                }
                write_off(
                    &read,
                    org,
                    &mut out.movements,
                    store,
                    &policy,
                    &calc,
                    m,
                    period,
                )?;
            }
        }
        out.skipped = !any && out.diagnostics.is_empty();
        Ok(out)
    }
}

/// The sides of 902 that the sale value of `item` of `store` went to in `period`, with their debit
/// turnovers (Дт 902 Кт 282 of the store and the item, by side: the slots, the cost object, the
/// set, i.e. the point of sale of the Z-report). The storno of the markup on 902 goes to the same
/// sides in proportion, so each point of sale keeps its own result after the closing.
fn sides_902(
    read: &dyn PostingReads,
    org: &Id,
    store: &Store,
    item: Option<Ref<Item>>,
    period: Period,
) -> Result<Vec<(CarriedSide, Amount)>> {
    let goods = s282(store, item);
    let cost = cost_of_sales_of(read, item)?;
    let mut q = CorrQuery::new(cost.account().code(), period.first_day(), period.last_day())
        .by_subconto(3)
        .by_side()
        .corr(acc::GOODS_IN_RETAIL.code());
    for (i, v) in goods.subs().iter().enumerate() {
        if let Some(v) = v {
            q = q.corr_sub(i, v);
        }
    }
    // Takes only the sides of the item itself. A store that keeps 282 by the store alone (a kiosk)
    // has one side of 282 for every item, so its sales of other items are not sides of this one
    // (902 is kept by item, Інструкція № 291, рах. 90).
    if let Some(item) = item {
        q = q.sub(0, item.id());
    }
    // The turnovers also come split by the corresponding side and the source, so they are summed
    // per side: one side of 902 is one row of the split (a row per sale would split the storno of
    // one side into parts).
    let mut by_side: std::collections::BTreeMap<CarriedSide, Amount> =
        std::collections::BTreeMap::new();
    for r in read.corr_turnovers_by_subconto(org, &q)? {
        *by_side.entry(r.side()).or_insert(Amount::ZERO) += r.dr;
    }
    Ok(by_side
        .into_iter()
        .filter(|(_, a)| a.is_positive())
        .collect())
}

/// Writes the entries of the markup write-off on goods sold. The amount is allocated between the
/// items by their realized sale value (items without sales get nothing); an item's part on 902 is
/// split between the sides of 902 of its sales in the month ([`sides_902`], `split_by_rows`).
#[expect(
    clippy::too_many_arguments,
    reason = "the inputs of one write-off of the step: the store, its policy, the period, the sales and the sides of 902"
)]
fn write_off(
    read: &dyn PostingReads,
    org: &Id,
    set: &mut MovementSet,
    store: &Store,
    policy: &RetailPolicy,
    calc: &ScopeCalc,
    total: Amount,
    period: Period,
) -> Result<()> {
    let items: Vec<(Option<Ref<Item>>, Amount)> = calc
        .realized
        .iter()
        .filter(|(_, v)| !v.is_zero())
        .map(|(k, v)| (*k, *v))
        .collect();
    if items.is_empty() || total.is_zero() {
        return Ok(());
    }
    // The realized sale values of the items are the allocation weights.
    let weights: Vec<_> = items.iter().map(|(_, v)| v.decimal()).collect();
    let shares = Amount::allocate(total, &weights).map_err(|e| Error::internal(e.to_string()))?;
    let content = format!(
        "Списання торгової націнки на реалізовані товари за {} (НП(С)БО 9 п. 22), «{}»",
        print::format::period(period),
        store.name
    );
    if !store.item_accounting && policy.markup_writeoff_style == WriteoffStyle::Split282 {
        set.entry(
            acc::entry(
                acc::TRADE_MARKUP.with((Some(store.warehouse), None)),
                s282(store, None),
                total,
            )
            .content(content.clone()),
        );
    }
    for ((item, _), m) in items.into_iter().zip(shares) {
        let s902 = cost_of_sales_of(read, item)?;
        let sides = sides_902(read, org, store, item, period)?;
        // The storno on 902 is split by the sides of the sales (П2); without a sale on 902, it is
        // one entry.
        let storno = |e: GlEntry| -> Result<Vec<GlEntry>> {
            if sides.is_empty() {
                return Ok(vec![e]);
            }
            split_by_rows(e.amount, &sides)?
                .into_iter()
                .map(|(side, part)| {
                    let mut part_entry = e.clone();
                    part_entry.amount = part;
                    let carried = side.with_sub(part_entry.dr_sub.clone());
                    Ok(part_entry.dr_carried(&carried))
                })
                .collect()
        };
        match policy.markup_writeoff_style {
            WriteoffStyle::Split282 => {
                // A store without item accounting keeps 282 without items: one entry of the whole
                // markup (below), 902 by item for the gross profit by item.
                if store.item_accounting {
                    set.entry(
                        acc::entry(s285(store, policy, item), s282(store, item), m)
                            .content(content.clone()),
                    );
                }
                for e in storno(
                    acc::entry(s902, s282(store, item), -m).content(format!("{content}, сторно")),
                )? {
                    set.entry(e);
                }
            }
            WriteoffStyle::Storno285 => {
                for e in storno(
                    acc::entry(s902, s285(store, policy, item), -m)
                        .content(format!("{content}, сторно")),
                )? {
                    set.entry(e);
                }
            }
        }
    }
    Ok(())
}
