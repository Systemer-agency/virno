//! The month's data that the closing steps work with: the ledger of 23, 24 and 91 by subconto, the
//! output, the services of auxiliary divisions, the manual bases, the WIP counts and the settings
//! of the divisions.
//!
//! Balances at the start of the month come from the ledger as they are (earlier months are final).
//! The entries of the month exclude the given sources: the steps of this closing that run later and
//! whose movements from a previous closing are still stored (on a re-close a step sees its own old
//! movements until the orchestrator replaces them).

use std::collections::{BTreeMap, BTreeSet};

use engine::assets::FixedAsset;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, RegisterRecord};
use kernel::Exact;

use crate::documents;
use crate::documents::allocation_base_input::BasePurpose;
use crate::documents::defect_act::{DefectActHeader, DefectKind, DefectSource};
use crate::documents::material_issue::{MATERIAL_ISSUE, MaterialIssueHeader, MaterialIssueTables};
use crate::documents::wip_count::WipCountHeader;
use crate::documents::{DEFECT_ACT, WIP_COUNT};
use crate::domain::calc::Sub;
use crate::model::divisions::{self, DivisionSettings};
use crate::model::policy::{ProductionPolicy, production_policy};
use crate::registers::{AuxRecord, BaseRecord, OutputRecord, ReleaseKind};
use engine::acc;

/// Position on 23: (division, product, article).
pub type Key23 = (Sub, Sub, Sub);

/// A consumer of an auxiliary division's services: (account, division, product, expense item,
/// capital investment object).
pub type AuxKey = (String, Sub, Sub, Sub, Sub);

/// An output movement of the month.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputRec {
    pub doc: Id,
    pub moment: Moment,
    /// The recorder of the movement (the output document at the moment of the movement): the
    /// provisional rows of a trial pass of the closing are booked on it.
    pub recorder: Recorder,
    pub division: Sub,
    pub item: String,
    pub warehouse: Option<Id>,
    pub kind: ReleaseKind,
    pub qty: Qty,
    pub planned: Amount,
}

/// A movement of an auxiliary division's services.
#[derive(Debug, Clone, PartialEq)]
pub struct AuxRec {
    pub doc: Id,
    pub division: Sub,
    pub service: String,
    pub consumer: AuxKey,
    pub qty: Qty,
    pub planned: Amount,
}

/// A count of WIP: the last posted `production.wip_count` of a division in the month.
#[derive(Debug, Clone, PartialEq)]
pub struct WipCountRec {
    pub doc: Document,
}

/// The ledger of the month by subconto.
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    /// Balance of 23 at the end of the month.
    pub bal23: BTreeMap<Key23, Amount>,
    /// Balance of 23 at the start of the month.
    pub open23: BTreeMap<Key23, Amount>,
    /// The balance rows of 23 behind a `bal23` key: the division as the entries have it (none when
    /// the policy's default division stands in for it) → the balance. The level steps credit 23 by
    /// these rows as read, so every row of 23 closes, not only the key.
    pub raw23: BTreeMap<Key23, BTreeMap<Sub, Amount>>,
    /// Debit turnover of 23 in the month.
    pub debit23: BTreeMap<Key23, Amount>,
    /// Credit turnover of 23 in the month.
    pub credit23: BTreeMap<Key23, Amount>,
    /// Credits of 23 in the month written by the level steps (corrections to the actual cost,
    /// services to their consumers, transfers of direct costs).
    pub closing_credit23: BTreeMap<Key23, Amount>,
    /// The allocation to its products of a division's direct costs that have no product (step A of
    /// the level closing: Дт 23 «продукт» Кт 23 «без продукту» of the same division and article),
    /// signed: `+` on the receiving product, `−` on the line without a product. The calculation
    /// shows it in a separate column, so a division's costs are not counted twice.
    pub transfer23: BTreeMap<Key23, Amount>,
    /// Planned credits of 23 by output documents (products and semis to stock).
    pub output_credits: BTreeMap<Key23, BTreeMap<Id, Amount>>,
    /// Planned credits of 23 by the consumers of auxiliary services.
    pub aux_credits: BTreeMap<Key23, BTreeMap<AuxKey, Amount>>,
    /// Balance of 91 at the end of the month: (division, article).
    pub bal91: BTreeMap<(Sub, Sub), Amount>,
    /// The balance rows of 91 behind a `bal91` key: the division as the entries have it (none when
    /// the policy's default division stands in for it) → the balance. The distribution credits 91
    /// by these rows as read, so every row of 91 closes, not only the key.
    pub raw91: BTreeMap<(Sub, Sub), BTreeMap<Sub, Amount>>,
    /// Balance of 24 at the end of the month: (division, product).
    pub bal24: BTreeMap<(Sub, Sub), Amount>,
    /// Debits of 24 in the month by recorder.
    pub debit24: BTreeMap<(Sub, Sub), BTreeMap<Id, Amount>>,
    /// The month's credits of 24 by recorder: the amounts by which a defect act reduces its loss,
    /// namely the recovery from the culprit, the claim to the supplier and the waste taken into
    /// stock (Інструкція № 291, рахунок 24).
    pub credit24: BTreeMap<(Sub, Sub), BTreeMap<Id, Amount>>,
    /// Entries of the month on 23 / 91 without a division.
    pub without_division: usize,
}

