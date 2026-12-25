//! «Облік доходів і витрат» `fop.income_expense_book`: income and paid expenses by date, with
//! monthly and annual totals.
//!
//! * A FOP of the 3rd group that is a VAT payer uses the typical form of наказ Мінфіну від
//!   30.11.2022 № 405 (п. 296.1 абз. 2 ПКУ, LAW): розділ I «Доходи» (графи 1–10) and розділ II
//!   «Витрати» (графи 1–8), records by day (Порядок, розд. I п. 6: «за підсумками робочого дня»),
//!   without VAT (розд. I п. 10); expenses are recorded when paid. The parameter `section` chooses
//!   the section.
//! * An entrepreneur on the general system uses Типова форма № 261 (наказ Мінфіну від 13.05.2021
//!   № 261): one list of income and expenses.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::report::params_object;
use engine::typed::FieldSet;
use kernel::Year;

use super::params::{IncomeExpenseParams, Section405};
use super::{payer_line, read_year, year_range};
use engine::kinds::Tax;
use engine::typed::{RegisterRecord, ReportRow as TypedRow, ReportRowValues};

use crate::model::status::{Group, RateClass, Timeline};
use crate::model::visibility::for_fop;
use crate::queries::income;
use crate::registers::EXPENSE;
use crate::registers::fop_expense::{ExpenseKind, ExpenseRecord};
use crate::registers::fop_income::IncomeKind;

/// A row of «Облік доходів і витрат» (Типова форма № 261).
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct BookRow {
    #[column(label = "Дата")]
    date: Option<String>,
    #[column(label = "Дохід (без ПДВ), грн")]
    income: Option<Amount>,
    #[column(label = "ПДВ у надходженні, грн")]
    income_vat: Option<Amount>,
    #[column(label = "Повернення, грн")]
    refund: Option<Amount>,
    #[column(label = "Витрати (без ПДВ), грн")]
    expense: Option<Amount>,
    #[column(label = "з них ПДВ, грн")]
    expense_vat: Option<Amount>,
    #[column(label = "Чистий дохід, грн")]
    net: Option<Amount>,
    #[column(label = "Первинні документи", kind = "text")]
    documents: Option<String>,
    #[column(label = "Контрагент")]
    counterparty: Option<String>,
    #[column(label = "Вид")]
    kind: Option<String>,
}

/// A row of розділ I «Доходи» of the form of наказ Мінфіну № 405: the графи 1–10.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct Form405IncomeRow {
    #[column(label = "1. Дата запису")]
    date: Option<String>,
    #[column(label = "2. Сума без ПДВ за продані товари (роботи, послуги), грн")]
    i2: Option<Amount>,
    #[column(label = "3. Сума повернутих коштів і передплати без ПДВ, грн")]
    i3: Option<Amount>,
    #[column(label = "4. Скоригована сума доходу (гр. 2 − гр. 3), грн")]
    i4: Option<Amount>,
    #[column(label = "5. Вартість безоплатно отриманих товарів (робіт, послуг) без ПДВ, грн")]
    i5: Option<Amount>,
    #[column(
        label = "6. Кредиторська заборгованість, за якою минув строк позовної давності, без ПДВ, грн"
    )]
    i6: Option<Amount>,
    #[column(label = "7. Сума від реалізації власної сільськогосподарської продукції, грн")]
    i7: Option<Amount>,
    #[column(label = "8. Всього (гр. 4 + гр. 5 + гр. 6 + гр. 7), грн")]
    i8: Option<Amount>,
    #[column(
        label = "9. Вид доходу, що оподатковується за ставкою 15 %",
        kind = "text"
    )]
    i9: Option<String>,
    #[column(label = "10. Сума доходу, що оподатковується за ставкою 15 %, грн")]
    i10: Option<Amount>,
}

