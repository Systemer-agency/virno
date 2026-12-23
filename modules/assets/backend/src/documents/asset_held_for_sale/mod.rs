//! «Переведення до необоротних активів, утримуваних для продажу» (П(С)БО 27, Наказ 291).
//!
//! Once the decision to sell an asset is taken (the asset is available for sale in its present
//! condition and the sale is highly probable within a year), it is no longer used or depreciated,
//! and the balance sheet shows it in line 1200. For every asset, in this order:
//! 1. depreciation for the month of the reclassification (П(С)БО 7 п. 29: depreciation stops from
//!    the month *after* it), unless switched off in the document;
//! 2. write-off of accumulated depreciation: Dt 131/132/133 Ct 10x/11x/12x;
//! 3. the residual value moves to 286: Dt 286 Ct 10x/11x/12x;
//! 4. `assets.in_use −1`, `assets.held_for_sale +1`.
//!
//! Tax accounting (ПКУ п. 138.1 абз. 4, п. 138.2 абз. 3): the tax cost and the accumulated tax
//! depreciation stay in `assets.tax_depreciation`, frozen, because the closing step depreciates
//! only the assets in use. The register also takes a second amount for the asset, its book residual
//! value moved to 286 (operation `HELD_FOR_SALE`, resource `book`). The differences of the residual
//! value fall in the month of the disposal from 286 («Вибуття необоротних активів»: row 1.1.2 is
//! that book residual value, row 1.2.2 the tax one); the valuation at the balance sheet date
//! («Оцінка утримуваних для продажу», Dt 946 Ct 286 / Dt 286 Ct 719) gives none. The groups 10, 11
//! keep the second half of their tax cost for the disposal. The purpose is the sale or, from
//! 13.11.2024, the distribution to the owners (НП(С)БО 27 у ред. наказу № 478; the switch
//! `assets.held_for_distribution`).

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{
    Basis, DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FieldSet, FromBasis, Kind,
    Ref, Remainder, Taken, TypedRow,
};

use super::common::{
    AssetSource, check_rows, display_bound, draft_card, end_suspension, row_card, row_error,
};
use super::{ASSETS, ASSETS_LABEL, AssetCommissioning, AssetOpening, CostTotal};
use crate::closing::depreciation::accrual::{FinalMonth, accrue_final_month};
use crate::domain::accrual::Balances;
use crate::model::accounts::HELD_ACCOUNT;
use crate::model::choice::{AssetState, asset_choices};
use crate::model::norms;
use crate::queries::state;
use crate::registers::{HeldRecord, InUseRecord, SuspendedRecord, TaxRecord};
use engine::typed::RegisterRecord;
use kernel::BookCost;

engine::document_kind!(
    /// «Переведення до необоротних активів, утримуваних для продажу».
    pub AssetHeldForSale = "assets.held_for_sale"
);
engine::typed_document!(
    AssetHeldForSale => header = HeldForSaleHeader, tables = HeldForSaleTables, totals = CostTotal
);

/// Code of the document type.
pub const HELD_FOR_SALE: &str = AssetHeldForSale::CODE;

/// Why the asset is held (НП(С)БО 27 розд. I п. 4, розд. II п. 1, 9).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HoldPurpose {
    /// Held for sale: valued at the lower of the carrying amount and the net realizable value.
    #[default]
    #[value(code = "SALE", label = "Продаж")]
    Sale,
    /// Held for distribution to the owners (the edition of the order № 478, from 13.11.2024):
    /// valued at the lower of the carrying amount and the fair value less the costs to
    /// distribute.
    #[value(code = "DISTRIBUTION", label = "Розподіл між власниками")]
    Distribution,
}

