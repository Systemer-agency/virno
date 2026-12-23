//! Advances of a civil-law or gig fee paid before the act, and what each act takes of them.
//!
//! Income paid before it is accrued is taxed on payment (ПКУ пп. 168.1.2; ВЗ — пп. 1.4 п. 16¹
//! підрозд. 10 розд. XX). An **advance** is a row of a posted «Виплата зарплати» to a performer (an
//! employee record of the kind ЦПХ / гіг-контракт) on 663 / 685 that pays no act
//! (`payroll.salary_payment::row_act`: neither its own act nor the act it was entered on), with the
//! PDFO and the military levy that the payment withheld itself. The row may name the contract
//! (column «Договір»); without one it is an advance of any contract of the performer.
//!
//! The acts of the performer take the advances in the order of their dates (and numbers). An act
//! takes the advances dated no later than it, of its contract (or of no contract), that no earlier
//! act has taken yet: the net up to its «До виплати», the PDFO and the military levy up to its own
//! taxes (tax is withheld from one income only once, пп. 168.1.1). What an act takes:
//!
//! * the taxes: the act does not withhold them again, because the calculator
//!   [`crate::payroll::calculators::gph_advance::AdvanceOffset`] books them back on behalf of the
//!   act (Дт 641 / 642 Кт 663);
//! * the net: the payments of the act pay only the rest of its «До виплати» («Заповнити», a payment
//!   «на підставі», the controls of a second payment and of an overpayment);
//! * 4ДФ shows the advance as the paid income of its month and does not warn that it pays no act.
//!
//! The allocation is computed from the posted documents every time (only the fields the act shows
//! are stored): when an advance is entered back-dated, or an act is unposted or posted later, the
//! calculator moves the taxes immediately, without reposting the act.

use std::collections::HashMap;

use engine::prelude::*;

use super::GPH_ACT;
use crate::hr::Employee;
use crate::payroll::documents::gph_act::GphActHeader;
use crate::payroll::documents::salary_payment::{
    PAYMENT_DOC, PaymentAccount, PaymentLine, T_PAYMENTS, row_act,
};
use crate::payroll::model::catalogs::gph_contract::{
    GphContract, GphContractData, GphContractKind,
};
use engine::kinds::Employee as EmployeeKind;
use engine::typed::{FieldId, FieldSet, Ref, TypedRow};

/// The settlement accounts of a fee (`gphSettlementAccount`).
const FEE_ACCOUNTS: &[PaymentAccount] = &[
    PaymentAccount::OtherPayments,
    PaymentAccount::OtherCreditors,
];

/// The row pays from an account of the fees (663 / 685).
fn fee_row(row: &Row) -> Result<bool> {
    Ok(row
        .read(PaymentLine::F.account)?
        .is_some_and(|a| FEE_ACCOUNTS.contains(&a)))
}

/// The performer of an act.
fn act_employee(act: &Document) -> Result<Option<Ref<EmployeeKind>>> {
    act.header.read(GphActHeader::F.employee)
}

/// An amount in an act's header (zero if blank).
fn act_amount(act: &Document, field: FieldId<Amount, impl Sized>) -> Result<Amount> {
    // saturate: a field of the document or its row: a blank or malformed value reads as not
    // entered; the typed check of the document reports a malformed one
    Ok(act.header.read(field)?.unwrap_or_default())
}

/// The net, the PDFO and the military levy.
pub type Parts = [Amount; 3];

/// One advance row.
#[derive(Debug, Clone)]
pub struct Advance {
    pub payment: Document,
    pub row: usize,
    pub contract: Option<Ref<GphContract>>,
    /// The net paid, the PDFO and the military levy withheld.
    pub parts: Parts,
}

/// What an act takes of the advances.
#[derive(Debug, Clone, Default)]
pub struct Taken {
    /// The net, the PDFO and the military levy taken.
    pub parts: Parts,
    /// By advance row: (payment, row, the parts taken of it).
    pub from: Vec<(Document, usize, Parts)>,
}

impl Taken {
    pub fn net(&self) -> Amount {
        self.parts[0]
    }
    pub fn pdfo(&self) -> Amount {
        self.parts[1]
    }
    pub fn military_levy(&self) -> Amount {
        self.parts[2]
    }
}