/// A row of розділ II «Витрати» of the form of наказ Мінфіну № 405: the графи 1–8.
#[derive(TypedRow, Debug, Clone, Default, PartialEq)]
struct Form405ExpenseRow {
    #[column(label = "1. Дата запису")]
    date: Option<String>,
    #[column(
        label = "2. Види витрат на придбання товарів (робіт, послуг)",
        kind = "text"
    )]
    e2: Option<String>,
    #[column(label = "3. Сума витрат на придбання товарів (робіт, послуг) без ПДВ, грн")]
    e3: Option<Amount>,
    #[column(label = "4. Витрати на оплату праці найманих працівників, грн")]
    e4: Option<Amount>,
    #[column(label = "5. Сума сплаченого єдиного внеску, грн")]
    e5: Option<Amount>,
    #[column(label = "6. Витрати від виробництва власної сільськогосподарської продукції, грн")]
    e6: Option<Amount>,
    #[column(label = "7. Інші витрати, пов'язані з провадженням господарської діяльності, грн")]
    e7: Option<Amount>,
    #[column(label = "8. Всього (гр. 3 + гр. 4 + гр. 5 + гр. 6 + гр. 7), грн")]
    e8: Option<Amount>,
}

/// «Облік доходів і витрат» for VAT payers of the 3rd group (п. 296.1 абз. 2 ПКУ, наказ Мінфіну
/// № 405) and entrepreneurs on the general system (Типова форма № 261, наказ Мінфіну від 13.05.2021
/// № 261).
pub struct IncomeExpenseBook;

/// The title of the typical form of наказ Мінфіну № 405.
pub const FORM_405_TITLE: &str = "Типова форма, за якою здійснюється облік доходів і витрат фізичними особами — підприємцями — платниками єдиного податку третьої групи, які є платниками податку на додану вартість";

impl Report for IncomeExpenseBook {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("fop.income_expense_book", "Облік доходів і витрат")
            .params(IncomeExpenseParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let (org, year) = read_year(params)?;
        let section = match params_object(params) {
            Ok(p) => IncomeExpenseParams::read_draft(&p).strict()?.section,
            // saturate: params that are not an object choose no section, so the report takes the
            // first one
            Err(_) => None,
        };
        let t = Timeline::load(ctx, &org)?;
        let (from, to) = year_range(year);
        if t.periods(from, to)
            .last()
            .is_some_and(|(_, _, s)| s.group == Some(Group::G3) && s.vat_payer)
        {
            let header = payer_line(ctx, &org, &t, year)?;
            return if section == Some(Section405::Expense) {
                form_405_expenses(ctx, &org, year, header)
            } else {
                form_405_income(ctx, &org, year, header)
            };
        }
        let mut r = ReportResult::new(
            "Облік доходів і витрат",
            payer_line(ctx, &org, &t, year)?,
            BookRow::columns(),
        );
        r.notices(crate::queries::commission_twice::notices(
            ctx, &org, from, to,
        )?);
        let names = ctx.names();
        let mut lines: Vec<(Moment, ReportRow, [Amount; 5])> = Vec::new();
        for m in income::income_rows(ctx, &org, from, to)? {
            let rec = income::record(&m)?;
            let kind = rec.kind;
            if kind == IncomeKind::Passive {
                continue;
            }
            let v = income::signed(&rec);
            let vat = rec.vat;
            let (inc, ref_, ivat) = if kind == IncomeKind::Refund {
                (Amount::ZERO, v, -vat)
            } else {
                (v, Amount::ZERO, vat)
            };
            // saturate: a document without a title (deleted) shows blank
            let title = ctx.document_title(&m.recorder_id)?.unwrap_or_default();
            let row = ReportRow::new(0)
                .cell("date", m.moment.date.format("%d.%m.%Y").to_string())
                .amount("income", inc)
                .amount("incomeVat", ivat)
                .amount("refund", ref_)
                .cell("documents", title)
                .cell(
                    "counterparty",
                    rec.counterparty
                        .map(|c| names.get(&c.id().to_string()))
                        // saturate: a blank counterparty shows blank
                        .unwrap_or_default(),
                )
                .cell("kind", kind.label())
                .drill_row(
                    "documents",
                    &["income", "refund"],
                    &Drill::document(m.recorder_id),
                );
            lines.push((m.moment, row, [inc, ivat, ref_, Amount::ZERO, Amount::ZERO]));
        }
        for m in ctx.movements(
            &MovementQuery::new(EXPENSE, org)
                .after(MomentBound::start_of_day(from))
                .through(MomentBound::end_of_day(to)),
        )? {
            let rec = ExpenseRecord::from_movement(&m)?;
            // saturate: a document without a title (deleted) shows blank
            let title = ctx.document_title(&m.recorder_id)?.unwrap_or_default();
            let (e, ev) = (rec.amount, rec.vat);
            // The payee: the counterparty, or the employee paid wages.
            let payee = rec
                .counterparty
                .map(|c| c.id())
                .or(rec.employee.map(|e| e.id()));
            let row = ReportRow::new(0)
                .cell("date", m.moment.date.format("%d.%m.%Y").to_string())
                .amount("expense", e)
                .amount("expenseVat", ev)
                .cell("documents", title)
                .cell(
                    "counterparty",
                    payee
                        .map(|id| names.get(&id.to_string()))
                        // saturate: a payment without a payee (a bank fee) has an empty cell
                        .unwrap_or_default(),
                )
                .cell("kind", expense_label(&rec, &names))
                .drill_row("documents", &["expense"], &Drill::document(m.recorder_id));
            lines.push((
                m.moment,
                row,
                [Amount::ZERO, Amount::ZERO, Amount::ZERO, e, ev],
            ));
        }
        lines.sort_by_key(|(m, _, _)| *m);
        let mut year_sum = [Amount::ZERO; 5];
        for period in year.first_period().through(year.last_period()) {
            let mut sum = [Amount::ZERO; 5];
            let mut any = false;
            for (_, row, v) in lines.iter().filter(|(m, _, _)| period.contains(m.date)) {
                any = true;
                for i in 0..5 {
                    sum[i] += v[i];
                }
                r.rows.push(row.clone());
            }
            if any {
                r.rows
                    .push(sum_row(&sum, format!("Разом за {}", period.label_ua())));
            }
            for i in 0..5 {
                year_sum[i] += sum[i];
            }
        }
        r.rows.push(sum_row(&year_sum, "Разом за рік".into()));
        r.totals = sum_row(&year_sum, String::new()).cells;
        Ok(r)
    }
}

