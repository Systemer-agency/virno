//! «Зміна стану необоротного активу» pauses the depreciation of an asset in use while it is not
//! used (taken out for reconstruction, modernization, completion, additional equipment or
//! conservation) and returns it to use.
//!
//! НП(С)БО 7 «Основні засоби», п. 29 абз. 4: «Нарахування амортизації припиняється, починаючи з
//! місяця, наступного за місяцем … переведення його на реконструкцію, модернізацію, добудову,
//! дообладнання, консервацію»; under абз. 3 the depreciation starts again from the month after the
//! month in which the asset became fit for use. Tax depreciation follows the national standards
//! (ПКУ пп. 138.3.1 абз. 1), and абз. 3 names conservation itself (Закон № 466-IX, from 08.08.2020
//! Закон № 786-IX), so it stops together with the accounting one.
//!
//! The document has no entries: the asset stays on its account (10x / 11x / 12x) and in
//! `assets.in_use`, and the document moves the register `assets.suspended` (+1 on taking it for
//! reconstruction or conservation, −1 on its return). Reconstruction costs are collected on 152,
//! and «Поліпшення (модернізація) необоротних активів» returns the asset to use (it closes the
//! suspension itself). Conservation ends with the return entered by this document. Months of the
//! pause are not months of use: the remaining useful life after it is the useful life less the
//! months depreciated (НП(С)БО 7 п. 4).

pub mod print {
    pub mod state_change_act;
}

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FieldSet, Kind, NoFields, Ref,
    RegisterRecord, Remainder, Taken, TypedRow,
};

use super::common::{check_rows, row_card, row_error};
use super::{ASSETS_LABEL, AssetCommissioning, AssetOpening};
use crate::model::choice::{AssetState, asset_choices};
use crate::queries::state;
use crate::registers::{SuspendedAttrs, SuspendedRecord};

engine::document_kind!(
    /// «Зміна стану необоротного активу».
    pub AssetStateChange = "assets.state_change"
);
engine::typed_document!(
    AssetStateChange => header = StateChangeHeader, tables = StateChangeTables, totals = NoFields
);

/// Code of the document type.
pub const STATE_CHANGE: &str = AssetStateChange::CODE;

/// What happens to the assets of the document (НП(С)БО 7 п. 29 абз. 3, 4).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateChangeKind {
    /// Put to a reconstruction, modernization, completion, additional equipment: the costs come
    /// to 152, «Поліпшення (модернізація)» returns the asset to use.
    #[value(
        code = "RECONSTRUCTION",
        label = "Переведення на реконструкцію, модернізацію, добудову, дообладнання"
    )]
    Reconstruction,
    /// Put to a conservation (ПКУ пп. 138.3.1 абз. 3).
    #[value(code = "CONSERVATION", label = "Консервація")]
    Conservation,
    /// Fit for use again: the end of a conservation, or of a reconstruction without costs to
    /// capitalize.
    #[value(code = "RETURN", label = "Повернення в експлуатацію (розконсервація)")]
    Return,
}

impl StateChangeKind {
    /// Whether the kind suspends the depreciation (a reconstruction, a conservation).
    pub fn suspends(self) -> bool {
        match self {
            StateChangeKind::Reconstruction | StateChangeKind::Conservation => true,
            StateChangeKind::Return => false,
        }
    }
}

/// «переведено на реконструкцію (модернізацію …)» / «законсервовано» of the messages, by the code of
/// the kind a suspension keeps (`assets.suspended`).
pub fn suspended_text(kind: &str) -> &'static str {
    match StateChangeKind::parse(kind) {
        Some(StateChangeKind::Conservation) => "законсервовано",
        Some(StateChangeKind::Reconstruction | StateChangeKind::Return) | None => {
            "переведено на реконструкцію (модернізацію, добудову, дообладнання)"
        }
    }
}

/// The header: the kind and the basis (an order of the head).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StateChangeHeader {
    #[field(label = "Вид")]
    pub kind: StateChangeKind,
    #[field(label = "Підстава", hint = "Наказ керівника")]
    pub reason: Option<String>,
}

