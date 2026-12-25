//! The in-memory ledger of one division while a level step works on it (23 by product and article),
//! the order of the steps A, B, C, and step **A**: direct costs on 23 without a product are
//! allocated to the month's products by the direct base of the division (Дт 23
//! [article, division, product] Кт 23 [article, division, —]), keeping the article.

use crate::rules::notices::ProductionNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::kinds::{Division as DivisionKind, ExpenseItem, Item};
use engine::prelude::*;
use engine::typed::Kind;
use kernel::Exact;

use crate::closing::production_defects::excess_account;
use crate::closing::{Articles, link_card_23, money};
use crate::documents::allocation_base_input::BasePurpose;
use crate::domain::calc::{Sub, shares};
use crate::model::articles::{Attrs, CostArticle};
use crate::model::divisions::{DirectBase, DivisionSettings};
use crate::queries::month_data::MonthData;
use engine::acc;

/// The in-memory ledger of one division while the step works on it.
pub(super) struct Division<'a> {
    pub(super) data: &'a MonthData,
    pub(super) d: &'a Sub,
    pub(super) s: &'a DivisionSettings,
    /// Balance of 23 by (product, article).
    pub(super) bal: BTreeMap<(Sub, Sub), Amount>,
    /// The month's debit turnover by (product, article), including this step's allocations.
    pub(super) debit: BTreeMap<(Sub, Sub), Amount>,
    pub(super) chart: Option<Chart>,
}

impl<'a> Division<'a> {
    pub(super) fn new(data: &'a MonthData, d: &'a Sub, s: &'a DivisionSettings) -> Self {
        let mut bal = BTreeMap::new();
        let mut debit = BTreeMap::new();
        for ((div, p, e), a) in &data.ledger.bal23 {
            if div == d && !a.is_zero() {
                *bal.entry((p.clone(), e.clone())).or_default() += *a;
            }
        }
        for ((div, p, e), a) in &data.ledger.debit23 {
            if div == d && !a.is_zero() {
                *debit.entry((p.clone(), e.clone())).or_default() += *a;
            }
        }
        Division {
            data,
            d,
            s,
            bal,
            debit,
            chart: None,
        }
    }

    pub(super) fn name(&self) -> &str {
        &self.s.name
    }

    pub(super) fn subs23(&self, article: &Sub, product: &Sub) -> Vec<(&'static str, String)> {
        let mut v = Vec::new();
        if let Some(a) = article {
            v.push((ExpenseItem::CODE, a.clone()));
        }
        if let Some(d) = self.d {
            v.push((DivisionKind::CODE, d.clone()));
        }
        if let Some(p) = product {
            v.push((Item::CODE, p.clone()));
        }
        v
    }

    pub(super) fn chart(&mut self, ctx: &ReadCtx<'_>) -> Result<Chart> {
        if let Some(chart) = &self.chart {
            return Ok(chart.clone());
        }
        let chart = ctx.chart()?;
        self.chart = Some(chart.clone());
        Ok(chart)
    }

    pub(super) fn move23(&mut self, product: &Sub, article: &Sub, amount: Amount, debit: bool) {
        *self
            .bal
            .entry((product.clone(), article.clone()))
            .or_default() += amount;
        if debit {
            *self
                .debit
                .entry((product.clone(), article.clone()))
                .or_default() += amount;
        }
    }

    pub(super) fn run(
        &mut self,
        ctx: &ReadCtx<'_>,
        articles: &Articles,
        attrs: &mut Attrs<'_, '_>,
        out: &mut StepOutcome,
    ) -> Result<()> {
        self.step_a(ctx, attrs, out)?;
        self.step_b(ctx, articles, attrs, out)?;
        self.step_c(ctx, articles, attrs, out)
    }

    /// The materials marked «понад норму» in the requisitions leave the costs of their product
    /// before anything is allocated or valued: Дт 901 (903 — a division of services) Кт 23
    /// [article, division, product] (НП(С)БО 16 п. 11). They are no part of the direct costs the
    /// overhead is distributed by either (unverified: the standard does not name the base).
    pub(super) fn above_norm_to_sales(
        &mut self,
        ctx: &ReadCtx<'_>,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let data = self.data;
        for ((division, product, article), amount) in &data.above_norm {
            if division != self.d {
                continue;
            }
            let chart = self.chart(ctx)?;
            let name = product
                .as_deref()
                .map(|p| ctx.names().get(p))
                // saturate: a key without a product shows blank
                .unwrap_or_default();
            let mut entry = GlEntry::between(
                excess_account(data, self.s),
                acc::PRODUCTION.account(),
                *amount,
            )
            .cr_by_kind(
                &chart,
                crate::domain::calc::sub_ids(&self.subs23(article, product))?,
            )
            .content(format!(
                "Матеріали понад норму «{name}» — до собівартості реалізації"
            ));
            if let Some(p) = product {
                entry = entry.dr_subs([p.clone()]);
            }
            out.movements.entry(entry);
            self.move23(product, article, -*amount, true);
        }
        Ok(())
    }

