//! Report `payroll.tax_report` «Зведення ПДФО, військового збору і ЄСВ (J0500111)» (for a ФОП, «…
//! за місяць», without the code of a legal entity's form): the values of a month's tax calculation
//! by person and accrual type, with the labour relations of annex Д5.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{period_subtitle, std_params};
use engine::typed::{FieldSet, Ref, ReportRow, ReportRowValues, TypedRow};

use crate::hr::Employee;
use crate::payroll::calc::accrual_rows;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::income_feature::IncomeFeature;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_taxes::{TAXES, TaxMove, tax};
use crate::payroll::reports::common::{
    card_params, employee_param, payslip_drill, posted_payrolls,
};

/// «Зведення ПДФО, ВЗ і ЄСВ» (the table parts of J0500111, simplified):
/// * додаток 4ДФ: a row for each person and income code (ознака доходу): income (non-cash income
///   grossed up by the natural coefficient), PSP, PDFO, military levy;
/// * додаток Д1, таблиця 6: a row for each person, category of the insured person (1 / 2, sick pay
///   29 / 36), month of action and accrual type (КТН 10 for vacation pay): ESV base and ESV;
/// * додаток Д5: the labour-relation events of every month of the range
///   ([`crate::payroll::regforms::d5`]), one line each, and what to fix in the source data before
///   the XML is filed.
///
/// Taxes come from the register `payroll.taxes` by income feature, that is, the parts the documents
/// posted ([`crate::payroll::domain::rules::pdfo_by_code`]), as 4ДФ shows them.
///
/// Income outside the payroll, ознака 157 (the ФОП suppliers) and ознака 109 (dividends of
/// participants who are individuals), comes from the same function as the 4ДФ of the XML
/// ([`crate::payroll::regforms::tax_calc::other_income_rows`]): графа 3а, 4а, 5а of every month the
/// range touches, so the group totals match those of 4ДФ.
pub struct PayrollTaxReport;

/// The report's 4ДФ lines: payroll income by employee and income outside the payroll by
/// counterparty, both by income code.
type DfLines = (
    BTreeMap<(Id, IncomeFeature), IncomeLine>,
    BTreeMap<(Id, IncomeFeature), OtherLine>,
);

/// A 4ДФ row of the income outside the payroll (ознаки 157, 109): the individual is a
/// counterparty, not an employee.
struct OtherLine {
    rnokpp: String,
    name: String,
    line: IncomeLine,
}

#[derive(Default)]
struct IncomeLine {
    /// PDFO base (grossed up for non-cash income).
    income: Amount,
    /// Wage-type income (the PSP applies to it).
    wages: Amount,
    military_levy_base: Amount,
    psp: Amount,
    pdfo: Amount,
    military_levy: Amount,
    /// 4ДФ графи 3, 4, 5 of the months of the range — the same rows as the file
    /// ([`crate::payroll::regforms::tax_calc::TaxCalc`]).
    paid: Amount,
    pdfo_paid: Amount,
    military_levy_paid: Amount,
}

#[derive(Default)]
struct EsvLine {
    accrued: Amount,
    base: Amount,
    esv: Amount,
}

/// Key of a Д1 row within a person and month of action: (category, accrual type).
type EsvKey = (String, String);

/// The columns of the report (`TaxReportRow::columns()`); the cells are written by the builders of a row
/// with the keys `C.<column>`.
#[derive(ReportRow, Debug, Clone, Default, PartialEq)]
pub struct TaxReportRow {
    #[column(label = "ПІБ")]
    pub name: Option<String>,
    #[column(label = "РНОКПП")]
    pub rnokpp: Option<String>,
    #[column(label = "Ознака доходу")]
    pub income_code: Option<String>,
    #[column(label = "Категорія ЗО")]
    pub category: Option<String>,
    #[column(label = "Місяць, за який нараховано", kind = "period")]
    pub action_period: Option<String>,
    #[column(label = "Тип нарахувань (КТН)")]
    pub accrual_type: Option<String>,
    #[column(label = "Нарахований дохід")]
    pub income: Option<Amount>,
    #[column(label = "ПСП")]
    pub psp: Option<Amount>,
    #[column(label = "ПДФО")]
    pub pdfo: Option<Amount>,
    #[column(label = "Військовий збір")]
    pub military_levy: Option<Amount>,
    #[column(label = "Виплачений дохід (гр. 3)")]
    pub paid: Option<Amount>,
    #[column(label = "ПДФО перераховано (гр. 4)")]
    pub pdfo_paid: Option<Amount>,
    #[column(label = "Військовий збір перераховано (гр. 5)")]
    pub military_levy_paid: Option<Amount>,
    #[column(label = "База ЄСВ")]
    pub esv_base: Option<Amount>,
    #[column(label = "ЄСВ")]
    pub esv: Option<Amount>,
    #[column(label = "Трудові відносини (Д5)")]
    pub d5_event: Option<String>,
}

