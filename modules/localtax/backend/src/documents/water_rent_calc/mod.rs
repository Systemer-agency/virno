//! «Розрахунок рентної плати за воду» `localtax.water_rent_calc`: the volume taken from a water
//! source for a quarter; the rent from the beginning of the year (пп. 255.11.1 ПКУ), the five-fold
//! rate above the annual limit of the permit (пп. 255.11.13), the part within the limit is an
//! expense, the part above it goes to another account (пп. 255.11.20). The calculation is [`calc`],
//! the print form lies in `print/`.

use chrono::Datelike;
use engine::analytics::CostAddress;
use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    Account, DocDraft, DocFields, DocInvariants, DocTotals, FieldSet, Kind, Ref, TypedRow,
};
use kernel::Exact;

use super::common::check_quarter_date;
use crate::domain::units::{CubicMeters, WaterRate};
use crate::domain::water::WaterCoefficient;
use crate::domain::water_code::{WaterBodyCode, WaterUse};
use crate::model::MODULE;
use crate::model::accounts;
use crate::model::catalogs::water_source::PermitKind;
use crate::model::catalogs::water_source::limit_of;
use crate::model::catalogs::{WaterSource, WaterSourceData};
use crate::model::expense::Expense;
use crate::model::taxes::{LocalTax, TaxExpense};
use crate::model::water_rates::{HOUSING_SCOPE, HousingScope, INTEGRATED_PERMIT};
use crate::rules::notices::LocaltaxNotice;

pub mod calc;
pub mod print {
    pub mod water_rent_calc_form;
}

use calc::{has_permit_on, water_calc, water_pricing};

engine::document_kind!(
    /// «Розрахунок рентної плати за воду».
    pub WaterRentCalc = "localtax.water_rent_calc"
);
engine::typed_document!(WaterRentCalc => header = WaterRentHeader, totals = WaterRentTotals);

pub const WATER_DOC: &str = WaterRentCalc::CODE;

/// The header of the calculation: the volume of the quarter and what `recalc` computes from it.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct WaterRentHeader {
    #[field(label = "Водний об'єкт (дозвіл)")]
    pub water_source: Ref<WaterSource>,
    #[field(label = "Забрано води за квартал, м³")]
    pub volume: CubicMeters,
    /// «Адреса витрат» of the rent within the limit: the account (92 by default), the item of
    /// expenses (blank means the item of the rent), the division and the types of the organization;
    /// over the limit the rent goes to the profit account, with no address.
    #[field(
        label = "Рахунок витрат (у межах ліміту)",
        default_value(engine::meta::address_default(accounts::DEFAULT_EXPENSE.code())),
        meta = |f| crate::model::catalogs::common::expense_address(f, "Порожньо — стаття рентної плати")
    )]
    pub expense: Option<CostAddress>,
    #[field(
        label = "Рахунок (понад ліміт)",
        default_value(json!(accounts::OVER_LIMIT.code())),
        hint = "Понад ліміт рентна плата справляється з прибутку, що залишається в розпорядженні (пп. 255.11.20 ПКУ)",
        choice(ChoiceParam::value(engine::meta::LEAF_PARAM, Value::Bool(true)))
    )]
    pub over_limit_account: Option<Account>,
    #[field(
        label = "Ставка, грн",
        read_only,
        skip_on_tab,
        hint = "Ставка на дату документа за кодом водного об'єкта: забір — пп. 255.5.1–255.5.2 ПКУ за регіоном чи басейном (грн за 100 м³), напої — пп. 255.5.6 (за 1 м³), рибництво — пп. 255.5.5 (за 10 тис. м³), шахтна вода — пп. 255.5.7"
    )]
    pub rate: Option<WaterRate>,
    #[field(
        label = "Ставка за, м³ (V)",
        read_only,
        skip_on_tab,
        hint = "Одиниця ставки (примітка 16 до додатка 5): 100 м³, для напоїв — 1 м³, для рибництва — 10 000 м³"
    )]
    pub rate_divisor: Option<i64>,
    #[field(
        label = "Коефіцієнт (р. 10.1–10.3)",
        read_only,
        skip_on_tab,
        hint = "0,005 — ТЕС з прямоточною системою (п. 255.6 ПКУ), 0,3 — житлово-комунальні підприємства (п. 255.7), 2 — без засобів вимірювальної техніки, якщо їх можна встановити (пп. 255.11.10)"
    )]
    pub coefficient: Option<Exact>,
    #[field(
        label = "Обсяг з початку року, м³",
        read_only,
        skip_on_tab,
        hint = "Рахується: обсяг попередніх розрахунків року за цим водним об'єктом і цього кварталу"
    )]
    pub cumulative_volume: Option<CubicMeters>,
    #[field(
        label = "У межах ліміту, м³",
        read_only,
        skip_on_tab,
        hint = "Частина обсягу з початку року в межах річного ліміту дозволу"
    )]
    pub within_limit: Option<CubicMeters>,
    #[field(
        label = "Понад ліміт, м³",
        read_only,
        skip_on_tab,
        hint = "Частина обсягу з початку року понад річний ліміт; без дозволу — увесь обсяг"
    )]
    pub over_limit: Option<CubicMeters>,
    #[field(
        label = "Рентна плата з початку року (р. 11)",
        read_only,
        skip_on_tab,
        hint = "Рахується: обсяг у межах ліміту за ставкою, понад ліміт — за ставкою з коефіцієнтом кратності"
    )]
    pub cumulative_amount: Option<Amount>,
    #[field(
        label = "За попередній період (р. 12)",
        read_only,
        skip_on_tab,
        hint = "Рентна плата з початку року з попереднього розрахунку року за цим водним об'єктом"
    )]
    pub previous_amount: Option<Amount>,
    #[field(
        label = "За квартал (р. 13)",
        read_only,
        skip_on_tab,
        hint = "Рахується: рентна плата з початку року мінус за попередній період"
    )]
    pub amount: Option<Amount>,
}

