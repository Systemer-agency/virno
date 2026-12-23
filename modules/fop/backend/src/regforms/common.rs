//! What the declaration forms share: the reporting period of a request, the rows of the filed
//! declaration that a clarifying one corrects, and the body of the form of a FOP (F0103309 and
//! F0103407 are one form of наказ № 578 у ред. № 57; the XSD differ only in the period marks and
//! the flag 8.2).

use chrono::Datelike;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use kernel::{FormLine, Percent, Year, dates};
use regforms::{
    Check, FieldSpec, Filled, FormData, FormPackage, LineTag, TableSpec, TaxPeriodKind,
};

use crate::documents::fop_declaration::{is_filed, period_of, rows_of};
use crate::domain::decl_period::DeclPeriod;
use crate::domain::declaration::DeclRows;
use crate::model::declaration_rows::{FopDeclarationForm, ROWS};
use crate::model::rates::EsvRates;
use crate::model::status::{Group, Timeline};
use crate::queries::declaration::{Declaration, PrevSource};

/// The insured person category code of a ФОП single tax payer in annex 1 (R081G1): «6», фізична
/// особа – підприємець на спрощеній системі оподаткування (наказ № 578 у ред. № 57, додаток 1,
/// п. 8.1, примітка 11). In the XSD F0134107 / F0133109 it is of type DGI2inom (1–99).
pub const ESV_CATEGORY: u32 = 6;

/// The cumulative period of the declaration (п. 294.1, 296.7 ПКУ).
pub fn decl_period(p: &regforms::ReportPeriod) -> std::result::Result<DeclPeriod, String> {
    match p.kind() {
        TaxPeriodKind::Quarter if p.quarter_number() == Some(1) => Ok(DeclPeriod::Q1),
        TaxPeriodKind::HalfYear => Ok(DeclPeriod::H1),
        TaxPeriodKind::NineMonths => Ok(DeclPeriod::M9),
        TaxPeriodKind::Year => Ok(DeclPeriod::Year),
        TaxPeriodKind::Month | TaxPeriodKind::Quarter => Err("Декларація складається наростаючим підсумком з початку року (п. 294.1, 296.7 ПКУ): оберіть I квартал, півріччя, три квартали або рік".to_string()),
    }
}

/// Checks that the organization paid the single tax on some day of the year up to the end of the
/// period, as a single tax declaration is filed only for the periods of the simplified system
/// (п. 296.1 ПКУ). A payer on the general system is rejected, so the form is not offered as «не
/// подано».
pub fn ensure_single_tax(ctx: &ReadCtx<'_>, org: &Id, year: Year, p: DeclPeriod) -> Result<()> {
    let timeline = crate::model::status::Timeline::load(ctx, org)?;
    let from = crate::domain::calendar::jan1(year);
    if timeline
        .periods(from, p.end(year))
        .iter()
        .any(|(_, _, s)| s.is_single())
    {
        return Ok(());
    }
    Err(Error::business(format!(
        "За {} організація не була платником єдиного податку (документ «Податковий статус»): декларація платника ЄП не подається (п. 296.1 ПКУ)",
        p.label_of(year)
    )))
}

/// Rows of the latest filed declaration document of the period (for a clarifying one).
pub fn filed_rows(
    ctx: &ReadCtx<'_>,
    doc_type: &str,
    org: &Id,
    year: Year,
    p: DeclPeriod,
) -> Result<Option<DeclRows>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![doc_type.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut found = None;
    for d in docs {
        if let Some(doc) = ctx.document_opt(&d.id)?
            && is_filed(ctx, &doc)?
            && period_of(&doc)? == Some((i64::from(year.get()), p))
            && doc.date.year() >= year.get()
        {
            found = Some(rows_of(&doc)?);
        }
    }
    Ok(found)
}

