//! «Земельна ділянка» `localtax.land_plot`: an organization's object of the land payment, which is
//! the land tax of an owner (permanent user, owner of a share) or the rent for state and communal
//! land (ст. 269–289 ПКУ; the lines of J0602008).

use engine::acc;
use engine::analytics::CostAddress;
use engine::assets::FixedAsset;
use engine::catalog::Phase;
use engine::core_catalogs::PURCHASE_CONTRACTS;
use engine::kinds::{Contract, Counterparty};
use engine::meta::Condition;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{CardDraft, CatalogFields, CatalogInvariants, DocFields, FieldEnum, Ref};
use kernel::{Address, Amount, Katottg, Percent, Year};

use super::common::{
    CardTable, KATOTTG_PATTERN, RELIEFS, asset_hint, expense_address, katottg_error, relief_errors,
};
use super::territorial_community::TerritorialCommunity;
use crate::domain::codes::{cadastral_ok, purpose_ok};
use crate::domain::units::{Hectares, SquareMeters, Valuation};
use crate::model::norms;
use crate::model::objects::{Plot, land_tax_rate_for};
use crate::rules::notices::LocaltaxNotice;

pub const LAND_PLOT: &str = "localtax.land_plot";

engine::catalog_kind!(
    /// «Земельна ділянка».
    pub LandPlot = LAND_PLOT
);
engine::typed_catalog!(LandPlot => LandPlotData);

/// Kind of the right to a land plot, codes 1–4 of column 3 of section I of J0602008
/// (примітка 11 до форми).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RightKind {
    #[value(code = "OWNERSHIP", label = "Власність")]
    Ownership,
    #[value(code = "PERMANENT_USE", label = "Постійне користування")]
    PermanentUse,
    #[value(
        code = "LEASE",
        label = "Оренда землі державної або комунальної власності"
    )]
    Lease,
    #[value(code = "SHARE", label = "Право на земельну частку (пай)")]
    Share,
}

impl RightKind {
    /// Code of column 3 of section I of J0602008 (примітка 11).
    pub fn form_code(self) -> u32 {
        match self {
            RightKind::Ownership => 1,
            RightKind::PermanentUse => 2,
            RightKind::Lease => 3,
            RightKind::Share => 4,
        }
    }
}

/// Kinds of the right to a land plot: the values of [`RightKind`].
pub const RIGHT_KINDS: &[(&str, &str)] = RightKind::OPTIONS;

/// The unit of area the НГО of the extract is given for.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NgoUnit {
    #[value(code = "SQM", label = "грн за 1 кв. м")]
    Sqm,
    #[value(code = "HA", label = "грн за 1 га")]
    Ha,
}

pub const NGO_UNITS: &[(&str, &str)] = NgoUnit::OPTIONS;

/// Plots that are not taxed.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LandExemption {
    #[value(code = "ST282", label = "Звільнено від сплати податку (ст. 282 ПКУ)")]
    St282,
    #[value(code = "ST283", label = "Не підлягає оподаткуванню (ст. 283 ПКУ)")]
    St283,
}

pub const LAND_EXEMPTIONS: &[(&str, &str)] = LandExemption::OPTIONS;

