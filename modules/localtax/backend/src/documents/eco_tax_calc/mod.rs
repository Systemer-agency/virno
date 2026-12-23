//! «Розрахунок екологічного податку» `localtax.eco_tax_calc` calculates for a quarter the tax on
//! the emissions of a stationary source, `Σ Мі × Нпі` separately for every pollutant (п. 249.2
//! ПКУ), with CO₂ taxed only above 500 т a year from 01.01.2019 (п. 240.7, 242.4 ПКУ); the
//! discharges into water bodies `Σ Мі × Нпі × Кос` (п. 249.5); the placement of waste
//! `Σ Нпі × Мі × Кт × Ко` (п. 249.6); and, for the sources of ionizing radiation of the other
//! payers, 10 % of the cost (п. 249.7). The entries are Dt the expense Ct 641 by tax (`eco_tax`,
//! `eco_tax_co2`, `eco_tax_discharge`, `eco_tax_waste`, `eco_tax_radioactive`). The print form is
//! in `print/`.

use chrono::Datelike;
use engine::analytics::CostAddress;
use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref, TypedRow,
};

use super::common::{check_quarter_date, earlier_in_year};
use crate::domain::eco::{self, Co2Year};
use crate::domain::units::{PerTonne, Tonnes, int};
use crate::model::MODULE;
use crate::model::accounts;
use crate::model::catalogs::pollutant::{Medium, is_co2, medium_of, pollutant_rate};
use crate::model::catalogs::{
    EmissionSource, EmissionSourceData, Pollutant, WasteKind, WasteKindData,
};
use crate::model::eco_rates::{
    DISCHARGE_LAKE_COEFFICIENT, DISCHARGE_RATE_SHARE, RADIATION_SOURCE_SHARE, RATES_BEFORE_2014,
    WASTE_DUMP_COEFFICIENT, WASTE_FAR_COEFFICIENT, WASTE_NEAR_COEFFICIENT, WASTE_RATES,
};
use crate::model::expense::Expense;
use crate::model::norms;
use crate::model::norms::Rated;
use crate::model::taxes::{LocalTax, TaxExpense};
use crate::rules::notices::LocaltaxNotice;
use kernel::{Exact, Rounding};

pub mod print {
    pub mod eco_tax_calc_form;
}

engine::document_kind!(
    /// «Розрахунок екологічного податку».
    pub EcoTaxCalc = "localtax.eco_tax_calc"
);
engine::typed_document!(EcoTaxCalc => header = EcoTaxHeader, tables = EcoTaxTables, totals = EcoTaxTotals);

pub const ECO_DOC: &str = EcoTaxCalc::CODE;

/// The header of the calculation.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EcoTaxHeader {
    #[field(label = "Стаціонарне джерело")]
    pub source: Ref<EmissionSource>,
    /// «Адреса витрат» of the tax: the account (92 by default), the item of expenses (blank means
    /// the item of the tax), the division and the types of the organization.
    #[field(
        label = "Рахунок витрат",
        default_value(engine::meta::address_default(accounts::DEFAULT_EXPENSE.code())),
        meta = |f| crate::model::catalogs::common::expense_address(f, "Порожньо — стаття екологічного податку")
    )]
    pub expense: Option<CostAddress>,
}

/// A pollutant emitted in the quarter.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct EmissionLine {
    #[field(label = "Забруднююча речовина")]
    pub pollutant: Ref<Pollutant>,
    #[field(label = "Обсяг, т")]
    pub volume: Tonnes,
    #[field(label = "Ставка, грн/т", read_only, skip_on_tab)]
    pub rate: Option<PerTonne>,
    #[field(label = "Сума податку", read_only, skip_on_tab)]
    pub amount: Option<Amount>,
}

/// A pollutant discharged into a water body in the quarter (ст. 245 ПКУ).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct DischargeLine {
    #[field(label = "Стаціонарне джерело")]
    pub source: Ref<EmissionSource>,
    #[field(label = "Забруднююча речовина")]
    pub pollutant: Ref<Pollutant>,
    #[field(label = "Обсяг, т")]
    pub volume: Tonnes,
    #[field(label = "Ставка, грн/т", read_only, skip_on_tab)]
    pub rate: Option<PerTonne>,
    #[field(
        label = "Кос",
        read_only,
        skip_on_tab,
        hint = "1,5 — скид у ставки й озера (п. 245.4 ПКУ), інакше 1"
    )]
    pub pond_coefficient: Option<Exact>,
    #[field(label = "Сума податку", read_only, skip_on_tab)]
    pub amount: Option<Amount>,
}

