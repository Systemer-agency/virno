//! Defects closed by a level step (Інструкція № 291, рахунок 24; НП(С)БО 16 п. 11). Final shop
//! defects posted without a planned cost are valued at the month's actual cost of a unit, and
//! defects taken from the warehouse are written off after the costing has revalued them, by the
//! rules of step 33.

use crate::rules::notices::ProductionNotice;
use engine::notice::Notice;
use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::RegisterRecord;
use kernel::{Exact, Rounding, Share};
use print::format;

use super::division::Division;
use super::{LevelStep, Within};
use crate::closing::production_defects::{
    DefectTarget, act_exceeds, act_shares, booked_cost, negative_balance, split_by_norm, write_off,
};
use crate::closing::{Articles, link_card_23, money};
use crate::domain::calc::{Sub, shares, sub_ref};
use crate::model::divisions::WipMethod;
use crate::queries::month_data::{DefectActRec, MonthData};
use crate::registers::CalcRecord;
use engine::acc;

impl LevelStep {
    /// Writes off 24 for the pairs with a defect taken from the warehouse whose batches are final
    /// at this level, by the rules of step 33 (НП(С)БО 16 п. 11): above the norms to the cost of
    /// sales, within the norms to 23 [Втрати від браку] of the product. For a division of this
    /// level, the loss was already put in the pool of the product before step C (`assumed`), so it
    /// is in the actual cost of the month's output, or stays in the WIP if there is no output. A
    /// division of a lower level is already closed: the loss stays in its WIP and joins the cost of
    /// next month's output. Returns the within-norm losses of the pairs of this level's divisions.
    pub(super) fn close_warehouse_defects(
        &self,
        read: &ReadCtx<'_>,
        data: &MonthData,
        articles: &Articles,
        assumed: &Within,
        force: bool,
        out: &mut StepOutcome,
    ) -> Result<Within> {
        let chart = read.chart()?;
        let names = read.names();
        let mut written = Within::new();
        for (key, acts) in &data.defect_acts {
            if !data.defects_from_warehouse(key) || data.defect_level(key)? != self.level {
                continue;
            }
            let in_pool = data.settings(&key.0)?.closing_level == self.level;
            // saturate: a key without movements has a zero balance
            let balance = data.ledger.bal24.get(key).copied().unwrap_or(Amount::ZERO);
            let division = data.settings(&key.0)?.name;
            // saturate: a key without a product shows blank
            let pname = key.1.as_deref().map(|x| names.get(x)).unwrap_or_default();
            if balance.is_negative() {
                out.diagnostics.push(negative_balance(
                    &data.org,
                    data.period,
                    &division,
                    &pname,
                    balance,
                ));
                continue;
            }
            if balance.is_zero() {
                continue;
            }
            let shares = act_shares(data, key, acts, |a| booked_cost(data, key, a));
            let (mut norm, mut excess) = split_by_norm(balance, &shares)?;
            if norm.is_negative() || excess.is_negative() {
                out.diagnostics
                    .push(act_exceeds(&data.org, data.period, &division, &pname));
                continue;
            }
            if in_pool {
                if !norm.is_zero() {
                    written.insert(key.clone(), norm);
                }
                // saturate: a key without movements has a zero balance
                let pooled = assumed.get(key).copied().unwrap_or(Amount::ZERO);
                if force && pooled != norm {
                    // The rounding rule of the search: if it did not settle (the secant oscillates
                    // on a cent), the pool keeps the assumed loss, and the cents of the difference
                    // go to the cost of sales with the loss above the norms, so that 23 = WIP and
                    // 24 = 0; the write-off entry shows them. This is a rounding difference of the
                    // method, not a notice, because no data of the accountant change it. (No case
                    // reaches it, so it has no code in the catalogue.)
                    excess += norm - pooled;
                    norm = pooled;
                }
            }
            write_off(
                &chart,
                articles,
                data,
                DefectTarget {
                    division: &key.0,
                    product: &key.1,
                    name: &pname,
                },
                (norm, excess),
                &mut out.movements,
            )?;
            if norm.is_zero() {
                continue;
            }
            let has_output = key
                .1
                .as_ref()
                .is_some_and(|p| data.output_products(&key.0).contains(p));
            if in_pool && has_output {
                out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::DefectWarehouseInCost, format!(
                        "{division}: втрати від браку «{pname}», виявленого на складі, у межах норм {} включено до собівартості випуску місяця",
                        money(norm)
                    ))));
                continue;
            }
            if !in_pool {
                out.movements.movement(
                    CalcRecord {
                        division: sub_ref(&key.0)?,
                        product: sub_ref(&key.1)?,
                        article: Some(engine::typed::Ref::new(articles.defects)),
                        wip: norm,
                        ..CalcRecord::default()
                    }
                    .receipt(),
                );
            }
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ProductionNotice::DefectWarehouseWip,
                format!(
                    "{division}: втрати від браку «{pname}», виявленого на складі, у межах норм {} залишено в незавершеному виробництві — у місяці підрозділ не випускав цього продукту, тож вони увійдуть у собівартість випуску наступного місяця",
                    money(norm)
                ),
            )));
        }
        Ok(written)
    }
}

