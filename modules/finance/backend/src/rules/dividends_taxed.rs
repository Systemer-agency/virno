//! `finance.dividends_taxed_on_accrual`: the company, as tax agent, taxes the dividends accrued to
//! a participant who is an individual, so the ПДФО and the military levy withheld from those
//! dividends (Дт 671 Кт 641 «ПДФО», Дт 671 Кт 642 «Військовий збір») equal the dividends × the
//! rate.
//!
//! **Basis.** ПКУ пп. 167.5.2: ПДФО 5 % on dividends from a payer of the profit tax; пп. 167.5.4:
//! the rate of п. 167.1 halved (9 %) on dividends from a non-payer (a single tax payer);
//! пп. 170.5.4: the tax agent (the issuer) withholds the tax when it accrues the dividends
//! (re-check of 11.11.2026, ПКУ ред. від 17.09.2026: the moment is set by пп. 170.5.4, not 170.5.1,
//! hence «on accrual» in the code of the rule); п. 16¹ підрозд. 10 розд. XX: the military levy (5 %
//! from 01.12.2024, the parameter `military_levy_rate`). The rates are the parameters
//! [`PDFO_RATE_NORM`] / [`PDFO_RATE_NON_PAYER_NORM`] with their dates.
//!
//! **The owner of the rule**: the finance module, whose document «Нарахування дивідендів» withholds
//! the taxes itself. The rule checks each participant and month on the ledger, comparing the
//! dividends accrued (Кт 671 from Дт 44, the participant in the subconto of 671) with what was
//! withheld from them in the same month, so it also checks an accrual entered as a manual
//! operation. The rates are those of the document ([`crate::queries::dividends::rates`]): **0 under
//! пп. 170.5.5 ПКУ** (a resident of Дія Сіті on the special conditions that paid no dividends for
//! two full calendar years in the status; the document's option overrides this), otherwise 5 % / 9
//! % and the military levy. A participant that is not an individual («Фізична особа», «ФОП») is not
//! checked (the profit tax of a nonresident and the dividends of a legal entity are other norms). A
//! difference of more than one kopeck per accrual is a warning of the full check (`In·Warn`).

use std::collections::BTreeMap;

use engine::format;
use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use kernel::Rounding;
use serde::Serialize;

/// Code of the rule.
pub const CODE: &str = "finance.dividends_taxed_on_accrual";

use crate::documents::dividends_accrual::{DividendsAccrual, DividendsHeader};
use crate::queries::dividends::{
    DIVIDENDS_ACCOUNT as DIVIDENDS, DIVIDENDS_DOC, exemption_170_5_5, is_individual, kind_of_card,
    rates,
};

/// The key of a finding: the month, the participant, the tax.
#[derive(Serialize)]
struct FindingKey<'a> {
    period: Period,
    participant: &'a str,
    tax: &'a str,
}

/// The details of a finding: the key, the dividends, the rate (a fraction), what is due and
/// what was withheld.
#[derive(Serialize)]
struct FindingDetails<'a> {
    #[serde(flatten)]
    key: FindingKey<'a>,
    accrued: Amount,
    rate: kernel::Decimal,
    due: Amount,
    withheld: Amount,
    difference: Amount,
}
pub use crate::queries::dividends::{PDFO_RATE_NON_PAYER_NORM, PDFO_RATE_NORM};

/// See the module documentation.
pub struct DividendsTaxedOnAccrual;

/// What a participant received and what was withheld in a month.
#[derive(Default)]
struct Month {
    accrued: Amount,
    accruals: i64,
    pdfo: Amount,
    levy: Amount,
    document: Option<Id>,
}

/// Accrued and withheld amounts over the area, by month and participant.
fn months(read: &ReadCtx<'_>, org: &Id, area: &Area) -> Result<BTreeMap<(Period, String), Month>> {
    // The taxes and the accounts of their settlements from their cards.
    let pdfo_tax = engine::core_catalogs::tax_settlement(read, Tax::PDFO.code())?;
    let levy_tax = engine::core_catalogs::tax_settlement(read, Tax::MILITARY_LEVY.code())?;
    let on = |account: &str, t: &Option<engine::core_catalogs::TaxSettlement>| {
        t.as_ref().is_some_and(|t| account.starts_with(t.account()))
    };
    let pdfo = pdfo_tax.as_ref().map(|t| t.id().to_string());
    let levy = levy_tax.as_ref().map(|t| t.id().to_string());
    let mut out: BTreeMap<(Period, String), Month> = BTreeMap::new();
    for e in read.gl_entries(&EntryQuery {
        org: Some(*org),
        from: area.from,
        to: area.to,
        account: Some(DIVIDENDS.to_string()),
        ..Default::default()
    })? {
        let g = &e.entry;
        let period = Period::of(e.moment.date);
        if g.cr.starts_with(DIVIDENDS) && g.dr.starts_with(engine::acc::RETAINED_EARNINGS.code()) {
            let Some(cp) = g.cr_sub[0].clone().filter(|s| !s.is_empty()) else {
                continue;
            };
            let m = out.entry((period, cp)).or_default();
            m.accrued += g.amount;
            m.accruals += 1;
            m.document.get_or_insert(e.recorder_id);
        } else if g.dr.starts_with(DIVIDENDS) {
            let Some(cp) = g.dr_sub[0].clone().filter(|s| !s.is_empty()) else {
                continue;
            };
            let tax = g.cr_sub[0].clone();
            if on(&g.cr, &pdfo_tax) && tax.is_some() && tax == pdfo {
                out.entry((period, cp)).or_default().pdfo += g.amount;
            } else if on(&g.cr, &levy_tax) && tax.is_some() && tax == levy {
                out.entry((period, cp)).or_default().levy += g.amount;
            }
        }
    }
    Ok(out)
}

