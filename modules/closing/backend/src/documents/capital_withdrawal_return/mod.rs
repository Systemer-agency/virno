//! «Повернення за операцією з виведення капіталу (Дія Сіті)» (`closing.capital_withdrawal_return`):
//! the funds or property that a Дія Сіті resident on the special conditions provided by an
//! operation taxed as a withdrawal of capital come back to the resident, and the tax is reduced
//! (пп. 137.10.5 ПКУ: «Якщо резиденту Дія Сіті - платнику податку на особливих умовах повністю або
//! частково повернуті … кошти або майно, раніше надані платником податку за результатами здійснення
//! операції, за якою … визначив суму податкових зобов'язань та сплатив відповідну суму до бюджету,
//! сплачений податок у відповідній сумі відображається … як зменшення податкових зобов'язань у
//! податковій декларації за податковий (звітний) період, в якому … повернуто кошти або майно»; ред.
//! 01.11.2026).
//!
//! The header names the operation (a posted `closing.capital_withdrawal`), what came back
//! (`returnKind`: rows 42–45 of the appendix ДІЯ) and the returned amount. The decrease is the tax
//! of the operation «у відповідній сумі», that is, in the share of the returned amount in the base:
//! `tax × returned / base`. The last return of the whole base takes the rest of the tax, so the
//! returns never exceed it.
//!
//! **A return in the year of the operation** (the accepted method): the tax of the operation is
//! declared and paid only after the year, so on the date of the return it is not «сплачений» and
//! there is nothing to reduce. The decrease is 0, there is no entry and no movement (rows 41–45 do
//! not show the return either in this or in the next declaration), and the document warns
//! ([`year_of_operation_warning`]). The share of such a return ([`Operation::forfeited_before`]) is
//! not given to the later returns: the last return of the whole rest takes the rest of the tax less
//! it. A return in a later year reduces the tax of the year of the return even before the tax of
//! the operation is paid; the document warns of the deadline of the payment
//! ([`unpaid_risk_warning`]). This agrees with the norm: a return of the next year falls into the
//! period whose declaration is filed after the tax of the year of the operation is declared and
//! paid.
//!
//! Posting on the date of the return: a red storno of the entry of the operation (Дт 981 Кт 641, or
//! the account of the policy option `capitalTaxCharge`) and an expense of the register
//! `closing.capital_withdrawal_tax` with the kind of the operation, `returnKind`, the returned
//! amount and the decrease, so that the liability of the year (`summary`) and Кт 641 go down
//! together and the declaration shows the return in rows 41–45 of the appendix ДІЯ.

pub mod print {
    pub mod capital_withdrawal_return_certificate;
}

use crate::rules::notices::ClosingDocNotice;
use chrono::{Datelike, NaiveDate};
use engine::document::Phase;
use engine::kinds::{Counterparty, Tax};
use engine::links::Returns;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTotals, FieldSet, Kind, Link, Ref, RegisterRecord,
    TypedRow,
};
use kernel::{Percent, Rounding};

use crate::documents::capital_withdrawal::{CapitalWithdrawal, WithdrawalHeader};
use crate::domain::format::{money, num};
use crate::model::MODULE;
use crate::model::policy::ClosingPolicy;
use crate::queries::capital_tax::{CAPITAL_TAX_SOURCE, ReturnKind, WithdrawalKind};
use crate::registers::capital_withdrawal_tax::CapitalTaxRecord;

engine::document_kind!(
    /// «Повернення за операцією з виведення капіталу (Дія Сіті)».
    pub CapitalWithdrawalReturn = "closing.capital_withdrawal_return"
);
engine::typed_document!(
    CapitalWithdrawalReturn => header = ReturnHeader, totals = ReturnTotals
);

