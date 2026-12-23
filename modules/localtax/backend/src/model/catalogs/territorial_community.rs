//! «Територіальна громада» `localtax.territorial_community`: the community code (КАТОТТГ), the tax
//! office its returns go to, the Treasury account of its budget and its council's dated rates for
//! the land payment (ст. 274, 277 ПКУ) and the property tax (пп. 266.5.1 ПКУ).

use chrono::NaiveDate;
use engine::catalog::Phase;
use engine::core_catalogs::TaxOfficeCatalog;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldSet, Ref};
use kernel::{Katottg, Percent};

use super::common::{CardTable, KATOTTG_PATTERN, typed_text};
use super::land_plot::RightKind;
use crate::domain::codes::{digits, purpose_ok};
use crate::model::norms::{self, Key};
use crate::rules::notices::LocaltaxNotice;
use engine::norms::keys::NotInForce;

pub const COMMUNITY: &str = "localtax.territorial_community";

engine::catalog_kind!(
    /// «Територіальна громада».
    pub TerritorialCommunity = COMMUNITY
);
engine::typed_catalog!(TerritorialCommunity => CommunityData);

/// The card of a community (`territorial_community.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct CommunityData {
    #[field(
        label = "Код громади за КАТОТТГ",
        hint = "UA і 17 цифр: код рівня громади, рядок 7 декларації з плати за землю",
        semantic(FieldSemantic::Code),
        pattern(KATOTTG_PATTERN),
        summary
    )]
    pub katottg: Katottg,
    #[field(
        label = "Контролюючий орган",
        hint = "ДПІ, до якої подаються декларації з місцевих податків за об'єкти громади"
    )]
    pub tax_office: Option<Ref<TaxOfficeCatalog>>,
    #[field(
        label = "Отримувач платежів до бюджету",
        hint = "Орган Казначейства: найменування з реквізитів рахунку бюджету громади"
    )]
    pub budget_payee: Option<String>,
    // The recipient is a Treasury body, so the code is an 8-digit ЄДРПОУ code (Положення про
    // ЄДРПОУ, постанова КМУ № 118 (unverified)).
    //
    // The code and the IBAN stay text and go into the payment instruction as the accountant typed
    // them (`kernel::Edrpou` / `Iban` would normalize them; the platform does not).
    #[field(
        label = "Код отримувача (ЄДРПОУ)",
        semantic(FieldSemantic::Edrpou),
        max_length(8)
    )]
    pub budget_payee_code: Option<String>,
    // The semantic IBAN comes from the name, so the platform's single IBAN policy applies.
    #[field(
        label = "Рахунок бюджету громади (IBAN)",
        hint = "Рахунок Казначейства для сплати місцевих податків громади"
    )]
    pub budget_iban: Option<String>,
}

/// A rate of the land payment set by the council.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct LandRateRow {
    #[field(label = "Діє з")]
    pub valid_from: Date,
    #[field(label = "Цільове призначення", hint = "Код КВЦПЗ хх.хх або розділ хх")]
    pub purpose: String,
    #[field(label = "Вид права", hint = "Порожньо — для всіх видів права")]
    pub right_kind: Option<RightKind>,
    #[field(label = "НГО проведено", default_value(json!(true)))]
    pub with_ngo: Option<bool>,
    #[field(label = "Ставка, % НГО", ctor = decimal)]
    pub rate: Percent,
    #[field(label = "Рішення ради")]
    pub decision: Option<String>,
}

/// A rate of the property tax, % of the minimum wage on 1 January (пп. 266.5.1 ПКУ).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PropertyRateRow {
    #[field(label = "Діє з")]
    pub valid_from: Date,
    #[field(
        label = "Клас будівель НК 018:2023",
        hint = "3–4 цифри: клас або група класів (122 — офісні будівлі)"
    )]
    pub object_type: String,
    #[field(label = "Житлова нерухомість")]
    pub residential: bool,
    #[field(label = "Зона")]
    pub zone: Option<String>,
    #[field(label = "Ставка, % мінімальної зарплати", ctor = decimal)]
    pub rate: Percent,
    #[field(label = "Рішення ради")]
    pub decision: Option<String>,
}

/// The council's land payment rates.
pub const LAND_RATES: CardTable<LandRateRow> = CardTable::new("landRates", "Ставки плати за землю");
/// The council's property tax rates.
pub const PROPERTY_RATES: CardTable<PropertyRateRow> =
    CardTable::new("propertyRates", "Ставки податку на нерухоме майно");