impl Invariant for DividendsTaxedOnAccrual {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "З дивідендів учаснику — фізичній особі утримано ПДФО і військовий збір за ставками"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. 167.5.2 (5 % з дивідендів платника податку на прибуток), пп. 167.5.4 (9 % з дивідендів неплатника), пп. 170.5.4 (податковий агент утримує податок під час нарахування дивідендів), пп. 170.5.5 (дивіденди резидента Дія Сіті на особливих умовах без виплат два календарні роки поспіль не оподатковуються); п. 16¹ підрозд. 10 розд. XX (військовий збір, пп. 1.7 — звільнення)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Податковий кодекс України",
                "пп. 167.5.2, 167.5.4, 170.5.4, 170.5.5",
            ))
            .also(Basis::verified(
                "Податковий кодекс України",
                "п. 16¹ підрозд. 10 розд. XX",
                2026,
                11,
                1,
            ))
            .area("finance")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .accounts(&[DIVIDENDS])
            .legal_paths(&["manual_operation", DIVIDENDS_DOC])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        for ((period, cp), m) in months(read, org, area)? {
            if !m.accrued.is_positive() {
                continue;
            }
            let Some(item) = engine::stored_id(Some(&cp), "вимір «Учасник» регістра")?
                .map(|id| read.catalog_item_opt(&id))
                .transpose()?
                .flatten()
            else {
                continue;
            };
            if !is_individual(kind_of_card(&item)?) {
                continue;
            }
            let date = period.last_day();
            // The пп. 170.5.5 exemption comes from the document's own option, otherwise from the
            // books.
            let doc = m
                .document
                .map(|d| read.document_opt(&d))
                .transpose()?
                .flatten();
            let exempt = match &doc {
                Some(d) if d.doc_type == DividendsAccrual::CODE => {
                    DividendsHeader::read_draft(&d.header)
                        // saturate(body_rule): a damaged document is the finding of `engine.body_matches_structure` with its field
                        .value
                        .exemption_applied
                        // saturate: a blank flag in a draft is off
                        .unwrap_or(false)
                }
                Some(d) => exemption_170_5_5(read, org, d.date)?.applies,
                None => exemption_170_5_5(read, org, date)?.applies,
            };
            // saturate: a movement without a document is dated by the period
            let r = rates(read, org, doc.as_ref().map_or(date, |d| d.date), exempt)?;
            // Tolerates one kopeck of rounding per accrual.
            let tolerance = Amount::from_scaled(m.accruals.max(1));
            for (what, r, withheld) in [
                ("ПДФО", r.pdfo, m.pdfo),
                ("військовий збір", r.military_levy, m.levy),
            ] {
                let due = m.accrued.percent(r, Rounding::Kopeck);
                let diff = withheld - due;
                if diff.abs() <= tolerance {
                    continue;
                }
                let percent = r.value().normalize();
                let mut f = Finding::new(format!(
                    "{}: з дивідендів {} учаснику {} утримано {what} {}, а за ставкою {percent} % — {}",
                    format::period_title(period),
                    format::money(m.accrued),
                    item.name,
                    format::money(withheld),
                    format::money(due)
                ))
                .key(serde_json::to_value(FindingKey {
                    period,
                    participant: &cp,
                    tax: what,
                })?)
                .at(date)
                .magnitude(diff.abs().decimal())
                .cause("Емітент корпоративних прав — податковий агент: з дивідендів фізичній особі утримуються ПДФО (5 % від платника податку на прибуток, 9 % від неплатника — пп. 167.5.2, 167.5.4 ПКУ) і військовий збір під час нарахування; резидент Дія Сіті на особливих умовах, який два повні календарні роки не виплачував дивідендів, не утримує їх (пп. 170.5.5 ПКУ)")
                .fix("Оформіть нарахування документом «Нарахування дивідендів»: він утримує ПДФО (Дт 671 Кт 641) і військовий збір (Дт 671 Кт 642) за ставками на дату рішення")
                .details(serde_json::to_value(FindingDetails {
                    key: FindingKey {
                        period,
                        participant: &cp,
                        tax: what,
                    },
                    accrued: m.accrued,
                    rate: r.fraction(),
                    due,
                    withheld,
                    difference: diff,
                })?);
                if let Some(d) = m.document {
                    f = f.document(d).link(Link::Document { id: d });
                }
                out.push(f);
            }
        }
        Ok(())
    }
}
