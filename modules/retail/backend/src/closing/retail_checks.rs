//! `retail.checks` (order 26): checks Z-reports and stores: drafts, duplicate fiscal numbers, days
//! without a Z-report and gaps in shift numbers (the registry rule `retail.z_complete`),
//! `retail.stock` = 282 (the registry rule `retail.store_stock_matches_ledger`), negative 282,
//! sales below the purchase price (п. 188.1 ПКУ), documents valued at an outdated average
//! percentage, and Z-reports valued at an outdated accounting price.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::FieldSet;
use engine::{Gate, RuleScope};

use super::doc_link;
use crate::documents::codes::{RATE_DEPENDENT, RETAIL_SALES_REPORT};
use crate::documents::retail_sales_report::{LineKind, ZReportHeader, compute_at};
use crate::model::catalogs::Store;
use crate::model::policy::RetailPolicy;
use crate::model::scope::Scope;
use crate::rules::notices::RetailNotice;
use crate::rules::store_stock::CODE as STORE_STOCK_MATCHES_LEDGER;
use crate::rules::z_complete::CODE as Z_COMPLETE;
use engine::notice::Notice;

engine::closing_step_kind!(
    /// `retail.checks`: the checks of the Z-reports and the stores.
    pub RetailChecksStep = "retail.checks"
);

/// Code of the checks step.
pub const CHECKS_STEP: &str = <RetailChecksStep as engine::platform::closing::StepKind>::CODE;

fn title(tx: &ReadCtx<'_>, d: &Document) -> Result<String> {
    Ok(tx
        .document_title(&d.id)?
        .unwrap_or_else(|| d.number.clone()))
}

fn month_docs(tx: &ReadCtx<'_>, org: &Id, period: Period, types: &[&str]) -> Result<Vec<Document>> {
    tx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types.iter().map(|s| s.to_string()).collect()),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// `retail.checks` (order 26).
pub struct RetailChecks;

