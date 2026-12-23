//! The XML of the declaration of a single tax payer of the 3rd group that is a legal entity,
//! J0103509, by the official XSD (наказ Мінфіну від 19.06.2015 № 578 у ред. наказу від 31.01.2025
//! № 57; реєстр електронних форм ДПС, ред. 01.10.2026: quarterly, within 40 days after the quarter,
//! п. 296.3 ПКУ, пп. 49.18.2 ПКУ).
//!
//! The rows come from the same computed declaration as the preview report, the document «Декларація
//! платника єдиного податку (юрособа)» and its print form. The XML gives each row by its two
//! columns, графа 3 (ставка 3 %) and графа 4 (ставка 5 %), which the declaration computes
//! ([`crate::domain::declaration::legal_columns`]); the print form shows their sum. The annex
//! J0135709 (мінімальне податкове зобов'язання, row 11) is filed only by owners and tenants of
//! agricultural land (п. 297¹ ПКУ) and is not produced.

use engine::calendar::FilingPeriod;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use kernel::FormLine;
use kernel::Rounding;
use kernel::Year;
use regforms::forms::{Dec2, Int, J0103509, J0103509Required};
use regforms::{
    Check, DocState, FieldSpec, FillRequest, Filled, FormPackage, LineTag, TableSpec,
    TaxPeriodKind, Term,
};

use super::common::{decl_period, ensure_single_tax, filed_rows};
use crate::documents::LEGAL_DECLARATION;
use crate::domain::decl_period::DeclPeriod;
use crate::domain::declaration::{COLUMN_ROWS, Columns, DeclRows, Meaning, split_columns};
use crate::model::declaration_rows::{LEGAL_ROWS, LegalDeclarationForm, legal};
use crate::queries::declaration::{self, Declaration, PrevSource};

pub const FORM: &str = "J0103509";

/// The two columns (графа 3, графа 4) of a line in the structure of the form, for the lines filed
/// by columns ([`COLUMN_ROWS`]).
type Slots<'a> = (&'a mut Option<Dec2>, &'a mut Option<Dec2>);

