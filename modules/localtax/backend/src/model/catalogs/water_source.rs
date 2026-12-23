//! «Водний об'єкт (спецводокористування)» `localtax.water_source`: a permit for special water use
//! with its annual limits (ст. 255 ПКУ). The return J0800108 has an annex for each of them.

use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldEnum};
use kernel::{Katottg, Year};

use super::common::{CardTable, KATOTTG_PATTERN, katottg_error};
use crate::domain::units::CubicMeters;
use crate::domain::water_code::{CodeKind, WaterBodyCode, WaterUse};

pub const WATER_SOURCE: &str = "localtax.water_source";

engine::catalog_kind!(
    /// «Водний об'єкт (спецводокористування)».
    pub WaterSource = WATER_SOURCE
);
engine::typed_catalog!(WaterSource => WaterSourceData);

/// The kind of water of a permit.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaterKind {
    #[value(code = "UNDERGROUND", label = "Підземні води")]
    Underground,
    #[value(code = "SURFACE", label = "Поверхневі води")]
    Surface,
}

/// Regions for the underground water rent rates (пп. 255.5.2 ПКУ). The rows of the norm list
/// `localtax.water_rent_underground_rates` are keyed by the region code
/// (`model::water_rates::UNDERGROUND_RATES`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaterRegion {
    #[value(code = "CRIMEA", label = "Автономна Республіка Крим")]
    Crimea,
    #[value(code = "VINNYTSIA", label = "Вінницька область")]
    Vinnytsia,
    #[value(code = "VOLYN", label = "Волинська область")]
    Volyn,
    #[value(code = "DNIPROPETROVSK", label = "Дніпропетровська область")]
    Dnipropetrovsk,
    #[value(code = "DONETSK", label = "Донецька область")]
    Donetsk,
    #[value(code = "ZHYTOMYR", label = "Житомирська область")]
    Zhytomyr,
    #[value(code = "ZAKARPATTIA", label = "Закарпатська область")]
    Zakarpattia,
    #[value(code = "ZAPORIZHZHIA", label = "Запорізька область")]
    Zaporizhzhia,
    #[value(code = "IVANO_FRANKIVSK", label = "Івано-Франківська область")]
    IvanoFrankivsk,
    #[value(code = "KYIV", label = "Київська область")]
    Kyiv,
    #[value(code = "KIROVOHRAD", label = "Кіровоградська область")]
    Kirovohrad,
    #[value(code = "LUHANSK", label = "Луганська область")]
    Luhansk,
    #[value(code = "LVIV", label = "Львівська область")]
    Lviv,
    #[value(code = "MYKOLAIV", label = "Миколаївська область")]
    Mykolaiv,
    #[value(code = "ODESA", label = "Одеська область")]
    Odesa,
    #[value(code = "POLTAVA", label = "Полтавська область")]
    Poltava,
    #[value(code = "RIVNE", label = "Рівненська область")]
    Rivne,
    #[value(code = "SUMY", label = "Сумська область")]
    Sumy,
    #[value(code = "TERNOPIL", label = "Тернопільська область")]
    Ternopil,
    #[value(code = "KHARKIV", label = "Харківська область")]
    Kharkiv,
    #[value(code = "KHERSON", label = "Херсонська область")]
    Kherson,
    #[value(code = "KHMELNYTSKYI", label = "Хмельницька область")]
    Khmelnytskyi,
    #[value(code = "CHERKASY", label = "Черкаська область")]
    Cherkasy,
    #[value(code = "CHERNIVTSI", label = "Чернівецька область")]
    Chernivtsi,
    #[value(code = "CHERNIHIV", label = "Чернігівська область")]
    Chernihiv,
    #[value(code = "KYIV_CITY", label = "м. Київ")]
    KyivCity,
    #[value(code = "SEVASTOPOL", label = "м. Севастополь")]
    Sevastopol,
}

pub const WATER_REGIONS: &[(&str, &str)] = WaterRegion::OPTIONS;

/// Regions whose underground water rate before 01.01.2022 depends on the district (пп. 255.5.2 ПКУ
/// у ред. до Закону № 1914-IX: «названі райони» і «інші … одиниці області»).
pub const SPLIT_REGIONS: &[&str] = &[
    WaterRegion::Zaporizhzhia.code(),
    WaterRegion::IvanoFrankivsk.code(),
    WaterRegion::Kyiv.code(),
    WaterRegion::Poltava.code(),
    WaterRegion::Rivne.code(),
    WaterRegion::Sumy.code(),
    WaterRegion::Khmelnytskyi.code(),
    WaterRegion::Chernihiv.code(),
];

