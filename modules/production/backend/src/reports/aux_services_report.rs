//! «Розподіл послуг допоміжних виробництв» (`production.aux_services_report`): for every auxiliary
//! division and service of the period, the quantity rendered, its actual cost, the tariff per unit
//! and the consumers (account, division, product, quantity, amount). A consumer's amount is
//! everything credited to it from 23 of the service: the planned cost posted by the auxiliary
//! service report and the closing's correction (step C-aux).

use std::collections::BTreeMap;

use engine::assets::FixedAsset;
use engine::kinds::{Division, ExpenseItem, Item};
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Kind, RegisterRecord};

use super::{RangeParams, card, name_of, org_range, read_params};
use crate::domain::calc::Sub;
use crate::model::divisions;
use crate::queries::month_data::AuxKey;
use crate::registers::AuxRecord;
use engine::acc;

static NAME: ColumnKey<String> = ColumnKey::flow("name");
static ACCOUNT: ColumnKey<String> = ColumnKey::flow("account");
static DIVISION: ColumnKey<String> = ColumnKey::flow("division");
static PRODUCT: ColumnKey<String> = ColumnKey::flow("product");
static QTY: ColumnKey<Qty> = ColumnKey::flow("qty");
static AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
static TARIFF: ColumnKey<Price> = ColumnKey::flow("tariff");

pub struct AuxServicesReport;

impl Report for AuxServicesReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "production.aux_services_report",
            "Розподіл послуг допоміжних виробництв",
        )
        .params(RangeParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, from, to) = org_range(&read_params(params)?)?;
        let chart = ctx.chart()?;
        // Quantities by (division, service) → consumer.
        let mut qty: BTreeMap<(Sub, String), BTreeMap<AuxKey, Qty>> = BTreeMap::new();
        for m in ctx.movements(
            &MovementQuery::new(AuxRecord::CODE, org)
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to)),
        )? {
            let r = AuxRecord::from_movement(&m)?;
            let Some(service) = r.service else {
                continue;
            };
            let key: AuxKey = (
                // saturate: a consumer's blank account shows as blank
                r.consumer_account.unwrap_or_default(),
                r.consumer_division.map(|d| d.to_string()),
                r.consumer_product.map(|p| p.to_string()),
                r.expense_item.map(|e| e.to_string()),
                r.asset.map(|a| a.to_string()),
            );
            *qty.entry((r.aux_division.map(|d| d.to_string()), service.to_string()))
                .or_default()
                .entry(key)
                .or_default() += r.qty;
        }
        // Amounts credited from 23 of the service to each consumer account.
        let mut amounts: BTreeMap<(Sub, String), BTreeMap<AuxKey, Amount>> = BTreeMap::new();
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            cr: Some(acc::PRODUCTION.to_string()),
            ..Default::default()
        })? {
            let g = &e.entry;
            let (Some(service), d) = (g.cr_sub[2].clone(), g.cr_sub[1].clone()) else {
                continue;
            };
            let Some(consumers) = qty.get(&(d.clone(), service.clone())) else {
                continue;
            };
            let acc_dr = chart.get(&g.dr);
            let at = |kind: &str| -> Sub {
                acc_dr
                    .and_then(|x| x.subconto_index(kind))
                    .and_then(|i| g.dr_sub[i].clone())
            };
            let key: AuxKey = (
                g.dr.to_string(),
                at(Division::CODE),
                at(Item::CODE),
                at(ExpenseItem::CODE),
                at(FixedAsset::CODE),
            );
            if consumers.contains_key(&key) {
                *amounts
                    .entry((d, service))
                    .or_default()
                    .entry(key)
                    .or_default() += g.amount;
            }
        }
        let names = ctx.names();
        let mut r = ReportResult::new(
            "Розподіл послуг допоміжних виробництв",
            engine::report::period_subtitle(from, to),
            vec![
                NAME.column("Підрозділ · послуга / споживач"),
                ACCOUNT.column("Рахунок"),
                DIVISION.column("Підрозділ-споживач"),
                PRODUCT.column("Продукт"),
                QTY.column("Кількість"),
                AMOUNT.column("Сума"),
                TARIFF.column("Тариф за одиницю"),
            ],
        );
        let mut total = Amount::ZERO;
        for ((d, service), consumers) in &qty {
            let empty = BTreeMap::new();
            // saturate: a key without amounts shows none
            let am = amounts.get(&(d.clone(), service.clone())).unwrap_or(&empty);
            let sq: Qty = consumers.values().copied().sum();
            let sa: Amount = am.values().copied().sum();
            let mut row = ReportRow::new(0)
                .style(RowStyle::Group)
                .put(
                    &NAME,
                    &format!(
                        "{} · {}",
                        name_of(&names, d, divisions::NO_DIVISION),
                        names.get(service)
                    ),
                )
                .put(&QTY, &sq)
                .put(&AMOUNT, &sa)
                .drill(
                    &AMOUNT,
                    card(
                        &org,
                        from,
                        to,
                        acc::PRODUCTION.code(),
                        &[&None, d, &Some(service.clone())],
                    ),
                );
            if let Some(t) = sa.unit_price(sq).filter(|_| sq.is_positive()) {
                row = row.put(&TARIFF, &t);
            }
            for (key, q) in consumers {
                // saturate: a key without movements has a zero balance
                let a = am.get(key).copied().unwrap_or(Amount::ZERO);
                let mut c = ReportRow::new(1)
                    // The name is the object of capital investments (151–153) if there is one,
                    // otherwise the expense item.
                    .put(
                        &NAME,
                        &match &key.4 {
                            Some(_) => name_of(&names, &key.4, ""),
                            None => name_of(&names, &key.3, "Без статті"),
                        },
                    )
                    .put(&ACCOUNT, &key.0)
                    .put(&DIVISION, &name_of(&names, &key.1, ""))
                    .put(&PRODUCT, &name_of(&names, &key.2, ""))
                    .put(&QTY, q)
                    .put(&AMOUNT, &a);
                if let Some(t) = a.unit_price(*q).filter(|_| q.is_positive()) {
                    c = c.put(&TARIFF, &t);
                }
                row = row.child(c);
            }
            total += sa;
            r.rows.push(row);
        }
        r.totals.put(AMOUNT.key(), total);
        Ok(r)
    }
}
