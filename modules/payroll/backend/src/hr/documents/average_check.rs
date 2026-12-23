//! A posted document paid by the average of Порядок № 100 («Відпустка», «Компенсація відпустки»,
//! «Звільнення») whose average no longer matches the accruals of its base period. Either it was
//! posted with a preliminary average before the payroll of a base month (п. 7 абз. 1, п. 8 абз. 1:
//! that month is left out of the earnings and the days), or an accrual of a base month changed
//! after it. The final average is the one over all the accrued months (п. 2 абз. 1, п. 3 абз. 2).
//! The document says so on its form, and the closing step «Перевірка зарплати» names it for the
//! month that completed its base period, with the averages, the pays and the difference. The sums
//! are computed again by filling a copy of the document, the same calculation that saving it runs.
//! Saving the document itself changes them (posting without saving keeps the sums).
//!
//! The check covers every document paid by an average (the sick leave, the maternity leave and
//! «Оплата за середнім заробітком» too) and applies to drafts: «Розрахунок застарів: було X, стане
//! Y» (saving a draft computes the sums again). The rule of the books is
//! `payroll.average_up_to_date` (the closing step «Перевірка зарплати»): a posted document is up to
//! date if it equals its calculation on the current data, or if its overpayment is decided. Its
//! notices are from the module's catalogue: `payroll.average_underpaid` (an error) and
//! `payroll.average_overpaid` (a warning); reposting a stale document reports
//! `payroll.average_stale`.
//!
//! The accepted method: the pay owed to the employee is accrued, and the month that completed the
//! base period does not close until the document is saved again (a dismissal is paid on its day,
//! ст. 116 КЗпП). A pay above the final one is lowered only while it is not paid. What was paid in
//! excess is not withheld without the employee's consent (п. 1 ч. 2 ст. 127 КЗпП): the document
//! shows it, and the accountant decides ([`OverpaymentDecision`]) whether it is left to the
//! employee (the accrual and the taxes stay) or withheld with the consent by a reversal in the
//! payroll of the month of the consent.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{FieldEnum, TypedRow};

use crate::domain::text::fmt_amount;
use crate::hr::documents::dismissal::DismissalHeader;
use crate::hr::documents::vacation::VacationHeader;
use crate::hr::queries::employment::doc_types;
use crate::payroll::PayrollNotice;
use engine::notice::Notice;

/// What the employer did about the overpayment of a posted document paid by an average, once its
/// base period is accrued. A document with a decision is up to date for
/// `payroll.average_up_to_date`.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverpaymentDecision {
    /// Left to the employee: the accrual and its taxes stay (ст. 127 КЗпП — no withholding
    /// without the consent).
    #[value(code = "LEFT_TO_EMPLOYEE", label = "Залишено працівникові")]
    LeftToEmployee,
    /// Withheld with the written consent of the employee: the accrual is reversed, with its PDFO,
    /// military levy and ESV, in the payroll for the month of consent.
    #[value(
        code = "WITHHELD_BY_CONSENT",
        label = "Утримується за згодою працівника"
    )]
    WithheldByConsent,
}

/// The key of the [`OverpaymentDecision`] field on documents paid by an average.
pub const OVERPAYMENT_FIELD: &str = "overpaymentDecision";
/// Its label.
pub const OVERPAYMENT_LABEL: &str = "Переплата після перерахунку середнього";
/// What a document of a kind compares: its averages and the pays computed from them, with the
/// words of the warning.
struct Kind {
    averages: &'static [(&'static str, &'static str)],
    pays: &'static [(&'static str, &'static str)],
    /// The day of the event the average is computed on: a date field of the header, or the document
    /// date.
    event: Event,
}