/// The identifiers of the columns.
const C: TaxReportRowFields = TaxReportRow::F;

/// The report title: a legal entity's tax calculation of the month is the form J0500111.
const TITLE: &str = "Зведення ПДФО, військового збору і ЄСВ (J0500111)";

/// The title for a ФОП-роботодавець. It files not J0500111 but the quarterly F0500111 with a
/// breakdown by the months of the quarter (ПКУ п. 51.1 абз. 2; наказ Мінфіну від 13.01.2015 № 4 у
/// ред. наказу від 07.05.2026 № 243, розд. I п. 6), so the title has no form code. The months of
/// this summary make up that form.
pub(crate) const TITLE_FOP: &str = "Зведення ПДФО, військового збору і ЄСВ за місяць";

impl Report for PayrollTaxReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("payroll.tax_report", TITLE).params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: PeriodParams = engine::accounting::reports::params::read(params)?;
        let org = p.org();
        let (from, to) = p.range()?;
        let kinds = Kinds::load(ctx)?;
        let fop = ctx.org_profile(&org)?.is_some_and(|p| p.is_fop());
        let result = ReportResult::new(
            if fop { TITLE_FOP } else { TITLE },
            period_subtitle(from, to),
            // The person comes first because a report's first column is its wide one (the tree and
            // the names of the groups); the РНОКПП of 10 digits follows.
            TaxReportRow::columns(),
        );
        let mut employees: BTreeMap<Id, Employee> = BTreeMap::new();
        let mut income: BTreeMap<(Id, IncomeFeature), IncomeLine> = BTreeMap::new();
        let mut esv: BTreeMap<(Id, Period), BTreeMap<EsvKey, EsvLine>> = BTreeMap::new();
        let mut rates: BTreeMap<Period, Rates> = BTreeMap::new();
        // income: rows of the posted accrual documents of the range (initial data documents
        // also write accruals, but they are not income of the reported period)
        for doc in posted_payrolls(ctx, &org, from, to)? {
            let month =
                crate::payroll::calc::doc_period(&doc)?.unwrap_or_else(|| Period::of(doc.date));
            if let std::collections::btree_map::Entry::Vacant(e) = rates.entry(month) {
                e.insert(Rates::on(ctx, month.first_day())?);
            }
            let r = &rates[&month];
            for row in accrual_rows(&doc, month)? {
                let Some(k) = kinds.get(&row.kind) else {
                    continue;
                };
                if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(row.employee)
                {
                    e.insert(Employee::load(ctx, &row.employee)?);
                }
                let mut sums = crate::payroll::calc::taxes::IncomeSums::default();
                sums.add(k, &row, r);
                if k.pdfo || k.military_levy {
                    let line = income.entry((row.employee, k.income_feature)).or_default();
                    line.income += sums.pdfo_base;
                    line.wages += sums.psp_income;
                    line.military_levy_base += sums.military_levy_base;
                }
            }
        }
        // The range's taxes by person and income feature: the parts the documents posted
        // (`rules::pdfo_by_code`), not a split of the person's total by sums of income. The social
        // benefit reduces the wages.
        let mut person_taxes: BTreeMap<(Id, IncomeFeature), (Amount, Amount, Amount)> =
            BTreeMap::new();
        for t in ctx.turnovers(
            TAXES,
            &org,
            from,
            to,
            &DimFilter::new(),
            &["employee", "tax", "incomeFeature"],
            Periodicity::None,
        )? {
            let (Some(emp), Some(code)) = (
                engine::stored_id(
                    t.dim(TaxMove::F.employee.name()),
                    "вимір «Працівник» регістра",
                )?,
                t.dim(TaxMove::F.tax.name()),
            ) else {
                continue;
            };
            let feature = t
                .dim(TaxMove::F.income_feature.name())
                .and_then(IncomeFeature::parse)
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .unwrap_or(IncomeFeature::WAGES);
            let amount = t.net_amount("amount")?;
            let e = person_taxes.entry((emp, feature)).or_insert((
                Amount::ZERO,
                Amount::ZERO,
                Amount::ZERO,
            ));
            match code {
                tax::PSP => e.0 += amount,
                tax::PDFO => e.1 += amount,
                tax::MILITARY_LEVY => e.2 += amount,
                _ => {}
            }
        }
        for (key, (psp, pdfo, ml)) in &person_taxes {
            if psp.is_zero() && pdfo.is_zero() && ml.is_zero() {
                continue;
            }
            // A feature with no income rows in the range is a correction of an earlier month.
            let l = income.entry(*key).or_default();
            l.psp += *psp;
            l.pdfo += *pdfo;
            l.military_levy += *ml;
        }
        // Д1 and the paid columns of 4ДФ take the file's rows for every month of the range
        // (`TaxCalc`) instead of computing them again. So vacation pay, the days of the accrual
        // month included, is a row of its own with КТН 10, as in the file.
        let mut month = Period::of(from);
        while month.first_day() <= to {
            let calc = crate::payroll::regforms::tax_calc::tax_calc(ctx, &org, month)?;
            for r in calc.d1.iter().filter(|r| !r.days_only) {
                if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(r.employee) {
                    e.insert(Employee::load(ctx, &r.employee)?);
                }
                let Some(action) = r.action else {
                    continue;
                };
                let l = esv
                    .entry((r.employee, action))
                    .or_default()
                    .entry((r.category.clone(), r.accrual_type.clone()))
                    .or_default();
                l.accrued += r.accrued;
                l.base += r.within_max + r.min_add;
                l.esv += r.esv;
            }
            for r in &calc.df {
                if r.paid.is_zero() && r.pdfo_paid.is_zero() && r.ml_paid.is_zero() {
                    continue;
                }
                // The rows outside the payroll (ознаки 157, 109) are of counterparties: below.
                let is_employee = employees.contains_key(&r.employee)
                    || ctx
                        .catalog_item_opt(&r.employee)?
                        .is_some_and(|c| c.catalog_type == crate::hr::EMPLOYEE);
                if !is_employee {
                    continue;
                }
                if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(r.employee) {
                    e.insert(Employee::load(ctx, &r.employee)?);
                }
                let l = income.entry((r.employee, r.income_code)).or_default();
                l.paid += r.paid;
                l.pdfo_paid += r.pdfo_paid;
                l.military_levy_paid += r.ml_paid;
            }
            month = month.next();
        }
        // ознаки 157 і 109: the rows of 4ДФ outside the payroll, by month of the range
        let mut other: BTreeMap<(Id, IncomeFeature), OtherLine> = BTreeMap::new();
        let mut result = result;
        let mut month = Period::of(from);
        while month.first_day() <= to {
            let o = crate::payroll::regforms::tax_calc::other_income_rows(ctx, &org, month)?;
            for r in o.rows {
                let e = other
                    .entry((r.employee, r.income_code))
                    .or_insert_with(|| OtherLine {
                        rnokpp: r.rnokpp.clone(),
                        name: String::new(),
                        line: IncomeLine::default(),
                    });
                e.line.income += r.accrued;
                e.line.pdfo += r.pdfo_accrued;
                e.line.military_levy += r.ml_accrued;
                e.line.paid += r.paid;
                e.line.pdfo_paid += r.pdfo_paid;
                e.line.military_levy_paid += r.ml_paid;
            }
            for n in o.notices {
                if !result.notices.contains(n.message()) {
                    result.notice(n);
                }
            }
            month = month.next();
        }
        for ((cp, _), l) in other.iter_mut() {
            l.name = ctx
                .catalog_item_opt(cp)?
                .map(|c| c.name)
                // saturate: text for the user: a missing value shows as empty text
                .unwrap_or_default();
        }
        finish(
            ctx,
            result,
            &org,
            (from, to),
            employees,
            (income, other),
            esv,
        )
    }
}