/// The body that the two FOP forms share (F0103309 and F0103407 are one form of наказ № 578 у ред.
/// № 57; the XSD differ only in the period marks and the flag 8.2, so the structures are two types
/// with the same fields): the rows, КВЕД, the advances of groups 1–2, the months of row 22, the
/// termination 8.1, the rows of a clarifying declaration against the filed one (`filed`), the year
/// of the period corrected and the flag of annex 1. The flag 8.2 and the marks of the period
/// corrected depend on the form.
macro_rules! fop_body {
    ($f:ident, $d:expr, $req:expr, $filed:expr) => {{
        let d: &$crate::queries::declaration::Declaration = $d;
        let rows = d.rows.fop_rows()?;
        let row = |l: &kernel::FormLine<$crate::model::declaration_rows::FopDeclarationForm>| {
            Some(regforms::forms::Dec2::from(rows.get(l)))
        };
        for (n, (code, name, _)) in (1u32..).zip(&d.kveds) {
            $f.T1RXXXXG1S.set(n, code.as_str());
            $f.T1RXXXXG2S.set(n, name.as_str());
        }
        // розд. II / III: щомісячні авансові внески ЄП 1 / 2 групи за кварталами (графи 1–4)
        for a in &d.advances {
            let quarters = if a.group == 1 {
                [&mut $f.R02G1, &mut $f.R02G2, &mut $f.R02G3, &mut $f.R02G4]
            } else {
                [&mut $f.R03G1, &mut $f.R03G2, &mut $f.R03G3, &mut $f.R03G4]
            };
            if let Some(slot) = (1u32..)
                .zip(quarters)
                .find_map(|(q, slot)| (q == a.quarter).then_some(slot))
            {
                *slot = Some(regforms::forms::Dec2::from(a.amount));
            }
        }
        {
            use $crate::model::declaration_rows::fop;
            $f.R001G3 = row(&fop::R01);
            $f.R002G3 = row(&fop::R02);
            $f.R003G3 = row(&fop::R03);
            $f.R004G3 = row(&fop::R04);
            $f.R005G3 = row(&fop::R05);
            $f.R006G3 = row(&fop::R06);
            $f.R007G3 = row(&fop::R07);
            $f.R008G3 = row(&fop::R08);
            $f.R009G3 = row(&fop::R09);
            $f.R010G3 = row(&fop::R10);
            $f.R011G3 = row(&fop::R11);
            $f.R012G3 = row(&fop::R12);
            $f.R013G3 = row(&fop::R13);
            $f.R0141G3 = row(&fop::R14_1);
            $f.R0142G3 = row(&fop::R14_2);
            // R014G3 is a required field of the form (примітка 7), set by `new`.
            $f.R021G3 = row(&fop::R21);
            $f.R022G3 = row(&fop::R22);
            $f.R023G3 = row(&fop::R23);
            $f.R024G3 = row(&fop::R24);
            $f.R025G3 = row(&fop::R25);
        }
        let months = [
            &mut $f.R08G1,
            &mut $f.R08G2,
            &mut $f.R08G3,
            &mut $f.R08G4,
            &mut $f.R08G5,
            &mut $f.R08G6,
            &mut $f.R08G7,
            &mut $f.R08G8,
            &mut $f.R08G9,
            &mut $f.R08G10,
            &mut $f.R08G11,
            &mut $f.R08G12,
        ];
        for (m, slot) in (1u32..).zip(months) {
            *slot = d.ml_months.contains(&m);
        }
        $f.M081 = d.termination;
        let filed: Option<&$crate::domain::declaration::DeclRows> = $filed;
        let clarifying = match filed {
            Some(f) if $req.state == regforms::DocState::Clarifying => Some(f),
            Some(_) | None => None,
        };
        if let Some(f) = clarifying {
            use $crate::domain::declaration::Meaning;
            // Rows 15–18, 26–29 against the filed declaration (п. 50.1 ПКУ).
            let dec = |a: Amount| Some(regforms::forms::Dec2::from(a));
            let (was, now) = (f.get(Meaning::TaxPayable), d.get(Meaning::TaxPayable));
            $f.R015G3 = dec(was);
            $f.R016G3 = dec(now);
            $f.R017G3 = dec((now - was).max_of(Amount::ZERO));
            $f.R018G3 = dec((was - now).max_of(Amount::ZERO));
            let (was, now) = (f.get(Meaning::LevyPayable), d.get(Meaning::LevyPayable));
            $f.R026G3 = dec(was);
            $f.R027G3 = dec(now);
            $f.R028G3 = dec((now - was).max_of(Amount::ZERO));
            $f.R029G3 = dec((was - now).max_of(Amount::ZERO));
            $f.HZYP = Some(regforms::forms::Int::from(d.year));
        }
        $f.HD1 = !d.esv.is_empty();
        clarifying.is_some()
    }};
}
pub(crate) use fop_body;

