//! «Об'єкт нерухомості» `localtax.real_estate`: an object of the tax on real estate other than land
//! (ст. 266 ПКУ; the rows of the annexes J0312108, J0312208).

use engine::acc;
use engine::analytics::CostAddress;
use engine::assets::FixedAsset;
use engine::core_catalogs::OrganizationData;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldEnum, Ref};
use kernel::{Address, Katottg, Share};

use super::common::{KATOTTG_PATTERN, RELIEFS, asset_hint, expense_address, relief_errors};
use super::territorial_community::TerritorialCommunity;
use crate::domain::codes::{digits, kved_in_b_to_f, kved_section};
use crate::domain::units::SquareMeters;

pub const REAL_ESTATE: &str = "localtax.real_estate";

engine::catalog_kind!(
    /// «Об'єкт нерухомості».
    pub RealEstate = REAL_ESTATE
);
engine::typed_catalog!(RealEstate => RealEstateData);

/// Objects that are not objects of the property tax (пп. 266.2.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropertyExemption {
    #[value(
        code = "SMALL_BUSINESS_TEMPORARY",
        label = "Нежитлові об'єкти МСП у тимчасових спорудах, МАФ, на ринках (пп. 266.2.2 «е» ПКУ)"
    )]
    SmallBusinessTemporary,
    #[value(
        code = "INDUSTRIAL_125",
        label = "Промислові та складські будівлі класу 125 виробника, не здані в оренду (пп. 266.2.2 «є» ПКУ)"
    )]
    Industrial125,
    #[value(
        code = "AGRI_1271",
        label = "Нежитлові сільськогосподарські будівлі класу 1271, не здані в оренду (пп. 266.2.2 «ж» ПКУ)"
    )]
    Agri1271,
    #[value(code = "OTHER", label = "Інша підстава пп. 266.2.2 ПКУ")]
    Other,
}

pub const PROPERTY_EXEMPTIONS: &[(&str, &str)] = PropertyExemption::OPTIONS;

/// A dwelling: the surcharge of пп. 266.7.1-1 ПКУ is over 300 м² for an apartment and over
/// 500 м² for a house.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DwellingKind {
    #[value(code = "APARTMENT", label = "Квартира")]
    Apartment,
    #[value(code = "HOUSE", label = "Будинок")]
    House,
}

pub const DWELLING_KINDS: &[(&str, &str)] = DwellingKind::OPTIONS;

/// The ownership share when the card has none: the whole object.
pub const WHOLE_SHARE: &str = "1/1";

/// The card of an object of real estate (`real_estate.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct RealEstateData {
    #[field(label = "Територіальна громада")]
    pub community: Ref<TerritorialCommunity>,
    #[field(
        label = "Код АТО за КАТОТТГ",
        hint = "UA і 17 цифр за Кодифікатором КАТОТТГ",
        semantic(FieldSemantic::Code),
        pattern(KATOTTG_PATTERN)
    )]
    pub katottg: Option<Katottg>,
    /// The address: an object of parts or the old line (`Address::Text`).
    #[field(label = "Адреса об'єкта", summary)]
    pub address: Option<Address>,
    #[field(
        label = "Клас будівлі НК 018:2023",
        hint = "4 цифри: 1220 — офісні будівлі, 1230 — торговельні, 1252 — склади"
    )]
    pub object_type: String,
    #[field(label = "Житлова нерухомість")]
    pub residential: bool,
    #[field(
        label = "Вид житла",
        visible_when(Condition::field_in(Self::F.residential, &["true"]))
    )]
    pub dwelling_kind: Option<DwellingKind>,
    #[field(label = "Загальна площа, кв. м")]
    pub total_area: SquareMeters,
    #[field(label = "Реєстраційний номер у ДРРП")]
    pub registry_number: Option<String>,
    #[field(label = "Право власності з")]
    pub owned_from: Date,
    #[field(label = "Право власності припинено")]
    pub owned_to: Option<Date>,
    /// A fraction `a/b` as text (`Share::parse_ratio`): `1/3` has no exact decimal to write
    /// back, so the field stays text.
    #[field(
        label = "Частка у власності",
        default_value(json!(WHOLE_SHARE)),
        hint = "Дробом: 1/1, 1/2"
    )]
    pub share: Option<String>,
    #[field(label = "Не є об'єктом оподаткування")]
    pub exemption: Option<PropertyExemption>,
    #[field(label = "Здано в оренду, лізинг, позичку")]
    pub leased_out: bool,
    #[field(label = "Основний засіб", meta = |f| asset_hint(f, acc::BUILDINGS))]
    pub asset: Option<Ref<FixedAsset>>,
    /// «Адреса витрат» of the tax: the account (92 by default), the item of
    /// expenses (the item of the tax by default), the division and the types of the organization.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default("92")),
        meta = |f| expense_address(f, "Порожньо — стаття «Податок на нерухоме майно»")
    )]
    pub expense: Option<CostAddress>,
}

impl RealEstateData {
    /// The card's ownership share (`share`, a fraction `a/b`); the whole object if blank.
    pub fn share_of(text: Option<&str>) -> std::result::Result<Share, kernel::ValueError> {
        match text.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(Share::WHOLE),
            Some(s) => Share::parse_ratio(s),
        }
    }
}

pub struct RealEstateCatalog;

