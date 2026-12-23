//! «Забруднююча речовина» `localtax.pollutant`: the environmental tax's pollutants of air (ст. 243
//! ПКУ) and water (ст. 245) and the basis of their rate. The rates themselves are dated norms
//! (`model::eco_rates`; CO₂: `localtax.eco_co2_rate`). The card says which row applies (its code or
//! name in п. 243.1 / 245.1, the hazard class, the ОБРВ or the ГДК); the seeder adds the usual
//! pollutants (`setup::seed`).

use chrono::NaiveDate;
use engine::meta::Condition;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, FieldEnum};

use crate::domain::units::PerTonne;
use crate::model::eco_rates::{
    AIR_CLASS_RATES, AIR_OBRV_RATES, AIR_RATES, CodeRateRow, DISCHARGE_GDK_RATES, DISCHARGE_RATES,
    RATES_BEFORE_2014,
};
use crate::model::norms::{self, Rated};

pub const POLLUTANT: &str = "localtax.pollutant";

engine::catalog_kind!(
    /// «Забруднююча речовина».
    pub Pollutant = POLLUTANT
);
engine::typed_catalog!(Pollutant => PollutantData);

/// Where the substance goes: into the air (викиди, ст. 243) or into a water body (скиди, ст. 245).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Medium {
    #[value(code = "AIR", label = "Викиди в атмосферне повітря (ст. 243 ПКУ)")]
    Air,
    #[value(code = "WATER", label = "Скиди у водні об'єкти (ст. 245 ПКУ)")]
    Water,
}

/// Which rate applies to the substance.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RateBasis {
    #[value(
        code = "LISTED",
        label = "Названа в ПКУ (п. 243.1 / 245.1) — за кодом або назвою"
    )]
    Listed,
    #[value(code = "HAZARD_CLASS", label = "За класом небезпечності (п. 243.2)")]
    HazardClass,
    #[value(
        code = "OBRV",
        label = "За орієнтовно безпечним рівнем впливу (п. 243.3)"
    )]
    Obrv,
    #[value(code = "GDK", label = "За ГДК або ОБРВ у воді (п. 245.2)")]
    Gdk,
    #[value(
        code = "NO_CLASS",
        label = "Без класу, ОБРВ і ГДК (п. 243.5 — як I клас; п. 245.3 — за найменшою ГДК)"
    )]
    NoClass,
}

/// The hazard class of a substance (п. 243.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HazardClass {
    #[value(code = "I", label = "I клас")]
    I,
    #[value(code = "II", label = "II клас")]
    Ii,
    #[value(code = "III", label = "III клас")]
    Iii,
    #[value(code = "IV", label = "IV клас")]
    Iv,
}

/// The ОБРВ of a substance in the air, мг/м³ (п. 243.3 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ObrvRange {
    #[value(code = "BELOW_0_0001", label = "Менше ніж 0,0001")]
    Below00001,
    #[value(code = "FROM_0_0001_TO_0_001", label = "0,0001–0,001 (включно)")]
    From00001To0001,
    #[value(code = "FROM_0_001_TO_0_01", label = "Понад 0,001–0,01 (включно)")]
    From0001To001,
    #[value(code = "FROM_0_01_TO_0_1", label = "Понад 0,01–0,1 (включно)")]
    From001To01,
    #[value(code = "ABOVE_0_1", label = "Понад 0,1")]
    Above01,
}

/// The ГДК or ОБРВ of a substance in water, мг/л (п. 245.2 ПКУ).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GdkRange {
    #[value(code = "UP_TO_0_001", label = "До 0,001 (включно)")]
    UpTo0001,
    #[value(code = "FROM_0_001_TO_0_1", label = "Понад 0,001–0,1 (включно)")]
    From0001To01,
    #[value(code = "FROM_0_1_TO_1", label = "Понад 0,1–1 (включно)")]
    From01To1,
    #[value(code = "FROM_1_TO_10", label = "Понад 1–10 (включно)")]
    From1To10,
    #[value(code = "ABOVE_10", label = "Понад 10")]
    Above10,
}