/// The first day on the simplified system of a payer whose status begins with its state
/// registration on `registered` (ПКУ пп. 298.1.2). For groups 1–2 registered after the 1st it is
/// the first day of the next month (абз. 1); for the 3rd group, the day of the registration
/// (абз. 2, without VAT). A payer of VAT at 3 % is also never a payer before its registration
/// (пп. 4 п. 293.8, п. 183.9 ПКУ, ЗІР 35291), so «з» is never before the registration.
fn single_from_registration(registered: Date, group: Option<Group>) -> Date {
    match group {
        Some(Group::G1 | Group::G2) if registered.day() != 1 => {
            dates::next_day(dates::last_day_of_month(registered))
        }
        Some(_) | None => registered,
    }
}

/// What a FOP's annex 1 (ЄСВ) takes besides the months of the declaration: its п. 8 «Період
/// перебування фізичної особи – підприємця на спрощеній системі оподаткування» and the rate of
/// графа 3 «Розмір єдиного внеску, відсоток» of each month.
pub struct EsvAnnex {
    /// П. 8, комірка «з».
    pub from: Date,
    /// П. 8, комірка «по».
    pub to: Date,
    /// The months of п. 9 (1–12), which are the months of the period of п. 8, with графа 3: the
    /// rate of the contribution set by the law for the month (ч. 5 ст. 8 Закону № 2464-VI: 22 %,
    /// the norm `esv_rate`; примітка 12 до додатка 1: «Зазначається розмір єдиного внеску,
    /// встановлений законом»). A month of the declaration outside п. 8 is not a line of п. 9.
    pub rates: Vec<(u32, Percent)>,
}

/// П. 8 of annex 1 and the rates of графа 3 for the months of ЄСВ `months` (of the computed
/// declaration for the XML, or of the annex of a filed document for its print); `None` if there is
/// no annex (no months).
///
/// П. 8 (ЗІР 41327, категорія 107.01.07, a ДПС position, not a norm; the form itself does not
/// explain the cells, unverified): «з» is the first calendar day of the month of the reporting
/// period from which the payer was on the simplified system, or the date of the state registration
/// when on that day the payer registered as a payer of the 3rd group without VAT; «по» is the last
/// calendar day of the month of the reporting period in which the payer was on the simplified
/// system, or the date of the state registration of the termination. The months of the annex before
/// the start of accounting (the opening data) are months on the simplified system too.
pub fn esv_annex_facts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: Year,
    p: DeclPeriod,
    months: &[kernel::Period],
) -> Result<Option<EsvAnnex>> {
    let Some(first_month) = months.first() else {
        return Ok(None);
    };
    let timeline = Timeline::load(ctx, org)?;
    // A provisional decision: only the last unbroken stretch on the single tax of the period
    // counts, as an earlier one of the year was declared with its own annex 1.
    let Some((run_from, run_to)) =
        timeline.last_single_run(crate::domain::calendar::jan1(year), p.end(year))
    else {
        return Err(Error::business(format!(
            "Додаток 1: за {} організація не була платником єдиного податку (п. 8 «Період перебування на спрощеній системі оподаткування»)",
            p.label_of(year)
        )));
    };
    let first = timeline.on(run_from).map(kernel::OnDate::into_value);
    let mut from = match first {
        Some(s) if s.registration_date == Some(run_from) => {
            single_from_registration(run_from, s.group)
        }
        Some(_) | None => dates::first_day_of_month(run_from),
    };
    // Months before accounting started in chekchek come from the opening data: the stretch begins
    // with the first status, which is the start of accounting, not the state registration on its
    // day. So these months extend the period back, but never before the day the payer became a
    // single tax payer by its registration in the year (пп. 298.1.2 ПКУ: the month of the
    // registration of the groups 1–2 is on the general system).
    if let Some(r) = timeline
        .records
        .first()
        .filter(|r| r.valid_from == run_from && r.registration_date != Some(r.valid_from))
        && first_month.first_day() < r.valid_from
    {
        let floor = match r.registration_date {
            Some(reg) if reg.year() == year.get() => single_from_registration(reg, r.group),
            Some(_) | None => crate::domain::calendar::jan1(year),
        };
        from = from.min(first_month.first_day()).max(floor);
    }
    let terminated = timeline
        .on(run_to)
        .is_some_and(|s| s.value().termination_date == Some(run_to));
    let to = if terminated {
        run_to
    } else {
        dates::last_day_of_month(run_to).min(p.end(year))
    };
    // The lines of п. 9 are the months of the period of п. 8 (примітки 1, 2): the month of the
    // registration of a payer of the groups 1–2 before that period is not on the simplified system.
    let mut rates = Vec::with_capacity(months.len());
    for m in months
        .iter()
        .filter(|m| m.last_day() >= from && m.first_day() <= to)
    {
        rates.push((m.month(), EsvRates::load(ctx, *m)?.rate));
    }
    Ok(Some(EsvAnnex { from, to, rates }))
}

