//! The financial statements of a micro or small enterprise in the format of Derzhstat: **S0110014**
//! (форми № 1-м, № 2-м) and **S0111007** (форми № 1-мс, № 2-мс).
//!
//! **Who files S, who files J.** The DPS position (ЗІР, категорія 102.20.02, № 42153, valid, read)
//! is that the financial statements «яка подається до Державної податкової служби і Державної
//! служби статистики України» take a form code beginning with «S»; «J» is for banks, budget
//! institutions and social insurance funds. A legal entity on the single tax (not a profit tax
//! payer) files its annual and interim statements as S0110014 / S0111007 (Порядок № 419 п. 2, п. 5
//! абз. 1, 5: to the bodies named in п. 2, statistics included); the statements of a profit tax
//! payer go with its return (п. 46.2 ПКУ) and stay J0901107 / J0901205 (`LINKED_DOCS` of J0100130).
//! So the S forms are refused for a profit tax payer, and J0901107 / J0901205 filed on their own
//! are refused for a single tax payer ([`single_tax_refusal`]).
//!
//! **Template.** «Формати звітних документів 2026» of Derzhstat (stat.gov.ua,
//! `pdf_xsd_xls_2026_1.zip`, folder «Фінзвітність»; `engine/crates/regforms/xsd/README.md`): the
//! body is the form itself: `A<line>_3` / `A<line>_4` of the balance sheet (at the beginning of the
//! year / at the end of the period), `B<line>_3` / `B<line>_4` of the income statement (the period
//! / the same period of the previous year), thousands of hryvnias with one decimal (`DGdecimal1`),
//! the same presented values as J0901107 / J0901205 (lines «у дужках» positive, 1420, 2290, 2350
//! signed). The header: `MY_DATE` is the date of the balance sheet, `REP_PERNM` the period of the
//! income statement («2026», «9 місяців 2026»), `N13` / `N14` / `LASTDAY` are «Дата (рік, місяць,
//! число)» of the form, the first day after the period (unverified: Derzhstat does not describe the
//! field beyond «LASTDAY»), `FIRM_*` is the card of the organization, `S_CH` the average number of
//! employees, `OBL` / `RAY` / `KATOTTG` the territory by КАТОТТГ.

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use regforms::forms::{Dec0, Int, S0110014, S0111007, Tag};
use regforms::{FillRequest, Filled, FormData, FormPackage, TaxPeriodKind, Term};

use super::{ANNUAL_NOTE, require_xml, xml_value};
use crate::model::edition::{FormKind, LineFill, LineKind};
use crate::model::norms::ANNUAL_DEADLINE;
use crate::queries::run::Builder;
use crate::queries::view::view_lines;

/// An S form of the simplified statements: its code, the DPS twin, the forms in the file, the
/// title, the norm and the header tags (declared once: the fill and the registration read the same
/// entry).
pub struct SForm {
    pub code: &'static str,
    pub j_code: &'static str,
    pub forms: &'static [&'static str],
    pub title: &'static str,
    pub norm: &'static str,
    header: HeaderTags,
}

/// The header tags of an S form `$f` (both XSD use the same names).
macro_rules! header_tags {
    ($f:ident) => {
        HeaderTags {
            my_date: $f::MY_DATE,
            rep_pernm: $f::REP_PERNM,
            n13: $f::N13,
            n14: $f::N14,
            lastday: $f::LASTDAY,
            kved_name: $f::FIRM_KVEDNM,
            territory: $f::FIRM_TERR,
            legal_form: $f::FIRM_OPFNM,
            legal_form_code: $f::FIRM_OPFCD,
            address: $f::FIRM_ADR,
            phone: $f::FIRM_TELORG,
            director: $f::FIRM_RUK,
            accountant: $f::FIRM_BUH,
            katottg: $f::KATOTTG,
            employees: $f::S_CH,
        }
    };
}

