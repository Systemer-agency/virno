//! Document `hr.transfer` «Кадрове переведення»: a change of position, salary or rate from a date,
//! also retroactive, written to `payroll.hr` (the next payroll recalculates the affected months);
//! its additional rules are in [`validate`].

pub mod print {
    pub mod transfer_order;
}
pub mod validate;

use engine::analytics::CostAddress;
use engine::document::Phase;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::typed::{
    Account, AnyDocRef, DocDraft, DocInvariants, FieldSet, FieldValue as _, Kind as _, TypedRow,
};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::documents::common::{
    HrEvent, OrderTerms, RECORD_ADDRESS, TermsFields, check_terms, header_employee, hr_write,
    terms_record,
};
use crate::hr::model::catalogs::employee::{EMPLOYEE, EXPENSE_ACCOUNTS, Employee};
use crate::hr::model::work_rate::WorkRate;
use crate::hr::queries::employment::{Timeline, doc_types};
use crate::model::settings::WORK_RATE_MAX;

pub mod model;

pub use model::{HrTransferHeader, TransferKind};

/// Kinds of the HR transfer: the options of [`TransferKind`].
pub const TRANSFER_KINDS: &[(&str, &str)] = &[
    ("TRANSFER", "Переведення на іншу посаду (ч. 1 ст. 32 КЗпП)"),
    (
        "MOVE",
        "Переміщення без зміни трудової функції (ч. 2 ст. 32 КЗпП)",
    ),
    ("TEMP", "Тимчасове переведення (ст. 33, 34 КЗпП)"),
    ("CONDITIONS", "Зміна істотних умов праці (ч. 3 ст. 32 КЗпП)"),
    ("SALARY_CHANGE", "Зміна окладу або ставки"),
];

engine::document_kind!(
    /// «Кадрове переведення» (change of position, salary or rate from a date, also retroactive).
    pub HrTransfer = doc_types::TRANSFER
);

impl DocumentType for HrTransfer {
    fn meta(&self) -> DocumentTypeMeta {
        let terms = TermsFields::F;
        DocumentTypeMeta::of(
            doc_types::TRANSFER,
            "Кадрове переведення",
            "Кадрові переведення",
        )
        .number_prefix("КП-")
        .printable()
        .fields(derived_terms(HrTransferHeader::field_metas()))
        // Groups: the employee, the date, the division, the position and the kind are the transfer
        // itself; the other groups are set on the header fields.
        .facet(
            "Оплата праці",
            &[terms.salary.name(), terms.work_rate.name()],
        )
    }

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
        out.notices(crate::hr::documents::hr_transfer::validate::transfer_warnings(ctx, doc)?);
        Ok(())
    }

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
        out.notices(
            crate::hr::documents::hr_transfer::validate::transfer_staffing_warnings(ctx, doc)?,
        );
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = HrTransferHeader::read(&doc.header)?;
        let (employee, from) = (h.employee.id(), h.effective_date);
        let terms = OrderTerms {
            indexation_raise: h.indexation_raise,
            work_schedule: h.work_schedule,
            kind: h.kind.map(TransferKind::code),
            end_date: h.end_date,
            expense: h.expense.clone(),
            ..OrderTerms::of(&h.terms)
        };
        let mut set = MovementSet::new();
        set.info(hr_write(
            doc,
            employee,
            from,
            terms_record(doc, HrEvent::Transfer, &terms),
        ));
        // A temporary transfer (ст. 33, 34 КЗпП): the terms before it return the day after its end;
        // the timeline reads the record as an ordinary transfer.
        if h.kind == Some(TransferKind::Temp)
            && let Some(end) = h.end_date
            && let Some(back) = end.succ_opt()
        {
            let emp = Employee::load(ctx, &employee)?;
            let tl = Timeline::load_excluding(ctx, &doc.org, &emp, Some(AnyDocRef(doc.id)))?;
            if let Some(t) = tl.terms_on(from).map(OnDate::into_value) {
                set.info(hr_write(
                    doc,
                    employee,
                    back,
                    return_record(doc, t, &ctx.chart()?)?,
                ));
            }
        }
        Ok(set)
    }
}

/// The code of the rule that derives the terms of a transfer ([`derive_terms_in_force`]).
pub(crate) const TERMS_IN_FORCE_RULE: &str = "payroll.transferTermsInForce";