impl<'a> Division<'a> {
    /// Values the final defects of the shop that wait for the actual cost (their acts were posted
    /// without a planned cost) and writes off 24 of the product (Інструкція № 291, рахунок 24 «Брак
    /// у виробництві»; НП(С)БО 16 п. 11).
    ///
    /// The defective units share the actual cost of the month with the good output:
    /// `V = (Pool − WIP) × q_defect / (q_output + q_defect)`, by articles in proportion to their
    /// actual cost. Without output the defect takes all of `Pool − WIP` if a count of the WIP has
    /// separated what is left in production; without such a count the costs stay in the WIP and the
    /// defect is not valued. The entry is Дт 24 [division, product] Кт 23
    /// [article, division, product]. The balance of 24 (`V` and the planned valuations of other
    /// acts less the waste, the recoveries and the claims) is written off as in step 33: within the
    /// norms to 23 [Втрати від браку], where it joins the actual cost of the output (or stays in
    /// the WIP of the product without output), above them to the cost of sales (Дт 901 / 903).
    ///
    /// `(p, pname)` is the product and its name; `(actual, final_wip)` is the actual cost of the
    /// month and the WIP left at its end, by articles.
    pub(super) fn value_defects(
        &mut self,
        (chart, arts): (&Chart, &Articles),
        (p, pname): (&str, &str),
        acts: &[&DefectActRec],
        has_output: bool,
        (actual, final_wip): (&mut BTreeMap<Sub, Amount>, &mut BTreeMap<Sub, Amount>),
        out: &mut StepOutcome,
    ) -> Result<()> {
        let data = self.data;
        let key = (self.d.clone(), Some(p.to_string()));
        let q: Qty = acts.iter().map(|a| a.qty).sum();
        let output_qty = data.output_qty(self.d, p);
        let total: Amount = actual.values().copied().sum();
        let numbers = acts
            .iter()
            .map(|a| a.number.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        // Without output the costs of the month are the WIP unless a count of the WIP has separated
        // what is left in production: only then the rest belongs to the defect.
        let counted = self.s.wip_method != WipMethod::None && data.wip_counts.contains_key(self.d);
        let value = if !has_output && !counted {
            for (e, a) in std::mem::take(actual) {
                *final_wip.entry(e).or_default() += a;
            }
            out.diagnostics.push(
                Diagnostic::from(Notice::new(ProductionNotice::DefectNoOutput, format!(
                        "{}: брак «{pname}» ({numbers}) не оцінено — у місяці немає випуску продукту, тож фактичну собівартість одиниці не визначити; витрати залишено в незавершеному виробництві",
                        self.name()
                    ))),
            );
            Amount::ZERO
        } else if !total.is_positive() || !q.is_positive() {
            out.diagnostics.push(
                Notice::new(
                    ProductionNotice::DefectNoCosts,
                    format!(
                        "{}: брак «{pname}» ({numbers}) оцінено нулем — у місяці немає фактичних витрат на продукт",
                        self.name()
                    ),
                )
                .cause("У місяці немає фактичних витрат на продукт підрозділу: перевірте підрозділ і продукт в акті про брак та у вимогах на матеріали")
                .link(link_card_23(&data.org, data.period, self.d))
                .into(),
            );
            Amount::ZERO
        } else if output_qty.is_zero() {
            total
        } else {
            // The share of the defective units among all the units of the month.
            let all = Exact::from(output_qty) + Exact::from(q);
            match Share::of(Exact::from(q), all) {
                Some(Ok(share)) => total.part(share, Rounding::Kopeck),
                // A quantity outside the whole (a negative output): the ratio as it is
                // saturate: a zero whole (no output and no defects) has no share.
                Some(Err(_)) | None => Exact::from(q).checked_div(all).map_or(Amount::ZERO, |r| {
                    (total.exact() * r).round(Rounding::Kopeck)
                }),
            }
        };
        if !value.is_zero() {
            let keys: Vec<Sub> = actual.keys().cloned().collect();
            let weights: Vec<Exact> = keys
                .iter()
                .map(|e| {
                    actual
                        .get(e)
                        // saturate: zero if the actual cost is unknown
                        .map_or(Exact::ZERO, |a| a.exact().max_of(Exact::ZERO))
                })
                .collect();
            // saturate: a zero quantity has no unit price
            let unit = value.unit_price(q).unwrap_or(Price::ZERO);
            if let Some(parts) = shares(value, &weights)? {
                let defect_subs = self.subs23(&None, &key.1);
                for (e, part) in keys.iter().zip(parts) {
                    if part.is_zero() {
                        continue;
                    }
                    out.movements.entry(
                        GlEntry::between(
                            acc::PRODUCTION_DEFECTS.account(),
                            acc::PRODUCTION.account(),
                            part,
                        )
                        .dr_by_kind(chart, crate::domain::calc::sub_ids(&defect_subs)?)
                        .cr_by_kind(
                            chart,
                            crate::domain::calc::sub_ids(&self.subs23(e, &key.1))?,
                        )
                        .content(format!(
                            "Брак «{pname}» за фактичною собівартістю ({numbers})"
                        )),
                    );
                    if let Some(a) = actual.get_mut(e) {
                        *a -= part;
                    }
                }
            }
            out.diagnostics.push(Diagnostic::from(Notice::new(ProductionNotice::DefectValuedAtActual, format!(
                    "{}: брак «{pname}» {} од. ({numbers}) оцінено за фактичною собівартістю одиниці {} — {}",
                    self.name(),
                    format::qty(q),
                    format::price(unit),
                    money(value)
                ))));
        }
        // saturate: a key without movements has a zero balance
        let balance = data.ledger.bal24.get(&key).copied().unwrap_or(Amount::ZERO) + value;
        if balance.is_negative() {
            out.diagnostics.push(negative_balance(
                &data.org,
                data.period,
                self.name(),
                pname,
                balance,
            ));
            return Ok(());
        }
        if balance.is_zero() {
            return Ok(());
        }
        // saturate: a key without defect acts has none
        let acts = data.defect_acts.get(&key).cloned().unwrap_or_default();
        // An act valued here brings its share of the valuation as its cost.
        let shares = act_shares(data, &key, &acts, |a| {
            if !a.at_closing {
                booked_cost(data, &key, a)
            } else {
                (value.exact() * Exact::from(a.qty))
                    .checked_div(Exact::from(q))
                    // saturate: the divisor is the positive quantity of the act
                    .unwrap_or(Exact::ZERO)
            }
        });
        let (norm, excess) = split_by_norm(balance, &shares)?;
        if norm.is_negative() || excess.is_negative() {
            out.diagnostics
                .push(act_exceeds(&data.org, data.period, self.name(), pname));
            return Ok(());
        }
        write_off(
            chart,
            arts,
            data,
            DefectTarget {
                division: self.d,
                product: &key.1,
                name: pname,
            },
            (norm, excess),
            &mut out.movements,
        )?;
        if !norm.is_zero() {
            let target = if has_output { actual } else { final_wip };
            *target.entry(Some(arts.defects.to_string())).or_default() += norm;
        }
        Ok(())
    }
}
