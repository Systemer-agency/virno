//! «Отримання в оренду» (`finance.lease_recognition`; НП(С)БО 14 «Оренда» in the edition of наказ
//! Мінфіну від 28.12.2022 № 468):
//! * the lessee recognizes a finance lease as an asset and a liability at the lesser of the fair
//!   value of the asset and the present value of the minimum lease payments (розд. II п. 1): Дт 152
//!   Кт 531; the fixed assets module then commissions and depreciates the asset;
//! * the object of an operating lease is kept off the balance sheet at the value of the contract
//!   (розд. II п. 4; Інструкція 291, рах. 01): Дт 01 when it is received (Кт 01 when it is
//!   returned, by «Повернення орендованого об'єкта», [`crate::documents::lease_return`]).

/// Print forms of the document.
pub mod print {
    pub mod lease_present_value;
}

use engine::acc;
use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::kinds::Contract;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DocDraft, DocFields, DocInvariants, DocTotals, FieldSet, Kind, Ref, TypedRow};
use kernel::CurAmount;

use super::common::{check_kind, lease, lease_contract};
use crate::domain::book_value::Carried;
use crate::model::SECTION;
use crate::model::contract::FinContract;
use crate::model::fin_kind::FinKind;
use crate::registers::{DEBT, DebtPart, debt_movement};
use crate::rules::notices::FinanceNotice;

engine::document_kind!(
    /// «Отримання в оренду».
    pub RecognitionDoc = "finance.lease_recognition"
);
engine::typed_document!(RecognitionDoc => header = RecognitionHeader, totals = RecognitionTotals);

/// Code of the document type.
pub const RECOGNITION: &str = RecognitionDoc::CODE;

/// The header of «Отримання в оренду». The unit of the amount depends on the kind of the lease
/// ([`Recognized`]): the currency of the contract for a finance lease, hryvnias for an operating
/// one. So the field has no `currency_of`: the currency of the contract would mark the hryvnias of
/// an operating lease in a currency contract as dollars.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RecognitionHeader {
    #[field(label = "Договір оренди", meta = lease_contract)]
    pub contract: Ref<Contract>,
    #[field(
        label = "Сума визнання",
        hint = "Фінансова оренда — менша з справедливої і теперішньої вартості мінімальних орендних платежів; операційна — вартість об'єкта за договором. Прямі витрати орендаря (переговори, юристи) — окремо «Надходженням необоротних активів» на 152: з 07.02.2023 вони входять у вартість активу"
    )]
    // НП(С)БО 14 розд. II п. 1 абз. 2 (ред. наказу Мінфіну № 468, з 07.02.2023): первісні прямі
    // витрати орендаря збільшують вартість визнаного активу.
    pub amount: Option<Amount>,
}

/// The totals (not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct RecognitionTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// What a recognition recognizes, by the kind of the lease (НП(С)БО 14 розд. II п. 1, 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recognized {
    /// A finance lease: the asset and the liability in the currency of the contract (Дт 152
    /// Кт 531, converted at the rate of the date).
    Finance(CurAmount),
    /// An operating lease: the value of the object on the off-balance account 01, in hryvnias.
    Operating(Amount),
}

impl Recognized {
    /// The amount of the document, in the unit of its kind of lease.
    pub fn of(c: &FinContract, amount: Amount) -> Recognized {
        match c.kind {
            FinKind::LeaseInFinance => Recognized::Finance(c.cur(amount)),
            FinKind::LeaseInOperating
            | FinKind::LoanReceived
            | FinKind::AidReceived
            | FinKind::LoanIssued
            | FinKind::AidIssued
            | FinKind::Deposit
            | FinKind::LeaseOutOperating => Recognized::Operating(amount),
        }
    }
}

/// Registers the document type with its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RecognitionDoc)
        .print(print::lease_present_value::LeasePresentValue)
        .typed::<RecognitionDoc>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<RecognitionDoc>(),
        Placement::new(SECTION, "documents", 230),
    ));
}

