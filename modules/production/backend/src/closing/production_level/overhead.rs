//! Step **B** of a level allocates the division's overhead (91): variable in full, fixed within the
//! normal capacity, the rest to the cost of sales (НП(С)БО 16 п. 16; Дт 23
//! [ЗВВ змінні / постійні, division, product] Кт 91, Дт 901 (903) Кт 91).

use crate::rules::notices::ProductionNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::kinds::{Division as DivisionKind, ExpenseItem};
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::RegisterRecord;
use kernel::Exact;
use print::format;

use super::division::Division;
use crate::closing::{Articles, link_card, money};
use crate::documents::allocation_base_input::BasePurpose;
use crate::domain::calc::{Capacity, OverheadInput, OverheadLine, Sub, allocate_overhead, sub_ref};
use crate::model::articles::{Attrs, Behavior, CostArticle};
use crate::model::divisions::{CapacityMeasure, OutputKind, OverheadBase};
use crate::registers::{CapacityRecord, OverheadRecord, ReleaseKind};
use engine::acc;

impl<'a> Division<'a> {
    fn overhead_weight(
        &self,
        base: OverheadBase,
        product: &str,
        attrs: &mut Attrs<'_, '_>,
    ) -> Result<Exact> {
        Ok(match base {
            OverheadBase::DirectWages => {
                self.debit_of(product, attrs, |a| a == CostArticle::Wages)?
            }
            OverheadBase::DirectCosts => {
                self.debit_of(product, attrs, CostArticle::in_direct_costs_base)?
            }
            OverheadBase::DirectMaterials => {
                self.debit_of(product, attrs, CostArticle::is_material)?
            }
            OverheadBase::OutputQty => Exact::from(self.data.output_qty(self.d, product)),
            OverheadBase::PlannedCost => self.data.output_planned(self.d, product).exact(),
            OverheadBase::Manual => {
                self.data
                    .base(self.d, &Some(product.to_string()), BasePurpose::Overhead)
            }
        })
    }

    fn actual_capacity(
        &self,
        bases: &[(Sub, Exact)],
        attrs: &mut Attrs<'_, '_>,
    ) -> Result<Capacity> {
        Ok(Capacity::new(match self.s.capacity_measure {
            CapacityMeasure::OutputQty => {
                let mut stock = Exact::ZERO;
                let mut services = Exact::ZERO;
                for o in self.data.outputs_of(self.d) {
                    match o.kind {
                        ReleaseKind::Product | ReleaseKind::Semi => stock += Exact::from(o.qty),
                        ReleaseKind::Service => services += Exact::from(o.qty),
                        // A by-product is not the output the capacity measures.
                        ReleaseKind::ByProduct => {}
                    }
                }
                for a in self.data.aux_of(self.d) {
                    services += Exact::from(a.qty);
                }
                // A services division measures its capacity in the services it rendered.
                if stock.is_zero() { services } else { stock }
            }
            CapacityMeasure::DirectWages => {
                if self.s.overhead_base == OverheadBase::DirectWages {
                    bases.iter().map(|(_, b)| *b).sum()
                } else {
                    let mut sum = Exact::ZERO;
                    for (p, _) in bases {
                        if let Some(p) = p {
                            sum += self.debit_of(p, attrs, |a| a == CostArticle::Wages)?;
                        }
                    }
                    sum
                }
            }
            CapacityMeasure::Manual => self.data.base(self.d, &None, BasePurpose::Capacity),
        }))
    }

