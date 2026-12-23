//! The statistical attributes that the form № 1-підприємництво reads from the master data: the
//! fields the module adds to the core catalogs (section «Статистика» of the cards) and their cached
//! lookup.
//!
//! * `item` (номенклатура), `contract`, `employee`, `expense_item` — `statKved`, the КВЕД class of
//!   the activity that the revenue or cost belongs to (Роз'яснення Держстату до форми,
//!   розд. IV.1–IV.3: «за кожним видом економічної діяльності (основний та другорядний) на рівні
//!   класу»). The contract overrides the item; the employee gives the class of their pay and
//!   expenses; without it, the main class of the organization applies (administration and auxiliary
//!   work belong to the main activity, розд. I.6, IV.2);
//! * `item`, `expense_item` — `onpCode`, the division (group) of the Основна номенклатура продукції
//!   ОНП-2020 (наказ Держстату від 08.01.2020 № 31) of the materials and services bought, for the
//!   rows of section 4 (Роз'яснення, розд. V.1);
//! * `expense_item` — `statKind`: the per diem (рядок 491 / 443, outside column 6), payments to
//!   subcontractors (column 7, розд. I.6, IV.8), the operating lease for more than a year (489 /
//!   441), employment agencies (490 / 442);
//! * `employee` — `statShared`: the employee works in several activities during the year; their
//!   count in column 1 is spread over the КВЕД classes in proportion to the costs (Роз'яснення,
//!   розд. IV.2: «розподілених за відповідними видами економічної діяльності пропорційно витратам,
//!   якщо одні й ті ж самі працівники підприємства займались у звітному році декількома видами
//!   економічної діяльності»);
//! * `fixed_asset` — `statAssetType`, the kind of the asset for the rows of sections 8 and 9
//!   (комп'ютерна техніка 2141, програмне забезпечення 2321 …; without it, by the account of the
//!   card), and `statUsed`, an asset bought used (section 9 column 3).
//!
//! The sections are card extensions (`crate::extensions::statistics`).

use std::collections::HashMap;
use std::sync::LazyLock;

use engine::assets::card::FixedAssetData;
use engine::core_catalogs::{CounterpartyData, CounterpartyKind, ExpenseItemData};
use engine::kinds::{Counterparty, ExpenseItem, Kved};
use engine::prelude::*;
use engine::typed::{DocFields, FieldEnum, Kind, Ref, TypedRow};

use super::edition::form;

/// The expense item kinds that the form distinguishes (`statKind`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatKind {
    #[value(
        code = "PER_DIEM",
        label = "Добові витрати (рядок 491 / 443 розділу 4, не в графі 6)"
    )]
    PerDiem,
    #[value(
        code = "SUBCONTRACT",
        label = "Платежі підрядникам за частину виробничого процесу (графа 7 розділу 3)"
    )]
    Subcontract,
    #[value(
        code = "LEASE_OVER_YEAR",
        label = "Оперативна оренда (лізинг) строком понад рік (рядок 489 / 441)"
    )]
    LeaseOverYear,
    #[value(
        code = "RECRUITMENT_AGENCY",
        label = "Агентства з працевлаштування: підбір працівників (рядок 490 / 442)"
    )]
    RecruitmentAgency,
}

/// The label of `statKved`.
const KVED_LABEL: &str = "Вид діяльності для статистики (КВЕД)";
/// The label of `onpCode`.
const ONP_LABEL: &str = "Вид продукції за ОНП-2020 (для статистики)";
/// The facet of the fields.
const FACET: &str = "Статистика";

/// The values of `onpCode`: the divisions and groups of ОНП-2020 in the form editions.
static ONP_VALUES: LazyLock<Vec<(String, String)>> = LazyLock::new(|| form().onp_values());

fn onp_options() -> Vec<(&'static str, &'static str)> {
    ONP_VALUES
        .iter()
        .map(|(c, l)| (c.as_str(), l.as_str()))
        .collect()
}

fn asset_type_options() -> Vec<(&'static str, &'static str)> {
    ASSET_TYPES.iter().map(|t| (t.0, t.1)).collect()
}

