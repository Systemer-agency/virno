//! «Поліпшення (модернізація) необоротних активів»: increases the initial cost of an asset in use
//! by the capital investments collected on 152/153/154 after its commissioning (modernization,
//! modification, completion, additional equipment, reconstruction).
//!
//! Under П(С)БО 7 «Основні засоби», п. 14, the initial cost grows by the costs of an improvement
//! that increases the future economic benefits expected from the asset; the costs of keeping it in
//! working order are expenses (П(С)БО 7 п. 15). The costs come to the capital investments account
//! of the asset: works and materials of contractors by «Надходження необоротних активів» (Dt 152 Ct
//! 631), materials from own stock by «Списання товарів», wages and ЄСВ by a manual operation (Dt
//! 152 Ct 66, 65). For every asset:
//! * Dt 10x/11x/12x Ct 152/153/154: the whole balance of capital investments of the asset;
//! * the tax cost increases by the same amount (ПКУ пп. 138.3.1: tax depreciation follows the
//!   national standards; П(С)БО 7 п. 14: the costs of an improvement increase the original cost of
//!   the asset), in `assets.tax_depreciation`, operation `improvement`;
//! * a low-value asset (111, 112, tax groups 10, 11) is depreciated by the one-off method of the
//!   policy (`mnmaMethod`, also for the tax register of the groups 10, 11): 100 % or 50 % of the
//!   improvement now (the rest of 50/50 at disposal).
//!
//! An asset put to a reconstruction («Зміна стану необоротного активу») is fit for use again: the
//! document ends the suspension of its depreciation (`assets.suspended −1`).
//!
//! From the next month the depreciation continues from the new carrying amount over the rest of the
//! useful life (see [`crate::domain::estimates`]). A longer useful life after the improvement is
//! set in the card and applies from the first month not depreciated yet.

pub mod print {
    pub mod oz2;
}

use crate::domain::method::MnmaMethod;
use crate::model::policy::AssetsPolicy;
use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{
    Basis, DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FromBasis, Kind, Ref,
    RegisterRecord, Remainder, Taken, TypedRow,
};

use super::common::{
    AssetSource, check_rows, display_bound, draft_card, end_suspension, row_card, row_error,
    source_assets,
};
use super::{ASSETS_LABEL, AssetCommissioning, AssetOpening, AssetReceipt, CostTotal};
use crate::closing::depreciation::accrual::{depreciation_address, push_accrual};
use crate::domain::accrual::{Balances, one_off_first};
use crate::model::choice::{AssetState, asset_choices};
use crate::model::groups::MNMA_HALF_SHARE;
use crate::queries::state;
use crate::registers::{SuspendedRecord, TaxOp, TaxRecord};

engine::document_kind!(
    /// «Поліпшення (модернізація) необоротних активів».
    pub AssetImprovement = "assets.improvement"
);
engine::typed_document!(
    AssetImprovement => header = ImprovementHeader, tables = ImprovementTables, totals = CostTotal
);

/// Code of the document type.
pub const IMPROVEMENT: &str = AssetImprovement::CODE;

/// Kind of improvement (П(С)БО 7 п. 14).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImprovementKind {
    #[value(code = "MODERNIZATION", label = "Модернізація")]
    Modernization,
    #[value(code = "MODIFICATION", label = "Модифікація")]
    Modification,
    #[value(code = "COMPLETION", label = "Добудова, дообладнання")]
    Completion,
    #[value(code = "RECONSTRUCTION", label = "Реконструкція")]
    Reconstruction,
}

/// The header: the kind of the improvement and its basis.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ImprovementHeader {
    #[field(
        label = "Вид поліпшення",
        default_value(json!(ImprovementKind::Modernization.code()))
    )]
    pub kind: ImprovementKind,
    #[field(
        label = "Підстава",
        hint = "Наприклад, наказ про модернізацію, договір підряду, акт виконаних робіт"
    )]
    pub reason: Option<String>,
}

/// A row: the asset improved, the capital investments and its cost before and after (computed).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ImprovementLine {
    #[field(
        key,
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::InUse],
            "Необоротний актив «{value}» не перебуває в експлуатації: поліпшують лише об'єкти, введені в експлуатацію",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(
        label = "Сума поліпшення",
        read_only,
        hint = "Залишок капітальних інвестицій (152 / 153 / 154) за об'єктом"
    )]
    pub amount: Option<Amount>,
    #[field(label = "Первісна вартість до поліпшення", read_only)]
    pub cost_before: Option<Amount>,
    #[field(label = "Первісна вартість після поліпшення", read_only)]
    pub cost_after: Option<Amount>,
}

/// The table parts of «Поліпшення (модернізація) необоротних активів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ImprovementTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<ImprovementLine>,
}

