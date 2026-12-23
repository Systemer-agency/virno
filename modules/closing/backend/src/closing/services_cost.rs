//! `closing.services_cost` (41): the cost of the services provided, Дт 903 Кт 23 for the costs of
//! 23 whose revenue is recognized (НП(С)БО 16 «Витрати» п. 7: the costs are recognized with the
//! revenue they were incurred for; п. 11: the cost of the services sold in the period; НП(С)БО 9
//! «Запаси» п. 6: the work in progress of services is the costs of the unfinished services whose
//! revenue is not recognized yet).
//!
//! Runs after the allocation of the overhead (40) and before the closing of 90 to 79 (70) and the
//! profit tax (80). It does not handle the costs of an organization whose production module keeps
//! 23 itself (the port `engine::ports::OverheadDistributor`, as in step 40). It works by the object
//! of costs ([`engine::ports::cost_object_key`]: the service or the project of the subconto
//! «Номенклатура», else the pool «без об'єкта»), in one order ([`crate::domain::services_cost`]):
//! 1. what a posted count («Інвентаризація незавершених послуг», or a count of the production
//!    module through the port `engine::ports::WipCount`) keeps on 23 stays there;
//! 2. an object: its revenue is that from services (703), never that of products or goods (701,
//!    702). An object that is a product (an output from 23 to 25, 26 or an item «Готова продукція»)
//!    is kept with a warning (a provisional decision). Without its revenue in the month, the costs
//!    stay on 23; with it, the step writes off cumulatively the share that the revenue from the
//!    start makes of the price of the contract. For a contract without a price, it writes off the
//!    whole remainder with a warning;
//! 3. the pool «без об'єкта» follows the policy option `closing.unassignedServiceCosts`. By default
//!    the whole remainder is written off in a month with revenue from services, with a warning
//!    naming the amount. The exception is an organization that outputs products from 23 (Кт 23 Дт
//!    25, 26 from the start): there the pool may be the work in progress of the products, so the
//!    default keeps it, with a warning naming the amount (the mixed case is an open reading).
//!
//! The step credits 23 by the balance rows of the key it read ([`close_from`], rule П1): the amount
//! of the key first, then its split between the rows by side (`engine::gl::split_by_rows`). The
//! credit is each row as read (the slots, the cost object, the set); the debit of 903 takes the
//! same cost object and set, with the item of the object (П2/П3). An object with a cost object has
//! its own price (`cost_object_prices`); an item takes the price of the contract of its revenue
//! ([`crate::queries::services_cost::object_terms`]). The step warns about costs that came after
//! the revenue of their object. Work in progress without a movement is the signal «Незавершене
//! виробництво без руху» of «Потребує уваги» ([`crate::review::service_wip`]: its months are a
//! setting, which the closing does not read).
//!
//! For a ФОП (who keeps no accounting, Закон № 996-XIV ч. 1 ст. 2), the step only gives the
//! management result by the chart; the single tax and the PDFO of a ФОП do not depend on 23.

use crate::rules::notices::ClosingNotice;
use engine::acc;
use engine::accounting::analytics::object::AnalyticObject;
use engine::core_catalogs::{ItemData, ItemKind};
use engine::gl::{CarriedSide, SideBalanceRow, split_by_rows};
use engine::kinds::{Contract, Division, ExpenseItem, Item};
use engine::notice::Notice;
use engine::ports::{CostObjectKey, KeyRef, WipWriteOff};
use engine::prelude::*;
use engine::typed::{Kind, Ref};

use super::links::account_card;
use super::overhead_allocation::overhead_distributed_elsewhere;
use crate::domain::format::{money, period_title};
use crate::domain::services_cost::{
    ContractTerms, Decision, MonthActivity, ObjectFacts, ObjectWhy, PoolWhy, object_decision,
    pool_decision,
};
use crate::model::policy::ClosingPolicy;
use crate::queries::services_cost::{
    ObjectMovements, ObjectRevenue, balances, counts, movements, net_of, object_terms, revenue,
};
use engine::closing::gl::end_of;
use engine::platform::closing::StepKind;