impl DocumentType for RecognitionDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(RECOGNITION, "Отримання в оренду", "Отримання в оренду")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .moves(&[DEBT])
            .number_prefix("ВО-")
            .printable()
            .header_of::<RecognitionHeader>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = RecognitionHeader::F;
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = RecognitionHeader::read_draft(&doc.header).value;
        if let Some(c) = lease(ctx, h.contract)? {
            // In the draft of the form, an amount not typed yet (or not a number) is blank.
            let blank = h.amount.is_none();
            match c.kind {
                FinKind::LeaseInFinance if blank => {
                    doc.header.write(f.amount, c.terms.lease_recognized());
                }
                FinKind::LeaseInOperating => {
                    doc.header.write(f.amount, c.terms.object_value);
                }
                // A recognized amount typed by the accountant, a contract of another kind (refused
                // by the checks).
                FinKind::LeaseInFinance
                | FinKind::LoanReceived
                | FinKind::AidReceived
                | FinKind::LoanIssued
                | FinKind::AidIssued
                | FinKind::Deposit
                | FinKind::LeaseOutOperating => {}
            }
        }
        // The total of the draft: a blank amount is zero, as the form shows it.
        let total = RecognitionHeader::read_draft(&doc.header)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            .value
            .amount
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .unwrap_or_default();
        doc.totals = Row::new();
        doc.totals.write(RecognitionTotals::F.total, total);
        Ok(())
    }

    /// Warns about the lessee's initial direct costs on 152 of the object of a finance lease
    /// recognized before the standard named them (НП(С)БО 14 розд. II п. 1 абз. 2, ред. наказу
    /// № 468, з 07.02.2023): the entries stay, and the accountant checks the policy. The costs are
    /// the entries of other documents on the object (152), so the warning appears when the document
    /// is posted, not in its form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        // saturate(input): `check_books` reads the input of a form, card or draft before it is
        // saved; the generic check of the save names a malformed field
        let h = RecognitionHeader::read_draft(&doc.header).value;
        let Some(c) = lease(ctx, h.contract)? else {
            return Ok(());
        };
        if c.kind != FinKind::LeaseInFinance
            || crate::model::norms::LEASE_INITIAL_DIRECT_COSTS_IN_ASSET.in_force(ctx, doc.date)?
        {
            return Ok(());
        }
        let direct = print::lease_present_value::initial_direct_costs(
            ctx,
            doc,
            &c,
            kernel::dates::last_day_of_year(doc.date),
        )?;
        if direct.is_positive() {
            out.notice(
                Notice::new(
                    FinanceNotice::LeaseDirectCostsBefore2023,
                    format!(
                    "До 07.02.2023 НП(С)БО 14 прямо не відносив первісні прямі витрати орендаря до вартості активу (розд. II п. 1 абз. 2 — з ред. наказу № 468). Ви включили {} у вартість об'єкта (рахунок 152): спосіб для того періоду визначає облікова політика (капіталізацію допускає НП(С)БО 7 п. 8)",
                        kernel::format_amount_ua(direct)
                    ),
                )
                .at(RecognitionHeader::F.contract.name()),
            );
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        let h = RecognitionHeader::read_draft(&doc.header).strict()?;
        let Some(c) = lease(ctx, h.contract)? else {
            return Ok(set);
        };
        let chart = ctx.chart()?;
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        match Recognized::of(&c, h.amount.unwrap_or_default()) {
            Recognized::Finance(amount) => {
                let asset = c
                    .terms
                    .asset
                    .map(|a| a.id().to_string())
                    // saturate: a contract without an asset shows blank
                    .unwrap_or_default();
                let uah = c.rate_on(ctx, doc.date)?.convert(amount)?;
                let account = c.account();
                let mut e = GlEntry::between(
                    acc::FIXED_ASSET_ACQUISITION.account(),
                    engine::typed::Account::parse(&account, &chart)?,
                    uah,
                )
                .dr_subs([asset])
                .cr_subs(c.subs(&chart, &account))
                .content(format!(
                    "Визнання активу й зобов'язання з фінансової оренди за договором {}",
                    c.title()
                ));
                if c.is_foreign() && chart.get(&account).is_some_and(|a| a.currency) {
                    e = e.cr_cur(amount);
                }
                set.entry(e);
                set.movement(debt_movement(
                    &c,
                    DebtPart::Principal,
                    1,
                    Carried::new(amount, uah),
                ));
            }
            Recognized::Operating(amount) => {
                set.entry(
                    GlEntry::debit_only(acc::LEASED_ASSETS.code(), amount)
                        .dr_subs([c.counterparty.to_string()])
                        .content(format!(
                            "Прийнято в операційну оренду за договором {}",
                            c.title()
                        )),
                );
            }
        }
        Ok(set)
    }
}

/// The structural invariants of «Отримання в оренду» (`engine::typed::DocInvariants`): a lease
/// contract with its object, and a recognized amount. The pipeline runs them on posting with the
/// generic checks and reports all errors together (1001).
impl DocInvariants for RecognitionDoc {
    type Reading = DocDraft<RecognitionDoc>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = RecognitionHeader::F;
        let c = lease(ctx, doc.header.contract)?;
        check_kind(c.as_ref(), f.contract.name(), errors);
        if let Some(c) = &c {
            // A blank amount gets the error below (the header has been read by its structure).
            // saturate: a blank field of a draft is zero here; the check reports the blank field
            // itself
            let amount = doc.header.amount.unwrap_or_default();
            if !amount.is_positive() {
                errors.push(FieldError::new(
                    f.amount.name(),
                    match c.kind {
                        FinKind::LeaseInOperating => {
                            "Вкажіть у договорі вартість об'єкта оренди (для позабалансового рахунку 01)"
                        }
                        FinKind::LeaseInFinance
                        | FinKind::LoanReceived
                        | FinKind::AidReceived
                        | FinKind::LoanIssued
                        | FinKind::AidIssued
                        | FinKind::Deposit
                        | FinKind::LeaseOutOperating => "Сума визнання має бути більшою за нуль",
                    },
                ));
            }
            if c.kind == FinKind::LeaseInFinance && c.terms.asset.is_none() {
                errors.push(FieldError::new(
                    f.contract.name(),
                    format!("У договорі «{}» не вказано об'єкт оренди", c.name),
                ));
            }
        }
        Ok(())
    }
}