/// The S forms.
pub const FORMS: &[SForm] = &[
    SForm {
        code: "S0110014",
        j_code: "J0901107",
        forms: &["1-м", "2-м"],
        title: "Фінансова звітність малого підприємства (форми № 1-м, № 2-м), формат Держстату",
        norm: "НП(С)БО 25, наказ Мінфіну від 25.02.2000 № 39, додаток 1; Порядок № 419 п. 2, 5; ЗІР 102.20.02 № 42153 (ідентифікатор форми на «S»)",
        header: header_tags!(S0110014),
    },
    SForm {
        code: "S0111007",
        j_code: "J0901205",
        forms: &["1-мс", "2-мс"],
        title: "Фінансова звітність мікропідприємства (форми № 1-мс, № 2-мс), формат Держстату",
        norm: "НП(С)БО 25, наказ Мінфіну від 25.02.2000 № 39, додаток 2; Порядок № 419 п. 2, 5; ЗІР 102.20.02 № 42153 (ідентифікатор форми на «S»)",
        header: header_tags!(S0111007),
    },
];

/// The S form of a J form of the simplified statements (`None` for the others).
pub fn s_form_of(j_code: &str) -> Option<&'static str> {
    FORMS.iter().find(|f| f.j_code == j_code).map(|f| f.code)
}

/// The refusal of J0901107 / J0901205 filed on their own by a single tax payer.
pub fn single_tax_refusal(
    ctx: &ReadCtx<'_>,
    req: &FillRequest,
    j_code: &str,
) -> Result<Option<Error>> {
    let Some(s) = s_form_of(j_code) else {
        return Ok(None);
    };
    if req.linked_to.is_some() {
        return Ok(None);
    }
    let system = ctx.tax_profile(&req.org, req.period.last_day())?.tax_system;
    if system.is_general() {
        return Ok(None);
    }
    Ok(Some(Error::field(
        "form",
        format!(
            "Платник єдиного податку подає фінансову звітність окремим документом з ідентифікатором форми на «S»: сформуйте {s} (формат Держстату; ЗІР 102.20.02 № 42153). {j_code} — лише додаток до декларації з податку на прибуток (п. 46.2 ПКУ)"
        ),
    )))
}

/// Writes the lines of a form: `<letter><line>_3`, `<letter><line>_4`.
fn put_lines(
    d: &mut FormData,
    schema: &regforms::xsd::Schema,
    run: &crate::queries::run::FormRun,
    letter: char,
    columns: [&str; 2],
) {
    for v in view_lines(run) {
        if v.def.kind == LineKind::Header || v.def.section == "eps" || v.def.fill == LineFill::Blank
        {
            continue;
        }
        for (i, key) in columns.iter().enumerate() {
            let tag = format!("{letter}{}_{}", v.code, i + 3);
            if !regforms::document::has_body_tag(schema, &tag) {
                continue;
            }
            let units = v.units(run, key);
            if units != 0 {
                d.set(&tag, xml_value(units, run.edition.step));
            }
        }
    }
}

/// The header fields that the S forms share (the same tags in both XSD).
struct HeaderTags {
    my_date: Tag<NaiveDate>,
    rep_pernm: Tag<String>,
    n13: Tag<String>,
    n14: Tag<String>,
    lastday: Tag<String>,
    kved_name: Tag<String>,
    territory: Tag<String>,
    legal_form: Tag<String>,
    legal_form_code: Tag<Int>,
    address: Tag<String>,
    phone: Tag<String>,
    director: Tag<String>,
    accountant: Tag<String>,
    katottg: Tag<String>,
    employees: Tag<Dec0>,
}

/// Puts a text of the card when it is not empty.
fn put(d: &mut FormData, tag: Tag<String>, value: &str) {
    if !value.trim().is_empty() {
        d.put(tag, value.trim().to_string());
    }
}