/// The section «Статистика» of the card `item` (номенклатура).
#[derive(DocFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct ItemStat {
    // protected: the statistical forms read it when they run, but posting never does
    #[field(
        protected,
        label = KVED_LABEL,
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 3: вид діяльності доходу від реалізації цієї продукції (послуги); порожньо — основний вид діяльності організації"
    )]
    pub stat_kved: Option<Ref<Kved>>,
    // protected: the statistical forms read it when they run, but posting never does
    #[field(
        protected,
        label = ONP_LABEL,
        ctor = enumeration(&onp_options()),
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 4: рядок матеріальних витрат за цією номенклатурою"
    )]
    pub onp_code: Option<String>,
}

/// The section «Статистика» of the card `contract`.
#[derive(DocFields, Debug, Clone, PartialEq)]
#[fields(classified)]
pub struct ContractStat {
    #[field(protected,
        label = KVED_LABEL,
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 3: вид діяльності доходів і витрат за договором; переважає вид діяльності номенклатури"
    )]
    pub stat_kved: Option<Ref<Kved>>,
}

/// The section «Статистика» of the card `employee`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EmployeeStat {
    #[field(
        label = KVED_LABEL,
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 3: вид діяльності, у якому працює особа (кількість, оплата праці, її витрати); порожньо — основний вид діяльності"
    )]
    pub stat_kved: Option<Ref<Kved>>,
    #[field(
        label = "Працює в кількох видах діяльності",
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 3, графа 1: кількість ділиться між видами діяльності пропорційно витратам — собівартості реалізованої продукції, товарів, робіт і послуг, продукції для власних потреб і необоротних активів, створених власними силами (Роз'яснення Держстату, розд. IV.2)"
    )]
    pub stat_shared: bool,
}

/// The section «Статистика» of the card `expense_item`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ExpenseItemStat {
    #[field(
        label = ONP_LABEL,
        ctor = enumeration(&onp_options()),
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 4: рядок витрат на оплату послуг і матеріалів за цією статтею"
    )]
    pub onp_code: Option<String>,
    #[field(label = "Особливий рядок форми № 1-підприємництво", facet(FACET))]
    pub stat_kind: Option<StatKind>,
    #[field(
        label = KVED_LABEL,
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 3: вид діяльності прямих витрат за статтею; порожньо — основний вид діяльності"
    )]
    pub stat_kved: Option<Ref<Kved>>,
}

/// The section «Статистика» of the card `fixed_asset`.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FixedAssetStat {
    #[field(
        label = "Вид активу для статистики (розділи 8, 9 форми № 1-підприємництво)",
        ctor = enumeration(&asset_type_options()),
        facet(FACET),
        hint = "Порожньо — за рахунком обліку картки"
    )]
    pub stat_asset_type: Option<String>,
    #[field(
        label = "Придбано таким, що був у використанні",
        facet(FACET),
        hint = "Форма № 1-підприємництво, розділ 9, графа 3; розділ 8, графа 4 — лише нові активи"
    )]
    pub stat_used: bool,
}

