//! «Норма природного убутку» `inventory.natural_loss_norm` (наказ Мінторгу СРСР від 02.04.1987
//! № 88; Положення № 879, розд. IV п. 4): a dated norm for a group of goods, for every warehouse or
//! for one. It is a percentage of a base: the turnover of a shop (дод. 1–2) or the quantity issued
//! from a warehouse (дод. 3–4). Grain has norms for the term of storage and for mechanical losses
//! (наказ Мінагрополітики № 316), and petroleum products have percentages for operations and for
//! storage per season (постанова КМУ № 686). The formulas are those of «Списання товарів»
//! (`documents::stock_writeoff::natural_loss`). The card is a structure ([`NaturalLossNormData`]);
//! the norms in effect are read through the core port [`engine::ports::NaturalLossNorms`]
//! (`crate::ports`), and the type of a norm is the core's [`LossNorm`].
//!
//! The catalog belongs to «Склад»: the warehouse write-off reads it directly, and the shop
//! write-off (`mod-retail`) reads it through the port and refers to its cards by the capability
//! [`Cap::NaturalLossNorms`](engine::Cap::NaturalLossNorms).

use engine::Cap;
use engine::core_catalogs::data_error;
use engine::kinds::{Item, Warehouse};
use engine::meta::Condition;
use engine::ports::{LossBase, LossNorm};
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogInvariants};
use engine::typed::{CatalogFields, FieldSet, Kind, Ref};
use kernel::Percent;

engine::catalog_kind!(
    /// «Норма природного убутку».
    pub NaturalLossNorm = "inventory.natural_loss_norm"
);
engine::typed_catalog!(NaturalLossNorm => NaturalLossNormData);

/// Code of the natural loss norm catalog.
pub const NATURAL_LOSS_NORM: &str = NaturalLossNorm::CODE;