/// The fill function of an S form.
pub fn fill(ctx: &ReadCtx<'_>, req: &FillRequest, code: &str) -> Result<Filled> {
    let SForm {
        j_code,
        forms,
        header: tags,
        ..
    } = FORMS
        .iter()
        .find(|f| f.code == code)
        .ok_or_else(|| Error::internal(format!("невідома форма {code}")))?;
    let to = req.period.last_day();
    if ctx.tax_profile(&req.org, to)?.tax_system.is_general() {
        return Err(Error::field(
            "form",
            format!(
                "Форма {code} — фінансова звітність платника єдиного податку. Платник податку на прибуток подає звітність разом з декларацією з податку на прибуток як {j_code} (п. 46.2 ПКУ)"
            ),
        ));
    }
    let schema =
        regforms::schemas::schema(code).map_err(|e| Error::internal(format!("XSD {code}: {e}")))?;
    let mut b = Builder::new(ctx, &req.org)?;
    let mut d = FormData::new(code);
    let mut warnings = Vec::new();
    let mut kinds = Vec::new();
    for form in *forms {
        let run = b.form(form, to, None)?;
        kinds.push(run.edition.kind);
        // The editions of the simplified forms carry the XSD of the DPS twin, and the S template
        // has the same lines.
        require_xml(run.edition, j_code)?;
        match run.edition.kind {
            FormKind::Balance => put_lines(&mut d, &schema, &run, 'A', ["begin", "end"]),
            FormKind::Income => put_lines(&mut d, &schema, &run, 'B', ["current", "previous"]),
            // The simplified statements have no other forms.
            FormKind::CashFlow
            | FormKind::CashFlowIndirect
            | FormKind::Equity
            | FormKind::Notes => {}
        }
        warnings.extend(super::form_remarks(&run));
    }
    // The books started after 1 January: the turnovers of the year are not all there.
    if let Some(w) = super::mid_year::warning(ctx, req, &kinds)? {
        warnings.insert(0, w);
    }
    // «1. Баланс на MY_DATE р.», «2. Звіт про фінансові результати за REP_PERNM р.»
    d.put(tags.my_date, to);
    d.put(
        tags.rep_pernm,
        regforms::derzhstat::period_name(&req.period),
    );
    // «Дата (рік, місяць, число)» is the first day after the period (unverified).
    if let Some(next) = to.succ_opt() {
        d.put(tags.n13, next.year().to_string());
        d.put(tags.n14, format!("{:02}", next.month()));
        d.put(tags.lastday, format!("{:02}", next.day()));
    }
    let t = &req.taxpayer;
    put(&mut d, tags.kved_name, &t.kved_name);
    put(&mut d, tags.territory, &t.territory);
    put(&mut d, tags.legal_form, &t.legal_form);
    if let Ok(n) = t.kopfg.trim().parse::<i64>() {
        d.put(tags.legal_form_code, Int::from(n));
    }
    put(&mut d, tags.address, &t.address);
    put(&mut d, tags.phone, &t.phone);
    put(&mut d, tags.director, t.director_name.as_str());
    put(&mut d, tags.accountant, t.accountant_name.as_str());
    put(&mut d, tags.katottg, &t.katottg);
    if let Some(n) = t.employees {
        d.put(tags.employees, Dec0::from(n));
    }
    let mut filled = Filled::new(d);
    for n in warnings {
        filled = filled.notice(n);
    }
    Ok(filled)
}

/// Registers S0110014 and S0111007 with the deadlines of the statements filed on their own
/// (Порядок № 419 п. 5 абз. 1, 5, п. 10; a micro enterprise files the annual ones only,
/// п. 2 абз. 16).
pub fn register(m: &mut ModuleBuilder<'_>) {
    for &SForm {
        code, title, norm, ..
    } in FORMS
    {
        let pkg = FormPackage::new(code)
            .title(title)
            .norm(norm)
            .valid_from(kernel::period!(2021, 1))
            .from_year_start(&[
                TaxPeriodKind::Quarter,
                TaxPeriodKind::HalfYear,
                TaxPeriodKind::NineMonths,
                TaxPeriodKind::Year,
            ], regforms::PreStart::Include /* forms 1-мс and 2-мс take the year through the frame; without the turnovers the fill says so (mid_year.rs) */);
        let pkg = match code {
            "S0111007" => super::micro_interim(pkg),
            _ => super::interim_deadline(pkg),
        }
        .deadline_moved(
            &[TaxPeriodKind::Year],
            Term::DayOfNextYear(ANNUAL_DEADLINE),
            ANNUAL_NOTE,
        );
        let pkg = super::filed_by_legal_entities(pkg);
        m.contribute::<regforms::RegForms>(regforms::registry::form(pkg, move |ctx, req| {
            fill(ctx, req, code)
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_are_valid() {
        for SForm { code, j_code, .. } in FORMS {
            assert_eq!(s_form_of(j_code), Some(*code));
            let p = FormPackage::new(code)
                .from_year_start(&[TaxPeriodKind::Year], regforms::WarnedByFill /* the fill names the statements of turnovers of the package (mid_year.rs, FOP-L10) */)
                .deadline_moved(
                    &[TaxPeriodKind::Year],
                    Term::DayOfNextYear(ANNUAL_DEADLINE),
                    ANNUAL_NOTE,
                );
            assert!(p.problems().is_empty(), "{code}: {:?}", p.problems());
        }
        assert_eq!(s_form_of("J0900108"), None);
    }
}