/// The kinds of the assets: `(code, label, row of section 8, row of section 9, detail row of
/// section 9)`.
pub const ASSET_TYPES: &[(&str, &str, &str, &str, &str)] = &[
    ("RESIDENTIAL", "Житлові будинки", "1110", "2110", ""),
    ("NONRESIDENTIAL", "Нежитлові будівлі", "1120", "2120", ""),
    ("ENGINEERING", "Інженерні споруди", "1130", "2130", ""),
    (
        "MACHINERY",
        "Машини, обладнання та інвентар",
        "1140",
        "2140",
        "",
    ),
    ("COMPUTERS", "Комп'ютерна техніка", "1140", "2140", "2141"),
    (
        "ELECTRONICS",
        "Інше електричне й електронне устатковання",
        "1140",
        "2140",
        "2142",
    ),
    ("FURNITURE", "Меблі та приладдя", "1140", "2140", "2143"),
    (
        "COMMUNICATION",
        "Комунікаційне обладнання",
        "1140",
        "2140",
        "2144",
    ),
    ("VEHICLES", "Транспортні засоби", "1150", "2150", ""),
    (
        "MOTOR_VEHICLES",
        "Автотранспортні засоби",
        "1150",
        "2150",
        "2151",
    ),
    ("LAND", "Земельні ділянки", "1160", "2160", ""),
    (
        "LAND_IMPROVEMENT",
        "Капітальні витрати на поліпшення земель",
        "1161",
        "2161",
        "",
    ),
    (
        "BIO_PLANT",
        "Довгострокові біологічні активи рослинництва",
        "1170",
        "2170",
        "",
    ),
    (
        "BIO_ANIMAL",
        "Довгострокові біологічні активи тваринництва",
        "1180",
        "2180",
        "",
    ),
    (
        "OTHER_TANGIBLE",
        "Інші матеріальні активи",
        "1190",
        "2190",
        "",
    ),
    (
        "INVESTMENT_PROPERTY",
        "Інвестиційна нерухомість",
        "1200",
        "2120",
        "",
    ),
    ("SOFTWARE", "Програмне забезпечення", "1300", "2300", "2321"),
    ("DATABASE", "Бази даних", "1300", "2300", "2324"),
    (
        "COPYRIGHT",
        "Авторське право і суміжні права (крім програмного забезпечення і баз даних)",
        "1300",
        "2300",
        "2323",
    ),
    (
        "NATURAL_RIGHTS",
        "Права користування природними ресурсами та майном",
        "1300",
        "2300",
        "2310",
    ),
    (
        "LAND_USE",
        "Права користування земельною ділянкою",
        "1300",
        "2300",
        "2311",
    ),
    (
        "DESIGNATIONS",
        "Права на комерційні позначення, об'єкти промислової власності",
        "1300",
        "2300",
        "2315",
    ),
    (
        "OTHER_INTANGIBLE",
        "Інші нематеріальні активи",
        "1300",
        "2300",
        "",
    ),
];

/// The kind of an asset by the account of its card (Роз'яснення, розд. IX): 100 інвестиційна
/// нерухомість, 101 земля, 102 поліпшення земель, 103 будівлі (нежитлові, if not set), 104 і
/// 106 машини, обладнання, інструменти, інвентар, 105 транспорт, 107–109 і 11х інші матеріальні,
/// 16 біологічні, 121–122 права користування, 123–124 позначення і промислова власність, 125
/// авторське право, 127 інші нематеріальні.
pub fn asset_type_by_account(account: &str) -> &'static str {
    const BY_ACCOUNT: &[(&str, &str)] = &[
        ("100", "INVESTMENT_PROPERTY"),
        ("101", "LAND"),
        ("102", "LAND_IMPROVEMENT"),
        ("103", "NONRESIDENTIAL"),
        ("104", "MACHINERY"),
        ("105", "VEHICLES"),
        ("106", "MACHINERY"),
        ("10", "OTHER_TANGIBLE"),
        ("11", "OTHER_TANGIBLE"),
        ("121", "NATURAL_RIGHTS"),
        ("122", "NATURAL_RIGHTS"),
        ("123", "DESIGNATIONS"),
        ("124", "DESIGNATIONS"),
        ("125", "COPYRIGHT"),
        ("12", "OTHER_INTANGIBLE"),
        ("161", "BIO_PLANT"),
        ("16", "BIO_ANIMAL"),
    ];
    BY_ACCOUNT
        .iter()
        .find(|(p, _)| account.starts_with(p))
        // saturate: an account outside the groups above is «інші необоротні матеріальні активи»
        .map_or("OTHER_TANGIBLE", |(_, t)| *t)
}

/// The rows of an asset kind (section 8, section 9, the detail row of section 9).
pub fn asset_rows(kind: &str) -> (&'static str, &'static str, &'static str) {
    ASSET_TYPES
        .iter()
        .find(|t| t.0 == kind)
        // saturate: a kind not in the list goes to the rows of the other assets
        .map_or(("1190", "2190", ""), |t| (t.2, t.3, t.4))
}

fn intangible(kind: &str) -> bool {
    asset_rows(kind).0 == "1300"
}

/// The ОНП-2020 divisions of the default expense items of the core: rent of premises is 68
/// (Роз'яснення V.3: «оренда нерухомості»), bank services 64, advertising 73, delivery 49.4
/// (freight transport by road). A value on the card overrides them.
const SEEDED_ONP: &[(&str, &str)] = &[
    ("rent", "68"),
    ("bank_fees", "64"),
    ("advertising", "73"),
    ("delivery", "49.4"),
];

/// An asset card as the form sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetCard {
    pub kind: &'static str,
    pub used: bool,
}