/// The card of a land plot (`land_plot.data`).
#[derive(CatalogFields, Debug, Clone, PartialEq)]
pub struct LandPlotData {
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
    #[field(label = "Адреса (за правовстановлюючими документами)")]
    pub address: Option<Address>,
    // Порядок ведення Державного земельного кадастру (постанова КМУ № 1051): 10, 2, 3 and 4
    // digits (unverified)
    #[field(
        label = "Кадастровий номер",
        hint = "хххххххххх:хх:ххх:хххх",
        semantic(FieldSemantic::Code),
        pattern(r"^\d{10}:\d{2}:\d{3}:\d{4}$"),
        summary
    )]
    pub cadastral_number: Option<String>,
    #[field(
        label = "Цільове призначення (КВЦПЗ)",
        hint = "хх.хх, постанова КМУ № 821; 01.xx — сільськогосподарські угіддя"
    )]
    pub purpose: String,
    #[field(label = "Вид права")]
    pub right_kind: RightKind,
    #[field(label = "Документ на право")]
    pub right_document: Option<String>,
    #[field(label = "Серія та номер документа")]
    pub right_doc_number: Option<String>,
    #[field(label = "Дата державної реєстрації права")]
    pub right_date: Date,
    #[field(label = "Номер запису про право")]
    pub right_reg_number: Option<String>,
    #[field(
        label = "Право припинено",
        hint = "Дата припинення права (продаж, закінчення користування): з наступного місяця плати немає"
    )]
    pub right_end_date: Option<Date>,
    #[field(
        label = "У межах населеного пункту",
        hint = "У межах — площа в кв. м, за межами — у га (примітка 15 до форми J0602008)"
    )]
    pub inside_settlement: Option<bool>,
    #[field(label = "Площа, га")]
    pub area_ha: Option<Hectares>,
    #[field(label = "Площа, кв. м")]
    pub area_sqm: Option<SquareMeters>,
    #[field(label = "Одиниця НГО")]
    pub ngo_unit: Option<NgoUnit>,
    #[field(label = "НГО одиниці площі (з витягу)")]
    pub ngo_per_unit: Option<Valuation>,
    #[field(
        label = "Рік проведення НГО",
        ctor = int,
        hint = "Від нього рахується кумулятивний коефіцієнт індексації (ст. 289 ПКУ)"
    )]
    pub ngo_year: Option<Year>,
    #[field(
        label = "У тому числі рілля, га",
        hint = "Частка ріллі не менше 50 % площі — мінімальне податкове зобов'язання не менше 1 400 грн з 1 га, інакше — 700 грн з 1 га (з 2024 року, п. 74 підрозд. 10 розд. XX ПКУ)"
    )]
    pub arable_area_ha: Option<Hectares>,
    #[field(
        label = "На території можливих бойових дій",
        hint = "Ділянка на території можливих бойових дій, включеній до Переліку територій, на яких ведуться (велися) бойові дії або тимчасово окупованих: мінімум 700 / 1 400 грн з 1 га для неї не діє (п. 74 підрозд. 10 розд. XX ПКУ, абз. 2)"
    )]
    pub possible_hostilities: bool,
    #[field(
        label = "НГО 1 га ріллі по області",
        hint = "Якщо НГО ділянки не проведено (ст. 277 ПКУ): значення на рік з урахуванням індексації"
    )]
    pub arable_ngo_per_ha: Option<Valuation>,
    // The lessor is the community council (which manages the land); the contract is with it (ЦКУ
    // ст. 626).
    #[field(
        label = "Орендодавець",
        ctor = engine::core_catalogs::counterparty_ref(Self::F.lease_contract.name()),
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lessor: Option<Ref<Counterparty>>,
    #[field(
        label = "Договір оренди",
        ctor = engine::core_catalogs::contract_ref(Self::F.lessor.name(), PURCHASE_CONTRACTS),
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_contract: Option<Ref<Contract>>,
    #[field(
        label = "Дата договору оренди",
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_contract_date: Option<Date>,
    #[field(
        label = "Номер договору оренди",
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_contract_number: Option<String>,
    #[field(
        label = "Орендна плата, % НГО",
        ctor = decimal,
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_rate: Option<Percent>,
    #[field(
        label = "Орендна плата за рік, грн",
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_annual: Option<Amount>,
    #[field(
        label = "Договір оренди діє по",
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub lease_end_date: Option<Date>,
    #[field(
        label = "Орендаря визначено на конкурентних засадах",
        hint = "Тоді орендна плата може перевищувати 12 % НГО (пп. 288.5.3 ПКУ)",
        visible_when(Condition::field_in(Self::F.right_kind, &[RightKind::Lease.code()]))
    )]
    pub competitive: bool,
    #[field(label = "Не оподатковується")]
    pub exemption: Option<LandExemption>,
    #[field(label = "Основний засіб", meta = |f| asset_hint(f, acc::LAND))]
    pub asset: Option<Ref<FixedAsset>>,
    /// «Адреса витрат» of the tax: the account (92 by default), the item of
    /// expenses (the item of the tax by default), the division and the types of the organization.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default("92")),
        meta = |f| expense_address(f, "Порожньо — стаття «Земельний податок»")
    )]
    pub expense: Option<CostAddress>,
}

/// The НГО of a unit of area from the extract for a year (`ngoByYear`).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct NgoYearRow {
    #[field(label = "Рік", ctor = int)]
    pub year: Year,
    #[field(label = "НГО одиниці площі")]
    pub ngo_per_unit: Valuation,
}