fn sum_row(s: &[Amount; 5], label: String) -> ReportRow {
    ReportRow::new(0)
        .cell("date", label)
        .amount("income", s[0])
        .amount("incomeVat", s[1])
        .amount("refund", s[2])
        .amount("expense", s[3])
        .amount("expenseVat", s[4])
        .amount("net", s[0] + s[2] - s[3])
        .style(RowStyle::Total)
}

// --- the typical form of наказ Мінфіну № 405 ---------------------------------------

/// The columns of розділ I «Доходи»: графа → key (the amounts of графи 2–8, 10).
const INCOME_COLS: [&str; 8] = ["i2", "i3", "i4", "i5", "i6", "i7", "i8", "i10"];

/// The columns of розділ II «Витрати» (the amounts of графи 3–8).
const EXPENSE_COLS: [&str; 6] = ["e3", "e4", "e5", "e6", "e7", "e8"];

/// The amounts of one day of a section and the drill-down documents.
#[derive(Default, Clone)]
struct Day {
    v: BTreeMap<&'static str, Amount>,
    kinds: Vec<String>,
    docs: Vec<Id>,
}

impl Day {
    fn add(&mut self, key: &'static str, a: Amount) {
        *self.v.entry(key).or_default() += a;
    }
    fn get(&self, key: &str) -> Amount {
        // saturate: a column without a value shows zero
        self.v.get(key).copied().unwrap_or_default()
    }
    fn label(&mut self, kind: &str) {
        if !kind.is_empty() && !self.kinds.iter().any(|k| k == kind) {
            self.kinds.push(kind.to_string());
        }
    }
    fn doc(&mut self, id: Id) {
        if !self.docs.contains(&id) {
            self.docs.push(id);
        }
    }
    fn merge(&mut self, o: &Day) {
        for (k, a) in &o.v {
            self.add(k, *a);
        }
    }
}