/// The header: whether the depreciation of the month is accrued, the purpose and the decision.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HeldForSaleHeader {
    /// Blank means yes ([`HeldForSaleHeader::accrues`]).
    #[field(
        label = "Нарахувати амортизацію за місяць переведення",
        default_value(json!(true)),
        hint = "Амортизація припиняється з місяця, наступного за місяцем переведення"
    )]
    pub accrue_depreciation: Option<bool>,
    /// Blank means the sale ([`HoldPurpose::Sale`]).
    #[field(
        label = "Призначення",
        default_value(json!("SALE")),
        hint = "Розподіл між власниками — з 13.11.2024"
    )]
    pub purpose: Option<HoldPurpose>,
    #[field(
        label = "Підстава (рішення про продаж)",
        hint = "Наприклад, наказ керівника про продаж об'єкта"
    )]
    pub reason: Option<String>,
}

/// A row: the asset reclassified and its balances before the document (computed).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct HeldForSaleLine {
    #[field(
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::InUse],
            "Необоротний актив «{value}» не перебуває в експлуатації (не введений або вже вибув)",
        )
    )]
    pub asset: Ref<FixedAsset>,
    #[field(label = "Первісна вартість", read_only)]
    pub cost: Option<Amount>,
    #[field(label = "Знос", read_only)]
    pub accumulated: Option<Amount>,
    #[field(
        label = "Залишкова вартість",
        read_only,
        hint = "Переноситься на рахунок 286"
    )]
    pub residual: Option<Amount>,
}

/// The table parts of «Переведення до утримуваних для продажу».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct HeldForSaleTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<HeldForSaleLine>,
}

impl DocumentType for AssetHeldForSale {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            HELD_FOR_SALE,
            "Переведення до утримуваних для продажу",
            "Переведення до утримуваних для продажу",)