pub struct ServicesCost;

engine::closing_step_kind!(
    /// The step `closing.services_cost` (41).
    pub ServicesCostStep = "closing.services_cost"
);

/// The warning for a contract whose revenue is recognized in part.
pub const PARTIAL_REVENUE: &str = "Дохід за договором визнано частково. Собівартість визначена пропорційно частці визнаного доходу. Для точного розподілу витрат рекомендується вести облік за етапами або оформити інвентаризацію незавершених послуг.";

/// The accounts the step posts to.
const POSTS_TO: &[&str] = &[acc::COST_OF_SERVICES.code(), acc::PRODUCTION.code()];

/// Reads the stored value of a subconto back as a reference (an empty one gives none); a value that
/// is not an id means damaged books and is an error.
fn ref_of<K: Kind>(value: Option<&str>) -> Result<Option<Ref<K>>> {
    match value {
        None | Some("") => Ok(None),
        Some(v) => match v.parse::<Id>() {
            Ok(id) => Ok(Some(Ref::new(id))),
            Err(e) => Err(Error::internal(format!(
                "аналітика рахунку 23 «{v}» не є посиланням на довідник: {e}"
            ))),
        },
    }
}

/// The entries Дт 903 Кт 23 that write off `amount` of an object from its balance rows by side. П1:
/// the amount of the key comes first, then [`split_by_rows`] splits it in proportion to the debit
/// balances of the rows, giving out the kopecks by the largest remainder. П2: the credit is each
/// row as read (the item of expenses, the division, the item, the cost object, the set). П3: the
/// debit of 903 takes the same cost object and set, and the item of the object: the item of the
/// key, or of the row for a cost object (the typed sides of the chart).
fn close_from(
    rows: &[SideBalanceRow],
    key: &CostObjectKey,
    amount: Amount,
    content: &str,
) -> Result<Vec<GlEntry>> {
    let sides: Vec<(CarriedSide, Amount)> = rows.iter().map(|r| (r.side.clone(), r.net)).collect();
    let mut out = Vec::new();
    for (side, share) in split_by_rows(amount, &sides)? {
        let item = match key.of() {
            KeyRef::Item(item) => Some(item),
            KeyRef::CostObject(_) | KeyRef::Pool => side.sub[2].as_deref(),
        };
        let credit = acc::PRODUCTION.with((
            ref_of::<ExpenseItem>(side.sub[0].as_deref())?,
            ref_of::<Division>(side.sub[1].as_deref())?,
            ref_of::<Item>(side.sub[2].as_deref())?,
        ));
        let e = acc::entry(
            acc::COST_OF_SERVICES.with(ref_of::<Item>(item)?),
            credit,
            share,
        );
        let debit = side.with_sub(e.dr_sub.clone());
        out.push(e.dr_carried(&debit).cr_carried(&side).content(content));
    }
    Ok(out)
}

/// The name of the object of a key (a cost object, an item) for the texts of the step.
fn key_name(names: &engine::Names<'_>, key: &CostObjectKey) -> String {
    match key.of() {
        KeyRef::CostObject(id) => names.opt(Some(&id.to_string())),
        KeyRef::Item(item) => names.opt(Some(item)),
        KeyRef::Pool => names.opt(None),
    }
}

impl ClosingStep for ServicesCost {
    // 2: the key «cost object → item → pool», the price of a cost object from its card, the credit
    // of 23 by the rows of the key as read
    fn version(&self) -> u32 {
        2
    }
    fn code(&self) -> &str {
        ServicesCostStep::CODE
    }

    fn label(&self) -> &str {
        "Собівартість наданих послуг (23 → 903)"
    }

    fn order(&self) -> u32 {
        41
    }

