//! «Підзвітні суми без звіту» (`cash.accountable_unreported`): the advances to accountable persons
//! not covered by an advance report or a return on a date, each with its deadline (ПКУ пп. 170.9.3,
//! 170.9.4). These are the rows of the indicator of the same name in the «Банк і каса» workplace
//! ([`crate::queries::accountable::unreported`], one read for both). An overdue advance stays while
//! it is owed, even after the closing that recorded it (its state names that month).

use chrono::NaiveDate;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Ref, ReportParams};

use crate::queries::accountable::unreported;

static EMPLOYEE: ColumnKey<String> = ColumnKey::flow("employee");
static DOCUMENT: ColumnKey<String> = ColumnKey::flow("document");
static ISSUED: ColumnKey<NaiveDate> = ColumnKey::flow("issued");
static AMOUNT: ColumnKey<Amount> = ColumnKey::flow("amount");
static UNCOVERED: ColumnKey<Amount> = ColumnKey::flow("uncovered");
static DEADLINE: ColumnKey<NaiveDate> = ColumnKey::flow("deadline");
static STATE: ColumnKey<String> = ColumnKey::flow("state");
/// The totals without a column: the advances listed and those past their deadline.
static COUNT: ColumnKey<i64> = ColumnKey::flow("count");
static OVERDUE: ColumnKey<i64> = ColumnKey::flow("overdue");

/// The parameters of «Підзвітні суми без звіту».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct AccountableUnreportedParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
}

/// Code of the report.
pub const ACCOUNTABLE_UNREPORTED: &str = "cash.accountable_unreported";

/// «Підзвітні суми без звіту».
pub struct AccountableUnreportedReport;

/// The state of an advance whose deadline has passed.
pub(crate) const OVERDUE_STATE: &str = "Строк минув — дохід особи (пп. 164.2.11 ПКУ)";

impl Report for AccountableUnreportedReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(ACCOUNTABLE_UNREPORTED, "Підзвітні суми без звіту")
            .keywords(&["підзвітні особи", "аванс під звіт", "авансовий звіт", "372"])
            .params(AccountableUnreportedParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = AccountableUnreportedParams::from_params(params)?;
        let (org, on) = (p.org.id(), p.date);
        let mut r = ReportResult::new(
            "Підзвітні суми без звіту",
            format!(
                "на {} — граничний строк звіту й повернення залишку: до кінця місяця, наступного за місяцем завершення відрядження чи дії під звіт (пп. 170.9.3 ПКУ)",
                kernel::format_date_ua(on)
            ),
            vec![
                EMPLOYEE.column("Підзвітна особа"),
                DOCUMENT.column("Документ видачі"),
                ISSUED.column("Дата видачі"),
                AMOUNT.column("Сума авансу"),
                UNCOVERED.column("Не покрито звітом чи поверненням"),
                DEADLINE.column("Граничний строк"),
                STATE.column("Стан"),
            ],
        );
        let names = ctx.names();
        let (mut count, mut overdue, mut total) = (0i64, 0i64, Amount::ZERO);
        for a in unreported(ctx, &org, on)? {
            count += 1;
            total += a.uncovered;
            if a.overdue {
                overdue += 1;
            }
            let state = match (a.overdue, a.recorded) {
                // The advance stays while it is owed; the closing of that month recorded it.
                (true, Some(month)) => {
                    format!(
                        "{OVERDUE_STATE}, записано в закритті за {}",
                        month.label_ua()
                    )
                }
                (true, None) => OVERDUE_STATE.to_string(),
                (false, _) => "У строк".to_string(),
            };
            let mut row = ReportRow::new(0)
                .put(&EMPLOYEE, &names.get(&a.employee.to_string()))
                .put(&ISSUED, &a.issued)
                .put(&AMOUNT, &a.amount)
                .put(&UNCOVERED, &a.uncovered)
                .put(&DEADLINE, &a.deadline)
                .put(&STATE, &state);
            if let Some(d) = a.document {
                if let Some(title) = ctx.document_title(&d)? {
                    row = row.put(&DOCUMENT, &title);
                }
                row = row.drill_row(&DOCUMENT, &[&AMOUNT], &Drill::document(d));
            }
            r.rows.push(row);
        }
        if count > 0 {
            r.rows.push(
                ReportRow::new(0)
                    .style(RowStyle::Total)
                    .put(&EMPLOYEE, &"Разом".to_string())
                    .put(&UNCOVERED, &total),
            );
        }
        r.totals.put(COUNT.key(), count);
        r.totals.put(OVERDUE.key(), overdue);
        r.totals.put(UNCOVERED.key(), total);
        Ok(r)
    }
}