/// The attributes of the catalog items, read once.
#[derive(Default)]
pub struct Attrs {
    items: HashMap<String, Option<engine::catalog::CatalogItem>>,
    kveds: HashMap<Id, Option<(String, String)>>,
}

impl Attrs {
    fn item(
        &mut self,
        ctx: &ReadCtx<'_>,
        id: &str,
    ) -> Result<Option<&engine::catalog::CatalogItem>> {
        if !self.items.contains_key(id) {
            let item = match Id::parse(id) {
                Ok(i) => ctx.catalog_item_opt(&i)?,
                // saturate: a subconto value that is a code of a list, not an id, names no card
                Err(_) => None,
            };
            self.items.insert(id.to_string(), item);
        }
        Ok(self.items.get(id).and_then(Option::as_ref))
    }

    /// The КВЕД class (code, name) that a reference points to.
    pub fn kved_class(&mut self, ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<(String, String)>> {
        if !self.kveds.contains_key(id) {
            let c = ctx
                .catalog_item_opt(id)?
                .filter(|c| c.catalog_type == engine::core_catalogs::KVED)
                .map(|c| (c.code, c.name));
            self.kveds.insert(*id, c);
        }
        Ok(self.kveds.get(id).cloned().flatten())
    }

    /// The class of КВЕД set on the first of `subs` that has one.
    pub fn kved_of(
        &mut self,
        ctx: &ReadCtx<'_>,
        subs: &[&Option<String>],
    ) -> Result<Option<(String, String)>> {
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            let id = match self.item(ctx, s)? {
                // Every card with the section «Статистика» has the same key.
                Some(i) => i.data.read(ItemStat::F.stat_kved)?.map(|r| r.id()),
                None => None,
            };
            if let Some(id) = id
                && let Some(c) = self.kved_class(ctx, &id)?
            {
                return Ok(Some(c));
            }
        }
        Ok(None)
    }