/// The НГО from the extract, by year.
pub const NGO_BY_YEAR: CardTable<NgoYearRow> = CardTable::new("ngoByYear", "НГО з витягу на рік");

pub struct LandPlotCatalog;

impl CatalogType for LandPlotCatalog {
    fn meta(&self) -> CatalogTypeMeta {
        let f = LandPlotData::F;
        CatalogTypeMeta::of(LAND_PLOT, "Земельна ділянка", "Земельні ділянки")
            .search_by(&["code", "name", f.cadastral_number.name(), f.katottg.name()])
            .org_scoped()
            .data_of::<LandPlotData>()
            // Semantic groups of the card: the cadastral number, the purpose and the kind of the
            // right are the plot itself.
            .facet(
                "Місцезнаходження",
                &[f.community.name(), f.katottg.name(), f.address.name()],
            )
            .facet(
                "Підстава",
                &[
                    f.right_document.name(),
                    f.right_doc_number.name(),
                    f.right_date.name(),
                    f.right_reg_number.name(),
                    f.right_end_date.name(),
                ],
            )
            .facet(
                "Характеристики",
                &[
                    f.inside_settlement.name(),
                    f.area_ha.name(),
                    f.area_sqm.name(),
                    f.ngo_unit.name(),
                    f.ngo_per_unit.name(),
                    f.ngo_year.name(),
                    f.arable_ngo_per_ha.name(),
                ],
            )
            .facet(
                "Оренда",
                &[
                    f.lessor.name(),
                    f.lease_contract.name(),
                    f.lease_contract_date.name(),
                    f.lease_contract_number.name(),
                    f.lease_rate.name(),
                    f.lease_annual.name(),
                    f.lease_end_date.name(),
                    f.competitive.name(),
                ],
            )
            .facet(
                "Податки",
                &[
                    f.exemption.name(),
                    f.arable_area_ha.name(),
                    f.possible_hostilities.name(),
                ],
            )
            .facet("Облік", &[f.asset.name(), f.expense.name()])
            .table(NGO_BY_YEAR.meta())
            .table(RELIEFS.meta())
    }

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
        let f = LandPlotData::F;
        let d = item.data_draft::<LandPlotData>().strict()?;
        if d.right_kind == Some(RightKind::Lease)
            && let Some(rate) = d.lease_rate
            && let Ok(plot) = Plot::from_item(item)
            && let Some(tax) = land_tax_rate_for(r, &plot, r.app().today())?
            && rate < tax
        {
            out.notice(
                Notice::new(
                    LocaltaxNotice::LeaseRateBelowTax,
                    format!(
                        "Орендна плата {} НГО менша за ставку земельного податку {} для цієї ділянки: за пп. 288.5.1 ПКУ вона не може бути меншою за земельний податок",
                        norms::percent_text(rate),
                        norms::percent_text(tax)
                    ),
                )
                .at(format!("data.{}", f.lease_rate.name())),
            );
        }
        Ok(())
    }
}

/// Invariants of the «Земельна ділянка» card, checked on its structure
/// (`engine::typed::CatalogInvariants`): the cadastral number, the purpose, the КАТОТТГ code, the
/// area and its unit, the year of the valuation, the lease rent and its limit, the dates of the
/// right and the reliefs. `catalog.save` runs them with the generic checks (1001, `data.<поле>`).
impl CatalogInvariants for LandPlot {
    type Reading = CardDraft<LandPlot>;