/// Annex 1 (ЄСВ) of a FOP: F0133109 for the quarterly form, F0134107 for the annual one, with the
/// same fields except the period marks. The main kind of activity of the annex is the main class of
/// the declaration's own table of activities (the tax status, the core classifier `kved`); the main
/// class of the organization card fills it (autofill) only when the status names none. Графа 3 of a
/// month is the rate of the contribution ([`EsvAnnex::rates`]); п. 8 is a required field of the
/// structure (the overlay `engine/crates/regforms/xsd/<package>/blank-required.tsv`).
macro_rules! esv_annex {
    ($a:ident, $d:expr, $facts:expr) => {{
        let d: &$crate::queries::declaration::Declaration = $d;
        let facts: &$crate::regforms::common::EsvAnnex = $facts;
        if let Some((code, _, _)) = d.kveds.iter().find(|(_, _, m)| *m).or(d.kveds.first()) {
            $a.HKVED = Some(code.clone());
        }
        let months = [
            (&mut $a.R091G2, &mut $a.R091G3, &mut $a.R091G4),
            (&mut $a.R092G2, &mut $a.R092G3, &mut $a.R092G4),
            (&mut $a.R093G2, &mut $a.R093G3, &mut $a.R093G4),
            (&mut $a.R094G2, &mut $a.R094G3, &mut $a.R094G4),
            (&mut $a.R095G2, &mut $a.R095G3, &mut $a.R095G4),
            (&mut $a.R096G2, &mut $a.R096G3, &mut $a.R096G4),
            (&mut $a.R097G2, &mut $a.R097G3, &mut $a.R097G4),
            (&mut $a.R098G2, &mut $a.R098G3, &mut $a.R098G4),
            (&mut $a.R099G2, &mut $a.R099G3, &mut $a.R099G4),
            (&mut $a.R0910G2, &mut $a.R0910G3, &mut $a.R0910G4),
            (&mut $a.R0911G2, &mut $a.R0911G3, &mut $a.R0911G4),
            (&mut $a.R0912G2, &mut $a.R0912G3, &mut $a.R0912G4),
        ];
        let (mut base, mut esv) = (Amount::ZERO, Amount::ZERO);
        for (m, (g2, g3, g4)) in (1u32..).zip(months) {
            // There are lines of п. 9 only for the months of the period of п. 8.
            let Some((_, rate)) = facts.rates.iter().find(|(month, _)| *month == m) else {
                continue;
            };
            for e in d.esv.iter().filter(|e| e.period.month() == m) {
                *g2 = Some(regforms::forms::Dec2::from(e.base));
                // The value of графа 3, «Розмір єдиного внеску, відсоток» (примітка 12), is 22,00.
                *g3 = Some(regforms::forms::Dec2::exact(rate.value()).ok_or_else(|| {
                    Error::internal(format!("ставка ЄСВ {rate} має більше двох знаків"))
                })?);
                *g4 = Some(regforms::forms::Dec2::from(e.esv));
                base += e.base;
                esv += e.esv;
            }
        }
        $a.R09G2 = Some(regforms::forms::Dec2::from(base));
        $a.R09G4 = Some(regforms::forms::Dec2::from(esv));
    }};
}
pub(crate) use esv_annex;