/// The part of a region used for underground water rates before 2022 (пп. 255.5.2 ПКУ у ред. Закону
/// № 2245-VIII і раніших): the code in the column `part` of the norm list.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegionPart {
    #[value(
        code = "LISTED_DISTRICTS",
        label = "Райони, названі в пп. 255.5.2 ПКУ (до 2022)"
    )]
    ListedDistricts,
    #[value(
        code = "OTHER",
        label = "Інші адміністративно-територіальні одиниці області"
    )]
    Other,
}

/// A district of river basins for the rates of surface water from 01.01.2022 (пп. 255.5.1 ПКУ у
/// ред. Закону № 1914-IX).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RiverBasinDistrict {
    #[value(code = "DNIPRO", label = "Район басейну річки Дніпро")]
    Dnipro,
    #[value(code = "DNISTER", label = "Район басейну річки Дністер")]
    Dnister,
    #[value(code = "DANUBE", label = "Район басейну річки Дунай")]
    Danube,
    #[value(code = "SOUTHERN_BUH", label = "Район басейну річки Південний Буг")]
    SouthernBuh,
    #[value(code = "DON", label = "Район басейну річки Дон")]
    Don,
    #[value(code = "VISTULA", label = "Район басейну річки Вісла")]
    Vistula,
    #[value(code = "CRIMEA", label = "Район басейну річок Криму")]
    Crimea,
    #[value(code = "BLACK_SEA", label = "Район басейну річок Причорномор'я")]
    BlackSea,
    #[value(code = "AZOV", label = "Район басейну річок Приазов'я")]
    Azov,
}

/// A river basin for surface water rates before 01.01.2022 (пп. 255.5.1 ПКУ у ред. до Закону
/// № 1914-IX; under п. 255.8, water from estuaries takes the rate of «Інших водних об'єктів»).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RiverBasinLegacy {
    #[value(
        code = "DNIPRO_NORTH_OF_KYIV",
        label = "Дніпра на північ від м. Києва (Прип'яті та Десни), включаючи м. Київ"
    )]
    DniproNorthOfKyiv,
    #[value(
        code = "DNIPRO_SOUTH_OF_KYIV",
        label = "Дніпра на південь від м. Києва (без Інгульця)"
    )]
    DniproSouthOfKyiv,
    #[value(code = "INHULETS", label = "Інгульця")]
    Inhulets,
    #[value(code = "SIVERSKYI_DONETS", label = "Сіверського Дінця")]
    SiverskyiDonets,
    #[value(code = "SOUTHERN_BUH", label = "Південного Бугу (без Інгулу)")]
    SouthernBuh,
    #[value(code = "INHUL", label = "Інгулу")]
    Inhul,
    #[value(code = "DNISTER", label = "Дністра")]
    Dnister,
    #[value(code = "VISTULA_WESTERN_BUH", label = "Вісли та Західного Бугу")]
    VistulaWesternBuh,
    #[value(code = "PRUT_SIRET", label = "Пруту та Сірету")]
    PrutSiret,
    #[value(code = "TYSA", label = "Тиси")]
    Tysa,
    #[value(code = "DANUBE", label = "Дунаю")]
    Danube,
    #[value(code = "CRIMEA_RIVERS", label = "Річок Криму")]
    CrimeaRivers,
    #[value(code = "AZOV_RIVERS", label = "Річок Приазов'я")]
    AzovRivers,
    #[value(
        code = "OTHER",
        label = "Інших водних об'єктів (зокрема лимани, п. 255.8 ПКУ)"
    )]
    Other,
}

/// The document that sets the water use limits (пп. 255.11.15 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PermitKind {
    #[value(
        code = "SPECIAL_WATER_USE",
        label = "Дозвіл на спеціальне водокористування"
    )]
    SpecialWaterUse,
    #[value(
        code = "INTEGRATED_ENVIRONMENTAL",
        label = "Інтегрований довкіллєвий дозвіл",
        hint = "Підстава лімітів з 08.08.2025 (пп. 255.11.15 ПКУ в ред. Закону № 4536-IX)"
    )]
    IntegratedEnvironmental,
}

/// The pattern of a water body code of додаток 16 (the list itself is [`WaterBodyCode`]).
const WATER_BODY_CODE_PATTERN: &str = r"^[1-8]\.[12]\.[1-4]$";