/// Where a document of a kind keeps the day of its event ([`Kind::event`]).
enum Event {
    /// The first day of the vacation.
    Vacation,
    /// The day of the dismissal.
    Dismissal,
    /// The date of the document (the compensation).
    DocDate,
    /// A date field of a document of the payroll (an area the personnel records do not import):
    /// the first day of the leave or of the payment.
    Field(&'static str),
}

const VACATION: Kind = Kind {
    averages: &[("avgDaily", "середньоденна")],
    pays: &[("amount", "оплата відпустки")],
    event: Event::Vacation,
};
const COMPENSATION: Kind = Kind {
    averages: &[("avgDaily", "середньоденна")],
    pays: &[("compensation", "компенсація невикористаної відпустки")],
    event: Event::DocDate,
};
const DISMISSAL: Kind = Kind {
    averages: &[
        ("avgDaily", "середньоденна"),
        ("avgMonthly", "середній місячний заробіток"),
    ],
    pays: &[
        ("compensation", "компенсація невикористаної відпустки"),
        ("severance", "вихідна допомога"),
    ],
    event: Event::Dismissal,
};

const AVERAGE_PAYMENT: Kind = Kind {
    averages: &[("avgDaily", "середньоденна")],
    pays: &[("amount", "оплата за середнім заробітком")],
    event: Event::Field("startDate"),
};
const SICK: Kind = Kind {
    averages: &[("avgDaily", "середньоденна")],
    pays: &[
        ("employerAmount", "допомога коштом роботодавця"),
        ("pfuAmount", "допомога коштом ПФУ"),
    ],
    event: Event::Field("startDate"),
};
const MATERNITY: Kind = Kind {
    averages: &[("avgDaily", "середньоденна")],
    pays: &[("totals.total", "допомога по вагітності та пологах")],
    event: Event::Field("startDate"),
};

fn kind_of(doc: &Document) -> Option<&'static Kind> {
    match doc.doc_type.as_str() {
        doc_types::VACATION => Some(&VACATION),
        doc_types::VACATION_COMPENSATION => Some(&COMPENSATION),
        doc_types::DISMISSAL => Some(&DISMISSAL),
        AVERAGE_PAYMENT_DOC => Some(&AVERAGE_PAYMENT),
        SICK_DOC => Some(&SICK),
        MATERNITY_DOC => Some(&MATERNITY),
        _ => None,
    }
}

const AVERAGE_PAYMENT_DOC: &str = doc_types::AVERAGE_PAYMENT;
const SICK_DOC: &str = doc_types::SICK_LEAVE;
const MATERNITY_DOC: &str = doc_types::MATERNITY_LEAVE;

/// The types of the documents paid by an average (the closing reads them).
fn average_doc_types() -> Vec<String> {
    [
        doc_types::VACATION,
        doc_types::VACATION_COMPENSATION,
        doc_types::DISMISSAL,
        AVERAGE_PAYMENT_DOC,
        SICK_DOC,
        MATERNITY_DOC,
    ]
    .map(str::to_string)
    .to_vec()
}

/// The overpayment decision of a document ([`OVERPAYMENT_FIELD`]); none if it is not decided.
fn decision_of(doc: &Document) -> Result<Option<OverpaymentDecision>> {
    Ok(OverpaymentDecision::parse(
        doc.header
            .text_of(OVERPAYMENT_FIELD, "Переплата після перерахунку середнього")?
            .trim(),
    ))
}

/// The total of the pays of a document, for its kind.
fn pays_of(kind: &Kind, doc: &Document) -> Result<Amount> {
    let mut total = Amount::ZERO;
    for (field, _) in kind.pays {
        // A pay that the document does not have adds nothing.
        if let Some(a) = amount_of(doc, field)? {
            total += a;
        }
    }
    Ok(total)
}

/// Fills a document paid by an average that has a decision about its overpayment
/// ([`OverpaymentDecision`]). The sums are computed again on a copy without the decision (`fill`).
/// A calculation below the sums of the document leaves them as they are: saving the document does
/// not lower an overpayment that was left to the employee or withheld by its own reversal. A
/// calculation not below them (a base month increased) takes the new sums and drops the decision.
/// `None` means there is no decision: fill as usual.
///
/// The traces of a trial that is not kept are dropped; the kept sums keep the explanation of the
/// version that computed them (the engine carries over the explanation of a value that a save left
/// as it was, `engine::explain`, `prepare_explanations`).
pub(crate) fn fill_decided(
    ctx: &dyn engine::BoundedReads,
    doc: &mut Document,
    fill: impl FnOnce(&mut Document) -> Result<()>,
) -> Result<Option<()>> {
    let Some(kind) = kind_of(doc) else {
        return Ok(None);
    };
    if decision_of(doc)?.is_none() {
        return Ok(None);
    }
    let mut fresh = doc.clone();
    fresh.header.remove(OVERPAYMENT_FIELD);
    // The explanations of the trial are kept only if its sums are.
    let explain = ctx.explain();
    let mark = explain.mark();
    fill(&mut fresh)?;
    if pays_of(kind, &fresh)? >= pays_of(kind, doc)? {
        *doc = fresh;
    } else {
        explain.rollback(mark);
    }
    Ok(Some(()))
}

