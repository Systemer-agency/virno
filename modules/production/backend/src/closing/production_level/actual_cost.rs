//! Step **C** of a level values the WIP by the method of the division (МР 373 п. 578). The actual
//! cost of the output is `Pool − WIP` by articles, and the output received at the planned cost is
//! corrected to it: Дт 26 / 25 Кт 23 (a negative correction is a red storno), with corrections of
//! the batches in `stock`. Services go to Дт 903, and the services of an auxiliary division go to
//! their consumers at the actual cost (step C-aux).

use crate::rules::notices::ProductionNotice;
use engine::notice::Notice;
use std::collections::{BTreeMap, BTreeSet};

use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::stock::{ADJUSTS_RECORDER, StockMove, item_accounts};
use engine::typed::RegisterRecord;
use engine::typed::{Kind, Ref};
use kernel::Exact;

use super::division::Division;
use crate::closing::{Articles, link_card_23, money};
use crate::documents::wip_count::{Completion, ITEMS, MANUAL, WipLineDraft, planned_part};
use crate::domain::calc::{
    ServiceRecipient, StockOutput, Sub, correct_stock_output, distribute_services, limit_wip,
    shares, sub_ref,
};
use crate::model::articles::{Attrs, CostArticle};
use crate::model::divisions::WipMethod;
use crate::model::plan::planned;
use crate::queries::month_data::AuxKey;
use crate::registers::{CalcRecord, ReleaseKind};
use engine::acc;

