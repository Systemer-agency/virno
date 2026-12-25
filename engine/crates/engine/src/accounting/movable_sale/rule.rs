//! `engine.person_sale_tax_withheld` (the second line of defence after posting): a purchase of
//! movable property from a natural person withholds the seller's ПДФО and military levy at the
//! rates of п. 173.1, 173.2, 173.6 ПКУ on its date. Its own entries Дт 631 (632) Кт 641 «ПДФО» and Кт 642
//! «Військовий збір» equal the tax of [`super::withholding`], computed again from the seller's
//! statement and the dated norms (0 for the first sale in a year of a passenger car, motorcycle or
//! moped owned for 183 days or more, which is not taxed). The rule catches a purchase posted before
//! a version of a norm was corrected, an entry of the document changed by hand, and a statement
//! left incomplete. The 4ДФ takes the same numbers per purchase ([`super::income`], ознака 105),
//! and the total of 641 / 642 is checked by the rule `payroll.reports_match_ledger`.

use crate::acc;
use kernel::{Amount, Id};

use super::income::purchases_all;
use super::{PersonSaleView, withholding};
use crate::EntryQuery;
use crate::error::Result;
use crate::format;
use crate::kinds::Tax;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::typed::FieldSet;

/// Code of the rule.
pub const CODE: &str = "engine.person_sale_tax_withheld";

/// See the module documentation.
pub struct PersonSaleTaxWithheld;

/// The key of a finding: the purchase and the tax (or `statement` if the statement is incomplete).
#[derive(serde::Serialize)]
struct FindingKey<'a> {
    document: Id,
    tax: &'a str,
}

impl Invariant for PersonSaleTaxWithheld {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "З доходу фізичної особи від продажу рухомого майна (легкового автомобіля, мотоцикла, мопеда) утримано ПДФО і військовий збір за ставками"
    }

    fn norm(&self) -> &str {
        "ПКУ п. 173.1, 173.2 (ставки й умови, у ред. Закону № 5064-IX з 01.01.2027 — строк 183 дні), п. 173.3 (покупець — податковий агент), п. 173.6 (нерезидент), п. 167.1, 167.2; п. 16¹ підрозд. 10 розд. XX (військовий збір)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Податковий кодекс України",
                "п. 167.1, 167.2, 173.1, 173.2, 173.3, 173.6",
            ))
            .also(Basis::verified(
                "Податковий кодекс України",
                "п. 16¹ підрозд. 10 розд. XX",
                2026,
                12,
                7,
            ))
            .area("payroll")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.22.0")
            .cost(Cost::PerOrgPeriod)
            .accounts(&crate::core_catalogs::tax_account_scope(&[
                acc::SUPPLIERS.code(),
                acc::FOREIGN_SUPPLIERS.code(),
            ]))
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        // The taxes and the accounts of their settlements from their cards.
        let pdfo_tax = crate::core_catalogs::tax_settlement(read, Tax::PDFO.code())?;
        let levy_tax = crate::core_catalogs::tax_settlement(read, Tax::MILITARY_LEVY.code())?;
        let on = |account: &str, t: &Option<crate::core_catalogs::TaxSettlement>| {
            t.as_ref().is_some_and(|t| account.starts_with(t.account()))
        };
        let (pdfo_id, levy_id) = (
            pdfo_tax.as_ref().map(|t| t.id()),
            levy_tax.as_ref().map(|t| t.id()),
        );
        for d in purchases_all(read, org)? {
            if area.from.is_some_and(|f| d.date < f) || area.to.is_some_and(|t| d.date > t) {
                continue;
            }
            // The price is what is due to the seller plus the taxes, as the document stored them
            // (net + ПДФО + ВЗ = the price, at any rates).
            // saturate(body_rule): a damaged document is the finding of
            // `engine.body_matches_structure` with its field
            let view = PersonSaleView::read_draft(&d.header).value;
            let f = view.sale;
            let price = match (f.seller_net, f.seller_pdfo, f.seller_military_levy) {
                (Some(n), Some(p), Some(l)) => Some(n + p + l),
                _ => None,
            };
            let due = match price {
                None => None,
                Some(p) => match withholding(read, org, d.date, view.counterparty, &d.header, p)? {
                    // No longer the property of a natural person, so not a matter for this rule.
                    None => continue,
                    Some(Ok(w)) => Some(w),
                    Some(Err(_)) => None,
                },
            };
            let Some(due) = due else {
                out.push(
                    Finding::new(format!(
                        "Документ № {} від {}: придбання рухомого майна у фізичної особи проведено без розрахунку податків продавця — не заповнено черговість продажу або дату державної реєстрації транспортного засобу",
                        d.number,
                        format::date(d.date)
                    ))
                    .key(serde_json::to_value(FindingKey {
                        document: d.id,
                        tax: "statement",
                    })?)
                    .at(d.date)
                    .document(d.id)
                    .cause("Покупець — податковий агент (п. 173.3 ПКУ): ставка ПДФО залежить від черговості продажу в році й строку володіння (п. 173.2)")
                    .fix("Відкрийте документ, заповніть «Продаж у році» і «Дата державної реєстрації за продавцем» і проведіть його знову"),
                );
                continue;
            };
            let (mut pdfo, mut levy) = (Amount::ZERO, Amount::ZERO);
            for e in read.gl_entries(&EntryQuery {
                org: Some(*org),
                recorder: Some(d.id),
                ..Default::default()
            })? {
                let g = &e.entry;
                let tax = g.cr_sub.first().cloned().flatten();
                let is = |t: Option<Id>| t.is_some() && tax == t.map(|i| i.to_string());
                if on(&g.cr, &pdfo_tax) && is(pdfo_id) {
                    pdfo += g.amount;
                } else if on(&g.cr, &levy_tax) && is(levy_id) {
                    levy += g.amount;
                }
            }
            let income = due.income;
            for (what, withheld, due) in [
                ("ПДФО", pdfo, due.pdfo),
                ("військовий збір", levy, due.military_levy),
            ] {
                let diff = withheld - due;
                if diff.abs() <= Amount::from_scaled(1) {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "№ {} від {}: з доходу продавця {} утримано {what} {}, а за ставкою на дату придбання — {}",
                        d.number,
                        format::date(d.date),
                        format::money(income),
                        format::money(withheld),
                        format::money(due)
                    ))
                    .key(serde_json::to_value(FindingKey { document: d.id, tax: what })?)
                    .at(d.date)
                    .magnitude(diff.abs().decimal())
                    .document(d.id)
                    .cause("Покупець рухомого майна у фізичної особи — податковий агент: утримує ПДФО за ставками п. 173.1, 173.2 ПКУ (з 01.01.2027 — з урахуванням строку володіння 183 дні; нерезидент — п. 173.6 і рішення облікової політики) і військовий збір 5 % з оподатковуваного доходу")
                    .fix("Проведіть документ придбання знову: він утримає податки за ставками на свою дату (Дт 631 або 632 Кт 641 і 642); не змінюйте його проводки вручну"),
                );
            }
        }
        Ok(())
    }
}