/// The header of a return: the operation, what came back, the amount and the decrease of the
/// tax.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct ReturnHeader {
    #[field(
        label = "Операція",
        meta = posted_operation,
        hint = "Проведена операція, прирівняна до виведення капіталу, з якої нараховано податок і кошти (майно) за якою повертаються (пп. 137.10.5 ПКУ)"
    )]
    pub operation: Link<Returns, CapitalWithdrawal>,
    #[field(
        label = "Що повернуто",
        default_value(json!(ReturnKind::FinAid.code())),
        hint = "Рядок 42–45 додатка ДІЯ: фінансова допомога, оплачені товари (роботи, послуги), оплата за поставлені товари, кошти від інвестицій за кордоном"
    )]
    pub return_kind: ReturnKind,
    /// The recipient of the operation's capital, taken from the operation.
    #[field(
        label = "Контрагент",
        read_only,
        hint = "З операції",
        party(role = crate::model::roles::CAPITAL_RECIPIENT, settles)
    )]
    pub counterparty: Option<Ref<Counterparty>>,
    #[field(
        label = "Повернуто коштів (вартість майна)",
        hint = "Сума, що повернулась резиденту за операцією, грн; не більше бази операції за вирахуванням попередніх повернень"
    )]
    pub amount: Amount,
    #[field(
        label = "Ставка податку операції, %",
        ctor = decimal,
        read_only,
        hint = "Ставка, з якою нараховано податок операції"
    )]
    pub rate_percent: Option<Percent>,
    #[field(
        label = "Зменшення податку на виведений капітал",
        read_only,
        hint = "Сплачений податок у відповідній сумі: податок операції × повернуто / база операції (пп. 137.10.5 ПКУ)"
    )]
    pub tax: Option<Amount>,
}

/// The operation is a posted one.
fn posted_operation(f: FieldMeta) -> FieldMeta {
    f.choice(ChoiceParam::values("$status", &["POSTED"]).message("{value} не проведено"))
}

/// The total of the document (the decrease; not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct ReturnTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The operation of a return and what is already returned by the other posted returns of it.
pub struct Operation {
    pub doc: Document,
    pub kind: WithdrawalKind,
    pub base: Amount,
    pub tax: Amount,
    /// Returned by the other posted returns.
    pub returned_before: Amount,
    /// Their decrease of the tax.
    pub decreased_before: Amount,
    /// The share of the tax that falls on the other posted returns made in the year of the
    /// operation. It neither reduces the tax nor passes to later returns.
    pub forfeited_before: Amount,
}

impl Operation {
    /// The rest of the base that can still come back.
    pub fn remaining(&self) -> Amount {
        (self.base - self.returned_before).max_of(Amount::ZERO)
    }

    /// The tax decrease for `amount` returned now: the tax in proportion to the amount in the base.
    /// A return of the whole remainder takes the rest of the tax.
    pub fn decrease(&self, amount: Amount) -> Amount {
        if self.base.is_zero() || !amount.is_positive() {
            return Amount::ZERO;
        }
        let rest = (self.tax - self.decreased_before - self.forfeited_before).max_of(Amount::ZERO);
        if amount >= self.remaining() {
            return rest;
        }
        self.share(amount).min_of(rest)
    }

    /// The tax of the operation «у відповідній сумі» for the returned `amount`:
    /// `tax × amount / base`.
    pub fn share(&self, amount: Amount) -> Amount {
        if self.base.is_zero() || !amount.is_positive() {
            return Amount::ZERO;
        }
        // Tax × returned amount / base, rounded to the kopeck (the general rounding).
        self.tax
            .exact()
            .checked_mul(amount.exact())
            .and_then(|x| x.checked_div(self.base.exact()))
            // saturate: a zero operation base forfeits nothing (there is no share to take)
            .map_or(Amount::ZERO, |x| x.round(Rounding::Kopeck))
    }

    /// The return on `date` is in the year of the operation (no decrease).
    pub fn same_year(&self, date: NaiveDate) -> bool {
        date.year() == self.doc.date.year()
    }
}

