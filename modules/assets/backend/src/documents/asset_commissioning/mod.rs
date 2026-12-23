//! «Введення в експлуатацію необоротних активів»: the whole balance of capital investments
//! (152/153/154) moves to the asset account (Dt 10x/11x/12x Ct 152/153/154). Low-value assets (112)
//! and library funds (111) are depreciated immediately, by the policy: 100% or 50% (Dt 9x Ct 132).
//!
//! The tax group is checked against the cost and the tax threshold in force on the date
//! (`assets.tax_threshold`, ПКУ пп. 14.1.138): above it the asset is a fixed asset for tax purposes
//! whatever its account, otherwise a low-value asset of group 11. The groups 10, 11 are not fixed
//! assets of ПКУ пп. 14.1.138 and take no part in the differences of ст. 138; their tax
//! depreciation register is written off immediately by the accounting method of low-value assets
//! (`mnmaMethod`, 100 % or 50 %). The separate tax method `assets.taxMnmaMethod` is retired.

pub mod print {
    pub mod na1;
    pub mod oz1;
}

use crate::domain::method::{Method, MnmaMethod};
use crate::model::policy::AssetsPolicy;
use engine::assets::FixedAsset;
use engine::kinds::{Division, Employee};
use engine::prelude::*;
use engine::typed::{
    Basis, DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FromBasis, Kind, Ref,
    RegisterRecord, Remainder, Taken, TypedRow,
};

use super::common::{
    AssetSource, check_rows, display_bound, draft_card, row_card, row_error, tax_group_cost_problem,
};
use super::{ASSETS_LABEL, AssetReceipt};
use crate::closing::depreciation::accrual::{depreciation_address, push_accrual};
use crate::domain::accrual::one_off_first;
use crate::domain::text::fmt_uah;
use crate::model::catalogs::fixed_asset::validate::is_short_life;
use crate::model::catalogs::fixed_asset::{
    residual_error, residual_problem, tax_term_problem, term_error,
};
use crate::model::choice::{AssetState, asset_choices};
use crate::model::groups::MNMA_HALF_SHARE;
use crate::model::groups::Threshold;
use crate::model::norms;
use crate::queries::state;
use crate::registers::{InUseAttrs, InUseRecord, TaxOp, TaxRecord};

engine::document_kind!(
    /// «Введення в експлуатацію необоротних активів».
    pub AssetCommissioning = "assets.commissioning"
);
engine::typed_document!(
    AssetCommissioning => header = CommissioningHeader, tables = CommissioningTables, totals = CostTotal
);

/// Code of the document type.
pub const COMMISSIONING: &str = AssetCommissioning::CODE;

/// The header of «Введення в експлуатацію»: where the asset is used and who is responsible for it
/// (the forms ОЗ-1, НА-1). Both are references: the division of the organization and an employee
/// working on the date (`engine::people::mvo`). They are the first location of the asset (the
/// register of the location of non-current assets starts from them).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CommissioningHeader {
    /// A division of the document's organization (the catalog is per organization).
    #[field(label = "Місце експлуатації (підрозділ)")]
    pub location: Option<Ref<Division>>,
    #[field(label = "Матеріально відповідальна особа", meta = engine::people::mvo)]
    pub responsible: Option<Ref<Employee>>,
}

/// A row: the asset put into use and its initial cost (computed).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct CommissioningLine {
    #[field(
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::New],
            "Необоротний актив «{value}» уже введено в експлуатацію, утримується для продажу або вибув",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(
        label = "Первісна вартість",
        read_only,
        hint = "Залишок капітальних інвестицій (152 / 153 / 154) за об'єктом"
    )]
    pub cost: Option<Amount>,
}

/// The table parts of «Введення в експлуатацію».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct CommissioningTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<CommissioningLine>,
}

/// The total of a document of the module (not shown under the form): the cost, the residual
/// value or the improvement of its rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct CostTotal {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