    fn posts_to(&self) -> &[&str] {
        POSTS_TO
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        if overhead_distributed_elsewhere(&read, org, period.last_day())? {
            let mut out = StepOutcome::skipped();
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::ServicesCostByProduction,
                "Собівартість і незавершене виробництво веде модуль Виробництво",
            )));
            return Ok(out);
        }
        let by_key = balances(&read, org, end_of(period))?;
        if by_key.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let moves = movements(&read, org, period.last_day())?;
        let (revenues, services_revenue) = revenue(&read, org, period)?;
        let counted = counts(&read, org, period)?;
        let mode = ClosingPolicy::for_org(&read, org, period.last_day())?.unassigned_service_costs;
        let names = read.names();
        let card = || {
            account_card(
                org,
                period.first_day(),
                period.last_day(),
                acc::PRODUCTION.code(),
            )
        };
        let mut out = StepOutcome::default();
        let mut total = Amount::ZERO;
        for (key, rows) in &by_key {
            let balance = net_of(rows);
            if !balance.is_positive() {
                continue;
            }
            let count = counted.get(key).copied();
            if !key.is_assigned() {
                let Decision { write_off, why } = pool_decision(
                    balance,
                    MonthActivity {
                        service_revenue: services_revenue.is_positive(),
                        product_output: moves.product_output.is_positive(),
                    },
                    count,
                    mode,
                );
                if write_off.is_positive() {
                    for e in close_from(
                        rows,
                        key,
                        write_off,
                        "Собівартість наданих послуг: витрати без об'єкта витрат",
                    )? {
                        out.movements.entry(e);
                    }
                    total += write_off;
                }
                pool_diagnostic(&mut out, why, write_off, balance - write_off, card());
                continue;
            }
            let name = key_name(&names, key);
            // An object without movements or revenue from the start has zeros.
            let m = match moves.by_key.get(key) {
                Some(m) => *m,
                None => ObjectMovements::default(),
            };
            let r = match revenues.get(key) {
                Some(r) => r.clone(),
                None => ObjectRevenue::default(),
            };
            // The price of the object depends on the kind of its key: its own price for a cost
            // object, that of the contract of its revenue for an item.
            let terms = object_terms(&read, org, key, &r, period.last_day())?;
            let product = m.product_output.is_positive()
                || match key.item() {
                    Some(item) => is_product(&read, item)?,
                    None => false,
                };
            let facts = ObjectFacts {
                balance,
                revenue_month: r.month,
                revenue_to_date: r.to_date,
                costs_to_date: m.costs,
                written_to_date: m.written,
                terms,
                count,
                product,
            };
            let Decision { write_off, why } = object_decision(&facts);
            if write_off.is_positive() {
                for e in close_from(
                    rows,
                    key,
                    write_off,
                    &format!("Собівартість наданих послуг «{name}»"),
                )? {
                    out.movements.entry(e);
                }
                total += write_off;
            }
            let left = balance - write_off;
            match why {
                ObjectWhy::Share(_) => {
                    let price = match facts.terms {
                        ContractTerms::Priced(p) => p,
                        ContractTerms::WithoutPrice | ContractTerms::Several => Amount::ZERO,
                    };
                    // The price depends on the kind of the key.
                    let whose = match key.cost_object() {
                        Some(_) => "ціни об'єкта витрат",
                        None => "ціни договору",
                    };
                    out.diagnostics.push(
                        Diagnostic::from(Notice::new(ClosingNotice::ServicesPartialRevenue, PARTIAL_REVENUE))
                            .cause(format!(
                                "«{name}»: дохід з початку {} з {whose} {}; на собівартість списано {}, незавершене виробництво {}",
                                money(r.to_date),
                                money(price),
                                money(write_off),
                                money(left)
                            ))
                            .link(card()),
                    );
                }
                ObjectWhy::WithoutPrice => {
                    // The price comes from the kind of the key: the cost object, or the contract of
                    // the revenue of an item.
                    let (notice, whose, cause, link) = match key.cost_object() {
                        Some(id) => (
                            ClosingNotice::ServicesCostObjectWithoutPrice,
                            "ціну об'єкта витрат",
                            "Без ціни об'єкта витрат частку визнаного доходу визначити неможливо, а лишити витрати на рахунку 23 означало б завищити запаси й прибуток (НП(С)БО 16 п. 7)",
                            Some(Link::Catalog {
                                catalog_type: AnalyticObject::CODE.to_string(),
                                id: *id,
                            }),
                        ),
                        None => (
                            ClosingNotice::ServicesContractWithoutPrice,
                            "ціну договору",
                            "Без ціни договору частку визнаного доходу визначити неможливо, а лишити витрати на рахунку 23 означало б завищити запаси й прибуток (НП(С)БО 16 п. 7)",
                            single_contract(&r).map(|id| Link::Catalog {
                                catalog_type: Contract::CODE.to_string(),
                                id,
                            }),
                        ),
                    };
                    let mut d = Diagnostic::from(Notice::new(
                        notice,
                        format!(
                            "«{name}»: {whose} не вказано — на собівартість списано весь залишок {}",
                            money(write_off)
                        ),
                    ))
                    .cause(cause);
                    if let Some(link) = link {
                        d = d.link(link);
                    }
                    out.diagnostics.push(d);
                }
                ObjectWhy::SeveralContracts => out.diagnostics.push(
                    Diagnostic::from(Notice::new(ClosingNotice::ServicesSeveralContracts,
                        format!(
                            "«{name}»: дохід визнано за кількома договорами — на собівартість списано весь залишок {}",
                            money(write_off)
                        )))
                    .cause("Витрати на рахунку 23 ведуться за послугою, а не за договором: витрати різних договорів однієї послуги не розрізнити")
                    .link(card()),
                ),
                ObjectWhy::AfterEarlierRevenue => out.diagnostics.push(
                    Diagnostic::from(Notice::new(ClosingNotice::ServicesCostsAfterRevenue,
                        format!(
                            "Витрати за об'єктом «{name}», дохід за яким визнано раніше: {} лишаються на рахунку 23",
                            money(left)
                        )))
                    .cause("У місяці доходу за об'єктом немає, а його витрати зазвичай прийшли після акта замовнику (акт субпідрядника наступного місяця)")
                    .link(card()),
                ),
                ObjectWhy::CountWritesOff(reason) => out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::ServicesWrittenOffByCount,
                    format!(
                        "«{name}»: за інвентаризацією ({}) на собівартість списано весь залишок {}",
                        match reason {
                            WipWriteOff::Completed => "договір завершено",
                            WipWriteOff::Unrecoverable => "відшкодування не очікується",
                        },
                        money(write_off)
                    )))),
                ObjectWhy::Product => out.diagnostics.push(
                    Diagnostic::from(Notice::new(ClosingNotice::ServicesObjectProduct,
                        format!(
                            "На рахунку 23 за «{name}» лишається {} — це продукція (випуск з 23 на 25, 26 або вид «Готова продукція»): на собівартість послуг не списано",
                            money(left)
                        )))
                    .cause("Незавершене виробництво продукції — запас (НП(С)БО 9 п. 6), а не собівартість наданих послуг: закриття списує на 903 лише витрати послуг")
                    .link(card()),
                ),
                ObjectWhy::NoRevenue | ObjectWhy::CountKeeps | ObjectWhy::WholeShare => {}
            }
        }
        if total.is_positive() {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::ServicesCostWrittenOff,
                format!(
                    "{}: на собівартість наданих послуг списано {} (Дт 903 Кт 23)",
                    period_title(period),
                    money(total)
                ),
            )));
        }
        if out.movements.is_empty() && out.diagnostics.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        out.skipped = out.movements.is_empty();
        Ok(out)
    }
}

