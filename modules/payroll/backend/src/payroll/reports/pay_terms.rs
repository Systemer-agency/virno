//! Report `payroll.pay_terms` «Строки виплати зарплати»: what is unpaid on a date of the salary of
//! a month, of the first half of a month and of vacation pay, each with its latest day
//! ([`crate::payroll::queries::pay_terms`]: ч. 1–3, 5 ст. 115 КЗпП, ч. 1 ст. 21 Закону «Про
//! відпустки»). It is the screen behind the «Зарплату не виплачено вчасно» and «Відпустку не
//! оплачено» indicators of «Зарплата»: the same lots on the same day, so a tile's number is what
//! the report shows. The names and amounts of individuals appear here, where access rights apply,
//! not on the tile.

use chrono::NaiveDate;
use engine::Severity;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};

use crate::domain::text::fmt_date;
use crate::payroll::queries::pay_terms::{DueLot, Term, unpaid_on};
use crate::payroll::reports::common::read_params;

pub const PAY_TERMS: &str = "payroll.pay_terms";

/// The parameters: the organization and the date.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct PayTermsParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: NaiveDate,
}

/// A row: an unpaid part of an accrual document.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct PayTermsRow {
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Виплата")]
    pub what: String,
    #[column(label = "Документ")]
    pub document: String,
    #[column(label = "Строк виплати")]
    pub due: NaiveDate,
    #[column(label = "Не виплачено")]
    pub amount: Amount,
    /// The row's tone in words ([`Severity::state_word`]): «Прострочено» when the term of the
    /// salary has passed, «Потребує дії» when that of the vacation pay has, «До відома» while the
    /// term has not passed.
    #[column(label = "Стан")]
    pub state_name: String,
    #[column(label = "Пояснення")]
    pub state_label: String,
}

/// The row's tone code (`error`, `warning`, `info`), a cell without a column for the cases and the
/// API; the «Стан» column says it in words.
pub const STATE: ColumnKey<String> = ColumnKey::flow("state");

/// «Зарплата за березень 2026» / «Зарплата за першу половину місяця, березень 2026» / «Оплата
/// відпустки з 01.06.2026» (the dictionary of the terms: «оплата відпустки» in the names).
pub fn what(l: &DueLot) -> String {
    match l.term {
        Term::Month(p) => format!("Зарплата за {}", p.label_ua()),
        Term::FirstHalf(p) => format!("Зарплата за першу половину місяця, {}", p.label_ua()),
        Term::Vacation(start) => format!("Оплата відпустки з {}", fmt_date(start)),
    }
}

/// The term in words: the law it comes from.
fn term_label(l: &DueLot, date: NaiveDate) -> String {
    let law = match l.term {
        Term::Month(_) => {
            "не пізніше семи днів після закінчення місяця, з вихідного — напередодні (ч. 1, 2 ст. 115 КЗпП)"
        }
        Term::FirstHalf(_) => {
            "не пізніше семи днів після першої половини місяця (1–15 число), з вихідного — напередодні (ч. 1–3 ст. 115 КЗпП)"
        }
        Term::Vacation(_) => {
            "до початку відпустки, якщо інше не передбачено законодавством, трудовим або колективним договором (ч. 1 ст. 21 Закону «Про відпустки»); з вихідного — напередодні (ч. 1, 2, 5 ст. 115 КЗпП)"
        }
    };
    if l.late_on(date) {
        format!("строк минув {}: {law}", fmt_date(l.due))
    } else {
        format!("строк — до {} включно: {law}", fmt_date(l.due))
    }
}

/// `payroll.pay_terms` «Строки виплати зарплати».
pub struct PayTermsReport;

impl Report for PayTermsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(PAY_TERMS, "Строки виплати зарплати").params(PayTermsParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PayTermsParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let mut result = ReportResult::new(
            "Строки виплати зарплати",
            format!(
                "не виплачено на кінець {}: зарплата за місяць, за першу половину місяця, оплата відпустки",
                fmt_date(date)
            ),
            PayTermsRow::columns(),
        );
        for l in unpaid_on(ctx, &org, date)? {
            let doc = l.lot.doc.map(|id| ctx.document(&id)).transpose()?;
            // The vacation pay: a contract may set another term the program does not know.
            let tone = match (l.late_on(date), l.term) {
                (false, _) => Severity::Info,
                (true, Term::Vacation(_)) => Severity::Warning,
                (true, Term::Month(_) | Term::FirstHalf(_)) => Severity::Error,
            };
            let cells = PayTermsRow {
                name: l.lot.name.clone(),
                what: what(&l),
                document: match &doc {
                    Some(d) => format!("{} від {}", d.number, fmt_date(d.date)),
                    // An opening-balance debt has no document.
                    None => String::new(),
                },
                due: l.due,
                amount: l.lot.debt,
                state_name: tone.state_word().to_string(),
                state_label: term_label(&l, date),
            };
            let mut row = ReportRow::of(0, &cells)
                .put(&STATE, &tone.state_code().to_string())
                .tone(PayTermsRow::F.state_name.name(), tone);
            if let Some(d) = doc {
                row = row.drill(PayTermsRow::F.document, Drill::document(d.id));
            }
            result.rows.push(row);
        }
        result.notice(engine::notice::Notice::new(
            crate::payroll::rules::notices::PayrollReportNotice::ReportMethodNote,
            "Виплата, у якій названо, що вона платить («За місяць», документ, на підставі якого її внесено), спершу погашає цей місяць чи документ; виплата без місяця й сума понад названий борг погашають нарахування з найранішим граничним днем першим, хоч би якою була дата документа. Дні виплати з колективного договору програма не знає — строки граничні за законом; інші виплати (звільнення, компенсації, акти ЦПД, допомога за рахунок Фонду) тут не показано",
        ));
        Ok(result)
    }
}