/// A water source card (`water_source.data`): the permit with its limits and the water use as a
/// code of додаток 16, which determines the rate, the divisor and the coefficient.
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct WaterSourceData {
    #[field(label = "Вид води", summary)]
    pub kind: WaterKind,
    #[field(
        label = "Регіон (ставка пп. 255.5.2 ПКУ)",
        hint = "Для підземних вод: ставка рентної плати регіону",
        visible_when(Condition::field_in(Self::F.kind, &["UNDERGROUND"]))
    )]
    pub region: Option<WaterRegion>,
    #[field(
        label = "Частина області для ставок до 2022 року",
        hint = "До 31.12.2021 ставка підземних вод восьми областей залежала від району (пп. 255.5.2 ПКУ): райони, названі в ПКУ, або інші адміністративно-територіальні одиниці області",
        visible_when(Condition::field_in(Self::F.region, SPLIT_REGIONS))
    )]
    pub region_part: Option<RegionPart>,
    #[field(
        label = "Район річкового басейну",
        hint = "Для поверхневих вод: ставка пп. 255.5.1 ПКУ з 01.01.2022",
        visible_when(Condition::field_in(Self::F.kind, &["SURFACE"]))
    )]
    pub river_basin_district: Option<RiverBasinDistrict>,
    #[field(
        label = "Басейн річки (до 2022 року)",
        hint = "Для розрахунків до 31.12.2021: басейн за пп. 255.5.1 ПКУ в ред. до Закону № 1914-IX; лиман — «Інших водних об'єктів» (п. 255.8)",
        visible_when(Condition::field_in(Self::F.kind, &["SURFACE"]))
    )]
    pub river_basin_legacy: Option<RiverBasinLegacy>,
    #[field(
        label = "Код водного об'єкта",
        hint = "За додатком 16 до декларації з рентної плати: перша цифра — напрям (1 — забір, 2 — напої, 3 — ТЕС, 4 — житлово-комунальні підприємства, 5 — рибництво, 6 — шахтні, кар'єрні, дренажні води), третя — поверхневий (1, 2) чи підземний (3, 4) об'єкт. Окрема картка на кожен код того самого дозволу",
        semantic(FieldSemantic::Code),
        pattern(WATER_BODY_CODE_PATTERN)
    )]
    pub water_body_code: Option<String>,
    #[field(
        label = "Код АТО за КАТОТТГ",
        hint = "UA і 17 цифр за Кодифікатором КАТОТТГ",
        semantic(FieldSemantic::Code),
        pattern(KATOTTG_PATTERN)
    )]
    pub katottg: Option<Katottg>,
    #[field(
        label = "Вид дозвільного документа",
        default_value(json!(PermitKind::SpecialWaterUse.code()))
    )]
    pub permit_kind: Option<PermitKind>,
    #[field(label = "Орган, що видав дозвіл")]
    pub permit_issuer: Option<String>,
    #[field(label = "Номер дозволу", summary)]
    pub permit_number: Option<String>,
    #[field(label = "Дата дозволу")]
    pub permit_date: Option<Date>,
    #[field(label = "Строк дії дозволу, років")]
    pub permit_years: Option<i64>,
    #[field(label = "Є засоби вимірювальної техніки", default_value(json!(true)))]
    pub meter: bool,
    #[field(
        label = "Можливість установлення засобів вимірювальної техніки є",
        hint = "Без засобів вимірювальної техніки, якщо їх можна встановити, рентна плата — у двократному розмірі (пп. 255.11.10 ПКУ)",
        default_value(json!(true)),
        visible_when(Condition::field_in(Self::F.meter, &["false"]))
    )]
    pub meter_installable: bool,
}

/// The annual limit of the permit for a year.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct LimitRow {
    #[field(label = "Рік", ctor = int)]
    pub year: Year,
    #[field(label = "Ліміт, м³")]
    pub limit_m3: CubicMeters,
}

/// The limits of the permit by year.
pub const LIMITS: CardTable<LimitRow> = CardTable::new("limits", "Ліміти забору води");

pub struct WaterSourceCatalog;