/// The filled form of a FOP with its annex 1 and the warning on rows 13 and 24.
pub fn fop_filled(main: FormData, annex: Option<FormData>, d: &Declaration) -> Filled {
    let mut filled = Filled::new(main);
    if let Some(a) = annex {
        filled = filled.annex(a);
    }
    if d.prev_source == PrevSource::Computed {
        filled = filled.notice(Notice::new(
            FopNotice::PreviousComputed,
            "Рядки 13 і 24 розраховано за даними обліку: поданої декларації за попередній період у програмі немає",
        ));
    }
    filled
}

/// The arithmetic checks of the form of a FOP (F0103309 and F0103407 have the same rows).
pub fn with_checks(p: FormPackage) -> FormPackage {
    p.check(Check::new(
        "R008G3 = R001G3 + R002G3 + R003G3 + R004G3 + R005G3 + R006G3 + R007G3",
        "Рядок 08 = сума рядків 01–07",
    ))
    .check(Check::new(
        "R009G3 = round((R002G3 + R004G3 + R007G3) * 0.15, 2)",
        "Рядок 09 = (рядки 02 + 04 + 07) × 15 %",
    ))
    .check(Check::new(
        "R010G3 = round(R005G3 * 0.03, 2)",
        "Рядок 10 = рядок 05 × 3 %",
    ))
    .check(Check::new(
        "R011G3 = round(R006G3 * 0.05, 2)",
        "Рядок 11 = рядок 06 × 5 %",
    ))
    .check(Check::new(
        "R012G3 = R009G3 + R010G3 + R011G3",
        "Рядок 12 = рядки 09 + 10 + 11",
    ))
    .check(Check::new(
        "R0141G3 = R012G3 - R013G3",
        "Рядок 14.1 = рядок 12 − рядок 13",
    ))
    .check(Check::new(
        "R014G3 = R0141G3 + R0142G3",
        "Рядок 14 = рядки 14.1 + 14.2",
    ))
    .check(Check::new(
        "R025G3 = R023G3 - R024G3",
        "Рядок 25 = рядок 23 − рядок 24",
    ))
    // In a clarifying declaration, розд. VI and VIII.2 take only positive values (виноска 8 of the
    // form).
    .check(Check::new(
        "R017G3 = max(0, R016G3 - R015G3)",
        "Рядок 17 = рядок 16 − рядок 15, якщо рядок 16 > рядка 15",
    ))
    .check(Check::new(
        "R018G3 = max(0, R015G3 - R016G3)",
        "Рядок 18 = рядок 15 − рядок 16, якщо рядок 16 < рядка 15",
    ))
    .check(Check::new(
        "R028G3 = max(0, R027G3 - R026G3)",
        "Рядок 28 = рядок 27 − рядок 26, якщо рядок 27 > рядка 26",
    ))
    .check(Check::new(
        "R029G3 = max(0, R026G3 - R027G3)",
        "Рядок 29 = рядок 26 − рядок 27, якщо рядок 27 < рядка 26",
    ))
}

/// Whether the body of the XSD `code` has the tag `tag` (F0103309 and F0103407 are one form with
/// two sets of period marks).
fn has_tag(code: &str, tag: &str) -> bool {
    regforms::forms::fields(code).is_some_and(|f| f.iter().any(|d| d.tag == tag))
}

