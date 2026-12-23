//! The XML of a legal entity's declarations, as a single tax payer of the 3rd group, for periods
//! before 2025 by the official XSD of the DPS (the archive of all the schemas `xsd_all.arj` of
//! tax.gov.ua, `engine/crates/regforms/xsd/README.md`):
//!
//! * **J0103507**: наказ Мінфіну № 578 as amended by наказ № 369 від 17.03.2017 (periods from 2021
//!   to the 9 months of 2022: the edition of the norm `fop.legal_declaration_form` by the last day
//!   of the period). Rows 01–10 are in the columns 3 % / 5 % (the form of the order,
//!   zakon.rada.gov.ua f445117n40.xls): 01 is the income, 02 over the limit, 03 not in money, 04
//!   from kinds of activity without the right, 05 = 01 + 02 + 03 + 04, 06 = 01 × С, 07 = (02 +
//!   03 + 04) × С × 2, 08 = 06 + 07, 09 the tax of the previous period, 10 = 08 − 09; rows 11–17 are the
//!   correction of an error (a clarifying declaration);
//! * **J0103508**: the edition of the order № 394 of 24.11.2022 with the changes of the order № 438
//!   (periods from the year 2022 to the year 2024): rows 01–10 are the same (the form
//!   f445117n49.docx), 11 is the minimum tax liability of the agricultural land (the annex, the
//!   annual declaration), 12 = 10 + 11; rows 13–19 are the correction;
//! * **J0103203**: the monthly declaration of the 2 % regime (наказ Мінфіну від 26.04.2022 № 124,
//!   the form f516675n17.docx, read; п. 9 підрозд. 8 розд. XX ПКУ, 04.2022– 07.2023): 01 is the
//!   income of the month, 02 = 01 × 2 %, 03 the minimum tax liability (the annual one), 04 = 02 +
//!   03; rows 05–08 are the correction.
//!
//! The rows are those of the computed declaration (the columns of J0103509 have the same rows
//! 01–12). Clarifying declarations of these editions and the annex of the minimum tax liability are
//! not produced (`engine/docs/help/16-fop.md`, «Обмеження»): filling rejects them with the reason.

use engine::calendar::FilingPeriod;
use engine::prelude::*;
use regforms::forms::{
    Dec2, Int, J0103203, J0103507, J0103507Required, J0103508, J0103508Required,
};
use regforms::{Check, DocState, FillRequest, Filled, FormPackage, TaxPeriodKind, Term};

use super::common::{decl_period, ensure_single_tax};
use crate::model::declaration_rows::legal;
use crate::queries::declaration;

/// The form of the edition of the order № 369.
pub const FORM_369: &str = "J0103507";
/// The form of the edition of the order № 394.
pub const FORM_394: &str = "J0103508";
/// The monthly form of the regime of 2 % (the order № 124).
pub const FORM_124: &str = "J0103203";

/// The checks of the rows 05–10 of both quarterly editions, by column.
fn row_checks(mut p: FormPackage, with_row_12: bool) -> FormPackage {
    for g in ["G3", "G4"] {
        let col = if g == "G3" {
            "графа 3"
        } else {
            "графа 4"
        };
        let mut checks = vec![
            (
                format!("R005{g} = R001{g} + R002{g} + R003{g} + R004{g}"),
                format!("Рядок 5 = рядки 1 + 2 + 3 + 4 ({col})"),
            ),
            (
                format!("R008{g} = R006{g} + R007{g}"),
                format!("Рядок 8 = рядки 6 + 7 ({col})"),
            ),
            (
                format!("R010{g} = R008{g} - R009{g}"),
                format!("Рядок 10 = рядок 8 − рядок 9 ({col})"),
            ),
        ];
        if with_row_12 {
            checks.push((
                format!("R012{g} = R010{g} + R011{g}"),
                format!("Рядок 12 = рядки 10 + 11 ({col})"),
            ));
        }
        for (expr, text) in checks {
            p = p.check(Check::new(&expr, &text));
        }
    }
    p
}