impl ClosingStep for RetailChecks {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        CHECKS_STEP
    }

    fn label(&self) -> &str {
        "Перевірка роздрібних продажів і залишків магазинів"
    }

    fn order(&self) -> u32 {
        26
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        if Store::of_org(&cx.read(), org)?.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let rules = cx.check_rules(
            org,
            period,
            &RuleScope::rules(&[STORE_STOCK_MATCHES_LEDGER, Z_COMPLETE]),
            Gate::Close,
        )?;
        let read = cx.read();
        let stores = Store::of_org(&read, org)?;
        let mut out = StepOutcome::default();
        let end = MomentBound::end_of_day(period.last_day());
        let zs = month_docs(&read, org, period, &[RETAIL_SALES_REPORT])?;

        // (2) Z-reports left as drafts
        for d in zs.iter().filter(|d| !d.is_posted() && !d.deletion_mark) {
            out.diagnostics.push(Diagnostic::from(
                Notice::new(
                    RetailNotice::ZDraft,
                    format!("«{}» не проведено", title(&read, d)?),
                )
                .cause(
                    "Z-звіт збережено як чернетку: виручка й списання товарів не потрапили в облік",
                )
                .link(doc_link(d.id)),
            ));
        }
        // (3) the same fiscal report entered twice
        let mut by_number: BTreeMap<(String, String), Vec<&Document>> = BTreeMap::new();
        for d in zs.iter().filter(|d| !d.deletion_mark) {
            let h = ZReportHeader::read_draft(&d.header).strict()?;
            by_number
                .entry((
                    // saturate: a Z-report without fiscal numbers is grouped under blank ones
                    // (posting rejects such a Z-report)
                    h.prro_fiscal_number.unwrap_or_default(),
                    // saturate: a Z-report without fiscal numbers is grouped under blank ones
                    // (posting rejects such a Z-report)
                    h.z_fiscal_number.unwrap_or_default(),
                ))
                .or_default()
                .push(d);
        }
        for ((prro, z), docs) in &by_number {
            if docs.len() > 1 {
                let names: Vec<String> = docs
                    .iter()
                    .map(|d| title(&read, d))
                    .collect::<Result<_>>()?;
                out.diagnostics.push(Diagnostic::from(
                    Notice::new(
                        RetailNotice::ZDuplicate,
                        format!(
                            "Z-звіт № {z} ПРРО {prro} введено двічі: {}",
                            names.join("; ")
                        ),
                    )
                    .cause("Один фіскальний звітний чек має відповідати одному документу")
                    .link(doc_link(docs[1].id)),
                ));
            }
        }
        // (1) working days without a Z-report, shift numbers without gaps: the rule
        // `retail.z_complete` of the registry (below, with the other rules)
        for store in &stores {
            if !store.at_sale_prices {
                continue;
            }
            // (5) negative balances of 282 by item
            if store.item_accounting {
                let rows = read.account_balance(
                    org,
                    &Scope::store(store.warehouse).stock_query().by_subconto(1),
                    end,
                )?;
                for r in rows
                    .iter()
                    .filter(|r| r.net().is_negative() || r.qty.is_negative())
                {
                    // saturate: the sales register always writes the item subconto of 702; a
                    // missing one is blank
                    let item = r.sub[0].clone().unwrap_or_default();
                    out.diagnostics.push(Diagnostic::from(
                        Notice::new(
                            RetailNotice::NegativeStock,
                            format!(
                                "Магазин «{}», товар «{}»: від'ємний залишок на 282 ({}, к-сть {})",
                                store.name,
                                read.repr(&item)?,
                                kernel::format_amount_ua(r.net()),
                                r.qty
                            ),
                        )
                        .cause("Продано або списано більше, ніж надійшло в магазин"),
                    ));
                }
            }
        }
        // Checks (1) and (4) are the registry rules (one check, one rule): the Z-reports are
        // complete; the goods of a store at sale prices equal 282 of its warehouse, and 282 has no
        // balance without a store.
        out.diagnostics.extend(rules);
        // (6) Sales below the purchase price (п. 188.1 ПКУ: the tax base is not below the purchase
        // price). The step's own entries of the month are read once, and K(t) once per Z-report and
        // scope (the lines of a store without item accounting share it); otherwise every sale line
        // would read both again, 600 reads of the whole ledger of a full database.
        let month_own = crate::queries::markup::own_entries(&read, org, period)?;
        // Computes K(t) of every Z-report of the month from one reading of a scope (the balances of
        // 282 and 285 at the start of the month and the entries of the month), instead of reading
        // the books from their start at every Z-report.
        let mut month_rates =
            crate::queries::markup::MonthRates::new(&read, org, period, &month_own)?;
        // Does the same for a store's goods balances just before each Z-report (the sale values of
        // its lines).
        let mut month_stock = crate::queries::stock::MonthStock::new(&read, org, period);
        for d in zs.iter().filter(|d| d.is_posted()) {
            // The VAT payer status on the day of the Z-report (the dated tax profile).
            let payer = read.is_vat_payer(org, d.date)?;
            let store_ref = ZReportHeader::read_draft(&d.header).strict()?.store.store;
            let Some(store) = stores.iter().find(|s| store_ref == Some(s.id)) else {
                continue;
            };
            if !store.at_sale_prices {
                continue;
            }
            let policy = RetailPolicy::for_org(&read, org, d.date)?;
            let mut below: Vec<String> = Vec::new();
            let mut rates: std::collections::HashMap<
                crate::model::scope::Scope,
                Option<crate::domain::markup::MarkupRate>,
            > = std::collections::HashMap::new();
            let stock = if store.item_accounting {
                Some(month_stock.balances_at(
                    store.warehouse,
                    d.date,
                    MomentBound::Before(crate::queries::stock::doc_moment(d)),
                )?)
            } else {
                None
            };
            for l in compute_at(&read, d, Some(store), payer, stock)?
                .iter()
                .filter(|l| l.kind == LineKind::Sale && !l.service)
            {
                let scope = crate::documents::common::scope_of(store, &policy, l.item);
                let rate = match rates.get(&scope) {
                    Some(r) => *r,
                    None => {
                        let r = month_rates
                            .rate_at(
                                &scope,
                                d.date,
                                MomentBound::Before(crate::queries::stock::doc_moment(d)),
                                policy.avg_percent_rounding,
                            )?
                            .rate;
                        rates.insert(scope, r);
                        r
                    }
                };
                let Some(k) = rate else {
                    continue;
                };
                let cost = l.sale - k.markup_of(l.sale);
                if l.net().amount() < cost {
                    below.push(format!(
                        "{} (виручка без ПДВ {}, оцінка собівартості {})",
                        l.name,
                        kernel::format_amount_ua(l.net().amount()),
                        kernel::format_amount_ua(cost)
                    ));
                }
            }
            if !below.is_empty() {
                out.diagnostics.push(Diagnostic::from(
                    Notice::new(
                        RetailNotice::BelowCost,
                        format!(
                            "«{}»: продаж нижче ціни придбання: {}",
                            title(&read, d)?,
                            below.join("; ")
                        ),
                    )
                    .cause(
                        "За п. 188.1 ПКУ база оподаткування не може бути нижчою за ціну придбання",
                    )
                    .link(doc_link(d.id)),
                ));
            }
        }
        // (7) documents valued at the average percentage of a moment that has changed since
        let docs = month_docs(&read, org, period, RATE_DEPENDENT)?;
        for d in docs.iter().filter(|d| d.is_posted()) {
            if outdated(&read, d)? {
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(RetailNotice::RateChanged, format!("«{}» розраховано за середньою націнкою, яка відтоді змінилася", title(&read, d)?),
                    )
                    .cause("Після проведення документа змінилися залишки 282/285 або продажі до нього (наприклад, закрито попередній місяць або введено документ заднім числом)")
                    .link(doc_link(d.id))),
                );
            }
        }
        // (8) Finds the Z-reports whose sale value (the accounting price of their moment) has
        // changed since they were posted, e.g. a price act or a receipt entered later with an
        // earlier date: the goods left in the store would otherwise be carried at a distorted
        // price.
        for d in zs.iter().filter(|d| d.is_posted() && !d.deletion_mark) {
            if outdated(&read, d)? {
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(RetailNotice::SaleValueChanged, format!(
                            "«{}» списав товари за обліковою ціною, яка відтоді змінилася",
                            title(&read, d)?
                        ),
                    )
                    .cause("Після проведення Z-звіту заднім числом введено або змінено документ, що змінює облікову ціну товару в магазині (акт переоцінки, передачу, списання)")
                    .link(doc_link(d.id))),
                );
            }
        }
        out.skipped = out.diagnostics.is_empty();
        Ok(out)
    }
}

type EntryKey = (
    String,
    String,
    Amount,
    [Option<String>; 3],
    [Option<String>; 3],
);

fn key_of(e: &GlEntry) -> EntryKey {
    (
        e.dr.to_string(),
        e.cr.to_string(),
        e.amount,
        e.dr_sub.clone(),
        e.cr_sub.clone(),
    )
}

/// Whether posting a document again would give other primary entries (its average percentage
/// changed after it was posted).
fn outdated(read: &ReadCtx<'_>, doc: &Document) -> Result<bool> {
    let ty = read.app().document_type(&doc.doc_type)?;
    // A document whose posting is now rejected is outdated: the check asks for it to be reposted,
    // which shows the rejection.
    let Some(fresh) = engine::unless_refused(PostingCtx::new(*read, doc).build(ty))? else {
        return Ok(true);
    };
    let mut a: Vec<EntryKey> = fresh
        .gl
        .iter()
        .filter(|e| !e.is_empty())
        .map(key_of)
        .collect();
    let mut b: Vec<EntryKey> = read
        .recorder_entries(&doc.id)?
        .into_iter()
        .filter(|e| e.source == "primary")
        .map(|e| key_of(&e.entry))
        .collect();
    a.sort();
    b.sort();
    Ok(a != b)
}