/// The allocation of one performer's advances.
#[derive(Debug, Default)]
pub struct Allocation {
    /// Act → what it takes.
    pub acts: HashMap<Id, Taken>,
    /// Every advance row, by (payment, row), and whether an act takes any part of it.
    pub rows: HashMap<(Id, usize), bool>,
}

impl Allocation {
    /// What the act takes (nothing if it takes no advance).
    pub fn of(&self, act: &Id) -> Taken {
        // saturate: a missing key or an empty list adds nothing, so the total is zero
        self.acts.get(act).cloned().unwrap_or_default()
    }
}

/// Whether the document is in the books, that is, has its own entries. The status is not used,
/// because the calculator [`crate::payroll::calculators::gph_advance::AdvanceOffset`] runs while a
/// document is being posted or unposted, when its entries are already written or deleted but its
/// status has not changed yet.
fn in_books(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(ctx
        .recorder_entries(&doc.id)?
        .iter()
        .any(|e| e.source == "primary"))
}

/// The documents of `doc_type` of the organization that may be in the books (not marked for
/// deletion; [`in_books`] decides).
fn candidates(ctx: &dyn PostingReads, org: &Id, doc_type: &str) -> Result<Vec<Document>> {
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.into()]),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}

/// Whether `emp` works under a contract (the advances are of the performers only).
fn contractor(ctx: &dyn engine::BoundedReads, emp: Ref<EmployeeKind>) -> Result<bool> {
    Ok(Employee::load(ctx, &emp.id())?.employment.is_contractor())
}

/// The advance rows of the posted payments to `employee` (see the module).
pub fn advances(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
) -> Result<Vec<Advance>> {
    if !contractor(ctx, employee)? {
        return Ok(Vec::new());
    }
    let payments = candidates(ctx, org, PAYMENT_DOC)?;
    advances_in(ctx, employee, &payments, &mut HashMap::new())
}

/// [`in_books`] of `doc`, remembered in `books` (document → in the books).
fn in_books_once(
    ctx: &dyn engine::BoundedReads,
    books: &mut HashMap<Id, bool>,
    doc: &Document,
) -> Result<bool> {
    if let Some(known) = books.get(&doc.id) {
        return Ok(*known);
    }
    let known = in_books(ctx, doc)?;
    books.insert(doc.id, known);
    Ok(known)
}

/// The advance rows of `employee` among the candidate `payments` ([`advances`]).
fn advances_in(
    ctx: &dyn engine::BoundedReads,
    employee: Ref<EmployeeKind>,
    payments: &[Document],
    books: &mut HashMap<Id, bool>,
) -> Result<Vec<Advance>> {
    let mut out = Vec::new();
    for p in payments {
        let mut mine = false;
        for r in p.rows(T_PAYMENTS) {
            if r.read(PaymentLine::F.employee)? == Some(employee) {
                mine = true;
                break;
            }
        }
        if !mine || !in_books_once(ctx, books, p)? {
            continue;
        }
        for (i, row) in p.rows(T_PAYMENTS).iter().enumerate() {
            let f = PaymentLine::F;
            if row.read(f.employee)? != Some(employee)
                || !fee_row(row)?
                || row_act(ctx, p, row)?.is_some()
            {
                continue;
            }
            // A blank amount in the row is zero.
            let amount = |field: FieldId<Amount, _>| row.read_or_default(field);
            out.push(Advance {
                payment: p.clone(),
                row: i,
                contract: row.read(f.contract)?,
                parts: [amount(f.amount)?, amount(f.pdfo)?, amount(f.military_levy)?],
            });
        }
    }
    out.sort_by(|a, b| {
        (a.payment.date, a.payment.number.as_str(), a.row).cmp(&(
            b.payment.date,
            b.payment.number.as_str(),
            b.row,
        ))
    });
    Ok(out)
}

/// The caps of an act: its «До виплати», PDFO and military levy.
fn caps(act: &Document) -> Result<Parts> {
    let f = GphActHeader::F;
    Ok([
        act_amount(act, f.to_pay)?,
        act_amount(act, f.pdfo)?,
        act_amount(act, f.military_levy)?,
    ])
}

