//! Report `assets.depreciation_sheet` «Відомість нарахування амортизації» for a period: the accounting
//! and tax depreciation by the expense accounts, the assets and the documents that accrued it,
//! the carrying amounts at the start and at the end.

use std::collections::BTreeMap;

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::report::{period_subtitle, std_params};
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues};
use serde::Serialize;

use super::{PeriodParams, account_label, add, put_amounts, read_params};
use crate::model::{AssetCard, CATALOG};
use crate::queries::accruals::{depreciation_entries, tax_accruals};
use crate::queries::state;
use crate::registers::TaxRecord;

/// Code of the report.
pub const DEPRECIATION_SHEET: &str = "assets.depreciation_sheet";

/// Відомість нарахування амортизації за період: бухгалтерська і податкова амортизація за
/// рахунками витрат, об'єктами і документами.
pub struct DepreciationSheet;

/// The parameters of «Відомість нарахування амортизації»: the period and one asset (blank for all).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct SheetParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Необоротний актив")]
    pub asset: Option<Ref<FixedAsset>>,
}

/// The columns of the sheet, for an expense account, an asset under it or a document of an asset
/// (the row builders write the cells: an amount column is blank for zero).
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct SheetLine {
    #[column(label = "Рахунок витрат / актив / документ")]
    pub name: String,
    #[column(label = "Інв. №")]
    pub inventory_number: String,
    #[column(label = "Метод амортизації")]
    pub method: String,
    #[column(label = "Залишкова вартість на початок")]
    pub open_book: Amount,
    #[column(label = "Амортизація (бухгалтерський облік)")]
    pub accounting: Amount,
    #[column(label = "Амортизація (податковий облік)")]
    pub tax: Amount,
    #[column(label = "Різниця")]
    pub difference: Amount,
    #[column(label = "Залишкова вартість на кінець")]
    pub close_book: Amount,
}

/// The parameters of the drill to «Картка рахунку» (the report of the core): the account and the
/// asset as its first subconto.
#[derive(Serialize)]
struct AccountCardDrill<'a> {
    account: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub1: Option<Ref<FixedAsset>>,
}

#[derive(Default)]
struct SheetAsset {
    accounting: Amount,
    tax: Amount,
    /// recorder → (moment, accounting, tax)
    docs: BTreeMap<Id, (Moment, Amount, Amount)>,
}

impl Report for DepreciationSheet {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(DEPRECIATION_SHEET, "Відомість нарахування амортизації")
            .params(SheetParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: SheetParams = read_params(params)?;
        let org = p.period.org.id();
        let (from, to) = p.period.range()?;
        let only = p.asset.map(|a| a.id());
        let mut assets: BTreeMap<Id, SheetAsset> = BTreeMap::new();
        for e in depreciation_entries(ctx, &org, from, to)? {
            let what = "аналітика «Основний засіб» проводки";
            let Some(asset) = engine::stored_id(e.entry.cr_sub[0].as_deref(), what)? else {
                continue;
            };
            let a = assets.entry(asset).or_default();
            a.accounting += e.entry.amount;
            let d = a
                .docs
                .entry(e.recorder_id)
                .or_insert((e.moment, Amount::ZERO, Amount::ZERO));
            d.1 += e.entry.amount;
        }
        for m in tax_accruals(ctx, &org, from, to)? {
            let r = TaxRecord::of(&m)?;
            let (asset, v) = (r.asset.id(), r.amount);
            let v = if m.sign < 0 { -v } else { v };
            let a = assets.entry(asset).or_default();
            a.tax += v;
            let d = a
                .docs
                .entry(m.recorder_id)
                .or_insert((m.moment, Amount::ZERO, Amount::ZERO));
            d.2 += v;
        }
        if let Some(only) = only {
            assets.retain(|id, _| *id == only);
        }
        // group by expense account
        let mut groups: BTreeMap<String, Vec<(AssetCard, SheetAsset)>> = BTreeMap::new();
        for (id, a) in assets {
            let item = ctx.catalog_item_of(CATALOG, &id)?;
            // The error names a card that cannot be read; otherwise its depreciation would drop out
            // of the totals.
            let card = AssetCard::parse(&item)?;
            groups
                .entry(card.expense.account.code().to_string())
                .or_default()
                .push((card, a));
        }
        let mut result = ReportResult::new(
            "Відомість нарахування амортизації",
            period_subtitle(from, to),
            SheetLine::columns(),
        );
        let c = SheetLine::F;
        let names_drill = |account: &str, asset: Option<Ref<FixedAsset>>| {
            let extra = serde_json::to_value(AccountCardDrill {
                account,
                sub1: asset,
            })
            // saturate: a structure of ids, dates and texts always serializes
            .unwrap_or_default();
            Drill::report("account_card", std_params(&org, from, to, extra))
        };
        let mut grand: BTreeMap<&'static str, Amount> = BTreeMap::new();
        for (account, mut list) in groups {
            list.sort_by_cached_key(|(card, _)| {
                (
                    card.inventory_number.clone(),
                    engine::catalog::uk_sort_key(&card.name),
                )
            });
            let mut group_totals: BTreeMap<&'static str, Amount> = BTreeMap::new();
            let mut children = Vec::new();
            for (card, a) in list {
                let open = state::balances(ctx, &org, &card, MomentBound::start_of_day(from))?;
                let close = state::balances(ctx, &org, &card, MomentBound::end_of_day(to))?;
                let values: BTreeMap<&'static str, Amount> = [
                    (c.open_book.name(), open.book_value()),
                    (c.accounting.name(), a.accounting),
                    (c.tax.name(), a.tax),
                    (c.difference.name(), a.accounting - a.tax),
                    (c.close_book.name(), close.book_value()),
                ]
                .into_iter()
                .collect();
                for (k, v) in &values {
                    add(&mut group_totals, k, *v);
                }
                let mut docs: Vec<(Id, (Moment, Amount, Amount))> = a.docs.into_iter().collect();
                docs.sort_by_key(|(_, (m, _, _))| *m);
                let mut row = put_amounts(
                    ReportRow::new(1)
                        .cell(c.name.name(), &card.name)
                        .cell(c.inventory_number.name(), card.inventory_number.trim())
                        .cell(
                            c.method.name(),
                            if card.class.one_off {
                                "Одноразово при введенні / вибутті"
                            } else {
                                card.method.label()
                            },
                        ),
                    &values,
                )
                .drill(
                    c.accounting.name(),
                    names_drill(card.class.depreciation_account.code(), Some(card.id)),
                );
                for (doc, (_, acc, tax)) in docs {
                    let title = ctx.document_title(&doc)?.unwrap_or_else(|| doc.to_string());
                    let drill = Drill::document(doc);
                    row = row.child(
                        ReportRow::new(2)
                            .cell(c.name.name(), title)
                            .amount(c.accounting.name(), acc)
                            .amount(c.tax.name(), tax)
                            .amount(c.difference.name(), acc - tax)
                            .drill_cells(
                                &[c.name.name(), c.accounting.name(), c.tax.name()],
                                &drill,
                            ),
                    );
                }
                children.push(row);
            }
            for (k, v) in &group_totals {
                add(&mut grand, k, *v);
            }
            let mut g = put_amounts(
                ReportRow::new(0)
                    .style(RowStyle::Group)
                    .cell(c.name.name(), account_label(ctx, &account)?),
                &group_totals,
            )
            .drill(c.accounting.name(), names_drill(&account, None));
            g.children = children;
            result.rows.push(g);
        }
        for (k, v) in &grand {
            result.totals.put(k, *v);
        }
        Ok(result)
    }
}
