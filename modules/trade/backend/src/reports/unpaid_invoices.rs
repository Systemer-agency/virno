//! «Рахунки покупцям без оплати» (`trade.unpaid_invoices`): the invoices to customers with a rest
//! that is neither paid by the payments referring to them nor shipped by the sales on their basis,
//! whose term passed no longer ago than the last aging interval. The read model is
//! [`crate::queries::unpaid_invoices`], so the report has the same lines that the signal of the
//! same name counts. It is a management report: the books keep the settlements by the contract,
//! shown in the report «Стан розрахунків з контрагентами».

use chrono::NaiveDate;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, ReportTotals};
use kernel::{CurAmount, Currency};

use crate::queries::unpaid_invoices::{Terms, unpaid_invoices};

/// Report code.
pub const UNPAID_INVOICES: &str = "trade.unpaid_invoices";

/// The title of the report and of the signal.
pub const TITLE: &str = "Рахунки покупцям без оплати";

pub struct UnpaidInvoicesReport;

/// The parameters: the organization and the date.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct UnpaidParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
}

/// A row for one invoice (the `document` cell with the invoice is added to it). The amounts of a
/// hryvnia invoice fill the hryvnia columns, and those of a foreign currency invoice fill the «у
/// валюті» columns after «Валюта». This follows the presentation rule for currency amounts: an
/// amount in a currency is blank in hryvnia rows and is not added up with hryvnias.
#[derive(ReportRow, Debug, Default, Clone)]
struct UnpaidRow {
    #[column(label = "Покупець")]
    counterparty: String,
    #[column(label = "Договір")]
    contract: String,
    #[column(label = "Рахунок")]
    title: String,
    /// «Оплатити до» of the invoice, otherwise by the contract, otherwise by the setting.
    #[column(label = "Строк оплати")]
    due: Option<NaiveDate>,
    #[column(label = "Днів після строку")]
    days_overdue: i64,
    #[column(label = "Валюта")]
    currency: String,
    #[column(label = "Сума рахунку у валюті", currency_of = Self::F.currency)]
    cur_total: Option<CurAmount>,
    #[column(label = "Оплачено за рахунком у валюті", currency_of = Self::F.currency)]
    cur_paid: Option<CurAmount>,
    #[column(label = "Відвантажено на підставі у валюті", currency_of = Self::F.currency)]
    cur_shipped: Option<CurAmount>,
    #[column(label = "Залишок до оплати у валюті", state, currency_of = Self::F.currency)]
    cur_rest: Option<CurAmount>,
    #[column(label = "Аванс за договором без посилання на рахунок у валюті", state, currency_of = Self::F.currency)]
    cur_advance: Option<CurAmount>,
    #[column(label = "Сума рахунку")]
    total: Option<Amount>,
    #[column(label = "Оплачено за рахунком")]
    paid: Option<Amount>,
    #[column(label = "Відвантажено на підставі")]
    shipped: Option<Amount>,
    #[column(label = "Залишок до оплати", state)]
    rest: Option<Amount>,
    /// The hint: the advance of the contract no payment referring to an invoice explains.
    #[column(label = "Аванс за договором без посилання на рахунок", state)]
    advance: Option<Amount>,
}

/// The totals: the rest of the invoices in hryvnias (amounts in different currencies are not added
/// up); the number of invoices is the number of rows.
#[derive(ReportTotals, Debug, Default, Clone)]
#[totals(of = UnpaidRow)]
struct UnpaidTotals {
    rest: Option<Amount>,
}

impl Report for UnpaidInvoicesReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(UNPAID_INVOICES, TITLE)
            .keywords(&["неоплачений рахунок", "рахунок на оплату", "оплата рахунку"])
            .params(UnpaidParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = UnpaidParams::read(&engine::report::params_object(params)?)?;
        let (org, at) = (p.org.id(), p.date);
        let terms = Terms::of(ctx)?;
        let names = ctx.names();
        let mut result = ReportResult::new(
            TITLE,
            format!(
                "на {}; строк оплати минув не більше ніж {} тому",
                engine::format::date(at),
                kernel::words::counted(terms.limit_days, ["день", "дні", "днів"])
            ),
            UnpaidRow::columns(),
        );
        let mut uah = Amount::ZERO;
        for u in unpaid_invoices(ctx, &org, at)? {
            // saturate: the contract's currency code is a valid code (UAH without one)
            let currency = engine::fx::parse_currency(&u.currency).unwrap_or(Currency::UAH);
            if currency.is_uah() {
                uah += u.rest;
            }
            let uah_row = currency.is_uah();
            // Fills a hryvnia cell of a hryvnia invoice; a zero stays blank, except in the total
            // and the rest.
            let grn = |a: Amount, always: bool| (uah_row && (always || !a.is_zero())).then_some(a);
            let cur = |a: Amount, always: bool| {
                (!uah_row && (always || !a.is_zero())).then(|| CurAmount::new(a, currency))
            };
            let name = |id: Option<Id>| -> String {
                // saturate: an invoice without a buyer or a contract leaves the cell blank
                id.map(|c| names.get(&c.to_string())).unwrap_or_default()
            };
            let row = UnpaidRow {
                counterparty: name(u.counterparty),
                contract: name(u.contract),
                title: format!(
                    "Рахунок покупцю № {} від {}",
                    u.number,
                    engine::format::date(u.date)
                ),
                due: Some(u.due),
                days_overdue: u.days_overdue,
                currency: u.currency.clone(),
                cur_total: cur(u.total, true),
                cur_paid: cur(u.paid, false),
                cur_shipped: cur(u.shipped, false),
                cur_rest: cur(u.rest, true),
                cur_advance: cur(u.unreferenced_advance, false),
                total: grn(u.total, true),
                paid: grn(u.paid, false),
                shipped: grn(u.shipped, false),
                rest: grn(u.rest, true),
                advance: grn(u.unreferenced_advance, false),
            };
            result.rows.push(
                ReportRow::of(0, &row)
                    .cell("document", u.id)
                    .drill(UnpaidRow::F.title.name(), Drill::document(u.id)),
            );
        }
        result.set_totals(&UnpaidTotals { rest: Some(uah) });
        Ok(result)
    }
}
