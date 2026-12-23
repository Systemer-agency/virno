//! Report `assets.card` «Картка необоротного активу»: the history of one asset on a date
//! (commissioning, depreciation, improvements, reclassification to held for sale, disposal) with
//! the initial cost, the accumulated depreciation and the carrying amount after every operation
//! ([`crate::queries::history`]). Its print form is the inventory card ОЗ-6 (НА-2 for an intangible
//! asset).

pub mod print {
    pub mod asset_card;
}

use engine::assets::FixedAsset;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, TypedRow};

use super::read_params;
use crate::model::AssetCard;
use crate::queries::history;

/// The parameters of «Картка необоротного активу».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AssetCardParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Необоротний актив")]
    pub asset: Ref<FixedAsset>,
    #[field(label = "На дату")]
    pub date: Date,
}

/// The columns of one line of the asset history (the row builders write the cells: an amount column
/// is blank for zero).
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct CardLine {
    #[column(label = "Дата")]
    pub date: Date,
    #[column(label = "Документ")]
    pub document: String,
    #[column(label = "Операція")]
    pub operation: String,
    #[column(label = "Первісна вартість (зміна)")]
    pub cost: Amount,
    #[column(label = "Знос (зміна)")]
    pub depreciation: Amount,
    #[column(label = "Залишкова вартість")]
    pub book_value: Amount,
    #[column(label = "Амортизація (податковий облік, зміна)")]
    pub tax: Amount,
}

/// Code of the report «Картка необоротного активу».
pub const ASSET_CARD: &str = "assets.card";

/// Картка необоротного активу на дату: рух об'єкта (введення, амортизація, переведення до
/// утримуваних для продажу, вибуття) з первісною вартістю, зносом і залишковою вартістю після
/// кожної операції. Друкується як «Інвентарна картка обліку основних засобів» (ОЗ-6).
pub struct AssetCardReport;

impl Report for AssetCardReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(ASSET_CARD, "Картка необоротного активу")
            .params(AssetCardParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: AssetCardParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let card = AssetCard::load(ctx, &org, p.asset)?;
        let lines = history::history(ctx, &org, &card, date)?;
        let mut result = ReportResult::new(
            "Картка необоротного активу",
            format!("{} на {}", card.title(), kernel::format_date_ua(date)),
            CardLine::columns(),
        );
        let c = CardLine::F;
        for l in &lines {
            let drill = Drill::document(l.recorder);
            result.rows.push(
                ReportRow::new(0)
                    .cell(c.date.name(), l.date)
                    .cell(c.document.name(), &l.title)
                    .cell(c.operation.name(), &l.operation)
                    .amount(c.cost.name(), l.cost)
                    .amount(c.depreciation.name(), l.depreciation)
                    .amount(c.book_value.name(), l.book_value)
                    .amount(c.tax.name(), l.tax)
                    .drill_row(c.document.name(), &[c.operation.name()], &drill),
            );
        }
        let t = history::totals(&lines);
        result.totals.write(c.cost, t.cost);
        result.totals.write(c.depreciation, t.depreciation);
        result.totals.write(c.book_value, t.book_value());
        result.totals.write(c.tax, t.tax);
        Ok(result)
    }
}

/// Registers the print form of the report: the inventory card ОЗ-6 / НА-2.
pub(crate) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::asset_card::InventoryCard);
}