/// Waste placed in the quarter (ст. 246 ПКУ).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WasteLine {
    #[field(label = "Місце розміщення")]
    pub site: Ref<EmissionSource>,
    #[field(label = "Вид відходів")]
    pub waste_kind: Ref<WasteKind>,
    #[field(
        label = "Кількість, т (шт.)",
        hint = "Тонни; для видів п. 246.1 ПКУ (лампи, обладнання з ртуттю) — штуки"
    )]
    pub quantity: Exact,
    #[field(label = "Ставка, грн", read_only, skip_on_tab)]
    pub rate: Option<Exact>,
    #[field(
        label = "Кт × Ко",
        read_only,
        skip_on_tab,
        hint = "Кт: 3 — у межах населеного пункту або ближче 3 км, 1 — далі (п. 246.5 ПКУ); Ко: 3 — звалище без повного виключення забруднення (п. 246.4)"
    )]
    pub place_coefficient: Option<Exact>,
    #[field(label = "Сума податку", read_only, skip_on_tab)]
    pub amount: Option<Amount>,
}

/// A source of ionizing radiation of another payer (п. 249.7 абз. останній ПКУ).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RadiationLine {
    #[field(label = "Найменування")]
    pub name: String,
    #[field(label = "Дата придбання")]
    pub acquired_on: Date,
    #[field(label = "Вартість без ПДВ")]
    pub cost_without_vat: Amount,
    #[field(
        label = "Договір повернення виробникові",
        hint = "Укладено до кінця кварталу придбання договір повернення відпрацьованого джерела виробникові за межі України — не платник (пп. 240.3.1 ПКУ)"
    )]
    pub return_contract: bool,
    #[field(label = "Сума податку", read_only, skip_on_tab)]
    pub amount: Option<Amount>,
}

/// The table parts of the calculation.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct EcoTaxTables {
    #[table(label = "Викиди за квартал")]
    pub emissions: Vec<EmissionLine>,
    #[table(label = "Скиди у водні об'єкти")]
    pub discharges: Vec<DischargeLine>,
    #[table(label = "Розміщення відходів")]
    pub waste_placement: Vec<WasteLine>,
    #[table(label = "Джерела іонізуючого випромінювання")]
    pub radiation_sources: Vec<RadiationLine>,
}

/// The totals of the calculation (`recalc`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct EcoTaxTotals {
    /// The main total: its label is the caption of the total of the generic print form.
    #[field(label = "Сума екологічного податку", default)]
    pub total: Amount,
}

/// The document with its print form and its invariants.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(EcoTaxDoc)
        .print(print::eco_tax_calc_form::EcoForm)
        .typed::<EcoTaxCalc>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<EcoTaxCalc>(),
        Placement::new(MODULE, "documents", 10),
    ));
}