/// The operation named by `doc`, without its other returns (`None` if none is named or it is not a
/// posted operation of the organization). A bounded read, for the form.
fn operation_head(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Operation>> {
    let f = ReturnHeader::F;
    let Some(id) = doc.header.read(f.operation)? else {
        return Ok(None);
    };
    let Some(op) = ctx.document_opt(&id.id())? else {
        return Ok(None);
    };
    if op.doc_type != CapitalWithdrawal::CODE || op.org != doc.org || op.status != DocStatus::Posted
    {
        return Ok(None);
    }
    // A posted operation has its kind and base, which are required header fields.
    let h = WithdrawalHeader::read(&op.header)?;
    Ok(Some(Operation {
        kind: h.kind,
        base: h.base,
        // saturate: «Заповнити» computes the tax on posting; a blank one means no tax
        tax: h.tax.unwrap_or(Amount::ZERO),
        doc: op,
        returned_before: Amount::ZERO,
        decreased_before: Amount::ZERO,
        forfeited_before: Amount::ZERO,
    }))
}

/// The operation named by `doc` (`None` if none is named or it is not a posted operation of the
/// organization), with what its other posted returns have already returned.
///
/// The other returns are found through the link index (they name the operation in their field).
pub fn operation_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Operation>> {
    let f = ReturnHeader::F;
    let Some(mut out) = operation_head(ctx, doc)? else {
        return Ok(None);
    };
    let others = ctx.documents_referring(
        &out.doc.id,
        CapitalWithdrawalReturn::CODE,
        f.operation.name(),
    )?;
    for o in others
        .iter()
        .filter(|o| o.id != doc.id && o.org == doc.org && o.status == DocStatus::Posted)
    {
        // A posted return has its amount (a required field of the header).
        let r = ReturnHeader::read(&o.header)?;
        let returned = r.amount;
        out.returned_before += returned;
        // saturate: «Заповнити» computes the decrease on posting; a blank one means none
        out.decreased_before += r.tax.unwrap_or(Amount::ZERO);
        if out.same_year(o.date) {
            out.forfeited_before += out.share(returned);
        }
    }
    Ok(Some(out))
}

impl DocumentType for CapitalWithdrawalReturn {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            CapitalWithdrawalReturn::CODE,
            "Повернення за операцією з виведення капіталу (Дія Сіті)",
            "Повернення за операціями з виведення капіталу (Дія Сіті)",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ПВК-")
        .moves(&[CapitalTaxRecord::CODE])
        .header_of::<ReturnHeader>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = ReturnHeader::F;
        let op = operation_of(ctx, doc)?;
        let amount = ReturnHeader::read_draft(&doc.header)
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .amount
            // saturate: in the form's draft, an amount not typed yet (or not a number) is zero
            .unwrap_or(Amount::ZERO);
        // Takes the rate and the counterparty from the operation. There is no decrease in the year
        // of the operation.
        let (tax, operation) = match &op {
            Some(o) if o.same_year(doc.date) => (Amount::ZERO, Some(o)),
            Some(o) => (o.decrease(amount.min_of(o.remaining())), Some(o)),
            None => (Amount::ZERO, None),
        };
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the
        // generic check on save reports a malformed field
        let of_op = operation.map(|o| WithdrawalHeader::read_draft(&o.doc.header).value);
        doc.header
            .write_opt(f.rate_percent, of_op.as_ref().and_then(|h| h.rate_percent));
        if let Some(cp) = of_op.as_ref().and_then(|h| h.counterparty) {
            doc.header.write(f.counterparty, cp);
        }
        doc.header.write(f.tax, tax);
        doc.totals.write(ReturnTotals::F.total, tax);
        Ok(())
    }

    /// Warns about a return in the year of the operation ([`Phase::Edit`], reading only the
    /// document and its operation). There is nothing to reject on posting or withdrawal.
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
        let amount = ReturnHeader::read_draft(&doc.header)
            // saturate(input): `check` reads a form, a card or a draft before it is saved; the
            // generic check on save reports a malformed field
            .value
            .amount
            // saturate: a draft without its amount yet gets no warning (`!amount.is_positive()`
            // below)
            .unwrap_or(Amount::ZERO);
        let Some(op) = operation_head(ctx, doc)? else {
            return Ok(());
        };
        if !amount.is_positive() || doc.date < op.doc.date {
            return Ok(());
        }
        if op.same_year(doc.date) {
            out.notice(year_of_operation_warning(&op, amount));
        }
        Ok(())
    }

    /// Warns about a return made before the deadline for paying the tax of the operation's year.
    /// Computing the deadlines reads the organization's status history, so this warning appears on
    /// posting, not in the form.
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
        // A posted return has its amount (a required field, checked before the posting).
        let amount = ReturnHeader::read(&doc.header)?.amount;
        let Some(op) = operation_head(ctx, doc)? else {
            return Ok(());
        };
        if !amount.is_positive() || doc.date < op.doc.date || op.same_year(doc.date) {
            return Ok(());
        }
        out.notices(unpaid_risk_warning(ctx, doc, &op)?);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = ReturnHeader::read(&doc.header)?;
        let op = ctx
            .document_opt(&h.operation.id())?
            .ok_or_else(|| Error::business("Операцію, за якою повернуто кошти, не знайдено"))?;
        // The posted operation has its kind (a required field of the header).
        let of_op = WithdrawalHeader::read(&op.header)?;
        let op_kind = of_op.kind;
        // saturate: «Заповнити» computes the decrease from the operation and its earlier returns
        // (`recalc`); a blank one means no decrease and no entry
        let tax = h.tax.unwrap_or(Amount::ZERO);
        let charge = ClosingPolicy::from_policy(&ctx.policy()?)?.capital_tax_charge;
        let tax_item = ctx.require_catalog_by_code(Tax::CODE, Tax::PROFIT_TAX.code())?;
        let mut set = MovementSet::new();
        if !tax.is_zero() {
            // A red storno of the operation's entry (П(С)БО 17: the current tax goes down).
            set.entry(
                GlEntry::between(charge.account_for(op_kind).account(), engine::acc::TAXES.account(), -tax)
                    .cr_subs([tax_item.id])
                    .source(CAPITAL_TAX_SOURCE)
                    .content(format!(
                        "Зменшення податку на виведений капітал (пп. 137.10.5 ПКУ): {} — повернуто {} за {} № {}",
                        op_kind.label(),
                        money(h.amount),
                        "операцією",
                        op.number
                    )),
            );
        }
        if op.date.year() == doc.date.year() {
            // A return in the year of the operation reduces nothing: rows 41–45 of the appendix ДІЯ
            // show no such return.
            return Ok(set);
        }
        set.movement(
            CapitalTaxRecord {
                kind: op_kind,
                counterparty: of_op.counterparty,
                return_kind: Some(h.return_kind),
                base: Amount::ZERO,
                credit: Amount::ZERO,
                tax,
                returned: h.amount,
            }
            .expense(),
        );
        Ok(set)
    }
}