/// Everything a closing step of production needs for a month.
pub struct MonthData {
    pub org: Id,
    pub period: Period,
    pub policy: ProductionPolicy,
    pub default_division: Sub,
    pub ledger: Ledger,
    pub outputs: Vec<OutputRec>,
    pub aux: Vec<AuxRec>,
    /// Manual bases: (division, product, purpose) → value.
    pub bases: BTreeMap<(Sub, Sub, BasePurpose), Exact>,
    pub wip_counts: BTreeMap<Sub, WipCountRec>,
    /// The month's defect acts by (division, product), ordered by date.
    pub defect_acts: BTreeMap<(Sub, Sub), Vec<DefectActRec>>,
    /// The materials marked «понад норму» in the requisitions of the month: their cost by the
    /// entries of the requisitions, by the position on 23 they were issued to.
    pub above_norm: BTreeMap<Key23, Amount>,
    settings: BTreeMap<Sub, DivisionSettings>,
}

/// A posted defect act of the month as the closing sees it.
#[derive(Debug, Clone)]
pub struct DefectActRec {
    pub id: Id,
    pub number: String,
    /// «У межах норм»: the loss goes to the cost of the product, otherwise to the cost of sales.
    pub within: bool,
    pub qty: Qty,
    /// A final defect found in the shop that the act posted without a valuation (the product had no
    /// planned cost): the closing values it at the month's actual unit cost (Інструкція № 291,
    /// рахунок 24).
    pub at_closing: bool,
    /// A final defect of finished goods found in the warehouse: the act took its cost from stock
    /// (Дт 24 Кт 26 / 25 by the costing), so a batch corrected by this closing revalues it only
    /// after the product's level step.
    pub from_warehouse: bool,
    /// The moment of the act.
    pub moment: Moment,
    /// The act as the recorder of the provisional rows of a trial pass of the closing.
    pub recorder: Recorder,
}

fn sub(v: &Option<String>) -> Sub {
    v.as_ref().filter(|s| !s.is_empty()).cloned()
}

impl MonthData {
    /// Loads the month, leaving the entries of `exclude_sources` of the month out.
    pub fn load(
        ctx: &ReadCtx<'_>,
        org: &Id,
        period: Period,
        exclude_sources: &[&str],
    ) -> Result<Self> {
        let policy = production_policy(ctx, org, period.last_day())?;
        let default_division = policy.default_division.map(|d| d.id().to_string());
        let mut data = MonthData {
            org: *org,
            period,
            policy,
            default_division,
            ledger: Ledger::default(),
            outputs: Vec::new(),
            aux: Vec::new(),
            bases: BTreeMap::new(),
            wip_counts: BTreeMap::new(),
            defect_acts: BTreeMap::new(),
            above_norm: BTreeMap::new(),
            settings: BTreeMap::new(),
        };
        data.load_registers(ctx)?;
        data.load_ledger(ctx, exclude_sources)?;
        data.load_documents(ctx)?;
        data.load_above_norm(ctx)?;
        let mut divisions: BTreeSet<Sub> = BTreeSet::new();
        divisions.extend(data.ledger.bal23.keys().map(|k| k.0.clone()));
        divisions.extend(data.ledger.debit23.keys().map(|k| k.0.clone()));
        divisions.extend(data.ledger.bal91.keys().map(|k| k.0.clone()));
        divisions.extend(data.ledger.bal24.keys().map(|k| k.0.clone()));
        divisions.extend(data.defect_acts.keys().map(|k| k.0.clone()));
        divisions.extend(data.outputs.iter().map(|o| o.division.clone()));
        divisions.extend(data.aux.iter().map(|a| a.division.clone()));
        divisions.extend(data.aux.iter().map(|a| a.consumer.1.clone()));
        for d in divisions {
            data.ensure_settings(ctx, &d)?;
        }
        Ok(data)
    }