/// The package of the edition of the order № 369.
pub fn package_369() -> FormPackage {
    let p = FormPackage::new(FORM_369).own_calendar()
        .title("Податкова декларація платника єдиного податку третьої групи (юридичної особи) — ред. наказу № 369")
        .norm("наказ Мінфіну від 19.06.2015 № 578 зі змінами, внесеними наказом від 17.03.2017 № 369; п. 296.3 ПКУ — щокварталу, 40 днів після кварталу")
        .from_year_start(&[
            TaxPeriodKind::Quarter,
            TaxPeriodKind::HalfYear,
            TaxPeriodKind::NineMonths,
            TaxPeriodKind::Year,
        ], regforms::PreStart::Include /* the income before the start of accounting comes from «Вступні дані єдиного податку» */)
        .valid_from(kernel::period!(2021, 3))
        .valid_to(kernel::period!(2022, 9))
        // Under п. 296.3 ПКУ group 3 payers file within the deadlines of a quarterly period, for
        // the year too (пп. 49.18.2 ПКУ, the core norm `tax_filing_days_quarter`), not those of an
        // annual one.
        .deadline(
            &[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::NineMonths,
                TaxPeriodKind::Year,
            ],
            Term::FilingDays(FilingPeriod::Quarter),
            "",
        );
    row_checks(p, false)
}

/// The package of the edition of the order № 394.
pub fn package_394() -> FormPackage {
    let p = FormPackage::new(FORM_394).own_calendar()
        .title("Податкова декларація платника єдиного податку третьої групи (юридичної особи) — ред. наказу № 394")
        .norm("наказ Мінфіну від 19.06.2015 № 578 у ред. наказу від 24.11.2022 № 394 зі змінами, внесеними наказом № 438; п. 296.3 ПКУ — щокварталу, 40 днів після кварталу")
        .from_year_start(&[
            TaxPeriodKind::Quarter,
            TaxPeriodKind::HalfYear,
            TaxPeriodKind::NineMonths,
            TaxPeriodKind::Year,
        ], regforms::PreStart::Include /* the income before the start of accounting comes from «Вступні дані єдиного податку» */)
        .valid_from(kernel::period!(2022, 12))
        .valid_to(kernel::period!(2024, 12))
        // Under п. 296.3 ПКУ group 3 payers file within the deadlines of a quarterly period, for
        // the year too (пп. 49.18.2 ПКУ, the core norm `tax_filing_days_quarter`), not those of an
        // annual one.
        .deadline(
            &[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::NineMonths,
                TaxPeriodKind::Year,
            ],
            Term::FilingDays(FilingPeriod::Quarter),
            "",
        );
    row_checks(p, true)
}

/// The package of the monthly declaration of the regime of 2 %.
pub fn package_124() -> FormPackage {
    FormPackage::new(FORM_124).own_calendar()
        .title("Податкова декларація платника єдиного податку третьої групи за ставкою 2 % (місячна)")
        .norm("наказ Мінфіну від 26.04.2022 № 124; п. 9 підрозд. 8 розд. XX ПКУ: податковий період — місяць, декларація — протягом 20 днів після місяця (пп. 9.7)")
        .periods(&[regforms::InYear::Month])
        .valid_from(kernel::period!(2022, 4))
        .valid_to(kernel::period!(2023, 7))
        // Under пп. 9.7 п. 9 підрозд. 8 розд. XX ПКУ the deadline is 20 calendar days after the
        // month, the general rule of a monthly period (пп. 49.18.1 ПКУ, the core norm
        // `tax_filing_days_month`).
        .check(Check::new(
            "R004G3 = R002G3 + R003G3",
            "Рядок 4 = рядки 2 + 3",
        ))
}

/// A clarifying declaration of the editions before 2025 is not made.
fn refuse_clarifying(req: &FillRequest, form: &str) -> Result<()> {
    if req.state == DocState::Clarifying {
        return Err(Error::business(format!(
            "Уточнюючу декларацію за формою {form} (редакція до 2025 року) програма не формує: розділ виправлення помилок (рядки самостійного виправлення, штраф п. 50.1 ПКУ) цієї редакції не підтримується. Подайте звітну нову декларацію або заповніть уточнюючу вручну"
        )));
    }
    Ok(())
}