/// The invariants of «Розрахунок екологічного податку» on its structure
/// (`engine::typed::DocInvariants`): the date of the quarter, the volume and the rate of every
/// pollutant on the date. The pipeline runs them on posting together with the generic checks and
/// reports every error at once (1001).
impl DocInvariants for EcoTaxCalc {
    type Reading = DocDraft<EcoTaxCalc>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = EmissionLine::F;
        let table = EcoTaxTables::F.emissions.name();
        let date = doc.doc.date;
        check_quarter_date(&doc.doc, errors);
        // The texts name the table «Викиди», not by its label («Викиди за квартал»): the paths of
        // the rows are written here, not by `TableId::row_error`.
        for (i, row) in doc.tables.emissions.iter().enumerate() {
            if !row.volume.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", f.volume.name()),
                    format!("Викиди, рядок {}: обсяг має бути більшим за нуль", i + 1),
                ));
            }
            if let Some(p) = row.pollutant
                && let Some(item) = ctx.catalog_item_opt(&p.id())?
            {
                let path = format!("{table}[{i}].{}", f.pollutant.name());
                if medium_of(&item)? == Medium::Water {
                    errors.push(FieldError::new(
                        path,
                        format!(
                            "Викиди, рядок {}: речовина «{}» — речовина скидів у водні об'єкти: внесіть її в таблицю «Скиди»",
                            i + 1,
                            item.name
                        ),
                    ));
                } else if let Rated::Missing(reason) = pollutant_rate(ctx, &item, date)? {
                    errors.push(FieldError::new(
                        path,
                        format!("Викиди, рядок {}: {reason}", i + 1),
                    ));
                }
            }
        }
        let d = DischargeLine::F;
        let table = EcoTaxTables::F.discharges.name();
        for (i, row) in doc.tables.discharges.iter().enumerate() {
            if !row.volume.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", d.volume.name()),
                    format!("Скиди, рядок {}: обсяг має бути більшим за нуль", i + 1),
                ));
            }
            if let Some(p) = row.pollutant
                && let Some(item) = ctx.catalog_item_opt(&p.id())?
            {
                let path = format!("{table}[{i}].{}", d.pollutant.name());
                if medium_of(&item)? != Medium::Water || is_co2(&item)? {
                    errors.push(FieldError::new(
                        path,
                        format!(
                            "Скиди, рядок {}: речовина «{}» — речовина викидів в атмосферне повітря: для скидів у картці речовини оберіть «Скиди у водні об'єкти»",
                            i + 1,
                            item.name
                        ),
                    ));
                } else if let Rated::Missing(reason) = pollutant_rate(ctx, &item, date)? {
                    errors.push(FieldError::new(
                        path,
                        format!("Скиди, рядок {}: {reason}", i + 1),
                    ));
                }
            }
        }
        let w = WasteLine::F;
        let table = EcoTaxTables::F.waste_placement.name();
        for (i, row) in doc.tables.waste_placement.iter().enumerate() {
            if !row
                .quantity
                .is_some_and(|q| q.decimal().is_sign_positive() && !q.is_zero())
            {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", w.quantity.name()),
                    format!(
                        "Відходи, рядок {}: кількість має бути більшою за нуль",
                        i + 1
                    ),
                ));
            }
            if let Some(k) = row.waste_kind
                && let Some(item) = ctx.catalog_item_opt(&k.id())?
                && let Rated::Missing(reason) = waste_rate(ctx, &item, date)?
            {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", w.waste_kind.name()),
                    format!("Відходи, рядок {}: {reason}", i + 1),
                ));
            }
        }
        let r = RadiationLine::F;
        let table = EcoTaxTables::F.radiation_sources.name();
        let quarter = Period::of(date).quarter_start().first_day();
        for (i, row) in doc.tables.radiation_sources.iter().enumerate() {
            if !row.cost_without_vat.is_some_and(|c| c.is_positive()) {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", r.cost_without_vat.name()),
                    format!(
                        "Джерела випромінювання, рядок {}: вартість без ПДВ має бути більшою за нуль",
                        i + 1
                    ),
                ));
            }
            // п. 249.7: the cost is determined as of the date of purchase, so the tax belongs to
            // the quarter of purchase.
            if let Some(on) = row.acquired_on
                && (on < quarter || on > date)
            {
                errors.push(FieldError::new(
                    format!("{table}[{i}].{}", r.acquired_on.name()),
                    format!(
                        "Джерела випромінювання, рядок {}: джерело придбано {} — податок за нього нараховує розрахунок кварталу придбання (п. 249.7 ПКУ)",
                        i + 1,
                        kernel::format_date_ua(on)
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The rate of a kind of waste on a date (п. 246.1–246.3 ПКУ), or the text of what is missing
/// (`Rated::Missing`).
fn waste_rate(
    ctx: &dyn engine::BoundedReads,
    item: &CatalogItem,
    date: chrono::NaiveDate,
) -> Result<Rated<Exact>> {
    let kind = item.data_draft::<WasteKindData>().strict()?;
    let code = WasteKindData {
        waste_class: kind.waste_class,
        listed_item: kind.listed_item,
    }
    .rate_code();
    // Before 01.01.2014 the list is not in force (`RATES_BEFORE_2014`).
    let Some(rows) = WASTE_RATES.on(ctx, date)? else {
        return Ok(Rated::Missing(RATES_BEFORE_2014.to_string()));
    };
    Ok(match rows.iter().find(|r| r.code == code) {
        Some(r) => Rated::Found(r.rate.exact()),
        None => Rated::Missing(format!(
            "для відходів «{}» немає рядка «{code}» у нормі «{}» на {}",
            item.name,
            WASTE_RATES.code(),
            kernel::format_date_ua(date)
        )),
    })
}

/// The flags of a source: a pond or a lake, a waste disposal site within a settlement (or closer
/// than 3 km), a dump without the full protection (a source that is not found has none).
#[derive(Debug, Clone, Copy, Default)]
struct SourceFlags {
    pond_or_lake: bool,
    within_settlement: bool,
    dump_without_full_protection: bool,
}

fn source_of(
    ctx: &dyn engine::BoundedReads,
    source: Option<Ref<EmissionSource>>,
) -> Result<SourceFlags> {
    let Some(s) = source else {
        return Ok(SourceFlags::default());
    };
    let Some(item) = ctx.catalog_item_opt(&s.id())? else {
        return Ok(SourceFlags::default());
    };
    let d = item.data_draft::<EmissionSourceData>().strict()?;
    Ok(SourceFlags {
        pond_or_lake: d.pond_or_lake == Some(true),
        within_settlement: d.within_settlement == Some(true),
        dump_without_full_protection: d.dump_without_full_protection == Some(true),
    })
}

/// The amounts of a document by tax, as `fill` wrote them in the rows.
#[derive(Debug, Clone, Copy, Default)]
struct Amounts {
    emissions: Amount,
    co2: Amount,
    discharges: Amount,
    waste: Amount,
    radiation: Amount,
}

pub struct EcoTaxDoc;

/// The emissions of a document as drafts (a blank field is `None`, a malformed one is an error).
fn emissions(doc: &Document) -> Result<Vec<<EmissionLine as FieldSet>::Draft>> {
    doc.table_draft(EcoTaxTables::F.emissions).strict()
}

/// Whether the pollutant of a line is CO₂ (a pollutant that is not found is not).
fn line_is_co2(ctx: &dyn engine::BoundedReads, pollutant: Option<Ref<Pollutant>>) -> Result<bool> {
    Ok(match pollutant {
        Some(p) => match ctx.catalog_item_opt(&p.id())? {
            Some(i) => is_co2(&i)?,
            None => false,
        },
        None => false,
    })
}

/// CO₂ of the organization in the year before the document, т.
fn co2_before(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Tonnes> {
    let mut sum = Tonnes::ZERO;
    for d in earlier_in_year::<EcoTaxCalc>(ctx, doc)? {
        for row in emissions(&d)? {
            if row.pollutant.is_some() && line_is_co2(ctx, row.pollutant)? {
                // saturate: a blank field of a draft counts as zero, as in the form and in the
                // recalculation
                sum += row.volume.unwrap_or_default();
            }
        }
    }
    Ok(sum)
}

/// The CO₂ of the year with the threshold on the document date.
fn co2_year(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Co2Year> {
    // п. 240.7, 242.4 ПКУ apply from 01.01.2019: before that there is no threshold, and every tonne
    // is taxed.
    let threshold = match norms::ECO_CO2_THRESHOLD.on(ctx, doc.date)? {
        Some(t) => t,
        None => Tonnes::ZERO,
    };
    Ok(Co2Year::new(co2_before(ctx, doc)?, threshold))
}

impl DocumentType for EcoTaxDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ECO_DOC,
            "Розрахунок екологічного податку",
            "Розрахунки екологічного податку",
        )
        .number_prefix("ЕП-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        .header_of::<EcoTaxHeader>()
        .tables_of::<EcoTaxTables>()
        .totals_of::<EcoTaxTotals>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let date = doc.date;
        let mut co2 = co2_year(ctx, doc)?;
        let mut total = Amount::ZERO;
        // Emissions: Мі × Нпі (п. 249.2); CO₂ is taxed above the threshold of the year (п. 242.4).
        let f = EmissionLine::F;
        let lines = emissions(doc)?;
        let rows = doc.rows_mut(EcoTaxTables::F.emissions.name());
        for (row, line) in rows.iter_mut().zip(lines) {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            let volume = line.volume.unwrap_or_default();
            let Some(p) = line.pollutant else {
                continue;
            };
            let Some(item) = ctx.catalog_item_opt(&p.id())? else {
                continue;
            };
            let rate = pollutant_rate(ctx, &item, date)?.found();
            row.write_opt(f.rate, rate);
            let amount = match rate {
                None => Amount::ZERO,
                // п. 242.4 ПКУ: the base of the year is reduced by the threshold; the quarter
                // pays for the part above it accumulated since January
                Some(r) if is_co2(&item)? => co2.taxed(volume, r),
                Some(r) => eco::amount(volume, r),
            };
            row.write(f.amount, amount);
            total += amount;
        }
        // Discharges: Мі × Нпі × Кос (п. 249.5; Кос = 1,5 for ponds and lakes, п. 245.4).
        let d = DischargeLine::F;
        let lines = doc.table_draft(EcoTaxTables::F.discharges).strict()?;
        let lake = DISCHARGE_LAKE_COEFFICIENT.get(ctx, date)?;
        let one = int(1);
        // п. 37 підрозд. 5 розд. XX ПКУ: for the liabilities of 2022–2024 the rates of п. 245.1,
        // 245.2 are taken at 30 / 60 / 90 %. The reduced rate keeps its kopecks, because the
        // formula of п. 249.5 takes «Нпі — ставки податку в поточному році за тонну … у гривнях з
        // копійками» (369,52 × 30 % = 110,856 → 110,86; the appendix form of наказ № 715 is
        // unverified).
        let share = DISCHARGE_RATE_SHARE.on(ctx, date)?;
        let mut filled = Vec::new();
        for line in lines {
            let flags = source_of(ctx, line.source)?;
            let rate = match line.pollutant {
                Some(p) => match ctx.catalog_item_opt(&p.id())? {
                    Some(item) => pollutant_rate(ctx, &item, date)?.found(),
                    None => None,
                },
                None => None,
            };
            let rate = match share {
                Some(part) => {
                    rate.map(|r| PerTonne::new((r.value() * part).round(Rounding::Kopeck).exact()))
                }
                None => rate,
            };
            let k = if flags.pond_or_lake { lake } else { one };
            // A row without its rate or volume has no amount yet (a draft).
            let amount = match (rate, line.volume) {
                (Some(r), Some(v)) => Some((r.of(v) * k).round(Rounding::Kopeck)),
                (None, _) | (_, None) => None,
            };
            filled.push((rate, k, amount));
        }
        for (row, (rate, k, amount)) in doc
            .rows_mut(EcoTaxTables::F.discharges.name())
            .iter_mut()
            .zip(filled)
        {
            row.write_opt(d.rate, rate);
            row.write(d.pond_coefficient, k);
            row.write_opt(d.amount, amount);
            if let Some(a) = amount {
                total += a;
            }
        }
        // відходи: Нпі × Мі × Кт × Ко (п. 249.6)
        let w = WasteLine::F;
        let lines = doc.table_draft(EcoTaxTables::F.waste_placement).strict()?;
        let (near, far, dump) = (
            WASTE_NEAR_COEFFICIENT.get(ctx, date)?,
            WASTE_FAR_COEFFICIENT.get(ctx, date)?,
            WASTE_DUMP_COEFFICIENT.get(ctx, date)?,
        );
        let mut filled = Vec::new();
        for line in lines {
            let flags = source_of(ctx, line.site)?;
            let rate = match line.waste_kind {
                Some(k) => match ctx.catalog_item_opt(&k.id())? {
                    Some(item) => waste_rate(ctx, &item, date)?.found(),
                    None => None,
                },
                None => None,
            };
            let kt = if flags.within_settlement { near } else { far };
            let ko = if flags.dump_without_full_protection {
                dump
            } else {
                one
            };
            let k = kt * ko;
            let amount = match (rate, line.quantity) {
                (Some(r), Some(q)) => Some((r * q * k).round(Rounding::Kopeck)),
                (None, _) | (_, None) => None,
            };
            filled.push((rate, k, amount));
        }
        for (row, (rate, k, amount)) in doc
            .rows_mut(EcoTaxTables::F.waste_placement.name())
            .iter_mut()
            .zip(filled)
        {
            row.write_opt(w.rate, rate);
            row.write(w.place_coefficient, k);
            row.write_opt(w.amount, amount);
            if let Some(a) = amount {
                total += a;
            }
        }
        // Sources of ionizing radiation: 10 % of the cost without VAT (п. 249.7). With a contract
        // for returning the source to the manufacturer the organization is not a payer
        // (пп. 240.3.1).
        let r = RadiationLine::F;
        let lines = doc
            .table_draft(EcoTaxTables::F.radiation_sources)
            .strict()?;
        let share = RADIATION_SOURCE_SHARE.get(ctx, date)?;
        let amounts: Vec<Option<Amount>> = lines
            .iter()
            .map(|line| match (line.return_contract, line.cost_without_vat) {
                (Some(true), _) => Some(Amount::ZERO),
                (_, Some(cost)) => Some(cost.percent(share, Rounding::Kopeck)),
                (_, None) => None,
            })
            .collect();
        for (row, amount) in doc
            .rows_mut(EcoTaxTables::F.radiation_sources.name())
            .iter_mut()
            .zip(amounts)
        {
            row.write_opt(r.amount, amount);
            if let Some(a) = amount {
                total += a;
            }
        }
        doc.totals.write(EcoTaxTotals::F.total, total);
        Ok(())
    }

    /// The CO₂ of the year adds up the earlier calculations of the year (other documents), so this
    /// warning is given on posting, not in the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        let f = EmissionLine::F;
        let table = EcoTaxTables::F.emissions.name();
        let mut co2 = co2_year(ctx, doc)?;
        for (i, row) in emissions(doc)?.iter().enumerate() {
            if row.pollutant.is_none() || !line_is_co2(ctx, row.pollutant)? {
                continue;
            }
            // saturate: a blank volume of a draft row counts as none; the check of the row rejects
            // it
            if co2.within(row.volume.unwrap_or_default()) {
                out.notice(
                    Notice::new(
                        LocaltaxNotice::Co2WithinThreshold,
                        format!(
                            "Викиди двоокису вуглецю з початку року — {} т, не більше {} т: екологічний податок за них не сплачується (п. 240.7, 242.4 ПКУ)",
                            co2.accumulated().normalize(),
                            co2.threshold().normalize()
                        ),
                    )
                    .at(format!("{table}[{i}].{}", f.volume.name())),
                );
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let chart = ctx.chart()?;
        let h = EcoTaxHeader::read_draft(&doc.header).strict()?;
        let expense = Expense::of_address(h.expense.as_ref(), None)?;
        let a = amounts(ctx, doc)?;
        let quarter = Period::of(doc.date).quarter();
        let mut set = MovementSet::new();
        for (tax, amount) in [
            (LocalTax::Eco, a.emissions),
            (LocalTax::EcoCo2, a.co2),
            (LocalTax::EcoDischarge, a.discharges),
            (LocalTax::EcoWaste, a.waste),
            (LocalTax::EcoRadioactive, a.radiation),
        ] {
            if amount.is_zero() {
                continue;
            }
            let item = tax.item(ctx)?;
            set.entry(expense.entry(
                ctx,
                &chart,
                TaxExpense::EcoTax,
                &item,
                amount,
                format!(
                    "{} за {quarter} квартал {} р.",
                    tax.label(),
                    doc.date.year()
                ),
            )?);
        }
        Ok(set)
    }
}

/// The amounts of the rows of a document by tax.
fn amounts(ctx: &dyn PostingReads, doc: &Document) -> Result<Amounts> {
    let mut a = Amounts::default();
    for row in emissions(doc)? {
        // saturate: the amount of a row is recalculated from its volume and rate (the check rejects
        // a blank volume); a blank amount adds nothing
        let amount = row.amount.unwrap_or_default();
        if line_is_co2(ctx, row.pollutant)? {
            a.co2 += amount;
        } else {
            a.emissions += amount;
        }
    }
    // A blank amount (of a row that the draft could not calculate) adds nothing.
    a.discharges = doc
        .table_draft(EcoTaxTables::F.discharges)
        .strict()?
        .iter()
        .filter_map(|r| r.amount)
        .sum();
    a.waste = doc
        .table_draft(EcoTaxTables::F.waste_placement)
        .strict()?
        .iter()
        .filter_map(|r| r.amount)
        .sum();
    a.radiation = doc
        .table_draft(EcoTaxTables::F.radiation_sources)
        .strict()?
        .iter()
        .filter_map(|r| r.amount)
        .sum();
    Ok(a)
}