pub struct CommunityCatalog;

impl CatalogType for CommunityCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = CommunityData::F;
        CatalogTypeMeta::of(COMMUNITY, "Територіальна громада", "Територіальні громади")
            .search_by(&["code", "name", f.katottg.name()])
            .data_of::<CommunityData>()
            .table(LAND_RATES.meta())
            .table(PROPERTY_RATES.meta())
    }

    /// Card warnings: a land tax rate dated before 01.01.2015 is accepted without checking its
    /// limit, because the Code set the rates then ([`norms::LAND_RATE_BEFORE_2015`]).
    fn check(
        &self,
        r: &dyn engine::BoundedReads,
        item: &CatalogItem,
        phase: Phase,
        out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let lr = LandRateRow::F;
        for (i, row) in LAND_RATES.drafts(&item.data)?.iter().enumerate() {
            // A row without a valid purpose or a date is an error of the invariants, not this.
            let (Some(purpose), Some(from)) =
                (row.purpose.as_deref().map(str::trim), row.valid_from)
            else {
                continue;
            };
            if !purpose_ok(purpose, true) {
                continue;
            }
            if land_rate_limits(r, purpose, row, from)?.1.is_none() {
                out.notice(
                    Notice::new(
                        LocaltaxNotice::LandRateBefore2015,
                        format!(
                            "Ставки плати за землю, рядок {}: {}",
                            i + 1,
                            norms::LAND_RATE_BEFORE_2015
                        ),
                    )
                    .at(LAND_RATES.path(i, lr.rate)),
                );
            }
        }
        Ok(())
    }
}