    /// The division of an entry: its subconto, or the default division of the policy.
    pub fn division(&self, v: &Option<String>) -> Sub {
        sub(v).or_else(|| self.default_division.clone())
    }

    fn ensure_settings(&mut self, ctx: &ReadCtx<'_>, d: &Sub) -> Result<()> {
        if self.settings.contains_key(d) {
            return Ok(());
        }
        let s = divisions::settings(
            ctx,
            &self.org,
            crate::domain::calc::sub_ref(d)?,
            self.period.last_day(),
        )?;
        self.settings.insert(d.clone(), s);
        Ok(())
    }

    /// Settings of a division of the month (defaults for an unknown one).
    pub fn settings(&self, d: &Sub) -> Result<DivisionSettings> {
        if let Some(s) = self.settings.get(d) {
            return Ok(s.clone());
        }
        Ok(DivisionSettings::defaults(
            engine::stored_id(d.as_deref(), "аналітика «Підрозділ» проводки")?,
            d.clone()
                .unwrap_or_else(|| divisions::NO_DIVISION.to_string()),
            divisions::DivisionKind::Main,
        ))
    }

    /// Divisions of a closing level, in the order of their names.
    pub fn divisions_of_level(&self, level: u8) -> Vec<Sub> {
        let mut v: Vec<(String, &Sub)> = self
            .settings
            .iter()
            .filter(|(_, s)| s.closing_level == level)
            .map(|(d, s)| (engine::catalog::uk_sort_key(&s.name), d))
            .collect();
        v.sort();
        v.into_iter().map(|(_, d)| d.clone()).collect()
    }

    /// Every division of the month with its settings.
    pub fn all_settings(&self) -> impl Iterator<Item = (&Sub, &DivisionSettings)> {
        self.settings.iter()
    }

    fn movements(&self, ctx: &ReadCtx<'_>, register: &str) -> Result<Vec<StoredMovement>> {
        ctx.movements(
            &MovementQuery::new(register, self.org)
                .after(MomentBound::start_of_day(self.period.first_day()))
                .through(MomentBound::end_of_day(self.period.last_day())),
        )
    }

    fn load_registers(&mut self, ctx: &ReadCtx<'_>) -> Result<()> {
        let text = |r: Option<String>| -> Sub { sub(&r) };
        for m in self.movements(ctx, OutputRecord::CODE)? {
            let r = OutputRecord::from_reg_row(&m.row)?;
            let Some(item) = r.item.map(|i| i.to_string()) else {
                continue;
            };
            let negative = m.sign < 0;
            self.outputs.push(OutputRec {
                doc: m.recorder_id,
                moment: m.moment,
                recorder: m.recorder(),
                division: self.division(&r.division.map(|d| d.to_string())),
                item,
                warehouse: r.warehouse.map(|w| w.id()),
                // saturate: a blank kind of a release is a product (the default of the field)
                kind: r.kind.unwrap_or(ReleaseKind::Product),
                qty: if negative { -r.qty } else { r.qty },
                planned: if negative {
                    -r.planned_amount
                } else {
                    r.planned_amount
                },
            });
        }
        for m in self.movements(ctx, AuxRecord::CODE)? {
            let r = AuxRecord::from_movement(&m)?;
            let Some(service) = r.service.map(|s| s.to_string()) else {
                continue;
            };
            self.aux.push(AuxRec {
                doc: m.recorder_id,
                division: self.division(&r.aux_division.map(|d| d.to_string())),
                service,
                consumer: (
                    // saturate: a blank account of a consumer is blank
                    r.consumer_account.unwrap_or_default(),
                    text(r.consumer_division.map(|d| d.to_string())),
                    text(r.consumer_product.map(|p| p.to_string())),
                    text(r.expense_item.map(|e| e.to_string())),
                    text(r.asset.map(|a| a.to_string())),
                ),
                qty: r.qty,
                planned: r.planned_amount,
            });
        }
        for m in self.movements(ctx, BaseRecord::CODE)? {
            let r = BaseRecord::from_reg_row(&m.row)?;
            // A base without a purpose belongs to no step.
            let Some(purpose) = r.purpose else {
                continue;
            };
            let key = (
                self.division(&r.division.map(|d| d.to_string())),
                text(r.product.map(|p| p.to_string())),
                purpose,
            );
            let value = Exact::from(r.value);
            *self.bases.entry(key).or_default() += if m.sign < 0 { -value } else { value };
        }
        Ok(())
    }

