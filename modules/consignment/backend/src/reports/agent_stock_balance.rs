//! «Запаси в комісіонерів і переробників» (`consignment.agent_stock_balance`): the balance at the
//! start, the receipts, the issues and the balance at the end of a period of
//! `consignment.stock_at_agents`, by kind → counterparty → contract → item, in quantity and at
//! cost. It provides the data for the notes (НП(С)БО 9 п. 29: the carrying amount of the
//! inventories handed over for processing or on commission) and for the reconciliation with the
//! counterparty; an item row opens the movements of the register.

use std::collections::BTreeMap;

use engine::accounting::reports::PeriodParams;
use engine::core_catalogs::ItemData;
use engine::kinds::{Counterparty, Item};
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{
    DimValue, FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues,
    ReportTotals, TypedRow,
};

use crate::model::AgentKind;
use crate::registers::STOCK_AT_AGENTS;
use crate::registers::stock_at_agents::F;

/// Code of the report.
pub const AGENT_STOCK_BALANCE: &str = AgentStockBalance::CODE;

/// The parameters of «Запаси в комісіонерів і переробників».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AgentStockBalanceParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Вид")]
    pub kind: Option<AgentKind>,
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
}

/// A report row: a kind, a counterparty, a contract or an item with its values.
#[derive(TypedReportRow, Default)]
struct BalanceLine {
    #[column(label = "Вид / контрагент / договір / номенклатура")]
    name: String,
    #[column(label = "Од.")]
    unit: Option<String>,
    #[column(label = "Залишок на початок, к-сть", state)]
    open_qty: Option<Qty>,
    #[column(label = "Залишок на початок, сума", state)]
    open_amount: Option<Amount>,
    #[column(label = "Передано, к-сть")]
    in_qty: Option<Qty>,
    #[column(label = "Передано, сума")]
    in_amount: Option<Amount>,
    #[column(label = "Вибуло, к-сть")]
    out_qty: Option<Qty>,
    #[column(label = "Вибуло, сума")]
    out_amount: Option<Amount>,
    #[column(label = "Залишок на кінець, к-сть", state)]
    close_qty: Option<Qty>,
    #[column(label = "Залишок на кінець, сума", state)]
    close_amount: Option<Amount>,
}

/// The report totals: the amounts.
#[derive(ReportTotals)]
#[totals(of = BalanceLine)]
struct BalanceTotals {
    open_amount: Amount,
    in_amount: Amount,
    out_amount: Amount,
    close_amount: Amount,
}

/// A flow: a zero is left blank (as `ReportRow::amount`).
fn flow<T: PartialEq + Default>(v: T) -> Option<T> {
    (v != T::default()).then_some(v)
}

/// A row's values: opening, receipts, issues, closing (quantity, amount).
#[derive(Debug, Clone, Copy, Default)]
struct Figures {
    open: (Qty, Amount),
    receipt: (Qty, Amount),
    issue: (Qty, Amount),
}

impl Figures {
    fn close(&self) -> (Qty, Amount) {
        (
            self.open.0 + self.receipt.0 - self.issue.0,
            self.open.1 + self.receipt.1 - self.issue.1,
        )
    }

    fn add(&mut self, other: &Figures) {
        self.open.0 += other.open.0;
        self.open.1 += other.open.1;
        self.receipt.0 += other.receipt.0;
        self.receipt.1 += other.receipt.1;
        self.issue.0 += other.issue.0;
        self.issue.1 += other.issue.1;
    }

    fn is_empty(&self) -> bool {
        let close = self.close();
        self.open == (Qty::ZERO, Amount::ZERO)
            && self.receipt == (Qty::ZERO, Amount::ZERO)
            && self.issue == (Qty::ZERO, Amount::ZERO)
            && close == (Qty::ZERO, Amount::ZERO)
    }

    /// Puts these values into `line` (quantities only for an item, `with_qty`). Balances are states
    /// and are shown even at zero; movements are flows.
    fn line(&self, mut line: BalanceLine, with_qty: bool) -> BalanceLine {
        let close = self.close();
        if with_qty {
            line.open_qty = Some(self.open.0);
            line.in_qty = flow(self.receipt.0);
            line.out_qty = flow(self.issue.0);
            line.close_qty = Some(close.0);
        }
        line.open_amount = Some(self.open.1);
        line.in_amount = flow(self.receipt.1);
        line.out_amount = flow(self.issue.1);
        line.close_amount = Some(close.1);
        line
    }
}

/// `(kind, counterparty, contract, item)` → figures (the texts of the dimensions).
type Key = (String, String, String, String);

/// «Запаси в комісіонерів і переробників».
pub struct AgentStockBalance;

impl AgentStockBalance {
    /// Code of the report.
    pub const CODE: &'static str = "consignment.agent_stock_balance";
}

/// A row of the report at the level `level`.
fn report_row(level: u32, line: &BalanceLine) -> ReportRow {
    ReportRow::of(level, line)
}