impl<'a> Division<'a> {
    pub(super) fn step_c(
        &mut self,
        ctx: &ReadCtx<'_>,
        arts: &Articles,
        attrs: &mut Attrs<'_, '_>,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let mut products: Vec<String> = Vec::new();
        for (p, _) in self.bal.keys() {
            if let Some(p) = p
                && !products.contains(p)
            {
                products.push(p.clone());
            }
        }
        for p in self.data.output_products(self.d) {
            if !products.contains(&p) {
                products.push(p);
            }
        }
        // A defect waiting for the actual cost closes its 24 here even without costs or output.
        for ((div, p), acts) in &self.data.defect_acts {
            if div == self.d
                && let Some(p) = p
                && acts.iter().any(|a| a.at_closing)
                && !products.contains(p)
            {
                products.push(p.clone());
            }
        }
        let mut count_missing = false;
        for p in products {
            self.close_product(ctx, arts, attrs, &p, &mut count_missing, out)?;
        }
        if count_missing {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::WipCountMissing, format!(
                        "{}: метод оцінки НЗВ потребує інвентаризації, але опису за місяць немає — НЗВ прийнято нульовим",
                        self.name()
                    ))),
            );
        }
        // The costs without a product left on the division are its WIP.
        for ((p, e), a) in &self.bal {
            if p.is_none() && !a.is_zero() {
                out.movements.movement(
                    CalcRecord {
                        division: sub_ref(self.d)?,
                        article: sub_ref(e)?,
                        wip: *a,
                        ..CalcRecord::default()
                    }
                    .receipt(),
                );
            }
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_lines,
        reason = "one closing step read top to bottom, kept from before X1"
    )]
    fn close_product(
        &mut self,
        ctx: &ReadCtx<'_>,
        arts: &Articles,
        attrs: &mut Attrs<'_, '_>,
        p: &str,
        count_missing: &mut bool,
        out: &mut StepOutcome,
    ) -> Result<()> {
        let product: Sub = Some(p.to_string());
        let data = self.data;
        let names = ctx.names();
        // P_e: planned credits of the output documents and of the services to consumers
        let mut planned_stock: BTreeMap<Sub, BTreeMap<Id, Amount>> = BTreeMap::new();
        let mut planned_aux: BTreeMap<Sub, BTreeMap<AuxKey, Amount>> = BTreeMap::new();
        for ((div, prod, e), by_doc) in &data.ledger.output_credits {
            if div == self.d && prod.as_deref() == Some(p) {
                planned_stock.insert(e.clone(), by_doc.clone());
            }
        }
        for ((div, prod, e), by_consumer) in &data.ledger.aux_credits {
            if div == self.d && prod.as_deref() == Some(p) {
                planned_aux.insert(e.clone(), by_consumer.clone());
            }
        }
        let mut articles: BTreeSet<Sub> = BTreeSet::new();
        for (prod, e) in self.bal.keys() {
            if prod.as_deref() == Some(p) {
                articles.insert(e.clone());
            }
        }
        articles.extend(planned_stock.keys().cloned());
        articles.extend(planned_aux.keys().cloned());
        let mut pool: BTreeMap<Sub, Amount> = BTreeMap::new();
        let mut planned: BTreeMap<Sub, Amount> = BTreeMap::new();
        for e in &articles {
            let bal = self
                .bal
                .get(&(product.clone(), e.clone()))
                .copied()
                // saturate: a key without movements has a zero balance
                .unwrap_or(Amount::ZERO);
            let pe: Amount = planned_stock
                .get(e)
                .map(|m| m.values().copied().sum())
                // saturate: a product without a planned cost of the article has none
                .unwrap_or(Amount::ZERO)
                + planned_aux
                    .get(e)
                    .map(|m| m.values().copied().sum())
                    // saturate: a product without planned auxiliary services has none
                    .unwrap_or(Amount::ZERO);
            pool.insert(e.clone(), bal + pe);
            planned.insert(e.clone(), pe);
        }
        let stock: Vec<_> = data
            .outputs_of(self.d)
            .filter(|o| o.item == p && o.kind.is_stock())
            .collect();
        let services_qty: Qty = data
            .outputs_of(self.d)
            .filter(|o| o.item == p && o.kind == ReleaseKind::Service)
            .map(|o| o.qty)
            .sum();
        let aux: Vec<_> = data.aux_of(self.d).filter(|a| a.service == p).collect();
        let pname = names.get(p);
        let has_stock = !stock.is_empty();
        let has_services = !services_qty.is_zero() || !aux.is_empty();
        if has_stock && has_services {
            // Documents accept an item only in the table for its kind: the products and
            // semi-finished products of «Звіт виробництва» are not services, while its services and
            // «Звіт допоміжного виробництва» take a service (`production_output::validate`,
            // `aux_service_report`). So one item of the month on both sides is a bug in the
            // program, not a problem in the data.
            return Err(Error::internal(format!(
                "{}: «{pname}» випущено і на склад, і як роботи (послуги)",
                self.name()
            )));
        }
        let defects = data.defects_at_closing(self.d, p);
        if !has_stock && !has_services && defects.is_empty() {
            // With no output, everything stays in WIP.
            let total: Amount = pool.values().copied().sum();
            if !total.is_zero() {
                out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::WipNoOutput, format!(
                        "{}: «{pname}» у місяці не випускали — витрати {} залишено в незавершеному виробництві",
                        self.name(),
                        money(total)
                    ))));
            }
            for (e, a) in &pool {
                if a.is_zero() {
                    continue;
                }
                out.movements.movement(
                    CalcRecord {
                        division: sub_ref(self.d)?,
                        product: sub_ref(&Some(p.to_string()))?,
                        article: sub_ref(e)?,
                        wip: *a,
                        ..CalcRecord::default()
                    }
                    .receipt(),
                );
            }
            return Ok(());
        }
        // W_e is the WIP at the end of the month, valued by the method of the division.
        let mut wip: BTreeMap<Sub, Amount> = BTreeMap::new();
        if self.s.wip_method != WipMethod::None {
            match data.wip_counts.get(self.d) {
                None => *count_missing = true,
                Some(count) => {
                    // The product may be in progress at several stages: one row per stage, the WIP
                    // is their sum; the manual valuation is one table per product, read once.
                    let rows: Vec<WipLineDraft> = count
                        .doc
                        .table_draft(ITEMS)
                        .strict()?
                        .into_iter()
                        .filter(|r| r.product.map(|i| i.to_string()).as_deref() == Some(p))
                        .collect();
                    for (n, row) in rows.iter().enumerate() {
                        if n > 0 && self.s.wip_method == WipMethod::Manual {
                            break;
                        }
                        for (e, a) in self.wip_of(ctx, attrs, p, (&count.doc, row), &pool, out)? {
                            *wip.entry(e).or_default() += a;
                        }
                    }
                }
            }
        }
        let mut actual: BTreeMap<Sub, Amount> = BTreeMap::new();
        let mut final_wip: BTreeMap<Sub, Amount> = BTreeMap::new();
        let mut exceeded = false;
        for (e, pl) in &pool {
            // saturate: a key without movements has a zero balance
            let (w, over) = limit_wip(wip.get(e).copied().unwrap_or(Amount::ZERO), *pl);
            exceeded |= over;
            final_wip.insert(e.clone(), w);
            let a = *pl - w;
            if !a.is_zero() {
                actual.insert(e.clone(), a);
            }
        }
        if exceeded {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::WipExceedsCosts, format!(
                        "{}: оцінка НЗВ «{pname}» за статтями більша за витрати — НЗВ обмежено сумою витрат",
                        self.name()
                    ))),
            );
        }
        let total_actual: Amount = actual.values().copied().sum();
        if total_actual.is_negative() {
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::NegativeActualCost, format!(
                        "{}: фактична собівартість «{pname}» від'ємна ({}): зворотні відходи, супутня продукція і брак, списані з рахунку 23, перевищують витрати на продукт",
                        self.name(),
                        money(total_actual)
                    )))
                // The planned credits of the output are added back to the pool, so only the credits
                // of waste, by-products and defects can make the actual cost negative.
                .cause("Фактична собівартість — це витрати на продукт за місяць мінус оцінка зворотних відходів, супутньої продукції і браку (НП(С)БО 16 п. 11, 12). Оцінка вийшла більшою за витрати (або витрати віднесено на інший продукт чи підрозділ)")
                .link(link_card_23(&data.org, data.period, self.d)),
            );
            return Ok(());
        }
        let chart = self.chart(ctx)?;
        if !defects.is_empty() {
            self.value_defects(
                (&chart, arts),
                (p, &pname),
                &defects,
                has_stock || has_services,
                (&mut actual, &mut final_wip),
                out,
            )?;
            articles.extend(actual.keys().cloned());
            articles.extend(final_wip.keys().cloned());
        }
        let mut corrections: BTreeMap<Sub, Amount> = BTreeMap::new();
        if has_stock {
            let Some(item) =
                ctx.catalog_item_opt(&Id::parse(p).map_err(|e| Error::internal(e.to_string()))?)?
            else {
                return Ok(());
            };
            let policy = ctx.policy(&data.org, data.period.last_day())?;
            let stock_account = item_accounts(&item, &policy)?
                .stock
                .map_or_else(|| acc::FINISHED_GOODS.account(), |a| a.into_account());
            let mut outputs: Vec<StockOutput> = Vec::new();
            for o in &stock {
                let Some(wh) = o.warehouse else { continue };
                let mut by_article: BTreeMap<Sub, Amount> = BTreeMap::new();
                for (e, docs) in &planned_stock {
                    if let Some(a) = docs.get(&o.doc) {
                        *by_article.entry(e.clone()).or_default() += *a;
                    }
                }
                match outputs
                    .iter_mut()
                    .find(|x| x.doc == o.doc && x.warehouse == wh)
                {
                    Some(x) => x.qty += o.qty,
                    None => outputs.push(StockOutput {
                        doc: o.doc,
                        moment: o.moment,
                        warehouse: wh,
                        qty: o.qty,
                        planned: by_article,
                    }),
                }
            }
            let c = correct_stock_output(&actual, &outputs)?;
            for (wh, article, amount) in &c.entries {
                out.movements.entry(
                    GlEntry::between(stock_account.clone(), acc::PRODUCTION.account(), *amount)
                        .dr_subs([p.to_string(), wh.to_string()])
                        .cr_by_kind(
                            &chart,
                            crate::domain::calc::sub_ids(&self.subs23(article, &product))?,
                        )
                        .content(format!(
                            "Коригування собівартості випуску «{pname}» до фактичної"
                        )),
                );
                *corrections.entry(article.clone()).or_default() += *amount;
            }
            if let Some(product) = engine::stored_id(Some(p), "аналітика «Продукція» рахунку 23")?
            {
                for (doc, wh, moment, delta) in &c.batches {
                    out.movements.movement(
                        StockMove::receipt(*wh, product)
                            .batch(*doc)
                            .qty(Qty::ZERO)
                            .amount(*delta)
                            .movement()
                            .attrs(adjusts(doc))
                            .at(*moment),
                    );
                }
            }
        } else if has_services {
            let mut recipients: Vec<ServiceRecipient<Option<AuxKey>>> = Vec::new();
            for a in &aux {
                match recipients
                    .iter_mut()
                    .find(|r| r.key.as_ref() == Some(&a.consumer))
                {
                    Some(r) => r.qty += a.qty,
                    None => {
                        let mut planned_r = BTreeMap::new();
                        for (e, by_consumer) in &planned_aux {
                            if let Some(x) = by_consumer.get(&a.consumer) {
                                planned_r.insert(e.clone(), *x);
                            }
                        }
                        recipients.push(ServiceRecipient {
                            key: Some(a.consumer.clone()),
                            qty: a.qty,
                            planned: planned_r,
                        });
                    }
                }
            }
            if !services_qty.is_zero() {
                recipients.push(ServiceRecipient {
                    key: None,
                    qty: services_qty,
                    planned: BTreeMap::new(),
                });
            }
            for (key, article, amount) in distribute_services(&actual, &recipients)? {
                let credit = self.subs23(&article, &product);
                let entry = match &key {
                    Some((account, division, consumer_product, expense_item, asset)) => {
                        let mut dr: Vec<(&str, String)> = Vec::new();
                        if let Some(e) = expense_item {
                            dr.push(("expense_item", e.clone()));
                        }
                        // 151–153: the actual cost of the services goes into the capital investment
                        // object (НП(С)БО 7 п. 8).
                        if let Some(a) = asset {
                            dr.push((FixedAsset::CODE, a.clone()));
                        }
                        if let Some(dv) = division {
                            dr.push(("division", dv.clone()));
                        }
                        if let Some(cp) = consumer_product {
                            dr.push(("item", cp.clone()));
                        }
                        GlEntry::between(
                            engine::typed::Account::parse(account, &chart)?,
                            acc::PRODUCTION.account(),
                            amount,
                        )
                        .dr_by_kind(&chart, crate::domain::calc::sub_ids(&dr)?)
                        .content(format!(
                            "Послуги допоміжного виробництва «{pname}» за фактичною собівартістю"
                        ))
                    }
                    None => GlEntry::between(
                        acc::COST_OF_SERVICES.account(),
                        acc::PRODUCTION.account(),
                        amount,
                    )
                    .dr_subs([p.to_string()])
                    .content(format!(
                        "Собівартість виконаних робіт, наданих послуг «{pname}»"
                    )),
                };
                // A service to a division on 23 is a turnover of 23 between its keys.
                out.movements.entry(
                    entry
                        .cr_by_kind(&chart, crate::domain::calc::sub_ids(&credit)?)
                        .internal_turnover(),
                );
                *corrections.entry(article).or_default() += amount;
            }
        }
        for e in &articles {
            // saturate: a key without movements has a zero balance
            let w = final_wip.get(e).copied().unwrap_or(Amount::ZERO);
            // saturate: a key without movements has a zero balance
            let a = actual.get(e).copied().unwrap_or(Amount::ZERO);
            // saturate: a key without movements has a zero balance
            let pe = planned.get(e).copied().unwrap_or(Amount::ZERO);
            // saturate: a key without movements has a zero balance
            let corr = corrections.get(e).copied().unwrap_or(Amount::ZERO);
            self.bal.insert((product.clone(), e.clone()), w);
            if w.is_zero() && a.is_zero() && pe.is_zero() && corr.is_zero() {
                continue;
            }
            out.movements.movement(
                CalcRecord {
                    division: sub_ref(self.d)?,
                    product: sub_ref(&Some(p.to_string()))?,
                    article: sub_ref(e)?,
                    wip: w,
                    actual: a,
                    planned: pe,
                    correction: corr,
                }
                .receipt(),
            );
        }
        Ok(())
    }

    /// WIP of a product by articles from its row of the count (МР 373 п. 578, 581–583).
    fn wip_of(
        &self,
        ctx: &ReadCtx<'_>,
        attrs: &mut Attrs<'_, '_>,
        p: &str,
        (count, row): (&Document, &WipLineDraft),
        pool: &BTreeMap<Sub, Amount>,
        out: &mut StepOutcome,
    ) -> Result<BTreeMap<Sub, Amount>> {
        let mut wip: BTreeMap<Sub, Amount> = BTreeMap::new();
        // saturate: a blank quantity in a posted count means nothing is in progress
        let qty = row.qty.unwrap_or(Qty::ZERO);
        let c = Completion::of_row(row.completion).share();
        let names = ctx.names();
        let method = self.s.wip_method;
        if method == WipMethod::Manual {
            for r in count.table_draft(MANUAL).strict()? {
                if r.product.map(|i| i.to_string()).as_deref() == Some(p)
                    && let Some(a) = r.expense_item
                {
                    *wip.entry(Some(a.to_string())).or_default() +=
                        // saturate: a blank amount in a manual row of a posted count means zero
                        r.amount.unwrap_or(Amount::ZERO);
                }
            }
            return Ok(wip);
        }
        let product_id = Id::parse(p).map_err(|e| Error::internal(e.to_string()))?;
        let plan = planned(ctx, &self.data.org, Ref::new(product_id), count.date)?;
        if method == WipMethod::Materials {
            // saturate: a blank materials amount in a posted count means zero
            let materials_amount = row.materials_amount.unwrap_or(Amount::ZERO);
            if materials_amount.is_positive() {
                let mut keys: Vec<Sub> = Vec::new();
                let mut weights: Vec<Exact> = Vec::new();
                for (e, pl) in pool {
                    if attrs.of(e.as_deref())?.cost_article == CostArticle::Materials {
                        keys.push(e.clone());
                        weights.push(pl.exact().max_of(Exact::ZERO));
                    }
                }
                if let Some(parts) = shares(materials_amount, &weights)? {
                    for (k, a) in keys.into_iter().zip(parts) {
                        wip.insert(k, a);
                    }
                } else if let Some(first) = keys.first() {
                    wip.insert(first.clone(), materials_amount);
                } else if let Some(m) = &plan {
                    for l in &m.lines {
                        let article = l.article.to_string();
                        if attrs.of(Some(&article))?.cost_article == CostArticle::Materials {
                            wip.insert(Some(article), materials_amount);
                            break;
                        }
                    }
                }
                return Ok(wip);
            }
        }
        let Some(plan) = plan else {
            if !qty.is_zero() {
                out.diagnostics.push(Diagnostic::from(Notice::new(
                    ProductionNotice::WipPlanMissing,
                    format!(
                        "{}: НЗВ «{}» не оцінено — немає планової собівартості на дату інвентаризації",
                        self.name(),
                        names.get(p)
                    ),
                )));
            }
            return Ok(wip);
        };
        for l in &plan.lines {
            let a = attrs.of(Some(&l.article.to_string()))?.cost_article;
            let value = planned_part(method, a, l.amount, qty, c);
            if !value.is_zero() {
                *wip.entry(Some(l.article.to_string())).or_default() += value;
            }
        }
        Ok(wip)
    }
}

/// The attributes of a correction of a batch: the receipt document it adjusts
/// (`engine::stock::ADJUSTS_RECORDER`).
fn adjusts(doc: &Id) -> Value {
    let mut attrs = serde_json::Map::new();
    attrs.insert(ADJUSTS_RECORDER.to_string(), Value::String(doc.to_string()));
    Value::Object(attrs)
}