/// Whether the item of an object is a product (the kind «Готова продукція» or «Напівфабрикат»).
fn is_product(ctx: &dyn PostingReads, item: &str) -> Result<bool> {
    // The item of an object is a subconto of 23: a text that is not an id means a damaged database,
    // reported with its analytics, never read as «not a product» (the share of the output, П(С)БО
    // 16 п. 11).
    let Some(id) =
        engine::stored_subconto(ctx.app(), "item", Some(acc::PRODUCTION.code()), Some(item))?
    else {
        return Ok(false);
    };
    let Some(card) = ctx.catalog_item_opt(&id)? else {
        return Ok(false);
    };
    if card.catalog_type != <Item as Kind>::CODE {
        return Ok(false);
    }
    Ok(matches!(
        card.data_draft::<ItemData>().strict()?.kind,
        Some(ItemKind::Product | ItemKind::Semi)
    ))
}

/// The contract of the revenue of an object, if there is exactly one.
fn single_contract(r: &ObjectRevenue) -> Option<Id> {
    let ids: Vec<&String> = r.contracts.iter().flatten().collect();
    match ids.as_slice() {
        // saturate: a subconto that is not an id names no card to link to (the link only)
        [one] => one.parse().ok(),
        _ => None,
    }
}

/// The diagnostic of the pool «без об'єкта».
fn pool_diagnostic(out: &mut StepOutcome, why: PoolWhy, written: Amount, left: Amount, card: Link) {
    match why {
        PoolWhy::WithRevenue if written.is_positive() => out.diagnostics.push(
            Diagnostic::from(Notice::new(ClosingNotice::ServicesUnassignedWrittenOff,
                format!(
                    "Витрати рахунку 23 без об'єкта витрат {} списано на собівартість наданих послуг (Дт 903 Кт 23): щоб лишити незавершене виробництво, вкажіть об'єкт витрат або внесіть інвентаризацію незавершених послуг",
                    money(written)
                )))
            .cause("У місяці є дохід від послуг, а витрати на рахунку 23 не прив'язано до послуги чи проєкту — облікова політика списує їх на собівартість у місяці з доходом (НП(С)БО 16 п. 7)")
            .link(card),
        ),
        PoolWhy::ProductOutput if left.is_positive() => out.diagnostics.push(
            Diagnostic::from(Notice::new(ClosingNotice::ServicesUnassignedProductOutput,
                format!(
                    "На рахунку 23 лишається {} без послуги в аналітиці: є випуск продукції — списання на собівартість послуг не виконано; оберіть режим в обліковій політиці",
                    money(left)
                )))
            .cause("Організація випускає продукцію з рахунку 23 (на 25, 26): витрати без послуги в аналітиці можуть бути незавершеним виробництвом продукції, тож закриття їх на собівартість послуг типово не списує")
            .link(card),
        ),
        PoolWhy::NoRevenue | PoolWhy::KeptByPolicy if left.is_positive() => {
            let cause = match why {
                PoolWhy::KeptByPolicy => "Облікова політика лишає витрати без об'єкта незавершеним виробництвом, доки не вказано послугу чи проєкт (НП(С)БО 9 п. 6)",
                PoolWhy::NoRevenue
                | PoolWhy::WithRevenue
                | PoolWhy::ProductOutput
                | PoolWhy::CountWritesOff(_) => "У місяці немає доходу від послуг: витрати без об'єкта лишаються незавершеним виробництвом і будуть списані на собівартість у першому місяці з доходом",
            };
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ClosingNotice::ServicesUnassignedKept,
                    format!(
                        "На рахунку 23 «Виробництво» залишаються витрати без об'єкта витрат {} на кінець місяця",
                        money(left)
                    )))
                .cause(cause)
                .link(card),
            );
        }
        PoolWhy::WithRevenue
        | PoolWhy::NoRevenue
        | PoolWhy::KeptByPolicy
        | PoolWhy::ProductOutput
        | PoolWhy::CountWritesOff(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_partial_revenue_warning_text() {
        assert!(PARTIAL_REVENUE.starts_with("Дохід за договором визнано частково."));
    }
}