/// The card of a pollutant (`pollutant.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct PollutantData {
    #[field(
        label = "Двоокис вуглецю",
        hint = "Ставка — п. 243.4 ПКУ; з 01.01.2019 оподатковується лише понад 500 т за рік (п. 240.7, 242.4 ПКУ)"
    )]
    pub co2: bool,
    #[field(label = "Норма ПКУ", summary)]
    pub norm: Option<String>,
    #[field(
        label = "Куди потрапляє",
        default_value(json!(Medium::Air.code()))
    )]
    pub medium: Option<Medium>,
    #[field(
        label = "Підстава ставки",
        hint = "Названа речовина — ставка рядка п. 243.1 (викиди) чи 245.1 (скиди) за кодом довідника або назвою",
        default_value(json!(RateBasis::Listed.code()))
    )]
    pub rate_basis: Option<RateBasis>,
    #[field(
        label = "Клас небезпечності",
        visible_when(Condition::field_in(Self::F.rate_basis, &["HAZARD_CLASS"]))
    )]
    pub hazard_class: Option<HazardClass>,
    #[field(
        label = "ОБРВ, мг/м³",
        visible_when(Condition::field_in(Self::F.rate_basis, &["OBRV"]))
    )]
    pub obrv_range: Option<ObrvRange>,
    #[field(
        label = "ГДК або ОБРВ у воді, мг/л",
        visible_when(Condition::field_in(Self::F.rate_basis, &["GDK"]))
    )]
    pub gdk_range: Option<GdkRange>,
}

pub fn pollutant_meta() -> CatalogTypeMeta {
    CatalogTypeMeta::of(POLLUTANT, "Забруднююча речовина", "Забруднюючі речовини")
        .search_by(&["code", "name"])
        .data_of::<PollutantData>()
}

/// Whether the pollutant is carbon dioxide (`co2`): taxed only above the threshold of a year.
pub fn is_co2(item: &CatalogItem) -> Result<bool> {
    Ok(item.data_draft::<PollutantData>().strict()?.co2 == Some(true))
}

/// A card's medium and rate basis. A blank one is the field's default value (`AIR`, `LISTED`:
/// `default_value` of the metadata), which covers the cards seeded before these fields existed.
fn medium_and_basis(medium: Option<Medium>, basis: Option<RateBasis>) -> (Medium, RateBasis) {
    let medium = match medium {
        Some(m) => m,
        None => Medium::Air,
    };
    let basis = match basis {
        Some(b) => b,
        None => RateBasis::Listed,
    };
    (medium, basis)
}

/// A pollutant's medium (`AIR` by default).
pub fn medium_of(item: &CatalogItem) -> Result<Medium> {
    Ok(medium_and_basis(item.data_draft::<PollutantData>().strict()?.medium, None).0)
}

/// The list row matching the card's code or, failing that, its name (the names of п. 243.1, 245.1
/// as the law writes them; case and spaces do not matter).
fn listed<'a>(rows: &'a [CodeRateRow], item: &CatalogItem) -> Option<&'a CodeRateRow> {
    let name = item.name.trim().to_lowercase();
    rows.iter()
        .find(|r| r.code == item.code)
        .or_else(|| rows.iter().find(|r| r.name.trim().to_lowercase() == name))
}