/// The fields of the transfer derived from the terms in force ([`derive_terms_in_force`]).
const DERIVED_TERMS: [&str; 5] = [
    TermsFields::F.division.name(),
    TermsFields::F.position.name(),
    TermsFields::F.salary.name(),
    TermsFields::F.work_rate.name(),
    HrTransferHeader::F.work_schedule.name(),
];

/// The code of the rule that derives the wage account of a transfer ([`derive_transfer_expense`]).
pub(crate) const EXPENSE_RULE: &str = "payroll.transferExpense";

/// The header of the transfer with the terms of [`DERIVED_TERMS`] derived from the employee and
/// «Діє з» (the terms of the order shared with the hire, `TermsFields`, are typed there).
fn derived_terms(fields: Vec<FieldMeta>) -> Vec<FieldMeta> {
    let from = [
        HrTransferHeader::F.employee.name(),
        HrTransferHeader::F.effective_date.name(),
    ];
    fields
        .into_iter()
        .map(|f| {
            if DERIVED_TERMS.contains(&f.name.as_str()) {
                // The rate in force, not the constant full rate of a new order.
                let mut f = f;
                f.default = None;
                f.derived(TERMS_IN_FORCE_RULE, &from)
            } else if f.name == HrTransferHeader::F.expense.name() {
                // The part «account» of the address: the item and the types of R are typed.
                f.derived_part(
                    EXPENSE_RULE,
                    engine::meta::ADDRESS_ACCOUNT,
                    &[from[0], from[1], TermsFields::F.division.name()],
                )
            } else {
                f
            }
        })
        .collect()
}

/// The derived division, position, salary and work schedule of a transfer:
/// like «Кадрове переміщення» of BAS, the terms in force on «Діє з» (without this
/// order: the order being changed does not count; the card's are their first version),
/// until the accountant enters what the transfer changes; an employee not working on the date
/// gives nothing (the choice and the invariants of the order say why). An offer: a written
/// order keeps the terms it was written with (ст. 9 Закону № 996-XIV) — a card corrected or an
/// earlier order entered later does not change it.
pub(crate) fn derive_terms_in_force(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let f = HrTransferHeader::F;
    let (Some(org), Some(id)) = (scope.org, scope.id(f.employee.name())) else {
        return Ok(None);
    };
    // saturate(input): a blank or malformed date of a draft derives nothing; the field's check
    // reports it
    let Some(from) = scope.header.read(f.effective_date).ok().flatten() else {
        return Ok(None);
    };
    let reads: &dyn engine::BoundedReads = ctx;
    let Some(item) = reads
        .catalog_item_opt(&id)?
        .filter(|i| i.catalog_type == EMPLOYEE)
    else {
        return Ok(None);
    };
    let emp = Employee::from_item(&item)?;
    let tl = Timeline::load_excluding(reads, &org, &emp, scope.id.map(AnyDocRef))?;
    let Some(t) = tl.terms_on(from).map(OnDate::into_value) else {
        return Ok(None);
    };
    let terms = TermsFields::F;
    let id_value = |id: Option<Id>| id.map(|i| Value::String(i.to_string()));
    Ok(match scope.field {
        n if n == terms.division.name() => id_value(t.division),
        n if n == terms.position.name() => id_value(t.position),
        n if n == f.work_schedule.name() => id_value(t.schedule),
        n if n == terms.work_rate.name() && t.rate > WorkRate::new(Decimal::ZERO) => Some(
            engine::typed::FieldValue::write_value(&WorkRate::new(t.rate.value())),
        ),
        n if n == terms.salary.name() && t.salary.is_positive() => {
            Some(engine::typed::FieldValue::write_value(&t.salary))
        }
        _ => None,
    })
}