/// The day of the event the average is computed on: the first day of the vacation, the dismissal
/// date, the date of the compensation.
fn event_of(doc: &Document) -> Result<Option<NaiveDate>> {
    let Some(kind) = kind_of(doc) else {
        return Ok(None);
    };
    Ok(match kind.event {
        Event::Vacation => doc.header.read(VacationHeader::F.start_date)?,
        Event::Dismissal => doc.header.read(DismissalHeader::F.dismissal_date)?,
        Event::DocDate => Some(doc.date),
        Event::Field(field) => doc.header.get_date(field)?,
    })
}

/// A copy of the document, filled again: what saving it would compute now, without a decision about
/// an overpayment. It runs the fill computation of the document's type over the bounded reads (for
/// the documents of both areas, [`kind_of`]).
fn refilled(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Document> {
    let mut copy = doc.clone();
    copy.header.remove(OVERPAYMENT_FIELD);
    match doc.doc_type.as_str() {
        doc_types::VACATION => crate::hr::documents::vacation::compute(ctx, &mut copy)?,
        doc_types::VACATION_COMPENSATION => {
            crate::hr::documents::vacation_compensation::compute(ctx, &mut copy)?
        }
        doc_types::DISMISSAL => crate::hr::documents::dismissal::compute(ctx, &mut copy)?,
        AVERAGE_PAYMENT_DOC | SICK_DOC | MATERNITY_DOC => {
            crate::payroll::compute_averages(ctx, &mut copy)?
        }
        _ => {}
    }
    Ok(copy)
}

/// A stored value and the one computed now.
struct Change {
    field: &'static str,
    label: &'static str,
    stored: Amount,
    now: Amount,
}

/// The changed averages of a document, with its pays.
pub(crate) struct Stale {
    field: &'static str,
    averages: Vec<Change>,
    pays: Vec<Change>,
    /// A draft: its record computes the sums again.
    draft: bool,
    /// A dismissal: the pay owed is paid on the day of the dismissal (ст. 116 КЗпП).
    dismissal: bool,
}

fn signed(a: Amount) -> String {
    if a.is_negative() {
        format!("−{}", fmt_amount(-a))
    } else {
        format!("+{}", fmt_amount(a))
    }
}

impl Stale {
    fn difference(&self) -> Amount {
        self.pays.iter().map(|c| c.now - c.stored).sum()
    }

    /// The pay owed to the employee is more than the document has (accrued).
    pub(crate) fn underpaid(&self) -> bool {
        self.difference().is_positive()
    }

    /// «було X, стане Y» of the pays (of the averages for a document without pays).
    fn was_will_be(&self) -> String {
        let list = if self.pays.iter().any(|c| c.now != c.stored) {
            &self.pays
        } else {
            &self.averages
        };
        let was: Vec<String> = list
            .iter()
            .filter(|c| c.now != c.stored)
            .map(|c| format!("{} {}", c.label, fmt_amount(c.stored)))
            .collect();
        let will: Vec<String> = list
            .iter()
            .filter(|c| c.now != c.stored)
            .map(|c| format!("{} {}", c.label, fmt_amount(c.now)))
            .collect();
        format!("було {}, стане {}", was.join(", "), will.join(", "))
    }

    /// The warning text; the document and the month closing show the same one.
    pub(crate) fn text(&self) -> String {
        let averages: Vec<String> = self
            .averages
            .iter()
            .map(|c| {
                format!(
                    "{} {} → {}",
                    c.label,
                    fmt_amount(c.stored),
                    fmt_amount(c.now)
                )
            })
            .collect();
        let head = format!(
            "Розрахунок застарів: {} ({})",
            self.was_will_be(),
            averages.join("; ")
        );
        if self.draft {
            return format!(
                "{head}. Дані для середнього змінилися після запису чернетки; запишіть документ — суми буде перераховано"
            );
        }
        let diff = self.difference();
        if diff.is_positive() {
            let pay_day = if self.dismissal {
                " і виплатіть її в день звільнення (ст. 116 КЗпП)"
            } else {
                ""
            };
            return format!(
                "{head}, недоплата {}. Різницю донараховують: запишіть документ повторно — запис перерахує суму{pay_day}; закриття місяця, яким завершено розрахунковий період, без цього не пройде",
                signed(diff)
            );
        }
        format!(
            "{head}. Переплата {} — без згоди працівника не утримується (п. 1 ч. 2 ст. 127 КЗпП). Якщо її ще не виплачено, запишіть документ повторно — суму буде зменшено; якщо виплачено, оберіть у полі «{OVERPAYMENT_LABEL}»: «{}» (нарахування й податки лишаються) або «{}» (сторно в нарахуванні зарплати місяця згоди)",
            fmt_amount(-diff),
            OverpaymentDecision::LeftToEmployee.label(),
            OverpaymentDecision::WithheldByConsent.label()
        )
    }

    /// The form field that the warning is shown on.
    pub(crate) fn field(&self) -> &'static str {
        self.field
    }
}