/// A pollutant's rate on a date, грн за 1 т (п. 243.1–243.5, 245.1–245.3 ПКУ). `Missing` holds a
/// text that says what the card lacks or what the norm does not have.
pub fn pollutant_rate(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
    date: NaiveDate,
) -> Result<Rated<PerTonne>> {
    let card = item.data_draft::<PollutantData>().strict()?;
    let when = kernel::format_date_ua(date);
    let name = item.name.trim();
    if card.co2 == Some(true) {
        // п. 243.4 ПКУ: the norm is the only source of the CO₂ rate. Before 01.01.2014 the rate is
        // not in force: the rates of 2011–2013 were a share of the Code's rates
        // (`RATES_BEFORE_2014`).
        return Ok(match norms::ECO_CO2_RATE.on(ctx, date)? {
            Some(rate) => Rated::Found(rate),
            None => Rated::Missing(RATES_BEFORE_2014.to_string()),
        });
    }
    let (medium, basis) = medium_and_basis(card.medium, card.rate_basis);
    let (list, key, what) = match (medium, basis) {
        (Medium::Air, RateBasis::Listed) => (AIR_RATES, None, "п. 243.1 ПКУ"),
        (Medium::Air, RateBasis::HazardClass) => (
            AIR_CLASS_RATES,
            Some(card.hazard_class.map(HazardClass::code)),
            "п. 243.2 ПКУ",
        ),
        // п. 243.5: without a class or ОБРВ, the rate is that of class I in п. 243.2.
        (Medium::Air, RateBasis::NoClass) => (
            AIR_CLASS_RATES,
            Some(Some(HazardClass::I.code())),
            "п. 243.5 ПКУ",
        ),
        (Medium::Air, RateBasis::Obrv) => (
            AIR_OBRV_RATES,
            Some(card.obrv_range.map(ObrvRange::code)),
            "п. 243.3 ПКУ",
        ),
        (Medium::Water, RateBasis::Listed) => (DISCHARGE_RATES, None, "п. 245.1 ПКУ"),
        (Medium::Water, RateBasis::Gdk) => (
            DISCHARGE_GDK_RATES,
            Some(card.gdk_range.map(GdkRange::code)),
            "п. 245.2 ПКУ",
        ),
        // п. 245.3: without ГДК and ОБРВ, the rate is that of the lowest ГДК in п. 245.2.
        (Medium::Water, RateBasis::NoClass) => (
            DISCHARGE_GDK_RATES,
            Some(Some(GdkRange::UpTo0001.code())),
            "п. 245.3 ПКУ",
        ),
        (Medium::Air, RateBasis::Gdk)
        | (Medium::Water, RateBasis::HazardClass | RateBasis::Obrv) => {
            return Ok(Rated::Missing(format!(
                "для речовини «{name}» підстава ставки «{}» не відповідає виду забруднення «{}»",
                basis.label(),
                medium.label()
            )));
        }
    };
    // Before 01.01.2014 the lists are not in force (`RATES_BEFORE_2014`).
    let Some(rows) = list.on(ctx, date)? else {
        return Ok(Rated::Missing(RATES_BEFORE_2014.to_string()));
    };
    let row = match key {
        None => listed(&rows, item),
        Some(None) => {
            return Ok(Rated::Missing(format!(
                "для речовини «{name}» не вказано {} у картці ({what})",
                match basis {
                    RateBasis::HazardClass => "клас небезпечності",
                    RateBasis::Obrv => "ОБРВ",
                    RateBasis::Gdk => "ГДК або ОБРВ",
                    RateBasis::Listed | RateBasis::NoClass => "підставу ставки",
                }
            )));
        }
        Some(Some(code)) => rows.iter().find(|r| r.code == code),
    };
    Ok(match row {
        Some(r) => Rated::Found(PerTonne::new(r.rate.exact())),
        None => Rated::Missing(format!(
            "для речовини «{name}» немає ставки на {when} ({what}): речовини немає серед названих у нормі «{}» — оберіть у картці підставу ставки (клас небезпечності, ОБРВ чи ГДК)",
            list.code()
        )),
    })
}

/// The invariants of the card «Забруднююча речовина»: the basis of the rate has what it needs
/// and fits the medium.
impl CatalogInvariants for Pollutant {
    type Reading = CardDraft<Pollutant>;

    fn check(
        card: &Self::Reading,
        _ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let f = PollutantData::F;
        let d = &card.data;
        if d.co2 == Some(true) {
            return Ok(());
        }
        let (medium, basis) = medium_and_basis(d.medium, d.rate_basis);
        let mut need = |missing: bool, field: &str, text: &str| {
            if missing {
                errors.push(FieldError::new(format!("data.{field}"), text));
            }
        };
        match (medium, basis) {
            (Medium::Air, RateBasis::HazardClass) => need(
                d.hazard_class.is_none(),
                f.hazard_class.name(),
                "Оберіть клас небезпечності речовини (п. 243.2 ПКУ)",
            ),
            (Medium::Air, RateBasis::Obrv) => need(
                d.obrv_range.is_none(),
                f.obrv_range.name(),
                "Оберіть ОБРВ речовини (п. 243.3 ПКУ)",
            ),
            (Medium::Water, RateBasis::Gdk) => need(
                d.gdk_range.is_none(),
                f.gdk_range.name(),
                "Оберіть ГДК або ОБРВ речовини у воді (п. 245.2 ПКУ)",
            ),
            (Medium::Air, RateBasis::Gdk) => need(
                true,
                f.rate_basis.name(),
                "ГДК у воді — підстава ставки скидів (п. 245.2 ПКУ): для викидів оберіть клас небезпечності або ОБРВ",
            ),
            (Medium::Water, RateBasis::HazardClass | RateBasis::Obrv) => need(
                true,
                f.rate_basis.name(),
                "Для скидів ставка — за назвою речовини (п. 245.1 ПКУ) або за ГДК (п. 245.2 ПКУ)",
            ),
            (Medium::Air | Medium::Water, RateBasis::Listed | RateBasis::NoClass) => {}
        }
        Ok(())
    }
}