.total_labels(&[engine::meta::total_labels::TOTAL]).moves(&[InUseRecord::CODE, HeldRecord::CODE, TaxRecord::CODE, SuspendedRecord::CODE])
        .number_prefix("УП-")
        // The totals are sums of the lines (`engine.document_lines_equal_totals`).
        .lines_total(CostTotal::F.total.name(), ASSETS, HeldForSaleLine::F.residual.name())
        .based_on_type::<AssetCommissioning>()
        .based_on_type::<AssetOpening>()
        // An asset is held for sale after it is in operation.
        .base_date(BaseDate::consumes("переводять до утримуваних для продажу об'єкт, введений в експлуатацію цим документом"))
        // An asset document has no side; the base fills the assets.
        .base_side_none("an asset document has no side (counterparty, employee): the base only fills the assets")
        .header_of::<HeldForSaleHeader>()
        .tables_of::<HeldForSaleTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let at = display_bound(doc);
        let org = doc.org;
        let f = HeldForSaleLine::F;
        let mut total = Amount::ZERO;
        for row in doc.rows_mut(HeldForSaleTables::F.assets.name()) {
            let b = match draft_card(ctx, row.read(f.asset)?)? {
                Some(card) => state::balances(ctx, &org, &card, at)?,
                None => Balances::default(),
            };
            row.write(f.cost, b.cost);
            row.write(f.accumulated, b.accumulated);
            row.write(f.residual, b.book_value());
            total += b.book_value();
        }
        doc.totals.write(CostTotal::F.total, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let period = Period::of(doc.date);
        let h = HeldForSaleHeader::read(&doc.header)?;
        let accrue = h.accrue_depreciation != Some(false);
        // НП(С)БО 27 у ред. наказу № 478: the category of the assets held for distribution to the
        // owners exists from the day of the switch `assets.held_for_distribution`
        if h.purpose == Some(HoldPurpose::Distribution)
            && !norms::HELD_FOR_DISTRIBUTION.in_force(ctx, doc.date)?
        {
            let since = norms::HELD_FOR_DISTRIBUTION
                .versions(ctx)?
                .into_iter()
                .filter(|v| v.status.applies() && v.value.trim() == "1" && v.valid_from > doc.date)
                .map(|v| v.valid_from)
                .min();
            return Err(Error::field(
                HeldForSaleHeader::F.purpose.name(),
                match since {
                    Some(from) => format!(
                        "Утримувані для розподілу між власниками визнаються з {} (НП(С)БО 27 у ред. наказу Мінфіну № 478)",
                        kernel::format_date_ua(from)
                    ),
                    None => format!(
                        "Утримувані для розподілу між власниками на {} не визнаються (норма «{}» не діє)",
                        kernel::format_date_ua(doc.date),
                        norms::HELD_FOR_DISTRIBUTION.code()
                    ),
                },
            ));
        }
        let asset_field = HeldForSaleLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(HeldForSaleTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if let Some((on, _)) = usage.held_for_sale {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} уже переведено до утримуваних для продажу {}",
                        card.title(),
                        kernel::format_date_ua(on)
                    ),
                ));
            }
            let (true, Some(commissioned_on)) = (usage.in_use, usage.commissioned_on) else {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} не перебуває в експлуатації (не введений або вже вибув)",
                        card.title()
                    ),
                ));
            };
            let mut b = state::balances(ctx, &org, &card, ctx.at())?;
            if accrue && !card.fully_one_off() {
                accrue_final_month(
                    ctx,
                    (&org, ctx.at()),
                    &mut set,
                    &card,
                    FinalMonth {
                        period,
                        commissioned_on,
                        note: "місяць переведення до утримуваних для продажу",
                    },
                    &mut b,
                )?;
            }
            set.entry(
                GlEntry::between(
                    card.class.depreciation_account.account(),
                    card.account.clone(),
                    b.accumulated,
                )
                .dr_subs([card.id])
                .cr_subs([card.id])
                .content(format!(
                    "Списання зносу: переведення до утримуваних для продажу {}",
                    card.title()
                )),
            );
            set.entry(
                GlEntry::between(HELD_ACCOUNT.account(), card.account.clone(), b.book_value())
                    .dr_subs([card.id])
                    .cr_subs([card.id])
                    .content(format!(
                        "Переведення до утримуваних для продажу {}",
                        card.title()
                    )),
            );
            end_suspension(ctx, &org, card.id, ctx.at(), &mut set)?;
            set.movement(InUseRecord::one(card.id).expense());
            set.movement(HeldRecord::one(card.id).receipt());
            // The tax residual value is not written off: it waits in the register for the disposal
            // from 286 (п. 138.2 абз. 3 ПКУ, «у разі ліквідації або продажу»). The book residual
            // value moved to 286 (row 1.1.2 of that month, п. 138.1 абз. 4) waits with it: the
            // valuation of 286 changes the balance of 286, not this amount.
            let book = b.book_value();
            if !book.is_zero() {
                set.movement(TaxRecord::held(card.id, BookCost::new(book)).receipt());
            }
        }
        Ok(set)
    }
}

/// «Переведення до утримуваних для продажу» на підставі a document of the module: the assets of
/// its rows, each once (`engine::typed::FromBasis`).
impl<B> FromBasis<B> for AssetHeldForSale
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
            // In use and not held for sale yet: the posting refuses an asset already reclassified.
            super::common::assets_left(ctx, &org, basis, date, |usage| {
                usage.in_use && usage.held_for_sale.is_none()
            })
        })?;
        let rows = doc.rows_mut(HeldForSaleTables::F.assets.name());
        for asset in left.get() {
            let asset = *asset;
            let mut r = Row::new();
            r.write(HeldForSaleLine::F.asset, asset);
            rows.push(r);
        }
        Ok(left.map(|_| ()))
    }
}

/// The invariants of «Переведення до утримуваних для продажу» (`engine::typed::DocInvariants`):
/// the rows of assets.
impl DocInvariants for AssetHeldForSale {
    type Reading = DocDraft<AssetHeldForSale>;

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

/// A base document for «на підставі»: the assets held for sale.
impl AssetSource for AssetHeldForSale {
    fn row_assets(basis: &DocDraft<Self>) -> Vec<Option<Ref<FixedAsset>>> {
        basis.tables.assets.iter().map(|l| l.asset).collect()
    }
}