/// Rows and totals of the tax report.
fn finish(
    ctx: &ReadCtx<'_>,
    mut result: ReportResult,
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    mut employees: BTreeMap<Id, Employee>,
    (income, other): DfLines,
    esv: BTreeMap<(Id, Period), BTreeMap<EsvKey, EsvLine>>,
) -> Result<ReportResult> {
    for (emp, _) in income.keys() {
        if let std::collections::btree_map::Entry::Vacant(e) = employees.entry(*emp) {
            e.insert(Employee::load(ctx, emp)?);
        }
    }
    let order = |id: &Id| {
        let e = &employees[id];
        (engine::catalog::uk_sort_key(&e.name), e.id)
    };
    let first_period = Period::of(from);
    let person = |row: ReportRow, emp: &Employee| {
        let emp_s = emp.id.to_string();
        row.cell(C.rnokpp.name(), &emp.rnokpp)
            .cell(C.name.name(), &emp.name)
            .drill(C.name.name(), payslip_drill(org, first_period, &emp_s))
    };
    // додаток 4ДФ: the payroll rows and the rows outside the payroll (157, 109) in one list by name
    let mut df: Vec<((String, Id), IncomeFeature, ReportRow, &IncomeLine)> = Vec::new();
    for ((emp, code), l) in &income {
        let e = &employees[emp];
        let row = person(ReportRow::new(1), e).drill(
            C.income.name(),
            Drill::report(
                "payroll.sheet",
                std_params(org, from, to, employee_param(&emp.to_string())),
            ),
        );
        df.push((order(emp), *code, row, l));
    }
    for ((cp, code), o) in &other {
        let row = ReportRow::new(1)
            .cell(C.rnokpp.name(), &o.rnokpp)
            .cell(C.name.name(), &o.name);
        let row = match other_income_drill(org, (from, to), Ref::new(*cp), code) {
            Some(d) => row
                .drill(C.name.name(), d.clone())
                .drill(C.income.name(), d),
            None => row,
        };
        df.push((
            (engine::catalog::uk_sort_key(&o.name), *cp),
            *code,
            row,
            &o.line,
        ));
    }
    df.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let (mut ti, mut tpsp, mut tp, mut tm) =
        (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let (mut tpaid, mut tpp, mut tmp) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    let mut group = ReportRow::new(0)
        .style(RowStyle::Group)
        .cell(C.name.name(), "Додаток 4ДФ: доходи, ПДФО і військовий збір");
    for (_, code, row, l) in df {
        ti += l.income;
        tpsp += l.psp;
        tp += l.pdfo;
        tm += l.military_levy;
        tpaid += l.paid;
        tpp += l.pdfo_paid;
        tmp += l.military_levy_paid;
        group.children.push(
            row.cell(C.income_code.name(), code.code())
                .amount(C.income.name(), l.income)
                .amount(C.psp.name(), l.psp)
                .amount(C.pdfo.name(), l.pdfo)
                .amount(C.military_levy.name(), l.military_levy)
                .amount(C.paid.name(), l.paid)
                .amount(C.pdfo_paid.name(), l.pdfo_paid)
                .amount(C.military_levy_paid.name(), l.military_levy_paid),
        );
    }
    group = group
        .amount(C.income.name(), ti)
        .amount(C.psp.name(), tpsp)
        .amount(C.pdfo.name(), tp)
        .amount(C.military_levy.name(), tm)
        .amount(C.paid.name(), tpaid)
        .amount(C.pdfo_paid.name(), tpp)
        .amount(C.military_levy_paid.name(), tmp);
    result.rows.push(group);
    // додаток Д1, таблиця 6
    let mut d1: Vec<(Id, Period, &EsvKey, &EsvLine)> = Vec::new();
    for ((emp, action), lines) in &esv {
        for (key, l) in lines {
            if l.base.is_zero() && l.esv.is_zero() {
                continue;
            }
            d1.push((*emp, *action, key, l));
        }
    }
    d1.sort_by_key(|(e, a, k, _)| (order(e), *a, (*k).clone()));
    let (mut tb, mut te) = (Amount::ZERO, Amount::ZERO);
    let mut group = ReportRow::new(0)
        .style(RowStyle::Group)
        .cell(C.name.name(), "Додаток Д1, таблиця 6: єдиний внесок");
    for (emp, action, (category, accrual_type), l) in d1 {
        // A КТН 3 row shows an earlier month's decrease without a minus, as in the file, and lowers
        // the totals.
        if accrual_type == crate::payroll::regforms::tax_calc::DECREASE_KTN {
            tb -= l.base;
            te -= l.esv;
        } else {
            tb += l.base;
            te += l.esv;
        }
        let e = &employees[&emp];
        let mut row = person(ReportRow::new(1), e)
            .cell(C.category.name(), category)
            .cell(C.action_period.name(), action.to_string())
            .amount(C.esv_base.name(), l.base)
            .amount(C.esv.name(), l.esv);
        if !accrual_type.is_empty() {
            row = row.cell(C.accrual_type.name(), accrual_type);
        }
        group.children.push(row);
    }
    group = group.amount(C.esv_base.name(), tb).amount(C.esv.name(), te);
    result.rows.push(group);
    result.rows.extend(d5_groups(ctx, org, from, to)?);
    result.totals.write(C.income, ti);
    result.totals.write(C.psp, tpsp);
    result.totals.write(C.pdfo, tp);
    result.totals.write(C.military_levy, tm);
    result.totals.write(C.paid, tpaid);
    result.totals.write(C.pdfo_paid, tpp);
    result.totals.write(C.military_levy_paid, tmp);
    result.totals.write(C.esv_base, tb);
    result.totals.write(C.esv, te);
    Ok(result)
}

/// A 4ДФ row outside the payroll opens the settlements with the person, as a payroll row opens the
/// payslip: the card of the income's account with the counterparty in the subconto. For ознака 157
/// (a ФОП supplier) it is 631 «Розрахунки з вітчизняними постачальниками» (the settlements service
/// also takes 632 / 685, `engine::settlements::self_employed`), for ознака 109 (dividends) 671
/// «Розрахунки за нарахованими дивідендами».
fn other_income_drill(
    org: &Id,
    (from, to): (NaiveDate, NaiveDate),
    cp: Ref<engine::kinds::Counterparty>,
    code: &IncomeFeature,
) -> Option<Drill> {
    let account = match *code {
        IncomeFeature::SELF_EMPLOYED => engine::acc::SUPPLIERS.code(),
        IncomeFeature::DIVIDENDS => engine::acc::DIVIDENDS_PAYABLE.code(),
        _ => return None,
    };
    Some(Drill::report(
        "account_card",
        std_params(org, from, to, card_params(account, &cp.to_string())),
    ))
}

/// Category of the person (Д5, графа 07) as the Порядок names it.
fn d5_category_label(c: u8) -> &'static str {
    match c {
        1 => "основне місце роботи",
        2 => "сумісництво",
        3 => "договір ЦПХ",
        4 => "догляд за дитиною від 3 до 6 років",
        5 => "вагітність і пологи",
        6 => "догляд за дитиною до 3 років",
        _ => "",
    }
}