/// A row: the asset.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StateChangeLine {
    #[field(
        label = "Необоротний актив",
        meta = |f| asset_choices(
            f,
            &[AssetState::InUse],
            "Необоротний актив «{value}» не перебуває в експлуатації (не введений або вже вибув)",
        )
    )]
    pub asset: Ref<FixedAsset>,
}

/// The table parts of «Зміна стану необоротного активу».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct StateChangeTables {
    #[table(label = ASSETS_LABEL)]
    pub assets: Vec<StateChangeLine>,
}

impl DocumentType for AssetStateChange {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            STATE_CHANGE,
            "Зміна стану необоротного активу",
            "Зміна стану необоротних активів",
        )
        .moves(&[SuspendedRecord::CODE])
        .number_prefix("ЗС-")
        .based_on_type::<AssetCommissioning>()
        .based_on_type::<AssetOpening>()
        .base_date(BaseDate::consumes(
            "змінюють стан об'єкта, введеного в експлуатацію цим документом",
        ))
        .base_side_none(
            "an asset document has no side (counterparty, employee): the base only fills the assets",
        )
        .header_of::<StateChangeHeader>()
        .tables_of::<StateChangeTables>()
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let org = ctx.org();
        let h = StateChangeHeader::read(&doc.header)?;
        let asset_field = StateChangeLine::F.asset.name();
        let mut set = MovementSet::new();
        for (i, line) in doc.table(StateChangeTables::F.assets)?.iter().enumerate() {
            let card = row_card(ctx, &org, i, line.asset)?;
            let usage = state::usage(ctx, &org, card.id, ctx.at())?;
            if !usage.in_use {
                return Err(row_error(
                    i,
                    asset_field,
                    format!(
                        "{} не перебуває в експлуатації (не введений, утримується для продажу або вже вибув)",
                        card.title()
                    ),
                ));
            }
            let suspended = state::suspension(ctx, &org, card.id, ctx.at())?;
            match (h.kind.suspends(), suspended) {
                (true, None) => {
                    set.movement(SuspendedAttrs::receipt(card.id, h.kind.code()));
                }
                (true, Some(s)) => {
                    return Err(row_error(
                        i,
                        asset_field,
                        format!(
                            "{} уже {} {}: амортизацію призупинено",
                            card.title(),
                            suspended_text(&s.kind),
                            kernel::format_date_ua(s.from)
                        ),
                    ));
                }
                (false, Some(_)) => {
                    set.movement(SuspendedRecord::one(card.id).expense());
                }
                (false, None) => {
                    return Err(row_error(
                        i,
                        asset_field,
                        format!(
                            "{} не переведено на реконструкцію чи консервацію: повертати в експлуатацію нічого",
                            card.title()
                        ),
                    ));
                }
            }
        }
        Ok(set)
    }
}

/// «Зміна стану необоротного активу» на підставі a document that put the assets into use: the
/// assets of its rows, each once (`engine::typed::FromBasis`).
impl<B> engine::typed::FromBasis<B> for AssetStateChange
where
    B: super::common::AssetSource + engine::typed::Basis<Read = DocDraft<B>>,
{
    fn from_basis(
        basis: &DocDraft<B>,
        taken: &Taken,
        _r: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let rows = doc.rows_mut(StateChangeTables::F.assets.name());
        for asset in super::common::source_assets(basis) {
            let mut r = Row::new();
            r.write(StateChangeLine::F.asset, asset);
            rows.push(r);
        }
        Ok(taken.whole())
    }
}

/// The invariants of «Зміна стану необоротного активу» (`engine::typed::DocInvariants`): the rows
/// of assets.
impl DocInvariants for AssetStateChange {
    type Reading = DocDraft<AssetStateChange>;

    fn check_reads(
        doc: &Self::Reading,
        _r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        check_rows(doc.tables.assets.iter().map(|l| l.asset), errors);
        Ok(())
    }
}

/// Registers the print form of the document.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::state_change_act::StateChangeAct);
}