    /// The debit turnover of a product, summed over the articles whose costing article matches.
    pub(super) fn debit_of(
        &self,
        product: &str,
        attrs: &mut Attrs<'_, '_>,
        pred: impl Fn(CostArticle) -> bool,
    ) -> Result<Exact> {
        let mut sum = Exact::ZERO;
        for ((p, e), a) in &self.debit {
            if p.as_deref() == Some(product) && pred(attrs.of(e.as_deref())?.cost_article) {
                sum += a.exact();
            }
        }
        Ok(sum)
    }

    /// The products that receive a cost without a product: the month's output, otherwise the
    /// products with costs in the month.
    pub(super) fn recipients(&self) -> Vec<String> {
        let out = self.data.output_products(self.d);
        if !out.is_empty() {
            return out;
        }
        let mut v: Vec<String> = Vec::new();
        for ((p, _), a) in &self.debit {
            if let Some(p) = p
                && !a.is_zero()
                && !v.contains(p)
            {
                v.push(p.clone());
            }
        }
        v
    }

    fn step_a(
        &mut self,
        ctx: &ReadCtx<'_>,
        attrs: &mut Attrs<'_, '_>,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let unassigned: Vec<(Sub, Amount)> = self
            .bal
            .iter()
            .filter(|((p, _), a)| p.is_none() && !a.is_zero())
            .map(|((_, e), a)| (e.clone(), *a))
            .collect();
        if unassigned.is_empty() {
            return Ok(());
        }
        let recipients = self.recipients();
        let mut weights: Vec<Exact> = Vec::new();
        let mut base = self.s.direct_base;
        for p in &recipients {
            weights.push(self.direct_weight(base, p, attrs)?);
        }
        if weights.iter().sum::<Exact>().is_zero() && base != DirectBase::OutputQty {
            base = DirectBase::OutputQty;
            weights = recipients
                .iter()
                .map(|p| Exact::from(self.data.output_qty(self.d, p)))
                .collect();
        }
        let total: Amount = unassigned.iter().map(|(_, a)| *a).sum();
        if recipients.is_empty() || weights.iter().sum::<Exact>().is_zero() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::DirectUnassignedWip, format!(
                        "{}: прямі витрати без продукту {} залишено в незавершеному виробництві",
                        self.name(),
                        money(total)
                    )).cause("У місяці немає випуску і витрат на конкретні продукти, тож немає бази розподілу").link(link_card_23(&self.data.org, self.data.period, self.d))),
            );
            return Ok(());
        }
        let chart = self.chart(ctx)?;
        let names = ctx.names();
        let base_label = match base {
            DirectBase::DirectMaterials => "прямі матеріальні витрати",
            DirectBase::OutputQty => "кількість випуску",
            DirectBase::PlannedCost => "планова собівартість випуску",
            DirectBase::Manual => "ручна база",
        };
        for (article, amount) in unassigned {
            let Some(parts) = shares(amount, &weights)? else {
                continue;
            };
            for (p, share) in recipients.iter().zip(parts) {
                if share.is_zero() {
                    continue;
                }
                let product = Some(p.clone());
                out.movements.entry(
                    GlEntry::between(acc::PRODUCTION.account(), acc::PRODUCTION.account(), share)
                        .dr_by_kind(
                            &chart,
                            crate::domain::calc::sub_ids(&self.subs23(&article, &product))?,
                        )
                        .cr_by_kind(
                            &chart,
                            crate::domain::calc::sub_ids(&self.subs23(&article, &None))?,
                        )
                        // The direct costs of the division to its products: a turnover of 23.
                        .internal_turnover()
                        .content(format!(
                            "Розподіл прямих витрат підрозділу на «{}» (база: {base_label})",
                            names.get(p)
                        )),
                );
                self.move23(&product, &article, share, true);
                self.move23(&None, &article, -share, false);
            }
        }
        Ok(())
    }

    fn direct_weight(
        &self,
        base: DirectBase,
        product: &str,
        attrs: &mut Attrs<'_, '_>,
    ) -> Result<Exact> {
        Ok(match base {
            DirectBase::DirectMaterials => {
                self.debit_of(product, attrs, CostArticle::is_material)?
            }
            DirectBase::OutputQty => Exact::from(self.data.output_qty(self.d, product)),
            DirectBase::PlannedCost => self.data.output_planned(self.d, product).exact(),
            DirectBase::Manual => {
                self.data
                    .base(self.d, &Some(product.to_string()), BasePurpose::Direct)
            }
        })
    }
}