/// An amount of the document: of its header, or of its totals (`totals.<field>`).
fn amount_of(doc: &Document, field: &str) -> Result<Option<Amount>> {
    match field.strip_prefix("totals.") {
        Some(f) => doc.totals.opt_amount(f),
        None => doc.header.opt_amount(field),
    }
}

/// Returns [`Stale`] for a document paid by an average whose sums differ from its calculation on
/// the current data (`payroll.average_up_to_date`). `None` if the document is not paid by an
/// average, is marked for deletion, its averages are current, or its overpayment is decided
/// ([`OverpaymentDecision`]).
pub(crate) fn stale(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<Stale>> {
    let Some(kind) = kind_of(doc) else {
        return Ok(None);
    };
    if doc.deletion_mark {
        return Ok(None);
    }
    let draft = doc.status != DocStatus::Posted;
    // A draft that was never computed has nothing that could be stale.
    let mut computed = false;
    for (field, _) in kind.averages {
        computed |= doc.header.opt_amount(field)?.is_some();
    }
    if draft && !computed {
        return Ok(None);
    }
    let now = refilled(ctx, doc)?;
    let changes = |list: &'static [(&'static str, &'static str)]| -> Result<Vec<Change>> {
        let mut out = Vec::new();
        for (field, label) in list {
            if let (Some(stored), Some(fresh)) = (amount_of(doc, field)?, amount_of(&now, field)?) {
                out.push(Change {
                    field,
                    label,
                    stored,
                    now: fresh,
                });
            }
        }
        Ok(out)
    };
    let averages: Vec<Change> = changes(kind.averages)?
        .into_iter()
        .filter(|c| c.now != c.stored)
        .collect();
    let Some(first) = averages.first() else {
        return Ok(None);
    };
    let field = first.field;
    let stale = Stale {
        field,
        averages,
        pays: changes(kind.pays)?,
        draft,
        dismissal: doc.doc_type == doc_types::DISMISSAL,
    };
    // An overpayment the accountant decided about is not stale.
    if !draft && !stale.underpaid() && decision_of(doc)?.is_some() {
        return Ok(None);
    }
    Ok(Some(stale))
}

/// Judges a saved document paid by the average: its stale average becomes the warning on its field.
/// There is one trial fill per saved version and state of the accruals it reads, kept as the
/// verdict of the document; the form, the posting and the closing read that verdict.
pub(crate) fn judge(ctx: &dyn PostingReads, doc: &Document) -> Result<engine::DocJudgement> {
    let stale = stale(ctx, doc)?;
    Ok(engine::DocJudgement {
        detail: stale
            .as_ref()
            .map(|s| {
                serde_json::to_value(StaleDetail {
                    underpaid: s.underpaid(),
                })
            })
            .transpose()?,
        stale_calculation: stale.map(|s| {
            Notice::on(
                PayrollNotice::AverageStale,
                FieldError::new(s.field(), s.text()),
            )
            .into_field_error()
        }),
        ..Default::default()
    })
}

