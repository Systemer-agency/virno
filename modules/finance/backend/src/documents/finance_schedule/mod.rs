//! «Графік платежів» (`finance.schedule`): the schedule of a financial contract, in force from the
//! date of the document. An empty table is filled from the terms of the contract (annuity,
//! differentiated, bullet, the constant periodic rate of a finance lease). A schedule after an
//! early repayment or a restructuring is computed from the state of the contract on its date:
//! either the term shrinks (`reduce_term`) or the payment does (`reduce_payment`). Rows entered by
//! hand make a custom schedule. The document posts nothing; the interest accrual, the overdue
//! principal and the current part (611/612) read it.
//!
//! The amounts of the rows and totals are in the currency of the contract (`currency_of` the
//! contract of the header).

/// Print forms of the document.
pub mod print {
    pub mod finance_schedule_print;
}

mod compute;
mod validate;

pub use compute::{compute, preview_at, totals};

use chrono::NaiveDate;
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::{
    Currencies, DocFields, DocTables, DocTotals, FieldEnum, FieldSet, Kind, Ref, TypedRow,
};
use kernel::CurAmount;

use crate::domain::interest::BaseDays;
use crate::domain::schedule::ScheduleMethod;
use crate::extensions::contract::ContractTerms;
use crate::model::fin_kind::contract_kind_codes;
use crate::model::{SECTION, contract};

engine::document_kind!(
    /// «Графік платежів».
    pub ScheduleDoc = "finance.schedule"
);
engine::typed_document!(
    ScheduleDoc => header = ScheduleHeader, tables = ScheduleTables, totals = ScheduleTotals
);

/// Code of the document type.
pub const SCHEDULE_DOC: &str = ScheduleDoc::CODE;
pub(super) const ROWS_LABEL: &str = "Графік";

/// The new schedule after an early repayment (`mode`; if blank, the term shrinks).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleMode {
    #[value(
        code = "REDUCE_TERM",
        label = "Скорочення строку (платіж тіла той самий)"
    )]
    ReduceTerm,
    #[value(code = "REDUCE_PAYMENT", label = "Зменшення платежу (строк той самий)")]
    ReducePayment,
}

/// The values of `mode`.
pub const MODES: &[(&str, &str)] = ScheduleMode::OPTIONS;

/// «Договір» of a document of the module: a contract with financial terms.
pub(crate) fn financial_contract(f: FieldMeta, message: &str) -> FieldMeta {
    f.choice(
        ChoiceParam::values(ContractTerms::F.fin_kind.name(), contract_kind_codes())
            .message(message),
    )
}

fn schedule_contract(f: FieldMeta) -> FieldMeta {
    financial_contract(
        f,
        "Графік платежів складають за договором з фінансовими умовами: у договорі «{value}» не обрано вид фінансового договору",
    )
}

/// The header of «Графік платежів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ScheduleHeader {
    #[field(key, label = "Договір", meta = schedule_contract)]
    pub contract: Ref<Contract>,
    #[field(label = "Спосіб погашення", hint = "Порожньо — за договором")]
    pub method: Option<ScheduleMethod>,
    #[field(
        label = "Новий графік після дострокового погашення",
        hint = "Порожньо — скорочення строку"
    )]
    pub mode: Option<ScheduleMode>,
}

/// A schedule row: a payment in the currency of the contract.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ScheduleRow {
    #[field(label = "Дата платежу")]
    pub date: Date,
    #[field(label = "Тіло", currency_of = ScheduleHeader::F.contract)]
    pub principal: CurAmount,
    #[field(label = "Відсотки", skip_on_tab, currency_of = ScheduleHeader::F.contract)]
    pub interest: Option<CurAmount>,
    #[field(
        label = "Разом",
        read_only,
        skip_on_tab,
        currency_of = ScheduleHeader::F.contract
    )]
    pub total: Option<CurAmount>,
    #[field(
        label = "Залишок тіла",
        read_only,
        skip_on_tab,
        currency_of = ScheduleHeader::F.contract
    )]
    pub balance: Option<CurAmount>,
    /// Length of the interest period in days of the base.
    #[field(label = "Днів", read_only, skip_on_tab)]
    pub days: Option<BaseDays>,
}

/// The table parts of «Графік платежів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct ScheduleTables {
    #[table(label = ROWS_LABEL)]
    pub rows: Vec<ScheduleRow>,
}