    pub(super) fn step_b(
        &mut self,
        ctx: &ReadCtx<'_>,
        articles: &Articles,
        attrs: &mut Attrs<'_, '_>,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let mut lines: Vec<OverheadLine> = Vec::new();
        for ((div, article), a) in &self.data.ledger.bal91 {
            if div != self.d || a.is_zero() {
                continue;
            }
            lines.push(OverheadLine {
                article: article.clone(),
                behavior: attrs.of(article.as_deref())?.overhead_behavior,
                amount: *a,
            });
        }
        if lines.is_empty() {
            return Ok(());
        }
        let recipients = self.recipients();
        let mut bases: Vec<(Sub, Exact)> = Vec::new();
        for p in &recipients {
            let w = self.overhead_weight(self.s.overhead_base, p, attrs)?;
            bases.push((Some(p.clone()), w));
        }
        // If a division with output has a zero base (no wages, say), the output quantity takes its
        // place, so that a working division's overhead stays in the cost of its products (НП(С)БО
        // 16 п. 15–16). Without output, the overhead goes to the cost of sales below.
        if bases.iter().map(|(_, b)| *b).sum::<Exact>().is_zero()
            && self.s.overhead_base != OverheadBase::OutputQty
        {
            let by_qty: Vec<(Sub, Exact)> = recipients
                .iter()
                .map(|p| {
                    (
                        Some(p.clone()),
                        Exact::from(self.data.output_qty(self.d, p)),
                    )
                })
                .collect();
            if !by_qty.iter().map(|(_, b)| *b).sum::<Exact>().is_zero() {
                out.diagnostics.push(Diagnostic::from(Notice::new(
                    ProductionNotice::OverheadBaseFallback,
                    format!(
                        "{}: база розподілу ЗВВ «{}» дорівнює нулю — ЗВВ розподілено пропорційно кількості випуску",
                        self.name(),
                        self.s.overhead_base.label().to_lowercase()
                    ),
                )));
                bases = by_qty;
            }
        }
        let actual = self.actual_capacity(&bases, attrs)?;
        let normal = self.s.normal_capacity;
        let r = allocate_overhead(&OverheadInput {
            lines: &lines,
            bases: &bases,
            actual_capacity: actual,
            normal_capacity: normal,
            method: self.data.policy.fixed_overhead_method,
            fixed_norm: self.s.fixed_overhead_norm,
        })?;
        let chart = self.chart(ctx)?;
        let cost_account = match self.s.output_kind {
            OutputKind::Services => acc::COST_OF_SERVICES.account(),
            OutputKind::Products => acc::COST_OF_FINISHED_GOODS_SOLD.account(),
        };
        let pct = r
            .ratio
            .map(|k| {
                format!(
                    " (потужність {} %)",
                    format::decimal(k.percent_value(), 2, 2)
                )
            })
            // saturate: a division without its normal capacity has no percent of it in the text
            .unwrap_or_default();
        // The entries that credit 91, in their order, with the article: the credit is set by the
        // balance rows below.
        let mut credits: Vec<(Sub, GlEntry)> = Vec::new();
        let mut variable_total = Amount::ZERO;
        let mut fixed_alloc = Amount::ZERO;
        for share in &r.shares {
            let target = match share.behavior {
                Behavior::Variable => {
                    variable_total += share.amount;
                    &articles.overhead_variable
                }
                Behavior::Fixed => {
                    fixed_alloc += share.amount;
                    &articles.overhead_fixed
                }
            };
            let target = Some(target.to_string());
            let content = match share.behavior {
                Behavior::Variable => "Розподіл змінних загальновиробничих витрат".to_string(),
                Behavior::Fixed => format!("Розподіл постійних загальновиробничих витрат{pct}"),
            };
            credits.push((
                share.article.clone(),
                GlEntry::between(
                    acc::PRODUCTION.account(),
                    acc::OVERHEADS.account(),
                    share.amount,
                )
                .dr_by_kind(
                    &chart,
                    crate::domain::calc::sub_ids(&self.subs23(&target, &share.product))?,
                )
                .content(content),
            ));
            self.move23(&share.product, &target, share.amount, true);
            out.movements.movement(
                OverheadRecord {
                    division: sub_ref(self.d)?,
                    article: sub_ref(&share.article)?,
                    behavior: Some(share.behavior),
                    product: sub_ref(&share.product)?,
                    allocated: share.amount,
                    // The register keeps the product's base with two decimals.
                    base: bases
                        .iter()
                        .find(|(p, _)| *p == share.product)
                        .map(|(_, b)| b.round(kernel::Rounding::Kopeck))
                        // saturate: a product without an allocation base counts as zero
                        .unwrap_or(Amount::ZERO),
                    ..OverheadRecord::default()
                }
                .receipt(),
            );
        }
        let mut unallocated_total = Amount::ZERO;
        for (article, amount) in &r.unallocated {
            unallocated_total += *amount;
            let content = if r.base_zero {
                "Загальновиробничі витрати без бази розподілу — до собівартості реалізації"
                    .to_string()
            } else {
                format!("Нерозподілені постійні загальновиробничі витрати{pct}")
            };
            credits.push((
                article.clone(),
                GlEntry::between(cost_account.clone(), acc::OVERHEADS.account(), *amount)
                    .content(content),
            ));
        }
        for e in self.credit91_by_rows(&chart, credits)? {
            out.movements.entry(e);
        }
        for l in &lines {
            let allocated = r
                .allocated
                .iter()
                .filter(|(a, _)| *a == l.article)
                .map(|(_, x)| *x)
                .sum::<Amount>();
            let unallocated = r
                .unallocated
                .iter()
                .filter(|(a, _)| *a == l.article)
                .map(|(_, x)| *x)
                .sum::<Amount>();
            out.movements.movement(
                OverheadRecord {
                    division: sub_ref(self.d)?,
                    article: sub_ref(&l.article)?,
                    behavior: Some(l.behavior),
                    amount: l.amount,
                    unallocated,
                    allocated,
                    ..OverheadRecord::default()
                }
                .receipt(),
            );
        }
        out.movements.movement(
            CapacityRecord {
                division: sub_ref(self.d)?,
                measure: Some(self.s.capacity_measure),
                actual: actual.stored(),
                // saturate: a division without its normal capacity stores none (П(С)БО 16 п. 12: all the fixed overhead is allocated)
                normal: normal.unwrap_or(Capacity::ZERO).stored(),
            }
            .receipt(),
        );
        let fixed_total: Amount = lines
            .iter()
            .filter(|l| l.behavior == Behavior::Fixed)
            .map(|l| l.amount)
            .sum();
        let card91 = link_card(
            &self.data.org,
            self.data.period,
            acc::OVERHEADS.code(),
            Some(self.d),
        );
        if r.base_zero {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::OverheadBaseZero, format!(
                        "{}: загальновиробничі витрати {} віднесено на собівартість реалізації ({cost_account}) — немає бази розподілу",
                        self.name(),
                        money(unallocated_total)
                    )).cause("У місяці підрозділ не випускав продукції і не мав прямих витрат на продукти (база розподілу дорівнює нулю)").link(card91)),
            );
            return Ok(());
        }
        if r.capacity_missing {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::NormalCapacityMissing, format!(
                        "{}: нормальну потужність не задано — постійні ЗВВ {} розподілено повністю",
                        self.name(),
                        money(fixed_total)
                    )).cause("НП(С)БО 16 п. 16: постійні ЗВВ розподіляються на продукцію в межах нормальної потужності, решта — до собівартості реалізації")),
            );
        }
        if r.norm_missing {
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ProductionNotice::OverheadNormMissing,
                format!(
                    "{}: для розподілу за нормативною ставкою немає нормативних постійних ЗВВ або нормальної потужності — застосовано коефіцієнт потужності",
                    self.name()
                ),
            )));
        }
        // Capacity counted in pieces of different products adds up units of different labor (a
        // wardrobe and a chest of drawers). The normal capacity is «очікуваний середній обсяг
        // діяльності» (НП(С)БО 16 п. 16), and for several products it is measured in comparable
        // units: standard hours, machine hours, direct wages (unverified: the norm does not name
        // the unit). This is an information notice with advice, not a warning: the figures follow
        // the policy the enterprise chose, and a monthly warning about a setting teaches users to
        // skip the diagnostics. The allocation stays as set.
        if self.s.capacity_measure == CapacityMeasure::OutputQty
            && normal.is_some_and(|n| !n.is_zero())
            && fixed_total.is_positive()
        {
            let mut products: Vec<&str> = Vec::new();
            for o in self.data.outputs_of(self.d) {
                if o.kind.is_stock() && !products.contains(&o.item.as_str()) {
                    products.push(&o.item);
                }
            }
            if products.len() > 1 {
                let names = ctx.names();
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ProductionNotice::CapacityMixedProducts, format!(
                            "{}: фактичну потужність {} пораховано в кількості випуску {} різних виробів ({}) — коефіцієнт потужності складає непорівнянні одиниці",
                            self.name(),
                            format::decimal(actual.exact().decimal(), 0, 3),
                            products.len(),
                            products
                                .iter()
                                .map(|p| format!("«{}»", names.get(p)))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )).cause("Нормальна потужність — очікуваний середній обсяг діяльності (НП(С)БО 16 п. 16); вироби різної трудомісткості в штуках не порівнянні, тож частка постійних ЗВВ у собівартості залежить від асортименту, а не від завантаження цеху")),
                );
            }
        }
        let capacity = match normal {
            Some(n) if !n.is_zero() => format!(
                "; потужність {} / {} ({})",
                format::decimal(actual.exact().decimal(), 0, 3),
                format::decimal(n.exact().decimal(), 0, 3),
                self.s.capacity_measure.label()
            ),
            _ => String::new(),
        };
        out.diagnostics.push(Diagnostic::from(Notice::new(
            ProductionNotice::OverheadAllocated,
            format!(
                "{}: розподілено ЗВВ — змінні {}, постійні {} з {}, не розподілено {}{capacity}",
                self.name(),
                money(variable_total),
                money(fixed_alloc),
                money(fixed_total),
                money(unallocated_total)
            ),
        )));
        Ok(())
    }

    /// Splits the Кт 91 of the step's entries by the balance rows of 91 behind the key (division,
    /// article) as read (Інструкція № 291, рах. 91 — аналітика «за місцями виникнення, центрами і
    /// статтями (видами) витрат»). With one row, the entries take its division as they were posted,
    /// or none when the policy's default division stood in for it. With several rows (with and
    /// without a division), `Amount::allocate_table` splits the entries of the article, so that
    /// each row is credited exactly its balance and 91 closes by every row, not only by the key.
    /// The entries keep their order.
    fn credit91_by_rows(
        &self,
        chart: &Chart,
        credits: Vec<(Sub, GlEntry)>,
    ) -> Result<Vec<GlEntry>> {
        let mut by_article: BTreeMap<Sub, Vec<usize>> = BTreeMap::new();
        for (i, (article, _)) in credits.iter().enumerate() {
            by_article.entry(article.clone()).or_default().push(i);
        }
        // What each entry becomes: one entry per balance row it credits.
        let mut split: Vec<Vec<GlEntry>> = vec![Vec::new(); credits.len()];
        for (article, indices) in by_article {
            let mut rows: Vec<(Sub, Amount)> = Vec::new();
            if let Some(raw) = self
                .data
                .ledger
                .raw91
                .get(&(self.d.clone(), article.clone()))
            {
                rows.extend(
                    raw.iter()
                        .filter(|(_, a)| !a.is_zero())
                        .map(|(d, a)| (d.clone(), *a)),
                );
            }
            if rows.is_empty() {
                rows.push((self.d.clone(), Amount::ZERO));
            }
            let credit = |division: &Sub| -> Vec<(&'static str, String)> {
                let mut v = Vec::new();
                if let Some(a) = &article {
                    v.push((ExpenseItem::CODE, a.clone()));
                }
                if let Some(d) = division {
                    v.push((DivisionKind::CODE, d.clone()));
                }
                v
            };
            if let [(division, _)] = rows.as_slice() {
                for &i in &indices {
                    let e = credits[i].1.clone();
                    split[i].push(
                        e.cr_by_kind(chart, crate::domain::calc::sub_ids(&credit(division))?),
                    );
                }
                continue;
            }
            let parts: Vec<Amount> = indices.iter().map(|&i| credits[i].1.amount).collect();
            let nets: Vec<Amount> = rows.iter().map(|(_, a)| *a).collect();
            let cells = Amount::allocate_table(&parts, &nets)
                .map_err(|e| Error::internal(e.to_string()))?;
            for (&i, by_row) in indices.iter().zip(cells) {
                for ((division, _), part) in rows.iter().zip(by_row) {
                    if part.is_zero() {
                        continue;
                    }
                    let mut entry = credits[i].1.clone();
                    entry.amount = part;
                    split[i].push(
                        entry.cr_by_kind(chart, crate::domain::calc::sub_ids(&credit(division))?),
                    );
                }
            }
        }
        Ok(split.into_iter().flatten().collect())
    }
}