/// The card of a natural loss norm (`natural_loss_norm.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct NaturalLossNormData {
    #[field(
        label = "Група товарів",
        summary,
        choice(ChoiceParam::is_group(true).message(
            "«{value}» не є групою номенклатури: норму встановлюють для групи товарів",
        )),
        hint = "Група номенклатури; норма діє для всіх товарів групи, крім груп з власною нормою"
    )]
    pub item_group: Ref<Item>,
    /// The base of the percentage: a new card is a norm of a shop unless the accountant chooses the
    /// warehouse.
    #[field(
        label = "Вид бази",
        summary,
        default_value(json!(LossBase::RetailTurnover.code())),
        hint = "Магазин — % до товарообороту між двома інвентаризаціями (наказ № 88, дод. 1–2); склад — % до кількості товару, відпущеного між двома суміжними інвентаризаціями, за терміном зберігання (дод. 3–4, п. 4 дод. 4); зерно — за формулою Порядку № 316 від терміну зберігання; нафтопродукти — за операціями приймання й відпуску і добовими залишками (постанова КМУ № 686)"
    )]
    pub base_kind: LossBase,
    #[field(
        label = "Склад",
        hint = "Місце зберігання; порожньо — норма діє для всіх складів і магазинів; норма складу переважає загальну"
    )]
    pub warehouse: Option<Ref<Warehouse>>,
    /// A percentage of the base, 0–100 % (stored in percent, four decimals); only for the shop and
    /// warehouse bases.
    #[field(
        label = "Норма, %",
        ctor = decimal,
        range(0, 100),
        summary,
        required_when(Condition::field_in(Self::F.base_kind, PERCENT_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PERCENT_BASES)),
        hint = "Відсоток від бази (товарообороту магазину чи кількості відпущеного зі складу), чотири знаки після коми, наприклад 0,0060"
    )]
    pub percent: Option<Percent>,
    /// Grain: the norm of biological losses for three months of storage, «б» in the formula of
    /// Порядок № 316 (дод. 1, by crop and place of storage).
    #[field(
        label = "Норма за 3 місяці зберігання, %",
        facet = "Зерно",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        hint = "Порядок № 316, дод. 1 — за культурою й місцем зберігання; наприклад, пшениця в елеваторі — 0,045"
    )]
    pub base_percent_3m: Option<Percent>,
    /// Grain: the norm for six months (дод. 1), for the record.
    #[field(
        label = "Норма за 6 місяців зберігання, %",
        facet = "Зерно",
        ctor = decimal,
        range(0, 100),
        visible_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        hint = "Порядок № 316, дод. 1 (довідково: розрахунок для терміну понад 3 місяці програма поки не виконує)"
    )]
    pub base_percent_6m: Option<Percent>,
    /// Grain: the norm for a year (дод. 1), for the record.
    #[field(
        label = "Норма за рік зберігання, %",
        facet = "Зерно",
        ctor = decimal,
        range(0, 100),
        visible_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        hint = "Порядок № 316, дод. 1 (довідково)"
    )]
    pub base_percent_12m: Option<Percent>,
    /// Grain: the norm of the mechanical losses, «m» of the formula (Порядок № 316, розд. II п. 3:
    /// 0,044 % in a granary, 0,03 % in an elevator, 0,014 % in containers).
    #[field(
        label = "Норма механічних втрат, %",
        facet = "Зерно",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, GRAIN_BASES)),
        hint = "«m» формули Порядку № 316 (розд. II п. 3): у зерносховищі — 0,044, в елеваторі — 0,03, у тарі — 0,014"
    )]
    pub mechanical_percent: Option<Percent>,
    /// Petroleum products: the percentage of a receipt in the autumn-winter period (постанова КМУ
    /// № 686, р. II).
    #[field(
        label = "Приймання, осінньо-зимовий період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        hint = "Постанова КМУ № 686, р. II — за групою нафтопродуктів; % до кількості прийнятого"
    )]
    pub receipt_percent_winter: Option<Percent>,
    #[field(
        label = "Приймання, весняно-літній період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES))
    )]
    pub receipt_percent_summer: Option<Percent>,
    #[field(
        label = "Відпуск, осінньо-зимовий період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        hint = "% до кількості відпущеного"
    )]
    pub issue_percent_winter: Option<Percent>,
    #[field(
        label = "Відпуск, весняно-літній період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES))
    )]
    pub issue_percent_summer: Option<Percent>,
    #[field(
        label = "Зберігання за добу, осінньо-зимовий період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        hint = "% за добу до фактичних добових залишків; на резервуари АЗС норми зберігання не поширюються (постанова № 686, р. I п. 10)"
    )]
    pub storage_percent_winter: Option<Percent>,
    #[field(
        label = "Зберігання за добу, весняно-літній період, %",
        facet = "Нафтопродукти",
        ctor = decimal,
        range(0, 100),
        required_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES)),
        visible_when(Condition::field_in(Self::F.base_kind, PETROLEUM_BASES))
    )]
    pub storage_percent_summer: Option<Percent>,
    #[field(
        label = "Середній термін зберігання, діб",
        hint = "Довідково: термін, за яким обрано норму складу (наказ № 88, дод. 4 п. 14 — для складів зі сталими залишками його встановлює організація)"
    )]
    pub storage_days: Option<i64>,
    #[field(label = "Діє з", facet = "Строки")]
    pub valid_from: Option<Date>,
    #[field(
        label = "Діє до",
        facet = "Строки",
        hint = "Останній день дії норми (включно); порожньо — без кінцевої дати"
    )]
    pub valid_to: Option<Date>,
    #[field(
        label = "Джерело норми",
        facet = "Підстава",
        hint = "Наприклад, «Наказ Мінторгу СРСР № 88, табл. 3, п. 12»",
        rename = "source"
    )]
    /// The legal act the norm comes from, as text (not a document in the database).
    pub legal_source: Option<String>,
}

/// The bases whose norm is the card's percentage.
const PERCENT_BASES: &[&str] = &[
    LossBase::RetailTurnover.code(),
    LossBase::WarehouseIssued.code(),
];
/// The grain base (Порядок № 316).
const GRAIN_BASES: &[&str] = &[LossBase::Grain316.code()];
/// The petroleum product base (постанова КМУ № 686).
const PETROLEUM_BASES: &[&str] = &[LossBase::Petroleum686.code()];

/// Whether the norm for a base is the card's percentage.
pub fn is_percent_base(base: LossBase) -> bool {
    match base {
        LossBase::RetailTurnover | LossBase::WarehouseIssued => true,
        LossBase::Grain316 | LossBase::Petroleum686 => false,
    }
}

/// The norm of a card; `None` for a card without an item group (an error of the checks).
fn norm_of(item: &CatalogItem) -> Result<Option<LossNorm>> {
    let d = item.data_draft::<NaturalLossNormData>().strict()?;
    let Some(group) = d.item_group else {
        return Ok(None);
    };
    let base = d.base_kind.ok_or_else(|| {
        Error::business(format!(
            "У нормі природного убутку «{}» не вказано вид бази",
            item.name
        ))
    })?;
    // The norms of grain and of petroleum products are computed from the other fields of the card.
    let percent = match (d.percent, is_percent_base(base)) {
        (Some(p), true) => p,
        (None, true) => {
            return Err(Error::business(format!(
                "У нормі природного убутку «{}» не вказано норму, %",
                item.name
            )));
        }
        (_, false) => Percent::ZERO,
    };
    Ok(Some(LossNorm {
        id: item.id,
        name: item.name.clone(),
        group: group.id(),
        base,
        warehouse: d.warehouse.map(|w| w.id()),
        percent,
        valid_from: d.valid_from,
        valid_to: d.valid_to,
        // saturate: the source is card text for the print form; blank means no source
        basis: d.legal_source.unwrap_or_default(),
    }))
}