/// The descriptions `(tag, line, name)` of the form `code` that its XSD has.
fn lines_of(p: FormPackage, code: &str, specs: &[(&str, &str, &str)]) -> FormPackage {
    specs
        .iter()
        .filter(|(tag, _, _)| has_tag(code, tag))
        .fold(p, |p, (tag, line, label)| {
            p.field_of(code, FieldSpec::new(tag, line, label))
        })
}

/// The XSD tag of a line of the form of a FOP: `R0` + the code without the dot + `G3` (`01` →
/// `R001G3`, `14.1` → `R0141G3`).
fn fop_tag(line: &FormLine<FopDeclarationForm>) -> Option<LineTag> {
    Some(LineTag::single(format!(
        "R0{}G3",
        line.as_str().replace('.', "")
    )))
}

/// The description of the form of a FOP, F0103309 or F0103407 (`code`), with its annex 1 (`annex`):
/// every tag of the body that chekchek does not fill from the card stands on the form by its line
/// (field) and its name word for word (наказ № 578 у ред. № 57, f445117n51.pdf). The rows 01–29
/// come from the module's catalog of lines ([`ROWS`]), which the computation, the document and the
/// print form also use.
pub fn fop_blank(p: FormPackage, code: &str, annex: &str) -> FormPackage {
    let p = p.lines_from(code, ROWS, fop_tag);
    let marks: Vec<(String, String)> = (1..=12)
        .map(|m| {
            (
                format!("R08G{m}"),
                format!(
                    "Відмітка про щомісячні авансові внески військового збору платників єдиного податку першої, другої груп: {m:02}"
                ),
            )
        })
        .collect();
    let mut header: Vec<(&str, &str, &str)> = vec![
        ("HD", "1", "Довідково"),
        (
            "H1KVP",
            "3",
            "Податковий (звітний) період, який уточнюється: I квартал",
        ),
        (
            "HHYP",
            "3",
            "Податковий (звітний) період, який уточнюється: півріччя",
        ),
        (
            "H3KVP",
            "3",
            "Податковий (звітний) період, який уточнюється: три квартали",
        ),
        (
            "HYP",
            "3",
            "Податковий (звітний) період, який уточнюється: рік",
        ),
        (
            "HZYP",
            "3",
            "Податковий (звітний) період, який уточнюється: 20__ року",
        ),
        (
            "M081",
            "8.1",
            "Особливі відмітки: платника податку, що подає цю податкову декларацію за останній податковий (звітний) період, на який припадає дата державної реєстрації припинення",
        ),
        (
            "M082",
            "8.2",
            "Особливі відмітки: платника податку, що подає цю податкову декларацію за останній податковий (звітний) період, в якому здійснено перехід на сплату інших податків і зборів",
        ),
        (
            "HNACTL",
            "9",
            "Фактична чисельність найманих працівників у звітному періоді (осіб)",
        ),
        (
            "R02G1",
            "II",
            "Щомісячні авансові внески єдиного податку, (грн, коп): I квартал",
        ),
        (
            "R02G2",
            "II",
            "Щомісячні авансові внески єдиного податку, (грн, коп): II квартал",
        ),
        (
            "R02G3",
            "II",
            "Щомісячні авансові внески єдиного податку, (грн, коп): III квартал",
        ),
        (
            "R02G4",
            "II",
            "Щомісячні авансові внески єдиного податку, (грн, коп): IV квартал",
        ),
        (
            "R03G1",
            "III",
            "Щомісячні авансові внески єдиного податку, (грн, коп): I квартал",
        ),
        (
            "R03G2",
            "III",
            "Щомісячні авансові внески єдиного податку, (грн, коп): II квартал",
        ),
        (
            "R03G3",
            "III",
            "Щомісячні авансові внески єдиного податку, (грн, коп): III квартал",
        ),
        (
            "R03G4",
            "III",
            "Щомісячні авансові внески єдиного податку, (грн, коп): IV квартал",
        ),
        (
            "R019G1",
            "19",
            "Сума штрафу, яка нарахована платником податку самостійно у зв'язку з виправленням помилки, %",
        ),
    ];
    header.extend(
        marks
            .iter()
            .map(|(t, l)| (t.as_str(), "VIII.1", l.as_str())),
    );
    header.extend([
        (
            "HJAR",
            "Доповнення",
            "Доповнення до цієї податкової декларації (заповнюється і додається відповідно до пункту 46.4 статті 46 глави 2 розділу II Податкового кодексу України): кількість аркушів",
        ),
        (
            "HD1",
            "Додаток 1",
            "Додаток 1 «Відомості про суми нарахованого доходу застрахованих осіб та суми нарахованого єдиного внеску»",
        ),
        (
            "HD2",
            "Додаток 2",
            "Додаток 2 «Розрахунок загального мінімального податкового зобов'язання за податковий (звітний) рік»",
        ),
        (
            "HEXECUTOR",
            "Уповноважена особа",
            "Прізвище (за наявності), ім'я, по батькові (за наявності) уповноваженої особи",
        ),
        (
            "HKEXECUTOR",
            "Уповноважена особа",
            "Реєстраційний номер облікової картки платника податків або серія (за наявності) та номер паспорта",
        ),
    ]);
    let p = lines_of(p, code, &header)
        .table_of(
            code,
            TableSpec::new("10", "Види підприємницької діяльності у звітному періоді").columns(&[
                ("T1RXXXXG1S", "1", "Код виду економічної діяльності (КВЕД)"),
                (
                    "T1RXXXXG2S",
                    "2",
                    "Назва згідно з кодом виду економічної діяльності (КВЕД)",
                ),
            ]),
        )
        .table_of(
            code,
            TableSpec::new(
                "Доповнення",
                "Доповнення до цієї податкової декларації (заповнюється і додається відповідно до пункту 46.4 статті 46 глави 2 розділу II Податкового кодексу України)",
            )
            .columns(&[("T2RXXXXG2S", "2", "Зміст доповнення")]),
        );
    esv_annex_blank(p, annex)
}

