//! `cash.tax_payee_known` (L3, a warning): the card of a basic tax that the organization paid using
//! the payee details of the card still has the payee.
//!
//! **Why.** A payment instruction carries the name, the code and the account of the payee
//! (Інструкція НБУ № 163, розд. II п. 37): «Сплата податків і зборів» without a counterparty takes
//! them from the card of the tax (`documents::bank_payment::tax_payee`). The program seeds no
//! invented account: the taxes credited by districts of Kyiv (the PDFO, the profit tax, the single
//! tax) have no payee until the accountant enters the district's payee, and an edit may remove it
//! from a card. The next payment without a counterparty is then rejected. The rule says so
//! beforehand, with what to enter and where.
//!
//! **What is checked.** For each tax of [`TAXES`] whose card has no payee (one of the three details
//! blank), the last posted «Сплата податків і зборів» of the organization for the tax without a
//! counterparty: that payment used the card, so the card has lost the payee since. A card without a
//! payee that no payment ever used (a new database) is not a finding: the payment asks for the
//! payee itself.

use engine::kinds::Tax;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::documents::bank_payment::BANK_PAYMENT;
use crate::documents::bank_payment::model::BankPaymentOp;
use crate::documents::bank_payment::tax_payee::tax_payee;
use crate::model::ops::Op;

/// Code of the rule.
pub const CODE: &str = "cash.tax_payee_known";

/// The catalog codes of the taxes whose former payee a release removed (`setup::seed`).
pub const TAXES: &[&str] = &["pdfo", "vat", "profit_tax", "esv"];

/// See the module documentation.
pub struct TaxPayeeKnown;

impl Invariant for TaxPayeeKnown {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "У картці податку, який сплачували за її реквізитами, є отримувач"
    }

    fn norm(&self) -> &str {
        "Інструкція про безготівкові розрахунки (постанова Правління НБУ від 29.07.2022 № 163), розд. II п. 37 (найменування, код і рахунок отримувача платіжної інструкції)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new(
                "Інструкція про безготівкові розрахунки (постанова НБУ № 163)",
                "розд. II п. 37",
            ))
            .area("cash")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.17.2")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        // The cards without a payee as (code, card); if there are none, there is nothing to look
        // for.
        let mut blank: Vec<CatalogItem> = Vec::new();
        for code in TAXES {
            if let Some(card) = read.catalog_by_code(Tax::CODE, code)?
                && tax_payee(&card)?.is_none()
            {
                blank.push(card);
            }
        }
        if blank.is_empty() {
            return Ok(());
        }
        let filter = DocFilter {
            org: Some(*org),
            types: Some(vec![BANK_PAYMENT.code.to_string()]),
            to: area.to,
            status: Some(DocStatus::Posted),
            ..Default::default()
        };
        // Newest first: the last payment of each tax by its card.
        for doc in read.all_document_heads(&filter)? {
            if blank.is_empty() {
                break;
            }
            if BANK_PAYMENT.op_of(&doc)? != Some(Op::TaxPayment)
                || !doc.header.blank_at(BankPaymentOp::F.counterparty)
            {
                continue;
            }
            let Some(tax) = doc.header.read(BankPaymentOp::F.tax)? else {
                continue;
            };
            let Some(at) = blank.iter().position(|c| c.id == tax.id()) else {
                continue;
            };
            let card = blank.remove(at);
            let title = read
                .document_title(&doc.id)?
                .unwrap_or_else(|| doc.id.to_string());
            out.push(
                Finding::new(format!(
                    "У картці податку «{}» немає реквізитів отримувача, хоча його сплачували за реквізитами картки — {title}",
                    card.name
                ))
                .key(Value::from(card.code.clone()))
                .at(doc.date)
                .cause("Наступну «Сплату податків і зборів» без контрагента програма не проведе: у платіжній інструкції має бути найменування, код і рахунок отримувача (Інструкція НБУ № 163, розд. II п. 37). Рахунки, які програма раніше сама вписувала в картки ПДФО, ПДВ, податку на прибуток і ЄСВ, не були рахунками Казначейства — у переліках ДПС таких немає, тож оновлення програми їх прибрало")
                .fix(format!(
                    "Відкрийте картку «{}» (Адміністрування → Довідники → Податки та збори) і впишіть найменування, код і рахунок отримувача з переліку рахунків для сплати податків вашого ГУ ДПС (у Києві ПДФО, податок на прибуток і єдиний податок зараховуються до бюджету району податкової адреси, ЄСВ — на рахунок ГУ ДПС). Звірте рахунок з Електронним кабінетом платника. Або обирайте в платежі контрагента — орган Казначейства чи ДПС з його рахунком",
                    card.name
                ))
                .document(doc.id)
                .link(Link::Document { id: doc.id }),
            );
        }
        Ok(())
    }
}