    fn check(
        card: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        card.strict_problems()?;
        let f = LandPlotData::F;
        let raw = &card.item.data;
        let d = &card.data;
        // saturate: the field's own check reports a blank cadastral number on a draft card
        let cadastral = d.cadastral_number.clone().unwrap_or_default();
        if !cadastral.trim().is_empty() && !cadastral_ok(cadastral.trim()) {
            errors.push(FieldError::new(
                format!("data.{}", f.cadastral_number.name()),
                format!(
                    "Кадастровий номер — у форматі хххххххххх:хх:ххх:хххх (10, 2, 3 і 4 цифри), а не «{cadastral}»"
                ),
            ));
        }
        // saturate: the field's own check reports a blank purpose on a draft card
        let purpose = d.purpose.clone().unwrap_or_default();
        if !purpose_ok(purpose.trim(), false) {
            errors.push(FieldError::new(
                format!("data.{}", f.purpose.name()),
                format!(
                    "Цільове призначення — код КВЦПЗ у форматі хх.хх (постанова КМУ № 821), наприклад 03.07, а не «{purpose}»"
                ),
            ));
        }
        katottg_error(raw, f.katottg, errors);
        let (ha, sqm) = (d.area_ha, d.area_sqm);
        let positive = ha
            .map(Hectares::is_positive)
            .or(sqm.map(SquareMeters::is_positive));
        let ha_path = format!("data.{}", f.area_ha.name());
        let sqm_path = format!("data.{}", f.area_sqm.name());
        match (ha, sqm) {
            (Some(_), Some(_)) => errors.push(FieldError::new(
                sqm_path.clone(),
                "Площу ділянки вказують або в га, або в кв. м, а не обидві (примітка 15 до форми J0602008)",
            )),
            (None, None) => errors.push(FieldError::new(
                sqm_path.clone(),
                "Вкажіть площу ділянки: у га — за межами населеного пункту, у кв. м — у його межах",
            )),
            (Some(_), None) | (None, Some(_)) if positive == Some(false) => errors
                .push(FieldError::new(
                    if ha.is_some() {
                        ha_path.clone()
                    } else {
                        sqm_path.clone()
                    },
                    "Площа ділянки має бути більшою за нуль",
                )),
            (Some(_), None) | (None, Some(_)) => {}
        }
        if let Some(inside) = d.inside_settlement {
            if inside && ha.is_some() && sqm.is_none() {
                errors.push(FieldError::new(
                    ha_path,
                    "Ділянку в межах населеного пункту декларують у кв. м (примітка 15 до форми J0602008)",
                ));
            } else if !inside && sqm.is_some() && ha.is_none() {
                errors.push(FieldError::new(
                    sqm_path,
                    "Ділянку за межами населеного пункту декларують у га (примітка 15 до форми J0602008)",
                ));
            }
        }
        if d.ngo_per_unit.is_some() && d.ngo_year.is_none() {
            errors.push(FieldError::new(
                format!("data.{}", f.ngo_year.name()),
                "Вкажіть рік проведення НГО: від нього рахується коефіцієнт індексації (ст. 289 ПКУ)",
            ));
        }
        let lease = d.right_kind == Some(RightKind::Lease);
        let rate = d.lease_rate;
        let annual = d.lease_annual;
        let rate_path = format!("data.{}", f.lease_rate.name());
        let annual_path = format!("data.{}", f.lease_annual.name());
        if !lease {
            if rate.is_some() {
                errors.push(FieldError::new(
                    rate_path,
                    "Відсоток орендної плати заповнюють лише для оренди землі державної чи комунальної власності",
                ));
            }
            if annual.is_some() {
                errors.push(FieldError::new(
                    annual_path,
                    "Річну орендну плату заповнюють лише для оренди землі державної чи комунальної власності",
                ));
            }
        } else {
            match (rate, annual) {
                (None, None) => errors.push(FieldError::new(
                    rate_path.clone(),
                    "Для оренди вкажіть орендну плату за договором: % НГО або суму за рік",
                )),
                (Some(_), Some(_)) => errors.push(FieldError::new(
                    annual_path,
                    "Орендну плату вказують або у % НГО, або сумою за рік",
                )),
                (Some(_), None) | (None, Some(_)) => {}
            }
            if let Some(r) = rate {
                let date = d.right_date.unwrap_or_else(|| ctx.app().today());
                let max = norms::LAND_RENT_MAX.get(ctx, date)?;
                if r > max && d.competitive != Some(true) {
                    errors.push(FieldError::new(
                        rate_path,
                        format!(
                            "Орендна плата не може перевищувати {} НГО (пп. 288.5.2 ПКУ), крім договорів, укладених на конкурентних засадах (пп. 288.5.3)",
                            norms::percent_text(max)
                        ),
                    ));
                }
            }
        }
        if let (Some(from), Some(to)) = (d.right_date, d.right_end_date)
            && to < from
        {
            errors.push(FieldError::new(
                format!("data.{}", f.right_end_date.name()),
                "Дата припинення права раніша за дату його реєстрації",
            ));
        }
        relief_errors(raw, errors)?;
        Ok(())
    }
}