/// Invariants of the «Територіальна громада» card, checked on its structure
/// (`engine::typed::CatalogInvariants`): the КАТОТТГ code, and the council's rates within the legal
/// limits. `catalog.save` runs them with the generic checks (1001, `data.<поле>`).
impl CatalogInvariants for TerritorialCommunity {
    type Reading = CardDraft<TerritorialCommunity>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let d = &card.item.data;
        let f = CommunityData::F;
        let code = typed_text(d, f.katottg);
        if Katottg::parse(code.trim()).is_err() {
            errors.push(FieldError::new(
                format!("data.{}", f.katottg.name()),
                format!(
                    "Код громади за КАТОТТГ — «UA» і 17 цифр (наприклад UA80000000000093317), а не «{code}»"
                ),
            ));
        }
        let lr = LandRateRow::F;
        for (i, row) in LAND_RATES.drafts(d)?.iter().enumerate() {
            // saturate: a row without a purpose matches none
            let purpose = row.purpose.clone().unwrap_or_default();
            if !purpose_ok(purpose.trim(), true) {
                errors.push(FieldError::new(
                    LAND_RATES.path(i, lr.purpose),
                    format!(
                        "Ставки плати за землю, рядок {}: цільове призначення — код КВЦПЗ хх.хх або розділ хх",
                        i + 1
                    ),
                ));
                continue;
            }
            let (Some(rate), Some(from)) = (row.rate, row.valid_from) else {
                continue;
            };
            if let Some(msg) = land_rate_problem(ctx, purpose.trim(), row, rate, from)? {
                errors.push(FieldError::new(
                    LAND_RATES.path(i, lr.rate),
                    format!("Ставки плати за землю, рядок {}: {msg}", i + 1),
                ));
            }
        }
        let pr = PropertyRateRow::F;
        for (i, row) in PROPERTY_RATES.drafts(d)?.iter().enumerate() {
            // saturate: a row without a class matches none
            let class = row.object_type.clone().unwrap_or_default();
            if !(digits(class.trim()) && (3..=4).contains(&class.trim().len())) {
                errors.push(FieldError::new(
                    PROPERTY_RATES.path(i, pr.object_type),
                    format!(
                        "Ставки податку на майно, рядок {}: клас будівель — 3–4 цифри за НК 018:2023",
                        i + 1
                    ),
                ));
            }
            let (Some(rate), Some(from)) = (row.rate, row.valid_from) else {
                continue;
            };
            // A rate dated before 01.01.2015: the program does not compute the property tax of
            // those years (`PROPERTY_BEFORE_2015`), the row is refused.
            let Some(max) = norms::PROPERTY_MAX_RATE.on(ctx, from)? else {
                errors.push(FieldError::new(
                    PROPERTY_RATES.path(i, pr.valid_from),
                    format!(
                        "Ставки податку на майно, рядок {}: {}",
                        i + 1,
                        norms::PROPERTY_BEFORE_2015
                    ),
                ));
                continue;
            };
            if rate.is_negative() || rate > max {
                errors.push(FieldError::new(
                    PROPERTY_RATES.path(i, pr.rate),
                    format!(
                        "Ставки податку на майно, рядок {}: ставка не може перевищувати {} розміру мінімальної заробітної плати на 1 січня за 1 м² (пп. 266.5.1 ПКУ)",
                        i + 1,
                        norms::percent_text(max)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The legal limits of a council's land rate on the date of the decision (ст. 274, 277 ПКУ): the
/// lower bound, the upper bound and the norm the message names. The upper bound is `None` if the
/// council's limit is not in force on that date: before 01.01.2015 the Code set the rates itself
/// ([`norms::LAND_RATE_BEFORE_2015`]), so the rate is not checked.
fn land_rate_limits(
    ctx: &dyn engine::BoundedReads,
    purpose: &str,
    row: &<LandRateRow as FieldSet>::Draft,
    from: NaiveDate,
) -> Result<(Percent, Option<Percent>, &'static str)> {
    let with_ngo = row.with_ngo != Some(false);
    // saturate: a purpose shorter than its section has none
    let section = purpose.get(..2).unwrap_or_default();
    let permanent = row.right_kind == Some(RightKind::PermanentUse);
    let lim = |limit: Key<Percent, NotInForce>| limit.on(ctx, from);
    // КВЦПЗ: section 01 is agricultural land, 09 forestry land (постанова КМУ № 821) (unverified:
    // угіддя within section 01).
    Ok(if section == "09" {
        // The limit for forest lands is in force from 01.01.2019 (Закон № 2628-VIII); before, the
        // general limit of the article applies: п. 274.1 with the НГО, п. 277.1 without.
        let max = match norms::LAND_FOREST_MAX.on(ctx, from)? {
            Some(max) => Some(max),
            None if with_ngo => lim(norms::LAND_MAX_RATE)?,
            None => lim(norms::LAND_NO_NGO_MAX)?,
        };
        (Percent::ZERO, max, "п. 274.1, 277.1 ПКУ (лісові землі)")
    } else if section == "01" {
        let max = if with_ngo {
            lim(norms::LAND_AGRI_MAX)?
        } else {
            lim(norms::LAND_NO_NGO_AGRI_MAX)?
        };
        // The lower bound «не менше 0,3 відсотка» is in force from 01.01.2017 (Закон № 1791-VIII);
        // before, the rate had no lower bound.
        let min = match norms::LAND_AGRI_MIN.on(ctx, from)? {
            Some(min) => min,
            None => Percent::ZERO,
        };
        (
            min,
            max,
            "п. 274.1, 277.1 ПКУ (сільськогосподарські угіддя)",
        )
    } else if !with_ngo {
        (Percent::ZERO, lim(norms::LAND_NO_NGO_MAX)?, "п. 277.1 ПКУ")
    } else if permanent {
        (
            Percent::ZERO,
            lim(norms::LAND_PERMANENT_USE_MAX)?,
            "п. 274.2 ПКУ (постійне користування)",
        )
    } else {
        (Percent::ZERO, lim(norms::LAND_MAX_RATE)?, "п. 274.1 ПКУ")
    })
}

/// The legal limits of a land rate of a council on the date of the decision: `Some(message)` when
/// the rate breaks them.
fn land_rate_problem(
    ctx: &dyn PostingReads,
    purpose: &str,
    row: &<LandRateRow as FieldSet>::Draft,
    rate: Percent,
    from: NaiveDate,
) -> Result<Option<String>> {
    let (min, max, norm) = land_rate_limits(ctx, purpose, row, from)?;
    Ok(if rate < min {
        Some(format!(
            "ставка не може бути меншою за {} НГО ({norm})",
            norms::percent_text(min)
        ))
    } else if let Some(max) = max
        && rate > max
    {
        Some(format!(
            "ставка не може перевищувати {} НГО ({norm})",
            norms::percent_text(max)
        ))
    } else {
        None
    })
}