/// Графа 9 «вид доходу, що оподатковується за ставкою 15 %» (пп. 1, 3, 4 п. 293.4 ПКУ).
fn excess_kind(kind: IncomeKind) -> &'static str {
    match kind {
        IncomeKind::NonMonetary => "інший спосіб розрахунків (пп. 3 п. 293.4 ПКУ)",
        IncomeKind::Violation => {
            "діяльність, що не дає права на спрощену систему (пп. 4 п. 293.4 ПКУ)"
        }
        IncomeKind::Manual => "перевищення обсягу доходу або порушення умов (п. 293.4 ПКУ)",
        // A receipt over the limit.
        IncomeKind::Sale
        | IncomeKind::Other
        | IncomeKind::FreeGoods
        | IncomeKind::Refund
        | IncomeKind::Passive
        | IncomeKind::AgentFee => "перевищення обсягу доходу (пп. 1 п. 293.4 ПКУ)",
    }
}

/// A year's rows by day, with monthly and annual totals.
fn day_rows(
    r: &mut ReportResult,
    year: Year,
    days: &BTreeMap<Date, Day>,
    row: impl Fn(String, &Day, RowStyle) -> ReportRow,
) {
    let mut total = Day::default();
    for period in year.first_period().through(year.last_period()) {
        let mut sum = Day::default();
        let mut any = false;
        for (d, day) in days.range(period.first_day()..=period.last_day()) {
            any = true;
            sum.merge(day);
            let mut out = row(d.format("%d.%m.%Y").to_string(), day, RowStyle::Normal);
            if let [one] = day.docs.as_slice() {
                out = out.drill_cells(&["date"], &Drill::document(*one));
            }
            r.rows.push(out);
        }
        if any {
            r.rows.push(row(
                format!("Разом за {}", period.label_ua()),
                &sum,
                RowStyle::Total,
            ));
        }
        total.merge(&sum);
    }
    let last = row("Разом за рік".into(), &total, RowStyle::Total);
    r.totals = row(String::new(), &total, RowStyle::Total).cells;
    r.rows.push(last);
}

/// Розділ I «Доходи» of the form № 405: гр. 2 is the income from the goods (works, services) sold,
/// without VAT; гр. 3 the refunds and returned prepayments, without VAT; гр. 4 = гр. 2 − гр. 3;
/// гр. 5 free goods; гр. 6 written-off payables (the book has no kind for them yet); гр. 7 own
/// agricultural produce (chekchek has no kind for it); гр. 8 = гр. 4 + 5 + 6 + 7; гр. 9–10 the kind
/// and the amount of the income at 15 % (пп. 1, 3, 4 п. 293.4 ПКУ), which is not in гр. 2–8.
fn form_405_income(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    header: String,
) -> Result<ReportResult> {
    let mut r = ReportResult::new(
        FORM_405_TITLE,
        format!("Розділ I. Доходи — {header}"),
        Form405IncomeRow::columns(),
    );
    let (from, to) = year_range(year);
    r.notices(crate::queries::commission_twice::notices(
        ctx, org, from, to,
    )?);
    let mut days: BTreeMap<Date, Day> = BTreeMap::new();
    for m in income::income_rows(ctx, org, from, to)? {
        let rec = income::record(&m)?;
        if rec.kind == IncomeKind::Passive {
            continue;
        }
        let amount = rec.amount;
        let excess = rec.rate_class.is_some_and(RateClass::is_excess);
        let day = days.entry(m.moment.date).or_default();
        day.doc(m.recorder_id);
        match (rec.kind, excess) {
            (IncomeKind::Refund, true) => day.add("i10", -amount),
            (IncomeKind::Refund, false) => day.add("i3", amount),
            (k, true) => {
                day.add("i10", amount);
                day.label(excess_kind(k));
            }
            (IncomeKind::FreeGoods, false) => day.add("i5", amount),
            // The other income at the rate of the group.
            (
                IncomeKind::Sale
                | IncomeKind::Other
                | IncomeKind::Manual
                | IncomeKind::NonMonetary
                | IncomeKind::Violation
                | IncomeKind::Passive
                | IncomeKind::AgentFee,
                false,
            ) => day.add("i2", amount),
        }
    }
    day_rows(&mut r, year, &days, |date, d, style| {
        let i4 = d.get("i2") - d.get("i3");
        let mut row = ReportRow::new(0).cell("date", date).style(style);
        for k in INCOME_COLS {
            let v = match k {
                "i4" => i4,
                "i8" => i4 + d.get("i5") + d.get("i6") + d.get("i7"),
                k => d.get(k),
            };
            row = row.amount(k, v);
        }
        row.cell("i9", d.kinds.join("; "))
    });
    Ok(r)
}