/// Allocates the advances of `employee` over their posted acts. `current` is an act being computed
/// (a draft, or a new version of a posted act), used in place of its stored version. This is for a
/// document form: it reads the performer's posted payments and acts by the index of the parties.
/// While a form is open no document is half posted, so «posted» means «in the books».
pub fn allocate(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
    current: Option<&Document>,
) -> Result<Allocation> {
    if !contractor(ctx, employee)? {
        return Ok(Allocation::default());
    }
    let of = |t: &str| {
        crate::queries::page::posted_of_parties(ctx, org, &[t], &[employee.id()], None, None)
    };
    let payments = of(PAYMENT_DOC)?;
    let acts = of(GPH_ACT)?;
    allocate_over(
        ctx,
        employee,
        current,
        &payments,
        &acts,
        &mut HashMap::new(),
    )
}

/// [`allocate`] while the books are changing (a posting, its calculators, the checks): it reads
/// every document of the organization that may be in the books. [`in_books`] decides, because a
/// document being posted has its entries before its status.
pub fn allocate_in_books(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
    current: Option<&Document>,
) -> Result<Allocation> {
    Candidates::default().allocate(ctx, org, employee, current)
}

/// The documents an allocation reads (the payments and the acts of the organization that may be in
/// the books), read once for all the performers of one computation ([`Allocations`]), since nothing
/// is written while it runs. Without this, the rows of one payment of the fees would read every
/// payment and every act of the history once per performer: the explanations of the payroll payment
/// of the IT company (≈ 30 performers) took 94 % of the time of a late month in its full database.
#[derive(Default)]
struct Candidates {
    org: Option<Id>,
    payments: Option<Vec<Document>>,
    acts: Option<Vec<Document>>,
    books: HashMap<Id, bool>,
}

impl Candidates {
    /// [`allocate`] over the documents read once.
    fn allocate(
        &mut self,
        ctx: &dyn PostingReads,
        org: &Id,
        employee: Ref<EmployeeKind>,
        current: Option<&Document>,
    ) -> Result<Allocation> {
        if self.org != Some(*org) {
            *self = Candidates {
                org: Some(*org),
                ..Default::default()
            };
        }
        if !contractor(ctx, employee)? {
            return Ok(Allocation::default());
        }
        let Candidates {
            payments,
            acts: stored_acts,
            books,
            ..
        } = self;
        let payments = loaded(payments, || candidates(ctx, org, PAYMENT_DOC))?;
        let stored_acts = loaded(stored_acts, || candidates(ctx, org, GPH_ACT))?;
        allocate_over(ctx, employee, current, payments, stored_acts, books)
    }
}

/// Allocates the advances of `employee` among the candidate `payments` over the candidate acts
/// `stored_acts` ([`allocate`]).
fn allocate_over(
    ctx: &dyn engine::BoundedReads,
    employee: Ref<EmployeeKind>,
    current: Option<&Document>,
    payments: &[Document],
    stored_acts: &[Document],
    books: &mut HashMap<Id, bool>,
) -> Result<Allocation> {
    let mut out = Allocation::default();
    let advances = advances_in(ctx, employee, payments, books)?;
    if advances.is_empty() {
        return Ok(out);
    }
    let mut acts: Vec<Document> = Vec::new();
    for a in stored_acts {
        if current.is_some_and(|c| c.id == a.id)
            || act_employee(a)? != Some(employee)
            || !in_books_once(ctx, books, a)?
        {
            continue;
        }
        acts.push(a.clone());
    }
    if let Some(c) = current
        && act_employee(c)? == Some(employee)
    {
        acts.push(c.clone());
    }
    acts.sort_by(|a, b| (a.date, a.number.as_str()).cmp(&(b.date, b.number.as_str())));
    let mut left: Vec<Parts> = advances.iter().map(|a| a.parts).collect();
    for a in &advances {
        out.rows.insert((a.payment.id, a.row), false);
    }
    for act in &acts {
        let contract = act.header.read(GphActHeader::F.contract)?;
        let mut cap = caps(act)?;
        let mut taken = Taken::default();
        for (k, adv) in advances.iter().enumerate() {
            if adv.payment.date > act.date
                || adv.contract.is_some_and(|c| Some(c) != contract)
                || cap.iter().all(|c| !c.is_positive())
            {
                continue;
            }
            let mut part: Parts = [Amount::ZERO; 3];
            for j in 0..3 {
                let t = left[k][j].min_of(cap[j]).max_of(Amount::ZERO);
                part[j] = t;
                left[k][j] -= t;
                cap[j] -= t;
                taken.parts[j] += t;
            }
            if part.iter().any(|p| p.is_positive()) {
                out.rows.insert((adv.payment.id, adv.row), true);
                taken.from.push((adv.payment.clone(), adv.row, part));
            }
        }
        if !taken.from.is_empty() {
            out.acts.insert(act.id, taken);
        }
    }
    Ok(out)
}