/// The norm of the card `id` (the port [`engine::ports::NaturalLossNorms::load`]).
pub fn load(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<LossNorm> {
    let item = ctx.catalog_item_of(NaturalLossNorm::CODE, id)?;
    norm_of(&item)?.ok_or_else(|| {
        Error::business(format!(
            "У нормі природного убутку «{}» не вказано групу товарів",
            item.name
        ))
    })
}

/// The norms of `base` in effect on `date` for `warehouse` (the port
/// [`engine::ports::NaturalLossNorms::in_effect`]). Each item group gets one norm: a card for the
/// warehouse wins over a card for every warehouse, then the latest «Діє з» wins.
pub fn in_effect(
    ctx: &dyn engine::BoundedReads,
    date: Date,
    base: LossBase,
    warehouse: Option<Id>,
) -> Result<Vec<LossNorm>> {
    let mut by_group: std::collections::BTreeMap<Id, LossNorm> = Default::default();
    // The norms not marked for deletion: a bounded page of the catalog.
    for item in ctx.catalog_items_page(NaturalLossNorm::CODE, None)? {
        let Some(norm) = norm_of(&item)? else {
            continue;
        };
        if norm.base != base
            || norm.valid_from.is_some_and(|d| d > date)
            || norm.valid_to.is_some_and(|d| d < date)
        {
            continue;
        }
        let specific = match norm.warehouse {
            None => false,
            Some(w) if Some(w) == warehouse => true,
            // A norm of another warehouse.
            Some(_) => continue,
        };
        let rank = (specific, norm.valid_from);
        match by_group.get(&norm.group) {
            Some(old) if (old.warehouse.is_some(), old.valid_from) >= rank => {}
            _ => {
                by_group.insert(norm.group, norm);
            }
        }
    }
    Ok(by_group.into_values().collect())
}

/// «Норма природного убутку» (наказ Мінторгу СРСР від 02.04.1987 № 88; Положення № 879).
pub struct NaturalLossNormCatalog;

impl CatalogType for NaturalLossNormCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of(
            NATURAL_LOSS_NORM,
            "Норма природного убутку",
            "Норми природного убутку",
        )
        .search_by(&["code", "name"])
        // The shop write-off refers to the cards by this capability.
        .capability(Cap::NaturalLossNorms)
        .data_of::<NaturalLossNormData>()
    }
}

/// The invariants of «Норма природного убутку» (`engine::typed::CatalogInvariants`): a
/// group of items, a percentage above zero, at most 100 %, to four decimals, «Діє до» not before
/// «Діє з».
impl CatalogInvariants for NaturalLossNorm {
    type Reading = CardDraft<NaturalLossNorm>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if card.item.is_group {
            return Ok(());
        }
        let f = <NaturalLossNormData as FieldSet>::F;
        card.strict_problems()?;
        let d = &card.data;
        if let Some(g) = d.item_group
            && let Some(group) = ctx.catalog_item_opt(&g.id())?
            && (group.catalog_type != Item::CODE || !group.is_group)
        {
            errors.push(data_error(
                f.item_group,
                format!(
                    "«{}» не є групою номенклатури: норму встановлюють для групи товарів",
                    group.name
                ),
            ));
        }
        if let Some(p) = d.percent {
            let p = p.value();
            if !p.is_sign_positive() || p.is_zero() || p > Percent::HUNDRED.value() {
                errors.push(data_error(
                    f.percent,
                    "Норма має бути більшою за нуль і не більшою за 100 %",
                ));
            } else if p.scale() > 4 && p.round_dp_with_strategy(4, kernel::ROUNDING) != p {
                errors.push(data_error(
                    f.percent,
                    "Норма задається з точністю до чотирьох знаків після коми",
                ));
            }
        }
        if let Some(days) = d.storage_days
            && days < 0
        {
            errors.push(data_error(
                f.storage_days,
                "Термін зберігання не може бути від'ємним",
            ));
        }
        if let (Some(from), Some(to)) = (d.valid_from, d.valid_to)
            && to < from
        {
            errors.push(data_error(
                f.valid_to,
                "«Діє до» не може бути раніше за «Діє з»",
            ));
        }
        Ok(())
    }
}