/// The months of п. 9 of annex 1: the suffix of the tag and the name of the line of the form.
const ANNEX_MONTHS: [(&str, &str); 12] = [
    ("1", "Січень"),
    ("2", "Лютий"),
    ("3", "Березень"),
    ("4", "Квітень"),
    ("5", "Травень"),
    ("6", "Червень"),
    ("7", "Липень"),
    ("8", "Серпень"),
    ("9", "Вересень"),
    ("10", "Жовтень"),
    ("11", "Листопад"),
    ("12", "Грудень"),
];

/// The note of the form that makes графа 3 of a month of п. 9 required.
const ANNEX_RATE_NOTE: &str = "примітка 12 до додатка 1: «Зазначається розмір єдиного внеску, встановлений законом»; примітки 1, 2: «обов'язково заповнюються всі рядки та графи пункту 9 Додатка 1 … за період визначений у пункті 8»";

/// The description of the form of annex 1 «Відомості про суми нарахованого доходу застрахованих
/// осіб та суми нарахованого єдиного внеску» (F0133109 / F0134107): its points 1–10 word for word;
/// п. 9 is a line per month by графи 2–4.
fn esv_annex_blank(p: FormPackage, annex: &str) -> FormPackage {
    let header: [(&str, &str, &str); 16] = [
        ("HD", "Тип", "Довідково"),
        (
            "HTINPF",
            "2",
            "Серія (за наявності) та номер паспорта для ідентифікації платника єдиного внеску у Пенсійному фонді України",
        ),
        (
            "H1KVP",
            "4",
            "Податковий (звітний) період, який уточнюється: I квартал",
        ),
        (
            "HHYP",
            "4",
            "Податковий (звітний) період, який уточнюється: півріччя",
        ),
        (
            "H3KVP",
            "4",
            "Податковий (звітний) період, який уточнюється: три квартали",
        ),
        (
            "HYP",
            "4",
            "Податковий (звітний) період, який уточнюється: рік",
        ),
        (
            "HZYP",
            "4",
            "Податковий (звітний) період, який уточнюється: 20__ року",
        ),
        ("H01", "5", "Тип форми: після припинення"),
        ("H02", "5", "Тип форми: призначення пенсії"),
        (
            "H03",
            "5",
            "Тип форми: перехід на сплату інших податків і зборів",
        ),
        (
            "H04",
            "5",
            "Тип форми: призначення матеріального забезпечення, страхових виплат",
        ),
        ("R06G1", "6", "Дата державної реєстрації припинення: число"),
        ("R06G2", "6", "Дата державної реєстрації припинення: місяць"),
        ("R06G3", "6", "Дата державної реєстрації припинення: рік"),
        (
            "R08G1D",
            "8",
            "Період перебування фізичної особи – підприємця на спрощеній системі оподаткування: з",
        ),
        (
            "R08G2D",
            "8",
            "Період перебування фізичної особи – підприємця на спрощеній системі оподаткування: по",
        ),
    ];
    let mut p = lines_of(p, annex, &header)
        .field_of(
            annex,
            FieldSpec::new("R081G1", "8.1", "Код категорії застрахованої особи"),
        )
        .graphs(
            annex,
            &[
                (
                    "2",
                    "Самостійно визначена сума доходу, на яку нараховується єдиний внесок з урахуванням максимальної величини",
                ),
                ("3", "Розмір єдиного внеску, відсоток"),
                (
                    "4",
                    "Сума єдиного внеску, яка підлягає сплаті на небюджетні рахунки, за даними звітного (податкового) періоду (графа 2 × графа 3)",
                ),
            ],
        );
    for (n, month) in ANNEX_MONTHS {
        p = p
            .field_of(
                annex,
                FieldSpec::new(&format!("R09{n}G2"), "9", month).graph("2"),
            )
            .field_of(
                annex,
                FieldSpec::new(&format!("R09{n}G3"), "9", month)
                    .graph("3")
                    // A month's графа 3 is required when its графа 2 or графа 4 is filled.
                    .required_with(
                        &[&format!("R09{n}G2"), &format!("R09{n}G4")],
                        ANNEX_RATE_NOTE,
                    ),
            )
            .field_of(
                annex,
                FieldSpec::new(&format!("R09{n}G4"), "9", month).graph("4"),
            );
    }
    p.field_of(annex, FieldSpec::new("R09G2", "9", "Усього").graph("2"))
        .field_of(annex, FieldSpec::new("R09G4", "9", "Усього").graph("4"))
        .fields_from(
            annex,
            [
                FieldSpec::new(
                    "R0101G3",
                    "10.1",
                    "Сума єдиного внеску, яка підлягала сплаті на небюджетні рахунки, за даними звітного (податкового) періоду, в якому виявлена помилка (рядок Усього графа 4 пункту 9 Додатка 1 до цієї податкової декларації)",
                ),
                FieldSpec::new(
                    "R0102G3",
                    "10.2",
                    "Уточнена сума єдиного внеску, яка підлягає сплаті на небюджетні рахунки, за даними звітного (податкового) періоду, у якому виявлена помилка",
                ),
                FieldSpec::new(
                    "R0103G3",
                    "10.3",
                    "Збільшення суми єдиного внеску, яка підлягала сплаті на небюджетні рахунки (рядок 2 – рядок 1, якщо рядок 2 > рядка 1)",
                ),
                FieldSpec::new(
                    "R0104G3",
                    "10.4",
                    "Зменшення суми єдиного внеску, яка підлягала сплаті на небюджетні рахунки (рядок 2 – рядок 1, якщо рядок 2 < рядка 1)",
                ),
                FieldSpec::new(
                    "R0105G3",
                    "10.5",
                    "Сума пені, яка нарахована платником самостійно відповідно до статті 25 Закону України «Про збір та облік єдиного внеску на загальнообов'язкове державне соціальне страхування»",
                ),
            ],
        )
}