/// The documents of `slot`, read by `load` the first time.
fn loaded(
    slot: &mut Option<Vec<Document>>,
    load: impl FnOnce() -> Result<Vec<Document>>,
) -> Result<&[Document]> {
    let docs = match slot.take() {
        Some(docs) => docs,
        None => load()?,
    };
    Ok(slot.insert(docs))
}

/// The allocations of the performers, computed once each (the checks and the reports read many
/// acts and payments), over the documents read once ([`Candidates`]).
#[derive(Default)]
pub struct Allocations {
    by_employee: HashMap<Ref<EmployeeKind>, Allocation>,
    candidates: Candidates,
}

impl Allocations {
    /// The allocation of `employee`.
    pub fn of(
        &mut self,
        ctx: &dyn engine::PostingReads,
        org: &Id,
        employee: Ref<EmployeeKind>,
    ) -> Result<&Allocation> {
        if let std::collections::hash_map::Entry::Vacant(e) = self.by_employee.entry(employee) {
            e.insert(self.candidates.allocate(ctx, org, employee, None)?);
        }
        Ok(&self.by_employee[&employee])
    }

    /// What the posted act `act` takes of its performer's advances.
    pub fn act(&mut self, ctx: &dyn engine::PostingReads, act: &Document) -> Result<Taken> {
        let Some(emp) = act_employee(act)? else {
            return Ok(Taken::default());
        };
        Ok(self.of(ctx, &act.org, emp)?.of(&act.id))
    }
}

/// What the posted act `act` takes of its performer's advances, computed for this act alone.
pub fn taken_by(ctx: &dyn engine::BoundedReads, act: &Document) -> Result<Taken> {
    let Some(emp) = act_employee(act)? else {
        return Ok(Taken::default());
    };
    Ok(allocate(ctx, &act.org, emp, None)?.of(&act.id))
}

/// A posted act's «До виплати» less the advance it takes, which is what its payments pay.
pub fn to_pay_after_advance(ctx: &dyn PostingReads, act: &Document) -> Result<Amount> {
    let taken = match act_employee(act)? {
        Some(emp) => allocate_in_books(ctx, &act.org, emp, None)?.of(&act.id),
        None => Taken::default(),
    };
    Ok(act_amount(act, GphActHeader::F.to_pay)? - taken.net())
}

/// The «Договір (аванс до акта)» column of the «Виплата зарплати» rows: the contract of an advance
/// paid before the act (a row without an act). Without a contract the advance goes to the first act
/// of the performer by date.
pub fn contract_field() -> FieldMeta {
    FieldMeta::reference(
        "contract",
        "Договір (аванс до акта)",
        crate::payroll::model::catalogs::gph_contract::GPH_CONTRACT,
    )
    .hint("Аванс до акта зарахується в акт за цим договором; без договору — у перший за датою акт виконавця")
    .choice(
        ChoiceParam::field("employee", "employee")
            .message("Договір «{value}» укладено з іншим виконавцем, ніж працівник рядка"),
    )
}

/// Whether the row `row` of a payment is an advance of a fee (see the module): a row to a
/// performer on 663 / 685 that pays no act.
pub fn is_advance_row(
    ctx: &dyn engine::BoundedReads,
    payment: &Document,
    row: &Row,
) -> Result<bool> {
    let Some(emp) = row.read(PaymentLine::F.employee)? else {
        return Ok(false);
    };
    Ok(fee_row(row)? && row_act(ctx, payment, row)?.is_none() && contractor(ctx, emp)?)
}