impl DocumentType for AssetCommissioning {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            COMMISSIONING,
            "Введення в експлуатацію необоротних активів",
            "Введення в експлуатацію необоротних активів",)
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[InUseRecord::CODE, TaxRecord::CODE])
        .number_prefix("ВЕ-")
        .based_on_type::<AssetReceipt>()
        // The asset put into operation is the one received, so it cannot be put into operation
        // before the receipt brought it onto 15x (П(С)БО 7 п. 8, 9).
        .base_date(BaseDate::consumes("вводять в експлуатацію об'єкт, отриманий цим документом"))
        // An asset document has no side (counterparty, employee): the receipt fills the assets, the
        // forms ОЗ-1, НА-1 name it as «Підстава».
        .base_side_none("an asset document has no side (counterparty, employee): the receipt only fills the assets and is named as «Підстава» of the forms")
        .header_of::<CommissioningHeader>()
        .tables_of::<CommissioningTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let org = doc.org;
        let f = CommissioningLine::F;
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(CommissioningTables::F.assets.name()) {
            let cost = match draft_card(ctx, row.read(f.asset)?)? {
                Some(card) => state::balances(ctx, &org, &card, at)?.capital,
                None => Amount::ZERO,
            };
            row.write(f.cost, cost);
            total += cost;
        }
        doc.totals.write(CostTotal::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let policy = AssetsPolicy::from_policy(&ctx.policy()?)?;
        let threshold = policy.threshold_on(ctx, doc.date)?;
        let half = MNMA_HALF_SHARE.on(ctx, doc.date)?;
        let chart = ctx.chart()?;
        let asset_field = CommissioningLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(CommissioningTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if usage.in_use {
                let when = usage
                    .commissioned_on
                    .map(|d| format!(" {}", kernel::format_date_ua(d)))
                    // saturate: the text of a message: a blank part is left out
                    .unwrap_or_default();
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} уже введено в експлуатацію{when}; витрати на поліпшення включіть до первісної вартості документом «Поліпшення (модернізація) необоротних активів»",
                        card.title()
                    ),
                ));
            }
            if let Some((on, _)) = usage.held_for_sale {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} з {} утримується для продажу; повернення до експлуатації не підтримується — скасуйте проведення документа переведення",
                        card.title(),
                        kernel::format_date_ua(on)
                    ),
                ));
            }
            let b = state::balances(ctx, &org, &card, ctx.at())?;
            let cost = b.capital;
            if !cost.is_positive() {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "на рахунку {} немає вартості {}. Спершу проведіть «Надходження необоротних активів»",
                        card.class.capital_account,
                        card.title()
                    ),
                ));
            }
            match card.class.threshold {
                Threshold::Above if cost <= threshold => {
                    return Err(row_error(
                        i,
                        asset_field,
                        format!(
                            "первісна вартість {} ({}) не перевищує вартісної межі {} з облікової політики; облікуйте об'єкт як МНМА на рахунку 112",
                            card.title(),
                            fmt_uah(cost),
                            fmt_uah(threshold)
                        ),
                    ));
                }
                Threshold::NotAbove if cost > threshold => {
                    return Err(row_error(
                        i,
                        asset_field,
                        format!(
                            "первісна вартість {} ({}) перевищує вартісну межу МНМА {} з облікової політики; облікуйте об'єкт як основний засіб (рахунки 103–109)",
                            card.title(),
                            fmt_uah(cost),
                            fmt_uah(threshold)
                        ),
                    ));
                }
                // Within the threshold of its class, or a class without one.
                Threshold::Above | Threshold::NotAbove | Threshold::None => {}
            }
            // The tax group by the cost on the date of commissioning: a fixed asset of пп. 14.1.138
            // and the row of group 4 for computers (пп. 138.3.3).
            if let Some(problem) = tax_group_cost_problem(ctx, &card, cost, doc.date)? {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{}: {problem}. Змініть податкову групу в картці",
                        card.title()
                    ),
                ));
            }
            // The production method in tax accounting is allowed only for a depreciation that
            // starts after the switch `assets.tax_production_method` (ПКУ пп. 138.3.1 абз. 1); the
            // depreciation starts on the day after the commissioning (НП(С)БО 7 п. 29 абз. 3).
            if card.tax_method == Method::Production && !card.tax_one_off() {
                let start = norms::production_start(doc.date);
                if let Some(problem) = norms::tax_production_problem(ctx, start)? {
                    return Err(row_error(
                        i,
                        asset_field,
                        format!(
                            "{}: {problem}; амортизація цього об'єкта починається {} — оберіть у картці інший податковий метод. Перехід наявних об'єктів на виробничий метод з II–IV кварталу 2020 року (п. 52 підрозд. 4 розд. XX ПКУ) програма не веде",
                            card.title(),
                            kernel::format_date_ua(start)
                        ),
                    ));
                }
            }
            // The tax useful life must be lawful (ПКУ пп. 138.3.3: the accounting one, not less
            // than the minimum of the group in force on the date of commissioning; п. 138.3.4). It
            // is checked here because the card was checked on the day it was saved.
            if let Some(problem) = tax_term_problem(ctx, &card, doc.date)? {
                return Err(row_error(
                    i,
                    asset_field,
                    term_error(&card, &problem, doc.date),
                ));
            }
            // The tax residual value is the accounting one (ПКУ пп. 138.3.1): the card fills it, a
            // card written before the rule may keep another.
            if let Some(problem) = residual_problem(&card) {
                return Err(row_error(i, asset_field, residual_error(&card, &problem)));
            }
            // A fixed asset serves more than one year (НП(С)БО 7 п. 4): the card refuses such a
            // term, a card written before the rule may keep it.
            if card.history.is_empty()
                && is_short_life(card.account.code(), i64::from(card.life.get()))
            {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{}: строк корисного використання {} міс. не перевищує року — це не основний засіб (НП(С)БО 7 п. 4, пп. 14.1.138 ПКУ), а малоцінний та швидкозношуваний предмет (рахунок 22). Змініть строк у картці",
                        card.title(),
                        card.life
                    ),
                ));
            }
            if card.residual > cost || card.tax_residual > cost {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "ліквідаційна вартість {} перевищує первісну вартість {}",
                        card.title(),
                        fmt_uah(cost)
                    ),
                ));
            }
            set.entry(
                GlEntry::between(
                    card.account.clone(),
                    card.class.capital_account.account(),
                    cost,
                )
                .dr_subs([card.id])
                .cr_subs([card.id])
                .content(format!("Введення в експлуатацію {}", card.title())),
            );
            set.movement(InUseAttrs::receipt(card.id, doc.date));
            set.movement(TaxRecord::cost(card.id, TaxOp::Commissioning, cost).receipt());
            // 100 % or 50 % by the policy in force on the date of the document (НП(С)БО 7 п. 27
            // абз. 2). A change of the method applies from the month after the decision, and the
            // wear of earlier commissionings is not recalculated (НП(С)БО 7 п. 28; a change of an
            // accounting estimate: НП(С)БО 6 п. 6–8, п. 14); the rule `assets.mnma_policy` checks
            // that reposting reproduces it. The tax register of the groups 10, 11 follows the same
            // method.
            let accounting_first = if card.accounting_one_off() {
                one_off_first(cost, policy.mnma_method, half)
            } else {
                Amount::ZERO
            };
            let tax_first = if card.tax_one_off() {
                one_off_first(cost, policy.mnma_method, half)
            } else {
                Amount::ZERO
            };
            if !(accounting_first.is_zero() && tax_first.is_zero()) {
                let what = match policy.mnma_method {
                    MnmaMethod::Full => "100% вартості",
                    MnmaMethod::Half => "50% вартості при введенні в експлуатацію",
                };
                push_accrual(
                    &mut set,
                    &chart,
                    &card,
                    &depreciation_address(ctx, &card, Period::of(doc.date))?,
                    accounting_first,
                    tax_first,
                    &format!("Амортизація {} ({what})", card.title()),
                );
            }
        }
        Ok(set)
    }
}