fn column_slots(f: &mut J0103509) -> [(FormLine<LegalDeclarationForm>, Slots<'_>); 14] {
    [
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
        // R012G3 / R012G4 are required fields of the form, set by `new`.
        (legal::R19, (&mut f.R019G3, &mut f.R019G4)),
        (legal::R20, (&mut f.R020G3, &mut f.R020G4)),
        (legal::R21, (&mut f.R021G3, &mut f.R021G4)),
    ]
}

/// The XSD tags of a line of the form: the rows of розд. II, III and V by графа 3 (3 %) and графа 4
/// (5 %), the rows 13–18 of розд. IV as one sum (графа 3, as the XSD has no графа 4).
fn legal_tags(line: &FormLine<LegalDeclarationForm>) -> Vec<LineTag> {
    let n = line.as_str();
    let tag = |g: &str| format!("R0{n}G{g}");
    let by_graphs =
        regforms::forms::fields(FORM).is_some_and(|f| f.iter().any(|d| d.tag == tag("4")));
    if by_graphs {
        vec![LineTag::at(tag("3"), "3"), LineTag::at(tag("4"), "4")]
    } else {
        vec![LineTag::single(tag("3"))]
    }
}

/// The description of form J0103509: the rows from the module's catalog of lines ([`LEGAL_ROWS`])
/// by their графи, the fields of розд. I that chekchek does not fill from the card, and the table
/// of the addition, word for word as the form prints them (наказ № 578 у ред. № 57,
/// f445117n52.pdf).
fn describe(p: FormPackage) -> FormPackage {
    const CORRECTED: &str = "Податковий (звітний) період, що уточнюється";
    let header = [
        ("HNY", "Порядковий номер", "Порядковий № за рік".to_string()),
        ("HD", "1", "Тип цієї податкової декларації: довідково".to_string()),
        (
            "HNUM_U",
            "1",
            "Реєстраційний номер декларації в контролюючому органі, яка уточнюється".to_string(),
        ),
        ("H1KVP", "3", format!("{CORRECTED}: I квартал")),
        ("HHYP", "3", format!("{CORRECTED}: півріччя")),
        ("H3KVP", "3", format!("{CORRECTED}: три квартали")),
        ("HYP", "3", format!("{CORRECTED}: рік")),
        ("HZYP", "3", format!("{CORRECTED}: 20__ року")),
        ("HINTURB", "4", "Платник податку: міжміський код".to_string()),
        ("HFAX", "4", "Платник податку: номер факсу".to_string()),
        (
            "HD1",
            "Додаток",
            "Додаток «Розрахунок загального мінімального податкового зобов'язання за податковий (звітний) рік»".to_string(),
        ),
    ];
    header
        .iter()
        .fold(
            p.lines_from(FORM, LEGAL_ROWS, legal_tags)
                .graphs(FORM, &[("3", "3 %"), ("4", "5 %")]),
            |p, (tag, line, label)| p.field(FieldSpec::new(tag, line, label)),
        )
        .table(
            TableSpec::new("Доповнення", "Доповнення до податкової декларації").columns(&[(
                "T1RXXXXG2S",
                "2",
                "Зміст доповнення",
            )]),
        )
}

/// The package of the form.
pub fn package() -> FormPackage {
    let mut p = FormPackage::new(FORM).own_calendar()
        .title("Податкова декларація платника єдиного податку третьої групи (юридичної особи)")
        .norm("наказ Мінфіну від 19.06.2015 № 578 у ред. наказу від 31.01.2025 № 57; п. 296.3 ПКУ — щокварталу, 40 днів після кварталу")
        .from_year_start(&[
            TaxPeriodKind::Quarter,
            TaxPeriodKind::HalfYear,
            TaxPeriodKind::NineMonths,
            TaxPeriodKind::Year,
        ], regforms::PreStart::Include /* the income before the start of accounting comes from «Вступні дані єдиного податку» */)
        .valid_from(kernel::period!(2025, 3))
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
    for g in ["G3", "G4"] {
        let (rate, double) = if g == "G3" {
            ("0.03", "0.06")
        } else {
            ("0.05", "0.10")
        };
        let col = if g == "G3" {
            "графа 3"
        } else {
            "графа 4"
        };
        for (expr, text) in [
            (
                format!("R005{g} = R001{g} + R002{g} + R003{g} + R004{g}"),
                format!("Рядок 5 = рядки 1 + 2 + 3 + 4 ({col})"),
            ),
            (
                format!("R006{g} = round(R001{g} * {rate}, 2)"),
                format!("Рядок 6 = рядок 1 × ставка ({col})"),
            ),
            (
                format!("R007{g} = round((R002{g} + R003{g} + R004{g}) * {double}, 2)"),
                format!("Рядок 7 = (рядки 2 + 3 + 4) × ставка × 2 ({col}, п. 293.5 ПКУ)"),
            ),
            (
                format!("R008{g} = R006{g} + R007{g}"),
                format!("Рядок 8 = рядки 6 + 7 ({col})"),
            ),
            (
                format!("R010{g} = R008{g} - R009{g}"),
                format!("Рядок 10 = рядок 8 − рядок 9 ({col})"),
            ),
            (
                format!("R012{g} = R010{g} + R011{g}"),
                format!("Рядок 12 = рядки 10 + 11 ({col})"),
            ),
            (
                format!("R019{g} = round(R005{g} * 0.01, 2)"),
                format!("Рядок 19 = рядок 5 × 1 % ({col})"),
            ),
            (
                format!("R021{g} = R019{g} - R020{g}"),
                format!("Рядок 21 = рядок 19 − рядок 20 ({col})"),
            ),
            (
                format!("R024{g} = max(0, R023{g} - R022{g})"),
                format!("Рядок 24 = рядок 23 − рядок 22, якщо рядок 23 > рядка 22 ({col})"),
            ),
            (
                format!("R025{g} = max(0, R022{g} - R023{g})"),
                format!("Рядок 25 = рядок 22 − рядок 23, якщо рядок 23 < рядка 22 ({col})"),
            ),
        ] {
            p = p.check(Check::new(&expr, &text));
        }
    }
    describe(p)
        .check(Check::new(
            "R015G3 = max(0, R014G3 - R013G3)",
            "Рядок 15 = рядок 14 − рядок 13, якщо рядок 14 > рядка 13",
        ))
        .check(Check::new(
            "R016G3 = max(0, R013G3 - R014G3)",
            "Рядок 16 = рядок 13 − рядок 14, якщо рядок 13 > рядка 14",
        ))
}

/// The values of the form from a computed declaration. `filed` holds the rows of the filed
/// declaration of the period that a clarifying one corrects; `self_penalty` is the rate of row 17,
/// `None` when the relief of пп. 69.38 підрозд. 10 розд. XX ПКУ is in force on the day of the
/// declaration (the dated norm `tax_self_correction_relief`).
pub fn form_data(
    d: &Declaration,
    req: &FillRequest,
    filed: Option<&DeclRows>,
    self_penalty: Option<kernel::Share>,
    number_in_year: u32,
) -> Filled {
    // «Порядковий № за рік» is numbered consecutively, from the count of declarations of any type
    // filed in the year.
    let payable = d.columns.get(&legal::R12);
    let mut f = J0103509::new(J0103509Required {
        HNY: Int::from(number_in_year),
        // Row 12 is «Підлягає обов'язковому заповненню» (примітка 3 of the form).
        R012G3: Dec2::from(payable.0),
        R012G4: Dec2::from(payable.1),
    });
    // Row 4 of розд. I: the КВЕД is the main activity of the declaration (of the tax status).
    if let Some((code, _, _)) = d.kveds.iter().find(|(_, _, m)| *m).or(d.kveds.first()) {
        f.HKVED = Some(code.clone());
    }
    for (line, (g3, g4)) in column_slots(&mut f) {
        let (a, b) = d.columns.get(&line);
        *g3 = Some(Dec2::from(a));
        *g4 = Some(Dec2::from(b));
    }
    let mut warnings = Vec::new();
    if req.state == DocState::Clarifying
        && let Some(filed) = filed
    {
        // Rows 13–18 of розд. IV (п. 50.1 ПКУ) use the sum of both columns of row 12.
        let (was, now) = (filed.get(Meaning::TaxPayable), d.get(Meaning::TaxPayable));
        let more = (now - was).max_of(Amount::ZERO);
        f.R013G3 = Some(Dec2::from(was));
        f.R014G3 = Some(Dec2::from(now));
        f.R015G3 = Some(Dec2::from(more));
        f.R016G3 = Some(Dec2::from((was - now).max_of(Amount::ZERO)));
        // самоштраф (пп. «а» п. 50.1 ПКУ, норма ядра tax_self_correction_penalty_rate); під час
        // воєнного стану не нараховується (`None`)
        f.R017G3 = Some(Dec2::from(match self_penalty {
            None => Amount::ZERO,
            Some(share) => more.percent(share.as_percent(), Rounding::Kopeck),
        }));
        // Rows 22–25 of розд. V are filled by column. Row 22 is row 21 of the filed declaration
        // (the sum of the columns), split by the columns of the current row 21.
        let now21 = d.columns.get(&legal::R21);
        let five = now21.1 != Amount::ZERO || now21.0 == Amount::ZERO;
        let (was21, assumed) = split_columns(filed.get(Meaning::LevyPayable), now21, five);
        if assumed {
            warnings.push(Notice::new(
                FopNotice::ColumnsSplitAssumed,
                "Рядок 22 (ВЗ за поданою декларацією) розкладено за графами 3 і 4 за поточними даними: у поданій декларації програма зберігає лише суму граф. Перевірте графи",
            ));
        }
        for (was, now, r22, r23, r24, r25) in [
            (
                was21.0,
                now21.0,
                &mut f.R022G3,
                &mut f.R023G3,
                &mut f.R024G3,
                &mut f.R025G3,
            ),
            (
                was21.1,
                now21.1,
                &mut f.R022G4,
                &mut f.R023G4,
                &mut f.R024G4,
                &mut f.R025G4,
            ),
        ] {
            *r22 = Some(Dec2::from(was));
            *r23 = Some(Dec2::from(now));
            *r24 = Some(Dec2::from((now - was).max_of(Amount::ZERO)));
            *r25 = Some(Dec2::from((was - now).max_of(Amount::ZERO)));
        }
        f.HZYP = Some(Int::from(d.year));
        match d.period {
            DeclPeriod::Q1 => f.H1KVP = true,
            DeclPeriod::H1 => f.HHYP = true,
            DeclPeriod::M9 => f.H3KVP = true,
            DeclPeriod::Year => f.HYP = true,
        }
    }
    let mut filled = Filled::new(f);
    for n in warnings {
        filled = filled.notice(n);
    }
    if d.column_split == crate::queries::declaration::ColumnSplit::Assumed {
        filled = filled.notice(Notice::new(
            FopNotice::ColumnsSplitAssumed,
            "Рядки 9 і 20 (нараховане за попередній період) розкладено за графами 3 і 4 за даними обліку: у поданій декларації програма зберігає лише суму граф, і вона відрізняється від розрахованої. Перевірте графи",
        ));
    }
    if d.prev_source == PrevSource::Computed {
        filled = filled.notice(Notice::new(
            FopNotice::PreviousComputed,
            "Рядки 9 і 20 розраховано за даними обліку: поданої декларації за попередній період у програмі немає",
        ));
    }
    filled
}

/// Where the columns do not add up to the rows of the declaration (the print form and the document
/// show the rows). That happens only when a period that ended before the start of accounting takes
/// the values the payer declared in another program (document «Вступні дані єдиного податку»).
fn columns_mismatch(d: &Declaration, columns: &Columns) -> Result<Vec<String>> {
    let rows = d.rows.legal_rows()?;
    Ok(COLUMN_ROWS
        .iter()
        .filter(|line| {
            let (a, b) = columns.get(line);
            a + b != rows.get(line)
        })
        .map(ToString::to_string)
        .collect())
}

/// «Порядковий № за рік» (HNY). The form says: «послідовно наростаючим числом від кількості поданих
/// відповідних декларацій будь-якого типу за рік». The number is the declarations of the year
/// already filed, plus this one. They are the facts of the journal of submissions
/// (`regforms::filing`): the exported files not rejected, the declarations marked filed and those
/// filed before the start of accounting (the opening data), each document once, in any edition of
/// the form (J0103507…J0103509). Whether the DPS counts a clarifying declaration is unverified: the
/// form says «будь-якого типу».
pub(crate) fn number_in_year(ctx: &ReadCtx<'_>, form: &str, org: &Id, year: Year) -> Result<u32> {
    let n = regforms::filing::book(ctx, org)?.filed_in_year(form, year);
    u32::try_from(n + 1)
        .map_err(|_| Error::internal(format!("забагато декларацій {form} за рік: {n}")))
}

fn fill(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let p = decl_period(&req.period).map_err(|m| Error::field("period", m))?;
    let year = req.period.year_of();
    // The clarifying declaration takes all the data, the reporting one the data as of the period
    // end.
    let d =
        declaration::declaration_for(ctx, &req.org, year, p, req.state == DocState::Clarifying)?;
    if !d.legal {
        return Err(Error::business(
            "Форма J0103509 — декларація юридичної особи — платника єдиного податку третьої групи. Фізична особа — підприємець подає F0103309 (квартальну) або F0103407 (річну, груп 1–2)",
        ));
    }
    ensure_single_tax(ctx, &req.org, year, p)?;
    let filed = filed_rows(ctx, LEGAL_DECLARATION, &req.org, year, p)?;
    let n = number_in_year(ctx, FORM, &req.org, year)?;
    // Under п. 50.1 ПКУ the fine for self-correction is the core norm on the date the clarifying
    // declaration is filed; the relief of пп. 69.38 підрозд. 10 розд. XX ПКУ is taken on the same
    // date (the legislation parameter `tax_self_correction_relief`: from 01.08.2023 until martial
    // law ends).
    let self_penalty =
        if engine::norms::keys::TAX_SELF_CORRECTION_RELIEF.in_force(ctx, req.today)? {
            None
        } else {
            Some(engine::norms::keys::TAX_SELF_CORRECTION_PENALTY_RATE.on(ctx, req.today)?)
        };
    let mut filled = form_data(&d, req, filed.as_ref(), self_penalty, n);
    let bad = columns_mismatch(&d, &d.columns)?;
    if !bad.is_empty() {
        filled = filled.error_text(format!(
            "Графи 3 і 4 рядків {} не дорівнюють рядкам декларації: за період, що закінчився до початку обліку в програмі, декларацію подано іншою програмою (документ «Вступні дані єдиного податку»)",
            bad.join(", ")
        ));
    }
    if let Some(n) = crate::queries::opening::missing_warning(ctx, &req.org, year)? {
        filled = filled.notice(n);
    }
    Ok(filled)
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        super::filed_by_single_tax_payers(package()),
        fill,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_matches_the_xsd() {
        let p = package();
        assert!(p.problems().is_empty(), "{:#?}", p.problems());
    }
}
