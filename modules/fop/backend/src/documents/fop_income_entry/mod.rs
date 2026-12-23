//! «Запис книги обліку доходів (вручну)» (КД-): income that did not arrive as money (free goods,
//! п. 292.3 ПКУ: дата доходу — дата акта; non-monetary income, п. 291.6, 293.4 ПКУ: 15 %, and for a
//! legal entity the double rate, п. 293.5), refunds and corrections.

use engine::app::{ItemRef, Menu};
use engine::document::Phase;
use engine::kinds::{Counterparty, Kved};
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTotals, FieldEnum, FieldSet, Kind, Ref, RegisterRecord,
    TypedRow,
};

use crate::model::choice::KVED_OF_STATUS;
use crate::model::visibility::for_single_tax;
use crate::registers::fop_income::IncomeKind;
use crate::registers::fop_income_src::{IncomeSrcRecord, ViolationMark};

engine::document_kind!(
    /// «Запис книги обліку доходів».
    pub IncomeEntry = "fop.income_entry"
);
engine::typed_document!(IncomeEntry => header = IncomeEntryHeader, totals = IncomeEntryTotals);

/// The kind of a manual record of the income book.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IncomeEntryKind {
    #[value(code = "MANUAL_INCOME", label = "Дохід (вручну)")]
    ManualIncome,
    #[value(
        code = "FREE_GOODS",
        label = "Безоплатно отримані товари, роботи, послуги"
    )]
    FreeGoods,
    #[value(
        code = "NON_MONETARY",
        label = "Дохід у негрошовій формі (за підвищеною ставкою)"
    )]
    NonMonetary,
    #[value(code = "MANUAL_REFUND", label = "Повернення коштів покупцю (вручну)")]
    ManualRefund,
    #[value(code = "CORRECTION", label = "Коригування (сума зі знаком)")]
    Correction,
}

/// The kinds of a manual record ([`IncomeEntryKind`]).
pub const KINDS: &[(&str, &str)] = IncomeEntryKind::OPTIONS;

/// The soft choice of the activity: the КВЕД of the status on the date of the income.
fn kved_choice(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::context(&format!("@{}", KVED_OF_STATUS.code), ChoiceContextKey::Date)
            .soft()
            .message("КВЕД «{value}» не зазначено в податковому статусі на дату доходу: дохід ФОП груп 1–2 за таким видом діяльності оподатковується за ставкою 15 % (пп. 2 п. 293.4 ПКУ), ФОП групи 3 — за своєю ставкою з обов'язком перейти на загальну систему (пп. 7 пп. 298.2.3 ПКУ)"),
    )
}

/// The header of «Запис книги обліку доходів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct IncomeEntryHeader {
    #[field(
        label = "Вид запису",
        default_value(json!(IncomeEntryKind::ManualIncome.code()))
    )]
    pub kind: IncomeEntryKind,
    #[field(label = "Контрагент", party(role = BUYER, settles))]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(
        label = "Сума доходу, грн",
        hint = "Без ПДВ для платника ПДВ; для коригування — зі знаком"
    )]
    pub amount: Amount,
    #[field(label = "ПДВ, грн", hint = "Лише для платника ПДВ (3 %)", default)]
    pub vat_amount: Amount,
    #[field(
        label = "Вид діяльності (КВЕД)",
        hint = "Дохід ФОП груп 1–2 за видом діяльності, не зазначеним у статусі, оподатковується за ставкою 15 % (пп. 2 п. 293.4 ПКУ); ФОП групи 3 — за своєю ставкою, але зобов'язаний перейти на загальну систему (пп. 7 пп. 298.2.3 ПКУ)",
        meta = kved_choice
    )]
    pub kved: Option<Ref<Kved>>,
    /// The rate by the payer: 15 % of a ФОП (п. 293.4 ПКУ), the double rate of a legal
    /// entity (п. 293.5 ПКУ).
    #[field(
        label = "Порушення умов: підвищена ставка",
        meta = |f: engine::meta::FieldMeta| f
            .worded(
                crate::model::visibility::for_fop(),
                Some("Порушення умов: ставка 15 % (п. 293.4 ПКУ)"),
                None
            )
            .worded(
                crate::model::visibility::for_legal_single(),
                Some("Порушення умов: подвійна ставка (п. 293.5 ПКУ)"),
                None
            )
    )]
    pub violation: bool,
    #[field(
        label = "Первинний документ",
        hint = "Наприклад: акт приймання-передачі № 5 від 12.03.2026"
    )]
    pub basis: String,
}