    fn load_ledger(&mut self, ctx: &ReadCtx<'_>, exclude: &[&str]) -> Result<()> {
        let chart = ctx.chart()?;
        let start = MomentBound::start_of_day(self.period.first_day());
        let output_docs: BTreeSet<Id> = self.outputs.iter().map(|o| o.doc).collect();
        let aux_docs: BTreeSet<Id> = self.aux.iter().map(|a| a.doc).collect();
        // opening balances
        for row in ctx.account_balance(
            &self.org,
            &AccountQuery::new(acc::PRODUCTION.code()).by_subconto(3),
            start,
        )? {
            let net = row.net();
            if net.is_zero() {
                continue;
            }
            let k = (
                self.division(&row.sub[1]),
                sub(&row.sub[2]),
                sub(&row.sub[0]),
            );
            *self.ledger.open23.entry(k.clone()).or_default() += net;
            *self.ledger.bal23.entry(k.clone()).or_default() += net;
            *self
                .ledger
                .raw23
                .entry(k)
                .or_default()
                .entry(sub(&row.sub[1]))
                .or_default() += net;
        }
        for row in ctx.account_balance(
            &self.org,
            &AccountQuery::new(acc::OVERHEADS.code()).by_subconto(2),
            start,
        )? {
            let net = row.net();
            if !net.is_zero() {
                let key = (self.division(&row.sub[1]), sub(&row.sub[0]));
                *self.ledger.bal91.entry(key.clone()).or_default() += net;
                *self
                    .ledger
                    .raw91
                    .entry(key)
                    .or_default()
                    .entry(sub(&row.sub[1]))
                    .or_default() += net;
            }
        }
        for row in ctx.account_balance(
            &self.org,
            &AccountQuery::new(acc::PRODUCTION_DEFECTS.code()).by_subconto(2),
            start,
        )? {
            let net = row.net();
            if !net.is_zero() {
                *self
                    .ledger
                    .bal24
                    .entry((self.division(&row.sub[0]), sub(&row.sub[1])))
                    .or_default() += net;
            }
        }
        // The entries of the month.
        let mut seen: BTreeSet<i64> = BTreeSet::new();
        for account in [
            acc::PRODUCTION.code(),
            acc::OVERHEADS.code(),
            acc::PRODUCTION_DEFECTS.code(),
        ] {
            let entries = ctx.gl_entries(&EntryQuery {
                org: Some(self.org),
                from: Some(self.period.first_day()),
                to: Some(self.period.last_day()),
                account: Some(account.to_string()),
                exclude_sources: exclude.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            })?;
            for e in entries {
                if !seen.insert(e.id) {
                    continue;
                }
                self.add_entry(&chart, &e, &output_docs, &aux_docs);
            }
        }
        Ok(())
    }