/// The totals of the calculation (`recalc`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct WaterRentTotals {
    /// The main total: its label is the caption of the total of the generic print form.
    #[field(label = "Рентна плата за квартал", default)]
    pub total: Amount,
}

/// The document with its print form and its invariants.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(WaterRentDoc)
        .print(print::water_rent_calc_form::WaterForm)
        .typed::<WaterRentCalc>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<WaterRentCalc>(),
        Placement::new(MODULE, "documents", 20),
    ));
}

/// The invariants of «Розрахунок рентної плати за воду» on its structure
/// (`engine::typed::DocInvariants`): the date of the quarter, the volume, the rate of the region
/// and the limit of the permit for the year. The pipeline runs them on posting together with the
/// generic checks and reports every error at once (1001).
impl DocInvariants for WaterRentCalc {
    type Reading = DocDraft<WaterRentCalc>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = WaterRentHeader::F;
        let h = &doc.header;
        let date = doc.doc.date;
        check_quarter_date(&doc.doc, errors);
        if h.volume.is_some_and(|v| v < CubicMeters::ZERO) {
            errors.push(FieldError::new(
                f.volume.name(),
                "Обсяг не може бути від'ємним",
            ));
        }
        if let Some(sid) = h.water_source
            && let Some(source) = ctx.catalog_item_opt(&sid.id())?
        {
            // saturate(input): `check_reads` reads a form, a card or a draft before it is saved;
            // the generic check on save reports a malformed field
            let card = source.data_draft::<WaterSourceData>().value;
            if let Err(reason) = water_pricing(ctx, &source, date)? {
                errors.push(FieldError::new(f.water_source.name(), reason));
            }
            if has_permit_on(ctx, &card, date)? && limit_of(&source, date.year())?.is_none() {
                errors.push(FieldError::new(
                    f.water_source.name(),
                    format!(
                        "У картці водного об'єкта «{}» немає ліміту забору води на {} рік: його встановлює дозвіл на спеціальне водокористування (пп. 255.11.13 ПКУ)",
                        source.name,
                        date.year()
                    ),
                ));
            }
        }
        Ok(())
    }
}

