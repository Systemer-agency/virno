//! History of one asset (the «Рух об'єкта» of an inventory card): every document that changed
//! its initial cost (10x/11x/12x), accumulated depreciation (13x) or carrying amount held for
//! sale (286), and its tax depreciation, in timeline order. Used by the report `assets.card` and
//! the print form «Інвентарна картка обліку основних засобів» (ОЗ-6).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{FieldSet, Operation};

use crate::documents::asset_disposal::{DisposalHeader, DisposalOp, DisposalOpKind};
use crate::documents::asset_improvement::ImprovementHeader;
use crate::documents::{
    COMMISSIONING, DISPOSAL, HELD_FOR_SALE, IMPROVEMENT, OPENING, improvement_kind_label,
};
use crate::model::AssetCard;
use crate::model::accounts::HELD_ACCOUNT;
use crate::registers::{TaxOp, TaxRecord};

/// One line of the history: a document, or the depreciation part of a document that also
/// accrues depreciation (commissioning of a low-value asset, the month of disposal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    pub date: Date,
    pub moment: Moment,
    pub recorder: Id,
    /// Number of the document («ВЕ-000001»).
    pub number: String,
    /// Title of the document («Введення в експлуатацію необоротних активів ВЕ-000001 від …»).
    pub title: String,
    /// What happened («Введення в експлуатацію», «Нарахування амортизації за січень 2026 р.»).
    pub operation: String,
    /// Change of the initial cost on the asset account.
    pub cost: Amount,
    /// Change of the accumulated depreciation (accrued +, written off −).
    pub depreciation: Amount,
    /// Change of the carrying amount held for sale (286).
    pub held: Amount,
    /// Change of the accumulated tax depreciation.
    pub tax: Amount,
    /// Carrying amount after the line: cost − depreciation + held for sale.
    pub book_value: Amount,
    /// Whether the line is an accrual of depreciation.
    pub accrual: bool,
}

/// Running state of the history.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HistoryTotals {
    pub cost: Amount,
    pub depreciation: Amount,
    pub held: Amount,
    pub tax: Amount,
}

impl HistoryTotals {
    pub fn book_value(&self) -> Amount {
        self.cost - self.depreciation + self.held
    }
}

fn sub_is(sub: &[Option<String>; 3], asset: &str) -> bool {
    sub[0].as_deref() == Some(asset)
}

/// The label of a document's operation in the history.
fn operation_label(ctx: &ReadCtx<'_>, recorder: &Id, accrual: bool, date: Date) -> Result<String> {
    let doc = ctx.document_opt(recorder)?;
    // saturate: a movement without a recorder document has no type
    let ty = doc.as_ref().map(|d| d.doc_type.as_str()).unwrap_or("");
    let month = print::format::period(Period::of(date));
    Ok(match (ty, accrual) {
        (COMMISSIONING, true) => "Амортизація при введенні в експлуатацію".to_string(),
        (IMPROVEMENT, true) => "Амортизація суми поліпшення".to_string(),
        (IMPROVEMENT, false) => {
            let kind = match &doc {
                Some(d) => ImprovementHeader::read_draft(&d.header).strict()?.kind,
                None => None,
            };
            format!(
                "Поліпшення ({}): збільшення первісної вартості",
                improvement_kind_label(kind).to_lowercase()
            )
        }
        (DISPOSAL, true) => format!("Амортизація за місяць вибуття ({month})"),
        (_, true) => format!("Амортизація за {month}"),
        (COMMISSIONING, false) => "Введення в експлуатацію".to_string(),
        (OPENING, false) => "Введення залишків (об'єкт в експлуатації)".to_string(),
        (HELD_FOR_SALE, false) => "Переведення до утримуваних для продажу".to_string(),
        (DISPOSAL, false) => {
            let kind = match &doc {
                Some(d) => DisposalHeader::read_draft(&d.header)
                    .strict()?
                    .kind
                    .as_ref()
                    .map(DisposalOp::draft_kind),
                None => None,
            };
            match kind {
                Some(DisposalOpKind::Sale) => "Вибуття: продаж".to_string(),
                Some(DisposalOpKind::Liquidation) | None => "Вибуття: ліквідація".to_string(),
            }
        }
        _ => match doc {
            Some(d) => ctx
                .app()
                .document_meta(&d.doc_type)
                .map(|m| m.label.clone())
                // saturate: an unknown code shows as itself
                .unwrap_or(d.doc_type),
            None => String::new(),
        },
    })
}

