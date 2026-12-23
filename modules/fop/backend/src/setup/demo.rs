//! The part of the demo template `demo_fop3` written by the module (`engine::demo`): the tax status
//! of the year, the proprietor's taxes of every quarter (left due for the cash module) and the
//! quarterly declarations (the timeline is in `mod-demo/src/templates/fop3.rs`). The monthly parts
//! span several years: in a volume database every year has its quarters, and the fourth quarter of
//! a year is settled and declared in the next one.

use crate::model::taxes::FopTax;
use engine::demo::{Demo, DemoPart, TaxDue};
use engine::prelude::*;
use engine::typed::{Kind, Ref, TypedRow};

use crate::documents::fop_declaration::{DeclarationHeader, FopDeclaration};
use crate::documents::fop_tax_status::TaxStatusHeader;
use crate::domain::decl_period::DeclPeriod;
use engine::tax_profile::status_doc::TaxStatus;

const T: &str = "demo_fop3";

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(DemoPart::setup(T, 10, "Податковий статус року", tax_status))
        .demo(
            DemoPart::month(
                T,
                90,
                "Податки ФОП за попередній квартал до сплати",
                quarter_taxes,
            )
            .multi_year(),
        )
        .demo(DemoPart::month(T, 110, "Декларація за квартал", declaration).multi_year());
}

/// The tax status of the year: group 3, 5 %, not a VAT payer, КВЕД 62.01. It stays in force in the
/// later years of a volume database (a status changes only by a new document).
fn tax_status(demo: &mut Demo<'_, '_>) -> Result<()> {
    let kved = demo.by_code(engine::core_catalogs::KVED, "62.01")?;
    let date = demo.date(1, 1)?;
    let (mut header, tables) = crate::setup::status_body(Ref::new(kved));
    if let Value::Object(h) = &mut header {
        crate::documents::put_flag(h, TaxStatusHeader::F.vat_payer, false);
    }
    demo.post_new(TaxStatus::CODE, date, header, tables)?;
    Ok(())
}

/// Whether the month is in a year after the story year (only in a volume database): the fourth
/// quarter of the previous year is settled in it.
fn later_year(demo: &Demo<'_, '_>) -> bool {
    demo.year > demo.story_year()
}

/// The proprietor's taxes of the previous quarter, paid on the 15th: ЄСВ for oneself is due by the
/// 20th of the next month (ч. 8 ст. 9 Закону № 2464-VI), ЄП and ВЗ within 10 days after the 40-day
/// filing deadline (п. 295.3 ПКУ). The fourth quarter of a year is settled in January (ЄСВ) and
/// February (ЄП, ВЗ) of the next one, so this happens only from the second year of a volume
/// database (the story's opening has no taxes of the quarter before it).
fn quarter_taxes(demo: &mut Demo<'_, '_>) -> Result<()> {
    let month = demo.month;
    let now = demo.running_period()?;
    let bank = demo.r("bank.current")?;
    let d15 = demo.day(15)?;
    // The previous program settled a quarter that ended before accounting started (in a database
    // that starts on 1 July, the second quarter; `Demo::opening_day`).
    let opening = demo.opening_day()?;
    if (matches!(month, 4 | 7 | 10) || (month == 1 && later_year(demo)))
        && now.prev().last_day() > opening
    {
        let quarter_esv = accrued(demo, FopTax::EsvSelf, now.prev())?;
        let t = demo.predefined(FopTax::EsvSelf.predefined())?;
        demo.owe(TaxDue::new(d15, bank, t, quarter_esv)?);
    }
    if (matches!(month, 5 | 8 | 11) || (month == 2 && later_year(demo)))
        && now.add_months(-2).last_day() > opening
    {
        for tax in [FopTax::SingleTaxFop, FopTax::MilitaryLevyFop] {
            let due = accrued(demo, tax, now.add_months(-2))?;
            let t = demo.predefined(tax.predefined())?;
            demo.owe(TaxDue::new(d15, bank, t, due)?);
        }
    }
    Ok(())
}

/// Credit turnover of the account in the card of tax `code`, as posted by the closing of the
/// quarter that ends with `quarter_end` (the accrual of the closing steps 64–66).
fn accrued(demo: &mut Demo<'_, '_>, tax: FopTax, quarter_end: Period) -> Result<Amount> {
    let from = quarter_end.add_months(-2).first_day();
    let to = quarter_end.last_day();
    let tax = engine::core_catalogs::require_tax_settlement(&demo.ctx.read(), tax.code())?;
    let rows = demo.ctx.read().account_turnovers(
        &demo.org,
        &AccountQuery::new(tax.account()).sub(0, tax.id()),
        from,
        to,
    )?;
    Ok(rows.iter().map(|r| r.cr).sum())
}

/// The quarterly declarations, filed before the deadline (40 days, п. 49.18.2 ПКУ): those for the
/// first three quarters in May, August and November, and the annual declaration for the previous
/// year in February (from the second year of a volume database).
fn declaration(demo: &mut Demo<'_, '_>) -> Result<()> {
    let (month, year) = (demo.month, demo.year);
    let filed = match month {
        2 if later_year(demo) => Some((year - 1, DeclPeriod::Year)),
        5 => Some((year, DeclPeriod::Q1)),
        8 => Some((year, DeclPeriod::H1)),
        11 => Some((year, DeclPeriod::M9)),
        _ => None,
    };
    // The previous program filed the declaration for a period that ended before accounting started
    // (in a database that starts on 1 July, the half-year).
    let before_start = demo.prev_period()?.prev().last_day() <= demo.opening_day()?;
    if let Some((of, period)) = filed
        && !before_start
    {
        let on = demo.day(5)?;
        let f = DeclarationHeader::F;
        let mut h = Row::new();
        h.write(f.year, i64::from(of));
        h.write(f.period_type, period);
        let doc = demo.post_new(
            FopDeclaration::CODE,
            on,
            Value::Object(h),
            Value::Object(Row::new()),
        )?;
        // Marks the document as filed in the journal of submissions, with its receipt.
        let year_of = kernel::Year::new(of).map_err(|e| Error::internal(e.to_string()))?;
        let report_period = period
            .tax_period(year_of)
            .map(regforms::ReportPeriod::from)
            .ok_or_else(|| {
                Error::internal(format!("декларація за {of} рік: період поза календарем"))
            })?;
        let id = doc["id"]
            .as_str()
            .ok_or_else(|| Error::internal("демо: проведена декларація без ідентифікатора"))
            .and_then(|s| Id::parse(s).map_err(|e| Error::internal(e.to_string())))?;
        let form = doc["header"]["form"]
            .as_str()
            .ok_or_else(|| Error::internal("демо: проведена декларація без форми"))?
            .to_string();
        let receipt = format!("91{month:02}{year:04}01");
        regforms::filing::mark_all(
            demo.ctx,
            &[regforms::filing::Mark {
                org: demo.org,
                form: &form,
                period: report_period,
                key: None,
                doc: Some(id),
                state: regforms::DocState::Original,
                filed_on: on,
                receipt: Some(&receipt),
            }],
        )?;
    }
    Ok(())
}