impl CatalogType for WaterSourceCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = WaterSourceData::F;
        CatalogTypeMeta::of(
            WATER_SOURCE,
            "Водний об'єкт (спецводокористування)",
            "Водні об'єкти",
        )
        .search_by(&["code", "name", f.permit_number.name()])
        .org_scoped()
        .data_of::<WaterSourceData>()
        // Semantic groups of the card: the kind of water and the metering are the object itself.
        .facet(
            "Місцезнаходження",
            &[
                f.region.name(),
                f.region_part.name(),
                f.river_basin_district.name(),
                f.river_basin_legacy.name(),
                f.water_body_code.name(),
                f.katottg.name(),
            ],
        )
        .facet(
            "Підстава",
            &[
                f.permit_kind.name(),
                f.permit_issuer.name(),
                f.permit_number.name(),
                f.permit_date.name(),
                f.permit_years.name(),
            ],
        )
        .table(LIMITS.meta())
    }
}

/// Invariants of the «Водний об'єкт» card, checked on its structure
/// (`engine::typed::CatalogInvariants`): the region of underground water, the water body code of
/// додаток 16 and its agreement with the kind of water, a single coefficient of р. 10.1–10.3
/// додатка 5 and the КАТОТТГ code. `catalog.save` runs them with the generic checks (1001,
/// `data.<поле>`).
impl CatalogInvariants for WaterSource {
    type Reading = CardDraft<WaterSource>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = WaterSourceData::F;
        let d = &card.data;
        let name = card.item.name.trim();
        if d.kind == Some(WaterKind::Underground) && d.region.is_none() {
            errors.push(FieldError::new(
                format!("data.{}", f.region.name()),
                "Для підземних вод оберіть регіон: від нього залежить ставка рентної плати (пп. 255.5.2 ПКУ)",
            ));
        }
        let code_text = d
            .water_body_code
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty());
        if let Some(text) = code_text {
            let path = format!("data.{}", f.water_body_code.name());
            match WaterBodyCode::parse(text) {
                None => errors.push(FieldError::new(
                    path,
                    format!(
                        "Код водного об'єкта «{text}» — не код додатка 16 до декларації з рентної плати: оберіть код з трьох цифр через крапку, останній розряд не 0 (наприклад, 1.2.3 — підземний водний об'єкт місцевого значення)"
                    ),
                )),
                Some(code) => {
                    let card_kind = d.kind.map(|k| match k {
                        WaterKind::Surface => CodeKind::Surface,
                        WaterKind::Underground => CodeKind::Underground,
                    });
                    if let (Some(by_code), Some(by_card)) = (code.kind(), card_kind)
                        && by_code != by_card
                    {
                        let (object, kind) = match by_code {
                            CodeKind::Surface => ("поверхневий водний об'єкт", WaterKind::Underground),
                            CodeKind::Underground => ("підземний водний об'єкт", WaterKind::Surface),
                        };
                        errors.push(FieldError::new(
                            path.clone(),
                            format!(
                                "{name}: код водного об'єкта {text} означає {object} (додаток 16 до декларації з рентної плати), а вид води — «{}»",
                                kind.label()
                            ),
                        ));
                    }
                    match code.water_use() {
                        WaterUse::Hydro | WaterUse::Transport => errors.push(FieldError::new(
                            path,
                            format!(
                                "{name}: рентна плата за воду для гідроенергетики й водного транспорту (код {text}; додатки 6 і 7 до декларації) у програмі не ведеться"
                            ),
                        )),
                        WaterUse::Thermal | WaterUse::Housing
                            if d.meter == Some(false) && d.meter_installable != Some(false) =>
                        {
                            errors.push(FieldError::new(
                                format!("data.{}", f.meter.name()),
                                format!(
                                    "{name}: до одного розрахунку застосовується лише один коефіцієнт р. 10.1, 10.2 або 10.3 додатка 5 (0,005, 0,3 або 2) — уточніть код водного об'єкта або облік приладами"
                                ),
                            ))
                        }
                        WaterUse::Abstraction
                        | WaterUse::Beverages
                        | WaterUse::Thermal
                        | WaterUse::Housing
                        | WaterUse::Fishery
                        | WaterUse::MineWater => {}
                    }
                }
            }
        }
        katottg_error(&card.item.data, f.katottg, errors);
        Ok(())
    }
}

/// The annual limit of the permit for a year (`limits`).
pub fn limit_of(source: &CatalogItem, year: i32) -> Result<Option<CubicMeters>> {
    Ok(LIMITS
        .drafts(&source.data)?
        .into_iter()
        .find(|r| r.year.map(Year::get) == Some(year))
        .and_then(|r| r.limit_m3))
}