/// The warning of a return in the year of the operation (the accepted method): the tax is not
/// reduced, and why.
pub fn year_of_operation_warning(op: &Operation, amount: Amount) -> Notice {
    let year = op.doc.date.year();
    Notice::new(
        ClosingDocNotice::ReturnSameYear,
        format!(
            "Кошти повернуто в {year} році — у тому самому році, що й надано за операцією № {} від {}. Податок на виведений капітал за цією операцією ще не сплачено: його декларують за {year} рік і сплачують після подання декларації. За пп. 137.10.5 ПКУ можна зменшити лише сплачений податок, тому програма податку не зменшує: за {year} рік лишається {}, а «відповідну суму» {} ({} × {} / {}) не показує ні в декларації за {year}, ні за {} рік. Так само пояснює ДПС (публікація пресслужби від 01.03.2023: зменшення — лише за операціями, з яких податок визначено в попередніх періодах і сплачено)",
            op.doc.number,
            kernel::format_date_ua(op.doc.date),
            money(op.tax),
            money(op.share(amount)),
            num(op.tax),
            num(amount),
            num(op.base),
            year + 1,
        ),
    )
    .at("date")
}

/// Warns about a return in a later year that comes before the deadline for paying the tax of the
/// operation's year (the accepted method). The decrease is made, but on the date of the return the
/// tax may still be unpaid, so the condition «сплатив відповідну суму до бюджету» of пп. 137.10.5
/// ПКУ, read literally, is not met. The deadlines are those of the annual declaration for the
/// operation's year ([`crate::queries::capital_tax::summary`]: пп. 49.18.6, п. 57.1).
pub fn unpaid_risk_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    op: &Operation,
) -> Result<Option<Notice>> {
    let year = op.doc.date.year();
    let year_end = kernel::dates::last_day_of_year(op.doc.date);
    let s = crate::queries::capital_tax::summary(ctx, &doc.org, year_end)?;
    if doc.date > s.payment_deadline {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        ClosingDocNotice::ReturnBeforeTaxPaid,
        format!(
            "Податок на виведений капітал за {year} рік за операцією № {} декларують до {} і сплачують до {} (пп. 49.18.6, п. 57.1 ПКУ); повернення {} може припасти на час, коли його ще не сплачено. Програма зменшує податок {} року на {}: декларацію за {} рік подають уже після того, як податок за {year} рік визначено й сплачено. За пп. 137.10.5 ПКУ зменшують лише сплачений податок: якщо податок за {year} рік не сплатити вчасно, ДПС може не визнати зменшення",
            op.doc.number,
            kernel::format_date_ua(s.filing_deadline),
            kernel::format_date_ua(s.payment_deadline),
            kernel::format_date_ua(doc.date),
            doc.date.year(),
            money(
                ReturnHeader::read_draft(&doc.header)
                    // saturate(input): `unpaid_risk_warning` reads the input of a form, card or
                    // draft before it is saved; the generic save check names a malformed field
                    .value
                    .tax
                    // saturate: the text of the warning on a draft not filled yet
                    .unwrap_or(Amount::ZERO)
            ),
            doc.date.year(),
        ),
    )
    .at("date")))
}

