//! «Довідка-розрахунок відсотків» (`finance.interest_statement_print`), the default print form of
//! the report `finance.interest_statement` and the primary document of the accrual (951/732). It
//! carries the details required by ст. 9 Закону № 996-XIV: the title and the period, the
//! organization, the contract with its day-count base and correspondence, the interest periods (the
//! accruals of the closing) with their segments of equal balance and rate, the total, also in
//! words, and the signatures.

use engine::gl::EntryQuery;
use engine::prelude::*;
use kernel::Currency;
use print::correspondence::Correspondence;
use print::data::{self, Col, Table};
use print::format;
use print::totals::CurrencyTotals;
use serde::Serialize;

use crate::domain::interest::InterestMethod;
use crate::model::accounts::accrual_accounts;
use crate::print::common::{contract_info, num, signatures};
use crate::queries::interest_calc::{InterestSegment, interest_calc};
use crate::reports::finance_interest_statement::{
    Basis, INTEREST_STATEMENT, StatementParams, interest_contracts,
};

/// The data of the template `interest_statement.typ`.
#[derive(Serialize)]
struct StatementData<'a> {
    frame: Value,
    title: &'a str,
    subtitle: String,
    org: &'a Party,
    info: Vec<(String, String)>,
    rows: Value,
    totals: Vec<[String; 2]>,
    words: Vec<String>,
    note: String,
    signatures: Value,
}

/// Code of the form.
pub const INTEREST_PRINT: &str = "finance.interest_statement_print";

const INTEREST_TEMPLATE: &str = include_str!("../../../../templates/interest_statement.typ");

pub struct InterestStatementPrint;

impl PrintForm for InterestStatementPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(INTEREST_PRINT, "Довідка-розрахунок відсотків")
            .report(INTEREST_STATEMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "довідка-розрахунок друкується зі звіту «Довідка-розрахунок відсотків»",
            ));
        };
        let p = StatementParams::of(params)?;
        let (org_id, from, to) = (p.org.id(), p.from, p.to);
        let read = ctx.read();
        let contracts = interest_contracts(&read, &p)?;
        let org = ctx.organization(&org_id, to)?;
        let title = "Довідка-розрахунок відсотків";
        let subtitle = format!("за {}", format::date_range(from, to));
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::center("Період"),
            Col::center("Днів"),
            num("Залишок тіла"),
            num("Ставка, %"),
            Col::center("Днів у році"),
            num("Відсотки"),
        ]);
        let mut info: Vec<(String, String)> = Vec::new();
        // A contract's interest is in its currency, so totals are kept per currency and never added
        // across currencies (Закон № 996-XIV ст. 9 ч. 2: the unit of measure of the operation;
        // НП(С)БО 21 п. 4: a foreign amount becomes hryvnias only at a rate).
        let mut totals = CurrencyTotals::new();
        let mut basis = Basis::default();
        for c in &contracts {
            let calc = interest_calc(&read, c, from, to)?;
            basis.see(&calc);
            if contracts.len() > 1 && calc.periods.is_empty() {
                // As in the report: a contract without interest in the period is not shown.
                continue;
            }
            if contracts.len() == 1 {
                info = contract_info(ctx, c);
                info.push((
                    "База нарахування".into(),
                    match c.terms.interest_method {
                        InterestMethod::Daily => c.terms.day_count.label().to_string(),
                        method @ InterestMethod::Periodic => method.label().to_string(),
                    },
                ));
                // Takes the correspondence from the contract's accrual entries in the period, not
                // from the accounts in the code.
                let (dr, cr) = accrual_accounts(c);
                let chart = ctx.chart()?;
                let mut sub_filter: [Option<String>; 3] = Default::default();
                for (slot, v) in sub_filter.iter_mut().zip(c.subs(&chart, cr)) {
                    *slot = Some(v).filter(|v| !v.is_empty());
                }
                let accrued = Correspondence::of(&ctx.entries(&EntryQuery {
                    org: Some(org_id),
                    from: Some(from),
                    to: Some(to),
                    account: Some(cr.to_string()),
                    sub_filter,
                    dr: Some(dr.to_string()),
                    ..Default::default()
                })?);
                if !accrued.is_empty() {
                    info.push(("Кореспонденція".into(), accrued.codes()));
                }
            } else {
                t.bold_row(vec![
                    String::new(),
                    format!("{} ({})", c.name, c.currency()),
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    format::amount(calc.total),
                ]);
            }
            // A row per interest period (the accrual of the closing); its segments of equal balance
            // and rate under it, numbered «1.1», «1.2», when there are several.
            for (n, p) in calc.periods.iter().enumerate() {
                let segments: Vec<&InterestSegment> = calc.segments_of(p).collect();
                let period = format::date_range(p.from, p.to);
                match segments.as_slice() {
                    [one] => {
                        t.row(segment_cells(
                            (n + 1).to_string(),
                            period,
                            segment_days(one),
                            one,
                            p.amount,
                        ));
                    }
                    many => {
                        t.bold_row(vec![
                            (n + 1).to_string(),
                            period,
                            p.days.to_string(),
                            String::new(),
                            String::new(),
                            String::new(),
                            format::amount(p.amount),
                        ]);
                        for (k, s) in many.iter().enumerate() {
                            t.row(segment_cells(
                                format!("{}.{}", n + 1, k + 1),
                                format::date_range(s.from, s.to),
                                segment_days(s),
                                s,
                                s.amount,
                            ));
                        }
                    }
                }
            }
            totals.add(c.cur(calc.total));
        }
        let totals = totals.or_zero(Currency::UAH);
        let total_rows = totals.lines("Нараховано відсотків");
        let in_words = totals.words();
        t.fit_width(data::PORTRAIT_WIDTH_MM);
        let name = match contracts.as_slice() {
            [one] => format!("{title} {} {}", one.name, format::date_range(from, to)),
            _ => format!("{title} {}", format::date_range(from, to)),
        };
        let data = StatementData {
            frame: data::report_frame(title, &subtitle, false),
            title,
            subtitle,
            org: &org,
            info,
            rows: t.to_json(),
            totals: total_rows,
            words: in_words,
            // saturate: a statement without rows has nothing to explain
            note: basis.note().unwrap_or_default(),
            signatures: signatures(&org),
        };
        Ok(PrintSource::new(
            INTEREST_TEMPLATE,
            serde_json::to_value(&data)?,
            engine::print::pdf_file_name(&name),
        ))
    }
}

/// A table row: the number, days, principal, rate, year base and interest, for a period with one
/// segment or for a segment of a period.
fn segment_cells(
    n: String,
    period: String,
    days: String,
    s: &InterestSegment,
    amount: Amount,
) -> Vec<String> {
    vec![
        n,
        period,
        days,
        format::amount(s.base),
        format!(
            "{}{}",
            format::decimal(s.rate.value(), 0, 4),
            if s.overdue { " (простр.)" } else { "" }
        ),
        // The constant periodic rate counts no days of a year.
        s.year_days.map_or_else(|| "—".into(), |d| d.to_string()),
        format::amount(amount),
    ]
}

/// The days of a segment; of a part of a period of the constant periodic rate — with the days of
/// the whole period its interest is shared over («15 з 31»).
fn segment_days(s: &InterestSegment) -> String {
    match s.period_days {
        Some(all) if all != s.days => format!("{} з {all}", s.days),
        _ => s.days.to_string(),
    }
}
