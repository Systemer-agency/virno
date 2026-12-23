//! Reports of the module with drill-down: one report per file; a report with a print form is a
//! folder with `print/`.

pub mod fop_budget_settlements;
pub mod fop_declaration_preview;
pub mod fop_income_book;
pub mod fop_income_expense_book;
pub mod fop_limit_monitor;
pub mod fop_tax_calendar;
pub mod params;

pub use fop_budget_settlements::BudgetSettlements;
pub use fop_declaration_preview::DeclarationPreview;
pub use fop_income_book::IncomeBook;
pub use fop_income_expense_book::IncomeExpenseBook;
pub use fop_limit_monitor::LimitMonitor;
pub use fop_tax_calendar::TaxCalendar;

use engine::app::{ItemRef, Menu};
use engine::core_catalogs::OrganizationData;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, ReportRowValues};
use kernel::Year;

use crate::model::status::Timeline;
use params::YearParams;

/// Registers the reports (with their print forms) in the order of the menu.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    fop_income_book::register(m);
    m.report(IncomeExpenseBook);
    for p in fop_income_expense_book::placements() {
        m.menu(Menu::place(ItemRef::report("fop.income_expense_book"), p));
    }
    m.report(LimitMonitor);
    for p in fop_limit_monitor::placements() {
        m.menu(Menu::place(ItemRef::report(LimitMonitor::CODE), p));
    }
    m.report(TaxCalendar);
    for p in fop_tax_calendar::placements() {
        m.menu(Menu::place(ItemRef::report(TaxCalendar::CODE), p));
    }
    m.report(BudgetSettlements);
    for p in fop_budget_settlements::placements() {
        m.menu(Menu::place(ItemRef::report("fop.budget_settlements"), p));
    }
    m.report(DeclarationPreview);
    for p in fop_declaration_preview::placements() {
        m.menu(Menu::place(ItemRef::report(DeclarationPreview::CODE), p));
    }
}

/// A report's organization and year: the year must be 2000–2100, otherwise «Вкажіть рік» (for a
/// blank year too).
fn read_year(params: &Value) -> Result<(Id, Year)> {
    let p = engine::report::params_object(params)?;
    let org = engine::report::Params(&p).org()?;
    let draft = YearParams::read_draft(&p).strict()?;
    Ok((org, year_of(draft.year)?))
}

/// The year from a report's params: a blank year, one outside 2000–2100 or a value that is not a
/// year gives «Вкажіть рік».
fn year_of(y: Option<i64>) -> Result<Year> {
    let wrong = || Error::field(YearParams::F.year.name(), "Вкажіть рік");
    let y = i32::try_from(y.ok_or_else(wrong)?).map_err(|_| wrong())?;
    if !(2000..=2100).contains(&y) {
        return Err(wrong());
    }
    Year::new(y).map_err(|_| wrong())
}

/// A report row built from its structure.
fn typed_row<R: ReportRowValues>(level: u32, row: &R) -> ReportRow {
    let mut r = ReportRow::new(level);
    r.cells = row.cells();
    r
}

/// The parameters of the core's «Картка рахунку» for a tax's account (from its card, read by the
/// one reader `engine::core_catalogs::settlement_of`), with the tax as the first subconto (the
/// drill-down of the payer's taxes).
fn account_card_params(tax: &engine::core_catalogs::TaxSettlement) -> Value {
    use engine::accounting::reports::AccountCardParams;
    use engine::typed::{SubcontoValue, TypedRow};
    let mut row = Row::new();
    row.write(AccountCardParams::F.account, tax.side().account().clone());
    row.write(AccountCardParams::F.sub1, SubcontoValue::Ref(tax.id()));
    Value::Object(row)
}

/// The cells of a row in the order of `keys` (the rest after), so that a report keeps the
/// established order of the cell keys in the JSON it returns.
fn in_order(mut row: ReportRow, keys: &[&str]) -> ReportRow {
    let old = std::mem::take(&mut row.cells);
    let mut cells = Row::new();
    for k in keys {
        if let Some(v) = old.get(*k) {
            cells.insert((*k).to_string(), v.clone());
        }
    }
    for (k, v) in old {
        if !keys.contains(&k.as_str()) {
            cells.insert(k, v);
        }
    }
    row.cells = cells;
    row
}

/// A flow amount: blank when zero (as `ReportRow::amount`).
fn nz(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

fn year_range(year: Year) -> (Date, Date) {
    (year.first_day(), year.last_day())
}

/// The header line of the payer: name, code, status, KVED.
fn payer_line(ctx: &ReadCtx<'_>, org: &Id, t: &Timeline, year: Year) -> Result<String> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let data = item.data_draft::<OrganizationData>().strict()?;
    // saturate: a blank text field of a draft prints blank, to be filled in by hand
    let edrpou = data.edrpou.unwrap_or_default();
    // The caption of the code depends on the kind of the card: a ФОП has no ЄДРПОУ.
    let code_label = engine::print::PartyCode::of_organization(
        engine::core_catalogs::OrgKind::of(&item)?,
        &edrpou,
    )
    .label();
    let (from, to) = year_range(year);
    let status = match t.periods(from, to).last() {
        Some((_, _, s)) => s.label_on(ctx, to)?,
        None => "не є платником єдиного податку (немає документа «Податковий статус»)".into(),
    };
    let mut line = format!(
        "{}, {code_label} {}; {status}; {year} рік",
        // saturate: a blank text field of a draft prints blank, to be filled in by hand
        match data.full_name.unwrap_or_default() {
            n if n.is_empty() => item.name.clone(),
            n => n,
        },
        edrpou
    );
    if let Some((_, _, s)) = t.periods(from, to).last() {
        let mut kveds = Vec::new();
        for (id, main) in &s.kveds {
            let k = ctx.catalog_item(&id.id())?;
            kveds.push(if *main {
                format!("{} (основний)", k.code)
            } else {
                k.code.clone()
            });
        }
        if !kveds.is_empty() {
            line.push_str(&format!("; КВЕД {}", kveds.join(", ")));
        }
    }
    Ok(line)
}