    /// The first of `subs` that is an `employee` card (the person of a pay entry, гр. 9).
    pub fn employee_of(
        &mut self,
        ctx: &ReadCtx<'_>,
        subs: &[&Option<String>],
    ) -> Result<Option<String>> {
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            if self
                .item(ctx, s)?
                .is_some_and(|i| i.catalog_type == engine::kinds::Employee::CODE)
            {
                return Ok(Some(s.clone()));
            }
        }
        Ok(None)
    }

    /// Whether the employee works in several activities (`statShared` on the employee card).
    pub fn shared(&mut self, ctx: &ReadCtx<'_>, employee: &str) -> Result<bool> {
        Ok(match self.item(ctx, employee)? {
            Some(i) => i.data_draft::<EmployeeStat>().strict()?.stat_shared == Some(true),
            None => false,
        })
    }

    /// The ОНП code set on the first of `subs` that has one, else the default of a core item.
    pub fn onp_of(
        &mut self,
        ctx: &ReadCtx<'_>,
        subs: &[&Option<String>],
    ) -> Result<Option<String>> {
        let mut seeded = None;
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            if let Some(i) = self.item(ctx, s)? {
                // The cards of `item` and `expense_item` have the same key.
                let code = i.data.read(ItemStat::F.onp_code)?;
                if let Some(code) = code.map(|c| c.trim().to_string()).filter(|c| !c.is_empty()) {
                    return Ok(Some(code));
                }
                if seeded.is_none() && i.catalog_type == ExpenseItem::CODE {
                    seeded = SEEDED_ONP
                        .iter()
                        .find(|(c, _)| *c == i.code)
                        .map(|(_, o)| o.to_string());
                }
            }
        }
        Ok(seeded)
    }

    /// The `statKind` of the expense item among `subs`.
    pub fn kind_of(
        &mut self,
        ctx: &ReadCtx<'_>,
        subs: &[&Option<String>],
    ) -> Result<Option<StatKind>> {
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            if let Some(i) = self.item(ctx, s)?
                && i.catalog_type == ExpenseItem::CODE
            {
                // The core item «Добові» is the per diem unless its card says otherwise.
                let seeded = (i.code == ExpenseItem::PER_DIEM.code()).then_some(StatKind::PerDiem);
                return Ok(i
                    .data_draft::<ExpenseItemStat>()
                    .strict()?
                    .stat_kind
                    .or(seeded));
            }
        }
        Ok(None)
    }

    /// The element of the expense item among `subs` (`costElement` of the core card).
    pub fn cost_element_of(
        &mut self,
        ctx: &ReadCtx<'_>,
        subs: &[&Option<String>],
    ) -> Result<String> {
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            if let Some(i) = self.item(ctx, s)?
                && i.catalog_type == ExpenseItem::CODE
            {
                return Ok(i
                    .data_draft::<ExpenseItemData>()
                    .strict()?
                    .cost_element
                    .map(|a| a.code().to_string())
                    // saturate: an expense item without a cost element has no element (empty)
                    .unwrap_or_default());
            }
        }
        Ok(String::new())
    }

    /// The counterparty among `subs` is a nonresident (`kind = NONRESIDENT`).
    pub fn nonresident(&mut self, ctx: &ReadCtx<'_>, subs: &[&Option<String>]) -> Result<bool> {
        for s in subs.iter().filter_map(|s| s.as_ref()) {
            if let Some(i) = self.item(ctx, s)?
                && i.catalog_type == Counterparty::CODE
            {
                return Ok(i.data_draft::<CounterpartyData>().strict()?.kind
                    == Some(CounterpartyKind::Nonresident));
            }
        }
        Ok(false)
    }

    /// The code of a core item (the `tax` of 64x).
    pub fn code_of(&mut self, ctx: &ReadCtx<'_>, sub: &Option<String>) -> Result<String> {
        Ok(match sub {
            Some(s) => self
                .item(ctx, s)?
                .map(|i| i.code.clone())
                // saturate: a subconto value that names no card has no code, like a missing
                // subconto below
                .unwrap_or_default(),
            None => String::new(),
        })
    }

    /// An asset card by the subconto `fixed_asset`: the kind (set and consistent with the
    /// account of the card, else by the account) and whether it was bought used.
    pub fn asset(
        &mut self,
        ctx: &ReadCtx<'_>,
        sub: &Option<String>,
        account: &str,
    ) -> Result<AssetCard> {
        let (card_account, set, used) = match sub {
            Some(s) => match self.item(ctx, s)? {
                Some(i) => {
                    let stat = i.data_draft::<FixedAssetStat>().strict()?;
                    (
                        i.data_draft::<FixedAssetData>()
                            .strict()?
                            .account
                            .map(|a| a.code().to_string())
                            // saturate: for a card without an account, use the account in the books
                            .unwrap_or_default(),
                        // saturate: when the card sets no kind, the account below determines it
                        stat.stat_asset_type.unwrap_or_default(),
                        stat.stat_used == Some(true),
                    )
                }
                None => (String::new(), String::new(), false),
            },
            None => (String::new(), String::new(), false),
        };
        // Use the account on the ledger side for the assets themselves, and the account of the card
        // for the capital investments (15x) and the accumulated depreciation (13x).
        let account = if account.starts_with(engine::acc::CAPITAL_INVESTMENTS.code())
            || account.starts_with(engine::acc::DEPRECIATION.code())
            || account.is_empty()
        {
            card_account
        } else {
            account.to_string()
        };
        let by_account = asset_type_by_account(&account);
        let kind = ASSET_TYPES
            .iter()
            .find(|t| t.0 == set && intangible(t.0) == intangible(by_account))
            // saturate: when the card sets no kind (or one of the other class), go by the account
            .map_or(by_account, |t| t.0);
        Ok(AssetCard { kind, used })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assets_by_account() {
        assert_eq!(
            asset_rows(asset_type_by_account("104")),
            ("1140", "2140", "")
        );
        assert_eq!(asset_rows(asset_type_by_account("1041")).0, "1140");
        assert_eq!(asset_rows(asset_type_by_account("103")).0, "1120");
        assert_eq!(asset_rows(asset_type_by_account("112")).0, "1190");
        assert_eq!(
            asset_rows(asset_type_by_account("125")),
            ("1300", "2300", "2323")
        );
        assert_eq!(asset_rows(asset_type_by_account("100")).0, "1200");
        assert_eq!(asset_rows("COMPUTERS"), ("1140", "2140", "2141"));
        assert_eq!(asset_rows("SOFTWARE"), ("1300", "2300", "2321"));
    }
}
