//! «Виробіток необоротних активів»: actual output (products, works, kilometres, machine hours)
//! of assets depreciated by the production method. Register `assets.output`.

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, Kind, NoFields, Ref, RegisterRecord,
    TypedRow,
};

use super::ASSETS;
use super::common::{check_rows, path, row_card, row_error, row_msg};
use crate::domain::method::Method;
use crate::model::catalogs::fixed_asset::DepreciationFields;
use crate::model::choice::{AssetState, asset_choices};
use crate::model::norms;
use crate::queries::state;
use crate::registers::OutputRecord;

engine::document_kind!(
    /// «Виробіток необоротних активів».
    pub AssetOutput = "assets.output"
);
engine::typed_document!(
    AssetOutput => header = NoFields, tables = OutputTables, totals = OutputTotals
);

/// Code of the document type.
pub const OUTPUT: &str = AssetOutput::CODE;

/// An asset in use depreciated by the production method (the card field «Метод амортизації»).
fn output_asset(f: FieldMeta) -> FieldMeta {
    asset_choices(
        f,
        &[AssetState::InUse],
        "Необоротний актив «{value}» не перебуває в експлуатації",
    )
    .choice(
        ChoiceParam::values(DepreciationFields::F.method.name(), &[Method::Production.code()])
            .message("Для «{value}» застосовується метод «{actual}», виробіток вводиться лише для виробничого методу"),
    )
}

/// A row: the output of an asset.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OutputLine {
    #[field(label = "Необоротний актив", meta = output_asset)]
    pub asset: Ref<FixedAsset>,
    #[field(label = "Обсяг продукції (робіт)")]
    pub qty: Qty,
}

/// The table parts of «Виробіток необоротних активів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct OutputTables {
    #[table(label = "Виробіток")]
    pub assets: Vec<OutputLine>,
}

/// The total output (not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct OutputTotals {
    #[field(no_meta)]
    pub qty: Option<Qty>,
}

impl DocumentType for AssetOutput {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            OUTPUT,
            "Виробіток необоротних активів",
            "Виробіток необоротних активів",
        )
        .total_labels(&[("qty", "Обсяг продукції")])
        .moves(&[OutputRecord::CODE])
        .number_prefix("ВР-")
        // The totals are sums of the lines (`engine.document_lines_equal_totals`).
        .lines_total(OutputTotals::F.qty.name(), ASSETS, OutputLine::F.qty.name())
        .tables_of::<OutputTables>()
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let mut total = Qty::ZERO;
        for l in doc.table_draft(OutputTables::F.assets).strict()? {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            total += l.qty.unwrap_or(Qty::ZERO);
        }
        doc.totals.write(OutputTotals::F.qty, total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let asset_field = OutputLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(OutputTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            // Output counts for the production method in either accounting or tax records (the tax
            // one from 23.05.2020, ПКУ пп. 138.3.1 абз. 1).
            if card.method != Method::Production && card.tax_method != Method::Production {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "для {} застосовується метод «{}», виробіток вводиться лише для виробничого методу",
                        card.title(),
                        card.method.label()
                    ),
                ));
            }
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            let (true, Some(commissioned_on)) = (usage.in_use, usage.commissioned_on) else {
                return Err(row_error(
                    i,
                    asset_field,
                    format!("{} не перебуває в експлуатації", card.title()),
                ));
            };
            // НП(С)БО 7 п. 29 абз. 4: there is no depreciation while the asset is under
            // reconstruction or conservation, so its output does not count.
            if let Some(s) = state::suspension(ctx, &org, card.id, ctx.at())? {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} {} {}: амортизація призупинена (НП(С)БО 7 п. 29 абз. 4)",
                        card.title(),
                        crate::documents::asset_state_change::suspended_text(&s.kind),
                        kernel::format_date_ua(s.from)
                    ),
                ));
            }
            // НП(С)БО 7 п. 29 абз. 3: the production method starts on the day after the asset
            // became fit for use, so output of that day and earlier does not count.
            if doc.date <= commissioned_on {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} введено в експлуатацію {}: виробіток для амортизації виробничим методом враховується з наступного дня — {} (НП(С)БО 7 п. 29 абз. 3). Вкажіть дату документа не раніше {}",
                        card.title(),
                        kernel::format_date_ua(commissioned_on),
                        kernel::format_date_ua(norms::production_start(commissioned_on)),
                        kernel::format_date_ua(norms::production_start(commissioned_on))
                    ),
                ));
            }
            set.movement(
                OutputRecord {
                    asset: card.id,
                    qty: line.qty,
                }
                .receipt(),
            );
        }
        Ok(set)
    }
}

/// The invariants of «Виробіток необоротних активів» (`engine::typed::DocInvariants`):
/// the rows of assets, a positive output.
impl DocInvariants for AssetOutput {
    type Reading = DocDraft<AssetOutput>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let lines = &doc.tables.assets;
        check_rows(lines.iter().map(|l| l.asset), errors);
        for (i, l) in lines.iter().enumerate() {
            if !l.qty.is_some_and(|v| v.is_positive()) {
                errors.push(FieldError::new(
                    path(i, OutputLine::F.qty.name()),
                    row_msg(i, "обсяг має бути більшим за нуль"),
                ));
            }
        }
        Ok(())
    }
}