/// The kind of an expense in the book; the depreciation names its object (пп. 177.4.8 ПКУ).
fn expense_label(rec: &ExpenseRecord, names: &engine::Names) -> String {
    match rec.asset {
        Some(asset) => format!(
            "{}: {}",
            rec.kind.label(),
            names.get(&asset.id().to_string())
        ),
        None => rec.kind.label().to_string(),
    }
}

/// Розділ II «Витрати» of the form № 405, by the date of the payment: гр. 2–3 are the kinds and the
/// amount of the purchased goods (works, services) without VAT; гр. 4 the employees' pay: the wages
/// paid, and the ПДФО and military levy withheld from them and paid to the budget (the accepted
/// reading: the withheld taxes are part of the wages); гр. 5 the ЄСВ paid; гр. 6 own agricultural
/// produce (none in chekchek); гр. 7 other expenses (bank services, other taxes, other); гр. 8 =
/// гр. 3 + … + гр. 7. The entrepreneur's own taxes (ЄП, ВЗ, ЄСВ за себе) are not expenses of the
/// book.
fn form_405_expenses(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    header: String,
) -> Result<ReportResult> {
    let mut r = ReportResult::new(
        FORM_405_TITLE,
        format!("Розділ II. Витрати — {header}"),
        Form405ExpenseRow::columns(),
    );
    let (from, to) = year_range(year);
    let mut days: BTreeMap<Date, Day> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(EXPENSE, *org)
            .after(MomentBound::start_of_day(from))
            .through(MomentBound::end_of_day(to)),
    )? {
        let rec = ExpenseRecord::from_reg_row(&m.row)?;
        let amount = rec.amount;
        let day = days.entry(m.moment.date).or_default();
        day.doc(m.recorder_id);
        let tax = rec
            .tax
            .map(|id| ctx.catalog_item_opt(&id.id()))
            .transpose()?
            .flatten()
            .map(|i| i.code)
            // No tax (or a deleted item) is no withheld tax
            // saturate: a record without the tax shows zero.
            .unwrap_or_default();
        // The withheld ПДФО and military levy go to the pay of the employees, ЄСВ to its column
        // (форма наказу Мінфіну № 405).
        let withheld = [Tax::PDFO.code(), Tax::MILITARY_LEVY.code()].contains(&tax.as_str());
        match rec.kind {
            ExpenseKind::Goods => {
                day.add("e3", amount);
                day.label(rec.kind.label());
            }
            ExpenseKind::Salary => day.add("e4", amount),
            ExpenseKind::Taxes if withheld => day.add("e4", amount),
            ExpenseKind::Taxes if tax == Tax::ESV.code() => day.add("e5", amount),
            ExpenseKind::Taxes
            | ExpenseKind::Fees
            | ExpenseKind::Depreciation
            | ExpenseKind::Other => day.add("e7", amount),
        }
    }
    day_rows(&mut r, year, &days, |date, d, style| {
        let mut row = ReportRow::new(0)
            .cell("date", date)
            .cell("e2", d.kinds.join("; "))
            .style(style);
        for k in EXPENSE_COLS {
            let v = match k {
                "e8" => d.get("e3") + d.get("e4") + d.get("e5") + d.get("e6") + d.get("e7"),
                k => d.get(k),
            };
            row = row.amount(k, v);
        }
        row
    });
    Ok(r)
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new("reporting", "regulatory", 31)
        .label("Облік доходів і витрат")
        .visible(for_fop())]
}