/// The computed quarterly declaration of a legal entity for the period of the request.
fn legal_declaration(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<declaration::Declaration> {
    let p = decl_period(&req.period).map_err(|m| Error::field("period", m))?;
    let year = req.period.year_of();
    let d = declaration::declaration_for(ctx, &req.org, year, p, false)?;
    if !d.legal {
        return Err(Error::business(
            "Форми J0103507 / J0103508 — декларація юридичної особи — платника єдиного податку третьої групи. Фізична особа — підприємець подає F0103309 (квартальну) або F0103407 (річну)",
        ));
    }
    ensure_single_tax(ctx, &req.org, year, p)?;
    Ok(d)
}

/// The main kind of activity of the declaration (розд. I).
fn main_kved(d: &declaration::Declaration) -> Option<String> {
    d.kveds
        .iter()
        .find(|(_, _, m)| *m)
        .or(d.kveds.first())
        .map(|(code, _, _)| code.clone())
}

fn fill_369(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    refuse_clarifying(req, FORM_369)?;
    let d = legal_declaration(ctx, req)?;
    let n = super::j0103509::number_in_year(ctx, FORM_369, &req.org, req.period.year_of())?;
    let mut f = J0103507::new(J0103507Required { HNY: Int::from(n) });
    f.HKVED = main_kved(&d);
    let slots = [
        (legal::R01, (&mut f.R001G3, &mut f.R001G4)),
        (legal::R02, (&mut f.R002G3, &mut f.R002G4)),
        (legal::R03, (&mut f.R003G3, &mut f.R003G4)),
        (legal::R04, (&mut f.R004G3, &mut f.R004G4)),
        (legal::R05, (&mut f.R005G3, &mut f.R005G4)),
        (legal::R06, (&mut f.R006G3, &mut f.R006G4)),
        (legal::R07, (&mut f.R007G3, &mut f.R007G4)),
        (legal::R08, (&mut f.R008G3, &mut f.R008G4)),
        (legal::R09, (&mut f.R009G3, &mut f.R009G4)),
        (legal::R10, (&mut f.R010G3, &mut f.R010G4)),
    ];
    for (line, (g3, g4)) in slots {
        let (a, b) = d.columns.get(&line);
        *g3 = Some(Dec2::from(a));
        *g4 = Some(Dec2::from(b));
    }
    Ok(Filled::new(f))
}

fn fill_394(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    refuse_clarifying(req, FORM_394)?;
    let d = legal_declaration(ctx, req)?;
    let n = super::j0103509::number_in_year(ctx, FORM_394, &req.org, req.period.year_of())?;
    let mut f = J0103508::new(J0103508Required { HNY: Int::from(n) });
    f.HKVED = main_kved(&d);
    let slots = [
        (legal::R01, (&mut f.R001G3, &mut f.R001G4)),
        (legal::R02, (&mut f.R002G3, &mut f.R002G4)),
        (legal::R03, (&mut f.R003G3, &mut f.R003G4)),
        (legal::R04, (&mut f.R004G3, &mut f.R004G4)),
        (legal::R05, (&mut f.R005G3, &mut f.R005G4)),
        (legal::R06, (&mut f.R006G3, &mut f.R006G4)),
        (legal::R07, (&mut f.R007G3, &mut f.R007G4)),
        (legal::R08, (&mut f.R008G3, &mut f.R008G4)),
        (legal::R09, (&mut f.R009G3, &mut f.R009G4)),
        (legal::R10, (&mut f.R010G3, &mut f.R010G4)),
        (legal::R11, (&mut f.R011G3, &mut f.R011G4)),
        (legal::R12, (&mut f.R012G3, &mut f.R012G4)),
    ];
    for (line, (g3, g4)) in slots {
        let (a, b) = d.columns.get(&line);
        *g3 = Some(Dec2::from(a));
        *g4 = Some(Dec2::from(b));
    }
    Ok(Filled::new(f))
}

fn fill_124(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    refuse_clarifying(req, FORM_124)?;
    let m = declaration::martial_declaration(ctx, &req.org, req.period.end())?;
    if !m.legal {
        return Err(Error::business(
            "Форма J0103203 — декларація юридичної особи; фізична особа — підприємець на ставці 2 % подає F0103203",
        ));
    }
    let row = |code: &str| match m.rows.get(code) {
        Some(v) => *v,
        // The monthly declaration always has rows 01 and 02.
        None => Amount::ZERO,
    };
    let tax = row("02");
    let f = J0103203 {
        R001G3: Some(Dec2::from(row("01"))),
        R002G3: Some(Dec2::from(tax)),
        // Row 03, the minimum tax liability (the annex, annual), is not produced.
        R004G3: Some(Dec2::from(tax)),
        ..Default::default()
    };
    Ok(Filled::new(f))
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        super::filed_by_single_tax_payers(package_369()),
        fill_369,
    ));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        super::filed_by_single_tax_payers(package_394()),
        fill_394,
    ));
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        super::filed_by_single_tax_payers(package_124()),
        fill_124,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_match_the_xsd() {
        for p in [package_369(), package_394(), package_124()] {
            assert!(p.problems().is_empty(), "{}: {:#?}", p.code, p.problems());
        }
    }
}