/// The structural invariants of «Повернення за операцією з виведення капіталу (Дія Сіті)»
/// (`engine::typed::DocInvariants`): a resident of Дія Сіті on the special conditions, the amount,
/// and a posted operation of a kind that the return decreases; the return is not dated before the
/// operation and does not exceed what is left (пп. 137.10.5 ПКУ). The pipeline runs them on posting
/// together with the generic checks and reports all errors together (1001).
impl DocInvariants for CapitalWithdrawalReturn {
    type Reading = DocDraft<CapitalWithdrawalReturn>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let date = doc.doc.date;
        if !ctx.tax_regime(&doc.doc.org, date)?.special_conditions() {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Зменшити податок на виведений капітал за пп. 137.10.5 ПКУ може лише резидент Дія Сіті на особливих умовах оподаткування, а на {} організація на загальних умовах або не є резидентом",
                    kernel::format_date_ua(date)
                ),
            ));
        }
        let f = ReturnHeader::F;
        let h = &doc.header;
        // saturate: a blank amount is rejected right below (it must be above zero)
        let amount = h.amount.unwrap_or(Amount::ZERO);
        if !amount.is_positive() {
            errors.push(FieldError::new(
                f.amount.name(),
                "Повернута сума має бути більшою за нуль",
            ));
        }
        match operation_of(ctx, &doc.doc)? {
            None => errors.push(FieldError::new(
                f.operation.name(),
                "Оберіть проведену операцію, прирівняну до виведення капіталу, цієї організації",
            )),
            Some(op) => {
                if let Some(what) = h.return_kind
                    && !what.kinds().contains(&op.kind)
                {
                    let allowed: Vec<&str> = what.kinds().iter().map(|k| k.label()).collect();
                    errors.push(FieldError::new(
                        f.operation.name(),
                        format!(
                            "«{}» (рядок {} додатка ДІЯ) зменшує податок лише за операціями виду «{}», а обрано операцію виду «{}»: за нею кошти (майно) резиденту не повертаються (пп. 137.10.5 ПКУ)",
                            what.label(),
                            what.row(),
                            allowed.join("», «"),
                            op.kind.label()
                        ),
                    ));
                }
                if date < op.doc.date {
                    errors.push(FieldError::new(
                        "date",
                        format!(
                            "Повернення не може бути раніше операції ({})",
                            kernel::format_date_ua(op.doc.date)
                        ),
                    ));
                }
                if amount.is_positive() && amount > op.remaining() {
                    errors.push(FieldError::new(
                        f.amount.name(),
                        format!(
                            "Повернути можна не більше {}: база операції {}{}",
                            money(op.remaining()),
                            money(op.base),
                            if op.returned_before.is_zero() {
                                String::new()
                            } else {
                                format!(", уже повернуто {}", money(op.returned_before))
                            }
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type with its invariants and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(CapitalWithdrawalReturn)
        .place(MODULE, 51)
        .print(print::capital_withdrawal_return_certificate::CapitalWithdrawalReturnCertificate)
        .typed::<CapitalWithdrawalReturn>()
        .invariants();
}