    fn add_entry(
        &mut self,
        chart: &Chart,
        e: &StoredGlEntry,
        output_docs: &BTreeSet<Id>,
        aux_docs: &BTreeSet<Id>,
    ) {
        let g = &e.entry;
        let a = g.amount;
        let under = |code: &str, root: &str| !code.is_empty() && chart.is_under(code, root);
        if under(&g.dr, acc::PRODUCTION.code()) {
            if sub(&g.dr_sub[1]).is_none() {
                self.ledger.without_division += 1;
            }
            let k = (
                self.division(&g.dr_sub[1]),
                sub(&g.dr_sub[2]),
                sub(&g.dr_sub[0]),
            );
            *self.ledger.bal23.entry(k.clone()).or_default() += a;
            *self
                .ledger
                .raw23
                .entry(k.clone())
                .or_default()
                .entry(sub(&g.dr_sub[1]))
                .or_default() += a;
            *self.ledger.debit23.entry(k).or_default() += a;
        }
        if under(&g.cr, acc::PRODUCTION.code()) {
            if sub(&g.cr_sub[1]).is_none() {
                self.ledger.without_division += 1;
            }
            let k = (
                self.division(&g.cr_sub[1]),
                sub(&g.cr_sub[2]),
                sub(&g.cr_sub[0]),
            );
            *self.ledger.bal23.entry(k.clone()).or_default() -= a;
            *self
                .ledger
                .raw23
                .entry(k.clone())
                .or_default()
                .entry(sub(&g.cr_sub[1]))
                .or_default() -= a;
            *self.ledger.credit23.entry(k.clone()).or_default() += a;
            // The valuation of a defect at the actual cost (Дт 24 Кт 23) is a reduction of the
            // costs, not the actual cost of the output.
            if e.source.starts_with("production.level_")
                && !under(&g.dr, acc::PRODUCTION_DEFECTS.code())
            {
                *self.ledger.closing_credit23.entry(k.clone()).or_default() += a;
            }
            if e.source.starts_with("production.level_") && under(&g.dr, acc::PRODUCTION.code()) {
                let to = (
                    self.division(&g.dr_sub[1]),
                    sub(&g.dr_sub[2]),
                    sub(&g.dr_sub[0]),
                );
                if k.1.is_none() && to.1.is_some() && to.0 == k.0 && to.2 == k.2 {
                    *self.ledger.transfer23.entry(k.clone()).or_default() -= a;
                    *self.ledger.transfer23.entry(to).or_default() += a;
                }
            }
            if output_docs.contains(&e.recorder_id)
                && e.source == "primary"
                && k.1.is_some()
                && sub(&g.dr_sub[0]) == k.1
                && !under(&g.dr, acc::PRODUCTION_DEFECTS.code())
            {
                *self
                    .ledger
                    .output_credits
                    .entry(k.clone())
                    .or_default()
                    .entry(e.recorder_id)
                    .or_default() += a;
            }
            if aux_docs.contains(&e.recorder_id) && e.source == "primary" {
                let acc_dr = chart.get(&g.dr);
                let at = |kind: &str| -> Sub {
                    acc_dr
                        .and_then(|x| x.subconto_index(kind))
                        .and_then(|i| sub(&g.dr_sub[i]))
                };
                let consumer: AuxKey = (
                    g.dr.to_string(),
                    at(Division::CODE),
                    at(Item::CODE),
                    at(ExpenseItem::CODE),
                    at(FixedAsset::CODE),
                );
                *self
                    .ledger
                    .aux_credits
                    .entry(k)
                    .or_default()
                    .entry(consumer)
                    .or_default() += a;
            }
        }
        if under(&g.dr, acc::OVERHEADS.code()) {
            if sub(&g.dr_sub[1]).is_none() {
                self.ledger.without_division += 1;
            }
            let key = (self.division(&g.dr_sub[1]), sub(&g.dr_sub[0]));
            *self.ledger.bal91.entry(key.clone()).or_default() += a;
            *self
                .ledger
                .raw91
                .entry(key)
                .or_default()
                .entry(sub(&g.dr_sub[1]))
                .or_default() += a;
        }
        if under(&g.cr, acc::OVERHEADS.code()) {
            let key = (self.division(&g.cr_sub[1]), sub(&g.cr_sub[0]));
            *self.ledger.bal91.entry(key.clone()).or_default() -= a;
            *self
                .ledger
                .raw91
                .entry(key)
                .or_default()
                .entry(sub(&g.cr_sub[1]))
                .or_default() -= a;
        }
        if under(&g.dr, acc::PRODUCTION_DEFECTS.code()) {
            let k = (self.division(&g.dr_sub[0]), sub(&g.dr_sub[1]));
            *self.ledger.bal24.entry(k.clone()).or_default() += a;
            *self
                .ledger
                .debit24
                .entry(k)
                .or_default()
                .entry(e.recorder_id)
                .or_default() += a;
        }
        if under(&g.cr, acc::PRODUCTION_DEFECTS.code()) {
            let k = (self.division(&g.cr_sub[0]), sub(&g.cr_sub[1]));
            *self.ledger.bal24.entry(k.clone()).or_default() -= a;
            *self
                .ledger
                .credit24
                .entry(k)
                .or_default()
                .entry(e.recorder_id)
                .or_default() += a;
        }
    }