/// The event of a Д5 row in one line for the report.
fn d5_event(r: &crate::payroll::regforms::d5::D5Row) -> String {
    let mut parts = vec![d5_category_label(r.category).to_string()];
    if let Some(d) = r.start {
        parts.push(format!("початок {}", kernel::format_date_ua(d)));
    }
    if let Some(d) = r.end {
        parts.push(format!("закінчення {}", kernel::format_date_ua(d)));
    }
    if r.transfer {
        parts.push("переведення".into());
    }
    if !r.position.is_empty() {
        parts.push(if r.profession_code.is_empty() {
            r.position.clone()
        } else {
            format!("{} (КП {})", r.position, r.profession_code)
        });
    }
    if !r.document.is_empty() {
        parts.push(r.document.clone());
    }
    if !r.termination.is_empty() {
        parts.push(format!("підстава: {}", r.termination));
    }
    parts.join("; ")
}

/// The tax report's «Додаток Д5» groups: the annex Д5 rows ([`crate::payroll::regforms::d5`]) for
/// every month of the range, and what to fix in the source data before the XML is filed.
fn d5_groups(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<ReportRow>> {
    let mut rows = Vec::new();
    let mut warnings = Vec::new();
    let mut p = Period::of(from);
    while p.first_day() <= to {
        let d5 = crate::payroll::regforms::d5::build(ctx, org, p)?;
        for r in &d5.rows {
            let full = [&r.last_name, &r.first_name, &r.middle_name]
                .iter()
                .filter(|s| !s.is_empty())
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            rows.push(
                ReportRow::new(1)
                    .cell(C.rnokpp.name(), &r.rnokpp)
                    .cell(C.name.name(), full)
                    .cell(C.category.name(), r.category.to_string())
                    .cell(C.action_period.name(), p.to_string())
                    .cell(C.d5_event.name(), d5_event(r))
                    .drill(
                        C.name.name(),
                        payslip_drill(org, p, &r.employee.to_string()),
                    ),
            );
        }
        warnings.extend(d5.warnings);
        p = p.next();
    }
    let mut out = Vec::new();
    if !rows.is_empty() {
        let mut group = ReportRow::new(0)
            .style(RowStyle::Group)
            .cell(C.name.name(), "Додаток Д5: трудові відносини");
        group.children = rows;
        out.push(group);
    }
    if !warnings.is_empty() {
        let mut group = ReportRow::new(0)
            .style(RowStyle::Group)
            .cell(C.name.name(), "Д5: що виправити перед поданням");
        group.children = warnings
            .iter()
            .map(|w| {
                ReportRow::new(1).cell(C.d5_event.name(), w.message().trim_start_matches("Д5: "))
            })
            .collect();
        out.push(group);
    }
    Ok(out)
}