/// The totals of the record: the amount.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct IncomeEntryTotals {
    #[field(no_meta, default)]
    pub total: Amount,
}

pub struct IncomeEntryDoc;

impl DocumentType for IncomeEntryDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            IncomeEntry::CODE,
            // The payer of either kind: a legal entity keeps no book of income (абз. 5 п. 296.1
            // ПКУ).
            "Запис доходу (вручну)",
            "Записи доходу (вручну)",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[
            crate::registers::fop_income::IncomeRecord::CODE,
            IncomeSrcRecord::CODE,
        ])
        .number_prefix("КД-")
        .header_of::<IncomeEntryHeader>()
    }

    /// An income from an activity outside the register (пп. 7 пп. 298.2.3 ПКУ): the record
    /// warns as a money receipt does (`crate::queries::activity`).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        out.notices(crate::queries::activity::outside_register_warnings(
            ctx, doc,
        )?);
        Ok(())
    }

    fn fill(&self, _r: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let amount = doc
            .header
            .read(IncomeEntryHeader::F.amount)?
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            .unwrap_or_default();
        doc.totals.write(IncomeEntryTotals::F.total, amount);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = IncomeEntryHeader::read(&doc.header)?;
        let refund = match h.kind {
            IncomeEntryKind::ManualRefund => true,
            IncomeEntryKind::Correction => h.amount.is_negative(),
            IncomeEntryKind::ManualIncome
            | IncomeEntryKind::FreeGoods
            | IncomeEntryKind::NonMonetary => false,
        };
        let kind = match h.kind {
            IncomeEntryKind::FreeGoods => IncomeKind::FreeGoods,
            IncomeEntryKind::NonMonetary => IncomeKind::NonMonetary,
            IncomeEntryKind::ManualRefund => IncomeKind::Refund,
            IncomeEntryKind::ManualIncome | IncomeEntryKind::Correction => IncomeKind::Manual,
        };
        // негрошова форма — порушення п. 291.6 ПКУ: ставка 15 % (п. 293.4) або подвійна ставка
        // юрособи (п. 293.5)
        let violation = h.violation || h.kind == IncomeEntryKind::NonMonetary;
        let record = IncomeSrcRecord {
            kind,
            counterparty: h.counterparty,
            kved: h.kved,
            violation: violation.then_some(ViolationMark::Yes),
            amount: h.amount.abs(),
            vat: h.vat_amount,
        };
        let mut set = MovementSet::new();
        set.movement(if refund {
            record.expense()
        } else {
            record.receipt()
        });
        Ok(set)
    }
}

/// The structural invariants of «Запис книги обліку доходів» (`engine::typed::DocInvariants`): the
/// amount (a correction takes either sign, but not zero) and the VAT. The pipeline runs them on
/// posting with the generic checks, all errors at once (1001).
impl DocInvariants for IncomeEntry {
    type Reading = DocDraft<IncomeEntry>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        e: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let f = IncomeEntryHeader::F;
        let h = &doc.header;
        // saturate: a blank field of a draft is zero here; the check reports the blank field itself
        let amount = h.amount.unwrap_or_default();
        if h.kind == Some(IncomeEntryKind::Correction) {
            if amount.is_zero() {
                e.push(FieldError::new(
                    f.amount.name(),
                    "Сума коригування не може бути нульовою",
                ));
            }
        } else if !amount.is_positive() {
            e.push(FieldError::new(
                f.amount.name(),
                "Сума має бути більшою за нуль",
            ));
        }
        if h.vat_amount.is_some_and(|v| v.is_negative()) {
            e.push(FieldError::new(
                f.vat_amount.name(),
                "ПДВ не може бути від'ємним",
            ));
        }
        Ok(())
    }
}

/// Registers the document type with its invariants.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(IncomeEntryDoc)
        .typed::<IncomeEntry>()
        .invariants();
    m.menu(Menu::place(
        ItemRef::of::<IncomeEntry>(),
        Placement::new("reporting", "documents", 60)
            .label("Записи доходу (вручну)")
            .visible(for_single_tax()),
    ));
}