    /// The rows «понад норму» of the requisitions ([`MonthData::above_norm`]). A posted requisition
    /// is read with the cost of its entries in the rows, whatever the scheme of the cost accounts
    /// debits (23 or 801), and the article of the row is written when the document is filled.
    fn load_above_norm(&mut self, ctx: &ReadCtx<'_>) -> Result<()> {
        for d in ctx.all_documents(&DocFilter {
            org: Some(self.org),
            types: Some(vec![MATERIAL_ISSUE.into()]),
            from: Some(self.period.first_day()),
            to: Some(self.period.last_day()),
            status: Some(DocStatus::Posted),
            ascending: true,
            ..Default::default()
        })? {
            if d.deletion_mark {
                continue;
            }
            let h = MaterialIssueHeader::read_draft(&d.header).strict()?;
            let division = self.division(&h.division.map(|i| i.to_string()));
            for row in d.table_draft(MaterialIssueTables::F.materials).strict()? {
                let Some(amount) = row.amount_estimate else {
                    continue;
                };
                if row.above_norm_reason.is_none() || amount.is_zero() {
                    continue;
                }
                let key = (
                    division.clone(),
                    row.product.or(h.product).map(|i| i.to_string()),
                    row.expense_item.map(|i| i.to_string()),
                );
                *self.above_norm.entry(key).or_default() += amount;
            }
        }
        // The level step credits 23 with them to the cost of sales: a reduction of the costs, not
        // the actual cost of the output. The credit is there once the step has run, with the key.
        for (key, amount) in &self.above_norm {
            if let Some(closing) = self.ledger.closing_credit23.get_mut(key) {
                *closing -= *amount;
            }
        }
        Ok(())
    }

    fn load_documents(&mut self, ctx: &ReadCtx<'_>) -> Result<()> {
        let docs = ctx.all_documents(&DocFilter {
            org: Some(self.org),
            types: Some(vec![WIP_COUNT.into(), DEFECT_ACT.into()]),
            from: Some(self.period.first_day()),
            to: Some(self.period.last_day()),
            status: Some(DocStatus::Posted),
            ascending: true,
            ..Default::default()
        })?;
        for d in docs {
            if d.deletion_mark {
                continue;
            }
            if d.doc_type == WIP_COUNT {
                let h = WipCountHeader::read_draft(&d.header).strict()?;
                let division = self.division(&h.division.map(|i| i.to_string()));
                // Ascending order: the last count of the division wins.
                self.wip_counts.insert(division, WipCountRec { doc: d });
            } else {
                let h = DefectActHeader::read_draft(&d.header).strict()?;
                let division = self.division(&h.division.map(|i| i.to_string()));
                let product = h.product.map(|i| i.to_string());
                let key = (division, product);
                // The act valued the defect (Дт 24 Кт 23 at the planned cost) when it has debits of
                // 24; a final defect of the shop without them waits for the actual cost.
                let valued = self
                    .ledger
                    .debit24
                    .get(&key)
                    .and_then(|m| m.get(&d.id))
                    .is_some_and(|a| !a.is_zero());
                let fin = h.defect_kind == Some(DefectKind::Final);
                // The defect of the warehouse and the external one are written off from the stock
                // at cost.
                let from_warehouse = fin && h.source.is_some_and(DefectSource::from_stock);
                let at_closing = fin && !from_warehouse && !valued;
                self.defect_acts.entry(key).or_default().push(DefectActRec {
                    id: d.id,
                    number: d.number.clone(),
                    within: h.within_norm == Some(true),
                    // saturate: a blank quantity of a defect act is none
                    qty: h.qty.unwrap_or(Qty::ZERO),
                    at_closing,
                    from_warehouse,
                    moment: d.moment(),
                    recorder: Recorder::of(&d),
                });
            }
        }
        Ok(())
    }

    /// Defect acts of a product of a division valued by the closing at the actual cost.
    pub fn defects_at_closing(&self, d: &Sub, product: &str) -> Vec<&DefectActRec> {
        self.defect_acts
            .get(&(d.clone(), Some(product.to_string())))
            .map(|v| v.iter().filter(|a| a.at_closing).collect())
            // saturate: a key without defect acts has none
            .unwrap_or_default()
    }