impl DocumentType for AssetImprovement {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            IMPROVEMENT,
            "Поліпшення (модернізація) необоротних активів",
            "Поліпшення (модернізація) необоротних активів",)
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[TaxRecord::CODE, SuspendedRecord::CODE])
        .number_prefix("ПНА-")
        .based_on_type::<AssetReceipt>()
        .based_on_type::<AssetCommissioning>()
        .based_on_type::<AssetOpening>()
        // The improvement increases an asset that the base document brought in (the works received,
        // the asset in operation), so it cannot come before it (П(С)БО 7 п. 14).
        .base_date(BaseDate::consumes("поліпшують об'єкт (роботи), що з'явився в обліку цим документом"))
        // An asset document has no side; the base fills the assets.
        .base_side_none("an asset document has no side (counterparty, employee): the base only fills the assets")
        .header_of::<ImprovementHeader>()
        .tables_of::<ImprovementTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let org = doc.org;
        let f = ImprovementLine::F;
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(ImprovementTables::F.assets.name()) {
            let b = match draft_card(ctx, row.read(f.asset)?)? {
                Some(card) => state::balances(ctx, &org, &card, at)?,
                None => Balances::default(),
            };
            row.write(f.amount, b.capital);
            row.write(f.cost_before, b.cost);
            row.write(f.cost_after, b.cost + b.capital);
            total += b.capital;
        }
        doc.totals.write(CostTotal::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let policy = AssetsPolicy::from_policy(&ctx.policy()?)?;
        let half = MNMA_HALF_SHARE.on(ctx, doc.date)?;
        let chart = ctx.chart()?;
        let asset_field = ImprovementLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(ImprovementTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if !usage.in_use {
                let why = if usage.held_for_sale.is_some() {
                    "утримується для продажу: поліпшення таких об'єктів не обліковується (НП(С)БО 27)"
                } else if usage.disposed.is_some() {
                    "уже вибув"
                } else {
                    "ще не введений в експлуатацію: капітальні інвестиції включаються до первісної вартості документом «Введення в експлуатацію»"
                };
                return Err(row_error(i, asset_field, format!("{} {why}", card.title())));
            }
            let b = state::balances(ctx, &org, &card, ctx.at())?;
            let amount = b.capital;
            if !amount.is_positive() {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "на рахунку {} немає капітальних інвестицій за {}. Спершу відобразіть витрати на поліпшення: «Надходження необоротних активів» від підрядника або ручна операція Дт {} Кт 20, 66, 65",
                        card.class.capital_account,
                        card.title(),
                        card.class.capital_account
                    ),
                ));
            }
            set.entry(
                GlEntry::between(
                    card.account.clone(),
                    card.class.capital_account.account(),
                    amount,
                )
                .dr_subs([card.id])
                .cr_subs([card.id])
                .content(format!(
                    "Поліпшення (збільшення первісної вартості) {}",
                    card.title()
                )),
            );
            set.movement(TaxRecord::cost(card.id, TaxOp::Improvement, amount).receipt());
            // A reconstruction (modernization …) is complete: the asset is fit for use again, and
            // the depreciation resumes from the next month (НП(С)БО 7 п. 29 абз. 3).
            end_suspension(ctx, &org, card.id, ctx.at(), &mut set)?;
            let accounting = if card.accounting_one_off() {
                one_off_first(amount, policy.mnma_method, half)
            } else {
                Amount::ZERO
            };
            // The tax register of the groups 10, 11 follows the accounting method.
            let tax = if card.tax_one_off() {
                one_off_first(amount, policy.mnma_method, half)
            } else {
                Amount::ZERO
            };
            if !(accounting.is_zero() && tax.is_zero()) {
                let what = match policy.mnma_method {
                    MnmaMethod::Full => "100% суми поліпшення",
                    MnmaMethod::Half => "50% суми поліпшення",
                };
                push_accrual(
                    &mut set,
                    &chart,
                    &card,
                    &depreciation_address(ctx, &card, Period::of(doc.date))?,
                    accounting,
                    tax,
                    &format!("Амортизація {} ({what})", card.title()),
                );
            }
        }
        Ok(set)
    }
}

/// Kinds of improvement (П(С)БО 7 п. 14).
pub const KINDS: &[(&str, &str)] = ImprovementKind::OPTIONS;

/// Label of a kind («Поліпшення» if blank).
pub fn kind_label(kind: Option<ImprovementKind>) -> &'static str {
    // saturate: a draft with a blank kind reads as the general «Поліпшення»
    kind.map_or("Поліпшення", ImprovementKind::label)
}

/// Registers the print form of the document: ОЗ-2.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::oz2::Oz2);
}

/// «Поліпшення (модернізація) необоротних активів» на підставі a document of the module: the assets of
/// its rows, each once (`engine::typed::FromBasis`).
impl<B> FromBasis<B> for AssetImprovement
where
    B: AssetSource + Basis<Read = DocDraft<B>>,
{
    fn from_basis(
        basis: &DocDraft<B>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let rows = doc.rows_mut(ImprovementTables::F.assets.name());
        for asset in source_assets(basis) {
            let mut r = Row::new();
            r.write(ImprovementLine::F.asset, asset);
            rows.push(r);
        }
        Ok(taken.whole())
    }
}

/// The invariants of «Поліпшення (модернізація) необоротних активів» (`engine::typed::DocInvariants`):
/// the rows of assets.
impl DocInvariants for AssetImprovement {
    type Reading = DocDraft<AssetImprovement>;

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