impl Report for AgentStockBalance {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            AgentStockBalance::CODE,
            "Запаси в комісіонерів і переробників",
        )
        .params(AgentStockBalanceParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = AgentStockBalanceParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let filter = DimFilter::new()
            .dim_opt(F.kind, p.kind.as_ref())
            .dim_opt(F.counterparty, p.counterparty.as_ref());
        let group = [
            F.kind.name(),
            F.counterparty.name(),
            F.contract.name(),
            F.item.name(),
        ];
        let mut figures: BTreeMap<Key, Figures> = BTreeMap::new();
        let key_of = |dim: &dyn Fn(&str) -> Option<String>| -> Key {
            (
                // saturate: a blank dimension shows blank
                dim(F.kind.name()).unwrap_or_default(),
                // saturate: a blank dimension shows blank
                dim(F.counterparty.name()).unwrap_or_default(),
                // saturate: a blank dimension shows blank
                dim(F.contract.name()).unwrap_or_default(),
                // saturate: a blank dimension shows blank
                dim(F.item.name()).unwrap_or_default(),
            )
        };
        for r in ctx.balance(
            STOCK_AT_AGENTS,
            &org,
            MomentBound::start_of_day(from),
            &filter,
            &group,
        )? {
            let k = key_of(&|d| r.dim(d).map(str::to_string));
            figures.entry(k).or_default().open = (r.qty(F.qty.name())?, r.amount(F.amount.name())?);
        }
        for t in ctx.turnovers(
            STOCK_AT_AGENTS,
            &org,
            from,
            to,
            &filter,
            &group,
            Periodicity::None,
        )? {
            let k = key_of(&|d| t.dim(d).map(str::to_string));
            let f = figures.entry(k).or_default();
            f.receipt = (
                t.receipt.qty(F.qty.name())?,
                t.receipt.amount(F.amount.name())?,
            );
            f.issue = (
                t.expense.qty(F.qty.name())?,
                t.expense.amount(F.amount.name())?,
            );
        }
        figures.retain(|_, f| !f.is_empty());
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Запаси в комісіонерів і переробників",
            period_subtitle(from, to),
            BalanceLine::columns(),
        );
        // Kind → counterparty → contract → item.
        type Tree = BTreeMap<String, BTreeMap<String, BTreeMap<String, Vec<(String, Figures)>>>>;
        let mut tree: Tree = BTreeMap::new();
        for ((kind, cp, contract, item), f) in figures {
            tree.entry(kind)
                .or_default()
                .entry(cp)
                .or_default()
                .entry(contract)
                .or_default()
                .push((item, f));
        }
        let named = |name: String| BalanceLine {
            name,
            ..BalanceLine::default()
        };
        let mut grand = Figures::default();
        for (kind, cps) in tree {
            let mut kind_total = Figures::default();
            // saturate: an unknown code shows as itself
            let label = AgentKind::parse(&kind).map_or(kind.clone(), |k| k.label().to_string());
            let mut kind_rows = Vec::new();
            for (cp, contracts) in cps {
                let mut cp_total = Figures::default();
                let mut cp_rows = Vec::new();
                for (contract, items) in contracts {
                    let mut c_total = Figures::default();
                    let mut c_rows = Vec::new();
                    let mut items = items;
                    items.sort_by_cached_key(|(i, _)| names.sort_key(i));
                    for (item, f) in items {
                        c_total.add(&f);
                        let line = BalanceLine {
                            unit: Some(unit_of(ctx, &item)?),
                            ..named(names.get(&item))
                        };
                        c_rows.push(
                            report_row(3, &f.line(line, true))
                                .cell(F.item.name(), names.get(&item)),
                        );
                    }
                    cp_total.add(&c_total);
                    let mut row = report_row(2, &c_total.line(named(names.get(&contract)), false))
                        .style(RowStyle::Group);
                    row.children = c_rows;
                    cp_rows.push(row);
                }
                kind_total.add(&cp_total);
                let mut row = report_row(1, &cp_total.line(named(names.get(&cp)), false))
                    .style(RowStyle::Group);
                row.children = cp_rows;
                kind_rows.push(row);
            }
            grand.add(&kind_total);
            let mut row =
                report_row(0, &kind_total.line(named(label), false)).style(RowStyle::Group);
            row.children = kind_rows;
            result.rows.push(row);
        }
        let close = grand.close();
        result.set_totals(&BalanceTotals {
            open_amount: grand.open.1,
            in_amount: grand.receipt.1,
            out_amount: grand.issue.1,
            close_amount: close.1,
        });
        Ok(result)
    }
}

/// The unit of a register item, given by its text (none if blank).
fn unit_of(ctx: &ReadCtx<'_>, item: &str) -> Result<String> {
    let card = match Ref::<Item>::from_dim(F.item.name(), Some(item))? {
        Some(r) => ctx.catalog_item_opt(&r.id())?,
        None => None,
    };
    Ok(match card {
        Some(it) => match it.data.read(ItemData::F.unit)? {
            Some(u) => ctx.repr(&u.id().to_string())?,
            None => String::new(),
        },
        None => String::new(),
    })
}