    /// Whether the balance of 24 of (division, product) is closed by the level step (some act
    /// of the month waits for the actual cost) rather than by step 33.
    pub fn defects_closed_by_level(&self, key: &(Sub, Sub)) -> bool {
        self.defect_acts
            .get(key)
            .is_some_and(|v| v.iter().any(|a| a.at_closing))
    }

    /// Whether the 24 balance of a (division, product) pair is closed by a level step after the
    /// batch corrections because an act of the month took the defect from the warehouse at stock
    /// cost (and no act is waiting for the actual cost: such a pair is closed by its division's
    /// level step in any case).
    pub fn defects_from_warehouse(&self, key: &(Sub, Sub)) -> bool {
        self.defect_acts
            .get(key)
            .is_some_and(|v| v.iter().any(|a| a.from_warehouse) && !v.iter().any(|a| a.at_closing))
    }

    /// The closing level that writes off 24 for a (division, product) pair with a defect from the
    /// warehouse: the later of its division's level and the levels of the divisions that output the
    /// product in the month, because the product's batches are final only after that level.
    pub fn defect_level(&self, key: &(Sub, Sub)) -> Result<u8> {
        let mut level = self.settings(&key.0)?.closing_level;
        if let Some(p) = &key.1 {
            for o in &self.outputs {
                if &o.item == p {
                    level = level.max(self.settings(&o.division)?.closing_level);
                }
            }
        }
        Ok(level)
    }

    /// Output movements of a division (all kinds).
    pub fn outputs_of<'s>(&'s self, d: &'s Sub) -> impl Iterator<Item = &'s OutputRec> + 's {
        self.outputs.iter().filter(move |o| o.division == *d)
    }

    /// Services of an auxiliary division to its consumers.
    pub fn aux_of<'s>(&'s self, d: &'s Sub) -> impl Iterator<Item = &'s AuxRec> + 's {
        self.aux.iter().filter(move |a| a.division == *d)
    }

    /// Products of a division with output (not by-products) or services to consumers, in a
    /// stable order.
    pub fn output_products(&self, d: &Sub) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for o in self.outputs_of(d) {
            if o.kind != ReleaseKind::ByProduct && !out.contains(&o.item) {
                out.push(o.item.clone());
            }
        }
        for a in self.aux_of(d) {
            if !out.contains(&a.service) {
                out.push(a.service.clone());
            }
        }
        out
    }

    /// Products of a division with debits on 23 in the month.
    pub fn costed_products(&self, d: &Sub) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for ((div, p, _), a) in &self.ledger.debit23 {
            if div == d
                && let Some(p) = p
                && !a.is_zero()
                && !out.contains(p)
            {
                out.push(p.clone());
            }
        }
        out
    }

    /// Output quantity of a product in a division (stock, services and auxiliary services).
    pub fn output_qty(&self, d: &Sub, product: &str) -> Qty {
        let mut q = Qty::ZERO;
        for o in self.outputs_of(d) {
            if o.item == product && o.kind != ReleaseKind::ByProduct {
                q += o.qty;
            }
        }
        for a in self.aux_of(d) {
            if a.service == product {
                q += a.qty;
            }
        }
        q
    }

    /// The planned amount of a product's output.
    pub fn output_planned(&self, d: &Sub, product: &str) -> Amount {
        let mut a = Amount::ZERO;
        for o in self.outputs_of(d) {
            if o.item == product && o.kind != ReleaseKind::ByProduct {
                a += o.planned;
            }
        }
        for x in self.aux_of(d) {
            if x.service == product {
                a += x.planned;
            }
        }
        a
    }

    /// Manual base value.
    pub fn base(&self, d: &Sub, product: &Sub, purpose: BasePurpose) -> Exact {
        self.bases
            .get(&(d.clone(), product.clone(), purpose))
            .copied()
            // saturate: a product without an allocation base has none
            .unwrap_or(Exact::ZERO)
    }

    /// Whether the month has posted documents of the module (any type).
    pub fn has_documents(&self) -> bool {
        !self.outputs.is_empty()
            || !self.aux.is_empty()
            || !self.wip_counts.is_empty()
            || !self.defect_acts.is_empty()
    }
}

/// The module's documents of a month with the given status: posted documents and drafts are queried
/// separately.
pub fn module_documents(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    status: DocStatus,
) -> Result<Vec<Document>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(documents::TYPES.iter().map(|t| t.to_string()).collect()),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(status),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs.into_iter().filter(|d| !d.deletion_mark).collect())
}