/// What the posted acts take of the advance row `row` of `payment` (the net, the PDFO and the
/// military levy together): zero for a draft or for an advance that no act takes yet.
pub fn taken_of_row(
    ctx: &dyn PostingReads,
    payment: &Document,
    row: usize,
    employee: Ref<EmployeeKind>,
) -> Result<Amount> {
    let allocation = allocate_in_books(ctx, &payment.org, employee, None)?;
    Ok(allocation
        .acts
        .values()
        .flat_map(|t| t.from.iter())
        .filter(|(p, r, _)| p.id == payment.id && *r == row)
        .map(|(_, _, parts)| parts.iter().copied().sum::<Amount>())
        .sum())
}

/// Whether the performer has a contract that an advance paid on `date` is for: the contract of the
/// row, or without one any contract of the performer, signed no later than `date` and not ended
/// before it. Money paid under it before the act is an advance that the acts of the contract take,
/// not an overpayment.
pub fn contract_in_force(
    ctx: &dyn PostingReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
    contract: Option<Ref<GphContract>>,
    date: Date,
) -> Result<bool> {
    let in_force = |c: &CatalogItem| -> Result<bool> {
        let f = <GphContractData as FieldSet>::F;
        Ok(c.data.read(f.employee)? == Some(employee)
            && c.data.read(f.date)?.is_none_or(|d| d <= date)
            && c.data.read(f.to)?.is_none_or(|t| date <= t))
    };
    if let Some(id) = contract {
        return match ctx.catalog_item_opt(&id.id())? {
            Some(c) => in_force(&c),
            None => Ok(false),
        };
    }
    for c in ctx.catalog_items(
        crate::payroll::model::catalogs::gph_contract::GPH_CONTRACT,
        Some(org),
    )? {
        if in_force(&c)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The PDFO and the military levy withheld from an advance of `net` paid to the performer (ПКУ
/// пп. 168.1.2: income paid before it is accrued is taxed on payment). The rates are those the act
/// would apply to the fee: 18 % (п. 167.1), 5 % for the gig fee of a Дія Сіті specialist
/// (пп. 170.14¹.2), the military levy 5 % (пп. 1.3 п. 16¹ підрозд. 10 розд. XX), without the social
/// tax benefit (абз. 2 пп. 169.2.3). `net` is the money paid out, so the income is grossed up:
/// `income = net / (1 − PDFO rate − levy rate)`, the taxes are `round2(income × rate)`, and the
/// income is chosen so that `income − PDFO − levy = net` to the kopeck (4 620,00 on hand at 18 %
/// and 5 % gives income 6 000,00, PDFO 1 080,00, levy 300,00; the case
/// `gph-act-advance-partial-and-storno`).
pub fn advance_taxes(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
    employee: Ref<EmployeeKind>,
    contract: Option<Ref<GphContract>>,
    net: Amount,
) -> Result<(Amount, Amount)> {
    if !net.is_positive() {
        return Ok((Amount::ZERO, Amount::ZERO));
    }
    let emp = Employee::load(ctx, &employee.id())?;
    let gig = match contract
        .map(|c| ctx.catalog_item_opt(&c.id()))
        .transpose()?
        .flatten()
    {
        Some(c) => {
            c.data.read(<GphContractData as FieldSet>::F.kind)? == Some(GphContractKind::Gig)
        }
        None => emp.employment == crate::hr::EmploymentType::Gig,
    };
    let rates = crate::payroll::model::rates::Rates::of_month(ctx, org, Period::of(date))?;
    let kinds = crate::payroll::model::catalogs::accrual_kind::Kinds::load(ctx)?;
    let code = if gig {
        crate::payroll::model::catalogs::accrual_kind::kind_codes::GIG_FEE
    } else {
        crate::payroll::model::catalogs::accrual_kind::kind_codes::GPH_FEE
    };
    // Chooses the rate the same way as the act (`payroll.gph_act::compute`).
    let preferential = kinds.by_code(code)?.diia_preferential
        && crate::payroll::queries::diia::is_specialist(&emp);
    let pdfo_rate = rates
        .diia_pdfo_rate
        .filter(|_| preferential)
        // saturate: a rate not set for the regime: the general rate of PDFO
        .unwrap_or(rates.pdfo_rate);
    Ok(crate::payroll::domain::rules::taxes::grossed_up_taxes(
        net,
        pdfo_rate.fraction(),
        rates.military_levy_rate.fraction(),
    ))
}