/// The derived account of the wages of a transfer:
/// the «Типовий рахунок витрат» of the division of the transfer when it names one explicitly (one
/// of the accounts of the wages — НП(С)БО 16 п. 11, 18), else the account in force of the employee
/// on «Діє з» (the transfer changes it from its date). The part «account» of the address
/// (`derived_part`): the item of expenses and the types of R are typed, a typed item does not make
/// the account manual. An account the accountant chose stays (manual). An offer: a written order
/// keeps its account when the division gets another typical one.
pub(crate) fn derive_transfer_expense(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let reads: &dyn engine::BoundedReads = ctx;
    let chart = reads.chart()?;
    let of_division = match scope.id(TermsFields::F.division.name()) {
        // The card of the division is stored data: a damaged value is an error naming it.
        Some(id) => match reads.catalog_item_opt(&id)? {
            Some(d) => d
                .data_draft::<engine::core_catalogs::DivisionData>()
                .strict()?
                .default_cost_account
                .map(|a| a.code().trim().to_string()),
            None => None,
        },
        None => None,
    }
    .filter(|a| !a.is_empty() && EXPENSE_ACCOUNTS.iter().any(|e| chart.is_under(a, e)));
    let account = match of_division {
        Some(a) => Some(a),
        None => in_force_account(ctx, scope)?,
    };
    Ok(account.map(Value::String))
}

/// The wage account in force for the transferred employee on «Діє з» (without this order).
fn in_force_account(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<String>> {
    let f = HrTransferHeader::F;
    let (Some(org), Some(id)) = (scope.org, scope.id(f.employee.name())) else {
        return Ok(None);
    };
    // saturate(input): a blank or malformed date of a draft derives nothing; the field's check
    // reports it
    let Some(from) = scope.header.read(f.effective_date).ok().flatten() else {
        return Ok(None);
    };
    let reads: &dyn engine::BoundedReads = ctx;
    let Some(item) = reads
        .catalog_item_opt(&id)?
        .filter(|i| i.catalog_type == EMPLOYEE)
    else {
        return Ok(None);
    };
    let emp = Employee::from_item(&item)?;
    let tl = Timeline::load_excluding(reads, &org, &emp, scope.id.map(AnyDocRef))?;
    Ok(tl
        .terms_on(from)
        .map(OnDate::into_value)
        .and_then(|t| t.expense_account.clone()))
}

/// The `payroll.hr` record that restores, the day after a temporary transfer ends, the terms in
/// force before it (ст. 33, 34 КЗпП). It has the keys the transfer writes for it, and the wage
/// account only if the terms have one.
fn return_record(
    doc: &Document,
    t: &crate::hr::queries::employment::Terms,
    chart: &Chart,
) -> Result<Value> {
    let mut v = json!({
        "event": HrEvent::Transfer.code(),
        "salary": t.salary,
        "workRate": WorkRate::new(t.rate.value()).text(),
        "position": t.position,
        "division": t.division,
        "workSchedule": t.schedule,
        "number": doc.number,
        "returnOfTemp": true,
    });
    if let Some(a) = t.expense_account.as_deref() {
        let analytics =
            engine::analytics::Analytics::of([(ExpenseItem::CODE, t.expense_item)])?.over(&t.dims);
        let address = CostAddress::new(Account::parse(a, chart)?, analytics);
        v[RECORD_ADDRESS] = address.write_value();
    }
    Ok(v)
}

/// The invariants of the transfer order (`engine::typed::DocInvariants`): the terms, the expense
/// account, the employment on the date of the transfer and the rules of [`validate`]. The order is
/// read as a draft; a malformed value is an error of its field and stops the document's own checks.
impl DocInvariants for HrTransfer {
    type Reading = DocDraft<HrTransfer>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (f, h) = (HrTransferHeader::F, &doc.header);
        check_terms(&h.terms, WORK_RATE_MAX.get_in_check(ctx)?, errors);
        if let (Some(emp), Some(from)) = (
            header_employee(ctx, &doc.doc.org, h.employee, errors)?,
            h.effective_date,
        ) {
            let tl =
                Timeline::load_excluding(ctx, &doc.doc.org, &emp, Some(AnyDocRef(doc.doc.id)))?;
            if !tl.is_employed_on(from) {
                errors.push(f.effective_date.error(format!(
                    "Працівник «{}» не працює в організації {}: спершу оформіть прийняття на роботу",
                    emp.name,
                    fmt_date(from)
                )));
            }
        }
        validate::validate_transfer(ctx, doc, errors)
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    // The terms in force of a transfer ([`derive_terms_in_force`]).
    m.derive_rule(
        TERMS_IN_FORCE_RULE,
        engine::meta::derived::offers(derive_terms_in_force),
    );
    m.derive_rule(
        EXPENSE_RULE,
        engine::meta::derived::offers(derive_transfer_expense),
    );
    m.document(HrTransfer)
        .print(print::transfer_order::TransferOrder)
        .typed::<HrTransfer>()
        .invariants();
}