/// History of an asset through the end of `through`.
pub fn history(
    ctx: &ReadCtx<'_>,
    org: &Id,
    card: &AssetCard,
    through: Date,
) -> Result<Vec<HistoryLine>> {
    let asset = card.id.to_string();
    let mut entries: BTreeMap<i64, StoredGlEntry> = BTreeMap::new();
    for account in [
        card.account.code(),
        card.class.depreciation_account.code(),
        HELD_ACCOUNT.code(),
    ] {
        let q = EntryQuery {
            org: Some(*org),
            to: Some(through),
            account: Some(account.to_string()),
            sub_filter: [Some(asset.clone()), None, None],
            ..Default::default()
        };
        for e in ctx.gl_entries(&q)? {
            entries.insert(e.id, e);
        }
    }
    let mut list: Vec<StoredGlEntry> = entries.into_values().collect();
    list.sort_by_key(|e| (e.moment, e.line_no));

    // (recorder, accrual) → index of the line
    let mut lines: Vec<HistoryLine> = Vec::new();
    let mut index: BTreeMap<(Id, bool), usize> = BTreeMap::new();
    let dep = card.class.depreciation_account.code();
    let (account, held) = (card.account.code(), HELD_ACCOUNT.code());
    for e in &list {
        let g = &e.entry;
        let dr_asset = g.dr.starts_with(account) && sub_is(&g.dr_sub, &asset);
        let cr_asset = g.cr.starts_with(account) && sub_is(&g.cr_sub, &asset);
        let dr_dep = g.dr.starts_with(dep) && sub_is(&g.dr_sub, &asset);
        let cr_dep = g.cr.starts_with(dep) && sub_is(&g.cr_sub, &asset);
        let dr_held = g.dr.starts_with(held) && sub_is(&g.dr_sub, &asset);
        let cr_held = g.cr.starts_with(held) && sub_is(&g.cr_sub, &asset);
        // An accrual: expense account (class 2 or 9) against accumulated depreciation; opening
        // balances (Dt 00) are not.
        let accrual = cr_dep && !g.dr.starts_with('0') && !g.dr.starts_with('1');
        let key = (e.recorder_id, accrual);
        let i = match index.get(&key) {
            Some(i) => *i,
            None => {
                let number = ctx
                    .document_opt(&e.recorder_id)?
                    .map(|d| d.number)
                    // saturate: a document without a number (deleted) shows blank
                    .unwrap_or_default();
                lines.push(HistoryLine {
                    date: e.moment.date,
                    moment: e.moment,
                    recorder: e.recorder_id,
                    number,
                    // saturate: a document without a title (deleted) shows blank
                    title: ctx.document_title(&e.recorder_id)?.unwrap_or_default(),
                    operation: operation_label(ctx, &e.recorder_id, accrual, e.moment.date)?,
                    cost: Amount::ZERO,
                    depreciation: Amount::ZERO,
                    held: Amount::ZERO,
                    tax: Amount::ZERO,
                    book_value: Amount::ZERO,
                    accrual,
                });
                index.insert(key, lines.len() - 1);
                lines.len() - 1
            }
        };
        let l = &mut lines[i];
        if dr_asset {
            l.cost += g.amount;
        }
        if cr_asset {
            l.cost -= g.amount;
        }
        if cr_dep {
            l.depreciation += g.amount;
        }
        if dr_dep {
            l.depreciation -= g.amount;
        }
        if dr_held {
            l.held += g.amount;
        }
        if cr_held {
            l.held -= g.amount;
        }
    }

    let moves = ctx.movements(
        &MovementQuery::new(TaxRecord::CODE, *org)
            .filter(TaxRecord::filter(Some(card.id), None))
            .through(MomentBound::end_of_day(through)),
    )?;
    for m in moves {
        let v = m.row.amount(TaxRecord::F.amount.name())?;
        if v.is_zero() {
            continue;
        }
        let v = if m.sign < 0 { -v } else { v };
        let accrual = TaxRecord::of(&m)?.operation == TaxOp::Accrual;
        let i = match index
            .get(&(m.recorder_id, accrual))
            .or_else(|| index.get(&(m.recorder_id, !accrual)))
        {
            Some(i) => *i,
            None => {
                let number = ctx
                    .document_opt(&m.recorder_id)?
                    .map(|d| d.number)
                    // saturate: a document without a number (deleted) shows blank
                    .unwrap_or_default();
                lines.push(HistoryLine {
                    date: m.moment.date,
                    moment: m.moment,
                    recorder: m.recorder_id,
                    number,
                    // saturate: a document without a title (deleted) shows blank
                    title: ctx.document_title(&m.recorder_id)?.unwrap_or_default(),
                    operation: operation_label(ctx, &m.recorder_id, accrual, m.moment.date)?,
                    cost: Amount::ZERO,
                    depreciation: Amount::ZERO,
                    held: Amount::ZERO,
                    tax: Amount::ZERO,
                    book_value: Amount::ZERO,
                    accrual,
                });
                index.insert((m.recorder_id, accrual), lines.len() - 1);
                lines.len() - 1
            }
        };
        lines[i].tax += v;
    }

    // Timeline order; within a document, the line created first goes first.
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|i| (lines[*i].moment, *i));
    let mut sorted: Vec<HistoryLine> = order.into_iter().map(|i| lines[i].clone()).collect();
    let mut t = HistoryTotals::default();
    for l in &mut sorted {
        t.cost += l.cost;
        t.depreciation += l.depreciation;
        t.held += l.held;
        t.tax += l.tax;
        l.book_value = t.book_value();
    }
    Ok(sorted)
}

/// Totals of a history.
pub fn totals(lines: &[HistoryLine]) -> HistoryTotals {
    let mut t = HistoryTotals::default();
    for l in lines {
        t.cost += l.cost;
        t.depreciation += l.depreciation;
        t.held += l.held;
        t.tax += l.tax;
    }
    t
}