pub struct WaterRentDoc;
impl DocumentType for WaterRentDoc {
    fn meta(&self) -> DocumentTypeMeta {
        let f = WaterRentHeader::F;
        DocumentTypeMeta::of(
            WATER_DOC,
            "Розрахунок рентної плати за воду",
            "Розрахунки рентної плати за воду",
        )
        .number_prefix("РВ-")
        // Posting writes entries and does not move any register.
        .writes_entries()
        .header_of::<WaterRentHeader>()
        .totals_of::<WaterRentTotals>()
        // Semantic groups: the water source is the document itself.
        .facet(
            "Обсяг",
            &[
                f.volume.name(),
                f.cumulative_volume.name(),
                f.within_limit.name(),
                f.over_limit.name(),
            ],
        )
        .facet("Облік", &[f.expense.name(), f.over_limit_account.name()])
        .facet(
            "Сума",
            &[
                f.rate.name(),
                f.rate_divisor.name(),
                f.coefficient.name(),
                f.cumulative_amount.name(),
                f.previous_amount.name(),
                f.amount.name(),
            ],
        )
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = WaterRentHeader::F;
        let calc = water_calc(ctx, doc)?;
        let h = &mut doc.header;
        match &calc {
            Some(c) => {
                h.write(f.rate, c.pricing.rate);
                h.write(f.rate_divisor, i64::from(c.pricing.divisor));
                h.write_opt(f.coefficient, c.pricing.coefficient.map(|(_, k)| k));
                h.write(f.cumulative_volume, c.cumulative);
                h.write(f.within_limit, c.within);
                h.write(f.over_limit, c.over);
                h.write(f.cumulative_amount, c.cumulative_amount);
                h.write(f.previous_amount, c.previous_amount);
                h.write(f.amount, c.amount);
            }
            None => {
                h.unset(f.rate);
                h.unset(f.rate_divisor);
                h.unset(f.coefficient);
                h.unset(f.cumulative_volume);
                h.unset(f.within_limit);
                h.unset(f.over_limit);
                h.unset(f.cumulative_amount);
                h.unset(f.previous_amount);
                h.unset(f.amount);
            }
        }
        doc.totals.write(
            WaterRentTotals::F.total,
            // saturate: a draft not calculated yet has no amount
            calc.map_or(Amount::ZERO, |c| c.amount),
        );
        Ok(())
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = WaterRentHeader::F;
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = WaterRentHeader::read_draft(&doc.header).value;
        let Some(sid) = h.water_source else {
            return Ok(());
        };
        let Some(source) = ctx.catalog_item_opt(&sid.id())? else {
            return Ok(());
        };
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let card = source.data_draft::<WaterSourceData>().value;
        let name = source.name.trim();
        // п. 255.7 ПКУ у ред. Закону № 1914-IX: from 01.01.2022 the coefficient applies only within
        // the technological norms of drinking water; the accountant splits the volume between cards
        // 4.x.x and 1.x.x.
        let housing = card
            .water_body_code
            .as_deref()
            .and_then(WaterBodyCode::parse)
            .is_some_and(|c| c.water_use() == WaterUse::Housing);
        // The coefficient comes only from the pricing of the source on the date (the earlier
        // calculations of the year change the volumes, not the coefficient), so this is a bounded
        // read. A source without a rate on the date has no coefficient to judge (the calculation
        // itself rejects it with the reason).
        if housing
            && let Ok(pricing) = water_pricing(ctx, &source, doc.date)?
            && matches!(pricing.coefficient, Some((WaterCoefficient::Housing, _)))
        {
            match HOUSING_SCOPE.version(ctx, doc.date)? {
                Some((HousingScope::DrinkingWaterNormatives, _)) => {
                    out.notice(
                        Notice::new(
                            LocaltaxNotice::WaterHousingBeyondNormatives,
                            format!(
                                "{name}: коефіцієнт 0,3 (п. 255.7 ПКУ) застосовано до всього обсягу картки з кодом 4.x.x: з 01.01.2022 він діє лише в межах технологічних нормативів використання питної води — обсяг понад нормативи внесіть у розрахунок з кодом 1.x.x"
                            ),
                        )
                        .at(f.water_source.name()),
                    );
                }
                Some((HousingScope::WholeVolume, _)) | None => {}
            }
        }
        // пп. 255.11.15 ПКУ у ред. Закону № 4536-IX: an integrated environmental permit is a basis
        // for limits from 08.08.2025; before that, the volume is treated as without a permit.
        if card.permit_kind == Some(PermitKind::IntegratedEnvironmental)
            && card
                .permit_number
                .as_deref()
                .is_some_and(|n| !n.trim().is_empty())
            && !INTEGRATED_PERMIT.in_force(ctx, doc.date)?
        {
            out.notice(
                Notice::new(
                    LocaltaxNotice::WaterIntegratedPermitNotInForce,
                    format!(
                        "{name}: інтегрований довкіллєвий дозвіл як підстава ліміту діє з 08.08.2025 (пп. 255.11.15 ПКУ в ред. Закону № 4536-IX): на {} увесь обсяг — як за понадлімітне використання",
                        kernel::format_date_ua(doc.date)
                    ),
                )
                .at(f.water_source.name()),
            );
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let Some(c) = water_calc(ctx, doc)? else {
            return Ok(MovementSet::new());
        };
        let h = WaterRentHeader::read_draft(&doc.header).strict()?;
        let chart = ctx.chart()?;
        let tax = LocalTax::WaterRent.item(ctx)?;
        let quarter = Period::of(doc.date).quarter();
        let year = doc.date.year();
        let mut set = MovementSet::new();
        let parts = [
            (
                Expense::of_address(h.expense.as_ref(), None)?,
                c.within_amount,
                "у межах ліміту",
            ),
            (
                Expense::of_header(h.over_limit_account, accounts::OVER_LIMIT),
                c.over_amount,
                "понад ліміт",
            ),
        ];
        for (expense, amount, what) in parts {
            if amount.is_zero() {
                continue;
            }
            set.entry(expense.entry(
                ctx,
                &chart,
                TaxExpense::WaterRent,
                &tax,
                amount,
                format!("Рентна плата за воду {what} за {quarter} квартал {year} р."),
            )?);
        }
        Ok(set)
    }
}