/// The totals (labels of `recalc`: no key shown as is), in the contract currency.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ScheduleTotals {
    #[field(label = "Тіло", currency_of = ScheduleHeader::F.contract)]
    pub principal: Option<CurAmount>,
    #[field(label = "Відсотки", currency_of = ScheduleHeader::F.contract)]
    pub interest: Option<CurAmount>,
    #[field(no_meta, currency_of = ScheduleHeader::F.contract)]
    pub total: Option<CurAmount>,
}

/// Registers the document type with its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(ScheduleDoc)
        .place(SECTION, 220)
        .print(print::finance_schedule_print::SchedulePrint)
        // The schedule versions of a contract are read through the index of references
        // (`queries::timeline::versions`).
        .typed::<ScheduleDoc>()
        .invariants();
}

impl DocumentType for ScheduleDoc {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(SCHEDULE_DOC, "Графік платежів", "Графіки платежів")
            .total_labels(&[engine::meta::total_labels::TOTAL])
            .number_prefix("ГФ-")
            .totals_of::<ScheduleTotals>()
            .printable()
            .header_of::<ScheduleHeader>()
            .tables_of::<ScheduleTables>()
    }

    /// A contract chosen in a new schedule with an empty table: the first schedule of the contract
    /// is dated by its issue and takes its method of repayment from it, so [`DocumentType::fill`]
    /// computes the rows of the preview «Розрахувати графік» (with the same function,
    /// [`compute::generate`]). A schedule after an early repayment keeps its own date.
    fn fields_changed(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        changed: &[String],
    ) -> Result<()> {
        let h = ScheduleHeader::F;
        if !changed.iter().any(|c| c == h.contract.name())
            || doc.seq != 0
            || !doc.rows(ScheduleTables::F.rows.name()).is_empty()
        {
            return Ok(());
        }
        let currencies = Currencies::of(ctx);
        let Some(r) = ScheduleHeader::read_draft_in(&doc.header, &currencies)
            .strict()?
            .contract
        else {
            return Ok(());
        };
        let Some(c) = contract::load(ctx, &r.id())? else {
            return Ok(());
        };
        if !compute::basis(ctx, &c, doc)?.first {
            return Ok(());
        }
        if let Some(start) = c.terms.start {
            doc.date = start;
        }
        if let Some(m) = c.terms.method {
            doc.header.write(h.method, m);
        }
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let currencies = Currencies::of(ctx);
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = ScheduleHeader::read_draft_in(&doc.header, &currencies).value;
        let contract = match h.contract {
            Some(r) => contract::load(ctx, &r.id())?,
            None => None,
        };
        let table = ScheduleTables::F.rows;
        let currency = match (&contract, h.contract) {
            (Some(c), _) => c.currency(),
            (None, Some(r)) => engine::fx::contract_currency_of(ctx, &r.id())?,
            (None, None) => kernel::Currency::UAH,
        };
        if let Some(c) = contract {
            let b = compute::basis(ctx, &c, doc)?;
            let drafts = doc.table_draft_in(table, &currencies).value;
            let given: Vec<(NaiveDate, Amount, Option<Amount>)> = drafts
                .iter()
                .filter_map(|r| {
                    let date = r.date?;
                    // saturate: a blank field of a draft counts as zero, as in the form and in the
                    // recalculation
                    let principal = r.principal.map_or(Amount::ZERO, |a| a.amount());
                    let interest = r.interest.map(|a| a.amount());
                    Some((date, principal, interest))
                })
                .collect();
            let incomplete = drafts.len() != given.len();
            if given.is_empty() && !incomplete {
                if let Some(rows) = compute::generate(&c, &b, h.method, h.mode) {
                    compute::put_rows(doc, currency, &rows);
                }
            } else if !incomplete {
                let mut sorted = given.clone();
                sorted.sort_by_key(|r| r.0);
                let dup = sorted.windows(2).any(|w| w[0].0 == w[1].0);
                if !dup && sorted == given {
                    let rows = compute::complete(&c, &b, &given);
                    compute::put_rows(doc, currency, &rows);
                }
            }
        }
        let (mut p, mut i) = (Amount::ZERO, Amount::ZERO);
        for r in doc.table_draft_in(table, &currencies).value {
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            p += r.principal.map_or(Amount::ZERO, |a| a.amount());
            // saturate: a blank field of a draft counts as zero, as in the form and in the
            // recalculation
            i += r.interest.map_or(Amount::ZERO, |a| a.amount());
        }
        let cur = |a: Amount| Some(CurAmount::new(a, currency));
        doc.totals = Row::new();
        ScheduleTotals {
            principal: cur(p),
            interest: cur(i),
            total: cur(p + i),
        }
        .write(&mut doc.totals);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        // The schedule is read by the accrual, the overdue step and the current part.
        Ok(MovementSet::new())
    }
}