/// Registers the print forms of the document: ОЗ-1 for the tangible assets, НА-1 for the
/// intangible ones.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::oz1::Oz1).print_form(print::na1::Na1);
}

/// «Введення в експлуатацію необоротних активів» на підставі a document of the module: the assets of
/// its rows, each once (`engine::typed::FromBasis`).
impl<B> FromBasis<B> for AssetCommissioning
where
    B: AssetSource + Basis<Read = DocDraft<B>>,
{
    fn from_basis(
        basis: &DocDraft<B>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let (org, date) = (doc.org, doc.date);
        let left = taken.rest(|_| {
            // Not in use yet: the posting refuses an asset already commissioned.
            super::common::assets_left(ctx, &org, basis, date, |usage| !usage.in_use)
        })?;
        let rows = doc.rows_mut(CommissioningTables::F.assets.name());
        for asset in left.get() {
            let asset = *asset;
            let mut r = Row::new();
            r.write(CommissioningLine::F.asset, asset);
            rows.push(r);
        }
        Ok(left.map(|_| ()))
    }
}

/// The invariants of «Введення в експлуатацію необоротних активів» (`engine::typed::DocInvariants`):
/// the rows of assets.
impl DocInvariants for AssetCommissioning {
    type Reading = DocDraft<AssetCommissioning>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let lines = &doc.tables.assets;
        check_rows(lines.iter().map(|l| l.asset), errors);
        Ok(())
    }
}

/// A base document for «на підставі»: the assets put into operation.
impl AssetSource for AssetCommissioning {
    fn row_assets(basis: &DocDraft<Self>) -> Vec<Option<Ref<FixedAsset>>> {
        basis.tables.assets.iter().map(|l| l.asset).collect()
    }
}