impl CatalogType for RealEstateCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = RealEstateData::F;
        CatalogTypeMeta::of(REAL_ESTATE, "Об'єкт нерухомості", "Об'єкти нерухомості")
            .search_by(&["code", "name", f.registry_number.name()])
            .org_scoped()
            .data_of::<RealEstateData>()
            // Semantic groups of the card: the class of the building is the object itself.
            .facet(
                "Місцезнаходження",
                &[f.community.name(), f.katottg.name(), f.address.name()],
            )
            .facet(
                "Характеристики",
                &[
                    f.residential.name(),
                    f.dwelling_kind.name(),
                    f.total_area.name(),
                ],
            )
            .facet(
                "Підстава",
                &[
                    f.registry_number.name(),
                    f.owned_from.name(),
                    f.owned_to.name(),
                    f.share.name(),
                ],
            )
            .facet("Податки", &[f.exemption.name(), f.leased_out.name()])
            .facet("Облік", &[f.asset.name(), f.expense.name()])
            .table(RELIEFS.meta())
    }
}

/// Invariants of the «Нерухоме майно» card, checked on its structure
/// (`engine::typed::CatalogInvariants`): the class of the building, the share, the area, the
/// ownership dates, the conditions of the exemptions of пп. 266.2.2 ПКУ and the reliefs.
/// `catalog.save` runs them with the generic checks (1001, `data.<поле>`).
impl CatalogInvariants for RealEstate {
    type Reading = CardDraft<RealEstate>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        card.strict_problems()?;
        let f = RealEstateData::F;
        let raw = &card.item.data;
        let d = &card.data;
        // saturate: the field's own check reports a blank class on a draft card
        let class = d.object_type.clone().unwrap_or_default();
        let class = class.trim();
        if !(class.len() == 4 && digits(class)) {
            errors.push(FieldError::new(
                format!("data.{}", f.object_type.name()),
                format!(
                    "Клас будівлі — 4 цифри за Класифікатором будівель і споруд НК 018:2023 (наприклад 1220), а не «{class}»"
                ),
            ));
        }
        if let Some(share) = d.share.as_deref()
            && !share.trim().is_empty()
            && let Err(e) = Share::parse_ratio(share)
        {
            errors.push(FieldError::new(
                format!("data.{}", f.share.name()),
                e.to_string(),
            ));
        }
        if let Some(a) = d.total_area
            && !a.is_positive()
        {
            errors.push(FieldError::new(
                format!("data.{}", f.total_area.name()),
                "Загальна площа має бути більшою за нуль",
            ));
        }
        if let (Some(from), Some(to)) = (d.owned_from, d.owned_to)
            && to < from
        {
            errors.push(FieldError::new(
                format!("data.{}", f.owned_to.name()),
                "Дата припинення права власності раніша за дату його набуття",
            ));
        }
        let leased = d.leased_out == Some(true);
        let exemption_path = format!("data.{}", f.exemption.name());
        match d.exemption {
            Some(PropertyExemption::Industrial125) => {
                let mut why = Vec::new();
                if !class.starts_with("125") {
                    why.push(format!(
                        "стосується лише будівель класу 125 «Промислові та складські будівлі», а клас об'єкта — {class}"
                    ));
                }
                if leased {
                    why.push(
                        "стосується лише будівель, що не здаються в оренду, лізинг, позичку"
                            .to_string(),
                    );
                }
                let kved = org_kved(ctx, &card.item)?;
                if !kved_in_b_to_f(&kved) {
                    why.push(format!(
                        "стосується лише платників з основною діяльністю в секціях B–F КВЕД ДК 009:2010 (основний КВЕД організації — {}, секція {})",
                        if kved.is_empty() { "не вказано" } else { kved.as_str() },
                        kved_section(&kved)
                    ));
                }
                if !why.is_empty() {
                    errors.push(FieldError::new(
                        exemption_path,
                        format!("Звільнення за пп. 266.2.2 «є» ПКУ {}", why.join("; ")),
                    ));
                }
            }
            Some(PropertyExemption::Agri1271) => {
                let mut why = Vec::new();
                if !class.starts_with("1271") {
                    why.push(format!(
                        "стосується лише нежитлових сільськогосподарських будівель класу 1271, а клас об'єкта — {class}"
                    ));
                }
                if leased {
                    why.push(
                        "стосується лише будівель, що не здаються в оренду, лізинг, позичку"
                            .to_string(),
                    );
                }
                if !why.is_empty() {
                    errors.push(FieldError::new(
                        exemption_path,
                        format!("Звільнення за пп. 266.2.2 «ж» ПКУ {}", why.join("; ")),
                    ));
                }
            }
            // The other grounds of пп. 266.2.2 ПКУ have no condition the card could check.
            Some(PropertyExemption::SmallBusinessTemporary | PropertyExemption::Other) | None => {}
        }
        relief_errors(raw, errors)?;
        Ok(())
    }
}

/// The main КВЕД of the card's organization (its `kved`); empty if none.
fn org_kved(ctx: &dyn PostingReads, item: &CatalogItem) -> Result<String> {
    let Some(org) = item.org.or(item.data.get_id("org")?) else {
        return Ok(String::new());
    };
    Ok(match ctx.catalog_item_opt(&org)? {
        Some(o) => o.data_draft::<OrganizationData>().strict()?.kved,
        None => None,
    }
    // saturate: an organization without its main КВЕД has none
    .unwrap_or_default())
}