/// The detail of the judgement: whether the stale average is an underpayment.
#[derive(serde::Serialize, serde::Deserialize)]
struct StaleDetail {
    underpaid: bool,
}

/// The warning `payroll.average_stale` on its field if the saved `doc` has a stale average, as its
/// verdict says (no trial while the verdict holds).
pub(crate) fn warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<FieldError>> {
    Ok(ctx.document_judgement(doc)?.stale_calculation)
}

/// [`warning`] with whether it is an underpayment (the closing check).
fn kept(ctx: &dyn PostingReads, doc: &Document) -> Result<Option<(FieldError, bool)>> {
    let judged = ctx.document_judgement(doc)?;
    let underpaid = judged
        .detail
        .clone()
        .map(serde_json::from_value::<StaleDetail>)
        .transpose()?
        .map(|d| d.underpaid)
        .ok_or_else(|| Error::internal("the judgement of a stale average without its detail"));
    match judged.stale_calculation {
        Some(w) => Ok(Some((w, underpaid?))),
        None => Ok(None),
    }
}

/// Closing diagnostics of the step `payroll.check` for the month `p`, for the rule
/// `payroll.average_up_to_date`. It covers documents paid by an average whose event falls in the
/// month after `p`, so that `p` is the last month of their base period (Порядок № 100, п. 2 абз. 1
/// і 4; Порядок № 1266, п. 25), and whose sums are not those of the current accruals: they were
/// posted before the payroll of `p`, whatever their date (a vacation of 02.06 for 08.06 with the
/// payroll of May posted on 05.06), or a base month changed after them. An underpayment stops the
/// closing (an error) until the document is saved again. An overpayment is a warning: if not paid
/// yet, save the document again; if paid, make the decision in the document.
pub(crate) fn closing(
    ctx: &ReadCtx<'_>,
    org: &Id,
    p: Period,
    paid_in_full: &dyn Fn(&Id, NaiveDate) -> Result<bool>,
) -> Result<Vec<Diagnostic>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(average_doc_types()),
        from: Some(p.prev().first_day()),
        to: Some(p.next().last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        let doc = ctx.document(&d.id)?;
        let Some(event) = event_of(&doc)? else {
            continue;
        };
        if Period::of(event) != p.next() {
            continue;
        }
        // The document's verdict gives the same text that its form and its posting warn with,
        // without a second trial fill.
        let Some((stale, underpaid)) = kept(ctx, &doc)? else {
            continue;
        };
        let text = match ctx.document_title(&d.id)? {
            Some(title) => format!("«{title}»: {}", stale.message),
            None => stale.message,
        };
        let cause = format!(
            "Документ проведено до нарахування зарплати за {} — останній місяць його розрахункового періоду (п. 2, 3, 7, 8 Порядку № 100; п. 3, 25 Порядку № 1266), або заробіток місяців періоду змінився після проведення",
            p.label_ua()
        );
        let notice = if underpaid {
            Notice::new(PayrollNotice::AverageUnderpaid, text)
        } else {
            // Checks whether it is paid in full by the end of the month of the event (from the
            // payroll settlements). The action in the catalogue names both ways, and the message
            // gives the one that applies to this document.
            let paid = paid_in_full(&d.id, p.next().last_day())?;
            let how = if paid {
                format!(
                    "Переплату виплачено: у полі «{OVERPAYMENT_LABEL}» документа оберіть «{}» або, за письмовою згодою працівника, «{}» і внесіть сторно в нарахування зарплати місяця згоди",
                    OverpaymentDecision::LeftToEmployee.label(),
                    OverpaymentDecision::WithheldByConsent.label()
                )
            } else {
                "Переплату ще не виплачено: відкрийте документ і запишіть його повторно — запис зменшить суму".to_string()
            };
            Notice::new(PayrollNotice::AverageOverpaid, format!("{text}. {how}"))
        };
        out.push(Diagnostic::from(
            notice.cause(cause).link(Link::Document { id: d.id }),
        ));
    }
    Ok(out)
}
