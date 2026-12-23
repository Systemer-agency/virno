//! The XML of the electronic form **S0400124** — № 1-підприємництво (річна) «Структурне обстеження
//! підприємства» за бланком наказу Держстату від 20.06.2025 № 96 (звіт за 2025 рік; the format is
//! додаток 2 до Порядку подання електронної звітності до органів державної статистики).
//!
//! The values are those of the report `statements.enterprise_survey`: [`survey_values`] gives every
//! cell of the form by its line and column, and this file only names the elements of the template:
//!
//! * розділ 1: ряд. 100 — `N1`; 101–104 — `A10x_1` (день), `A10x_2` (місяць); 105–107 — `A10x_1`;
//! * розділ 2: «Так» — `A20x_1`, «Ні» — `A20x_2`;
//! * розділ 3: ряд. 300 — `A300_n` (гр. 1–5), `A300_{n+1}` (гр. 6–17); рядки за КВЕД — таблиці `T1`
//!   (гр. А, Б, 1–5) і `T2` (гр. А, 6–17) з тим самим `ROWNUM`;
//! * розділ 4: `A4xx`, ряд. 441–443 — `A481`–`A483`; розділи 5–7: `A5xx`, `A6xx`, `A700_1/2`;
//! * розділи 8, 9: `A<рядок>_<графа>`; розділ 10 програма не веде (одне місце діяльності).
//!
//! The template exists for form № 96 only. Держстат has not published a template of form № 202 (the
//! report for 2026; stat.gov.ua, «Формати звітних документів 2027»): for 2026 there is only the
//! report, and the package ends with 2025 (`valid_to`).

use engine::notice::Notice;
use engine::prelude::*;
use regforms::forms::{Int, S0400124};
use regforms::{FillRequest, Filled, FormData, FormPackage, TaxPeriodKind, Term};

use crate::model::norms::ENTERPRISE_SURVEY_DEADLINE;
use crate::rules::notices::survey::SurveyNotice;

use crate::queries::survey::form::{FormValues, Node, Value as Cell, survey_values};
use crate::reports::enterprise_survey::{self, EnterpriseSurvey, inputs_of};

/// The code of the form edition that the template is made for.
const EDITION: &str = "96";

/// The element of a section cell; `None` for a cell that the template has no element for.
fn tag_of(section: usize, line: &str, column: &str) -> Option<String> {
    let col: u32 = column.parse().ok()?;
    match section {
        4..=6 if col == 1 => Some(match line {
            "441" => "A481".into(),
            "442" => "A482".into(),
            "443" => "A483".into(),
            _ => format!("A{line}"),
        }),
        3 if line == "300" => Some(format!("A300_{}", if col <= 5 { col } else { col + 1 })),
        7..=9 => Some(format!("A{line}_{col}")),
        _ => None,
    }
}

/// A cell value as a template number.
fn number(v: &Cell) -> Option<Decimal> {
    match v {
        Cell::Int(n) => Some(Decimal::from(*n)),
        Cell::Tenths(n) => Some(Decimal::new(*n, 1)),
        Cell::Text(_) | Cell::Mark(_) | Cell::YesNo(_) => None,
    }
}

/// The S0400124 values of the form, and the problems of the mapping as `(field, message)`.
pub fn data_of(f: &FormValues, tin: &str) -> (FormData, Vec<String>) {
    // saturate: the XSD is compiled in; without it every tag is reported as unknown
    let schema = regforms::schemas::schema("S0400124").ok();
    let known = |t: &str| {
        schema
            .as_ref()
            .is_some_and(|s| regforms::document::has_body_tag(s, t))
    };
    let mut d = FormData::new("S0400124");
    let mut problems = Vec::new();
    d.put(S0400124::EDRPOUF, tin.to_string());
    d.put(S0400124::YY, Int::from(f.year));
    // sections[0] is the header of the respondent; then the sections 1–10 in order
    for (i, section) in f.sections.iter().enumerate().skip(1) {
        let mut cells: Vec<&Node> = Vec::new();
        collect(section, &mut cells);
        match i {
            1 => {
                for n in cells {
                    let (Some(line), Some(v)) = (n.line.as_deref(), n.value.as_ref()) else {
                        continue;
                    };
                    match (line, v) {
                        ("100", Cell::Int(m)) => {
                            d.put(S0400124::N1, Int::from(*m));
                        }
                        (_, Cell::Text(t)) if !t.is_empty() => {
                            // «число.місяць»
                            let mut it = t.split('.');
                            if let (Some(day), Some(month)) = (it.next(), it.next()) {
                                d.set(&format!("A{line}_1"), day.trim_start_matches('0'));
                                d.set(&format!("A{line}_2"), month.trim_start_matches('0'));
                            }
                        }
                        (_, Cell::Mark(true)) => {
                            d.set(&format!("A{line}_1"), 1);
                        }
                        _ => {}
                    }
                }
            }
            2 => {
                for n in cells {
                    if let (Some(line), Some(Cell::YesNo(yes))) = (n.line.as_deref(), &n.value) {
                        d.set(&format!("A{line}_{}", if *yes { 1 } else { 2 }), 1);
                    }
                }
            }
            3 => {
                // The lines by КВЕД: one ROWNUM per class in T1 and T2.
                let mut row = 0;
                for line in &section.children {
                    let Some(code) = line.line.as_deref() else {
                        continue;
                    };
                    if code == "300" {
                        for c in &line.children {
                            put(&mut d, &mut problems, &known, 3, c);
                        }
                        continue;
                    }
                    row += 1;
                    d.cell("T1RXXXXG1S", row, code);
                    d.cell("T1RXXXXG2S", row, line.label.as_str());
                    d.cell("T2RXXXXG1S", row, code);
                    for c in &line.children {
                        let (Some(col), Some(v)) = (
                            // saturate: a column that is not a number is not a column of the form
                            c.column.as_deref().and_then(|x| x.parse::<u32>().ok()),
                            c.value.as_ref().and_then(number),
                        ) else {
                            continue;
                        };
                        let tag = if col <= 5 {
                            format!("T1RXXXXG{}", col + 2)
                        } else {
                            format!("T2RXXXXG{}", col - 4)
                        };
                        d.cell(&tag, row, v);
                    }
                }
            }
            4..=9 => {
                for c in cells {
                    put(&mut d, &mut problems, &known, i, c);
                }
            }
            _ => {}
        }
    }
    (d, problems)
}

/// The nodes with a line, a column and a value under `n`.
fn collect<'a>(n: &'a Node, out: &mut Vec<&'a Node>) {
    if n.line.is_some() && n.value.is_some() {
        out.push(n);
    }
    for c in &n.children {
        collect(c, out);
    }
}

fn put(
    d: &mut FormData,
    problems: &mut Vec<String>,
    known: &dyn Fn(&str) -> bool,
    section: usize,
    n: &Node,
) {
    let (Some(line), Some(col), Some(v)) = (
        n.line.as_deref(),
        n.column.as_deref(),
        n.value.as_ref().and_then(number),
    ) else {
        return;
    };
    if line.is_empty() {
        return;
    }
    match tag_of(section, line, col) {
        Some(t) if known(&t) => {
            d.set(&t, v);
        }
        // A «Х» cell of the form has no element; a value there is a data error.
        _ if v.is_zero() => {}
        _ => problems.push(format!(
            "Ряд. {line} гр. {col} ({v}): у шаблоні S0400124 такої клітинки немає (на бланку — «Х»)"
        )),
    }
}

/// S0400124: the report for 2025 (бланк № 96).
pub fn s0400124_package() -> FormPackage {
    let params = EnterpriseSurvey
        .meta()
        .params
        .into_iter()
        .filter(|p| p.name != "org" && p.name != "year");
    params.fold(
        FormPackage::new("S0400124")
            .title("№ 1-підприємництво (річна) «Структурне обстеження підприємства»")
            .norm("наказ Держстату від 20.06.2025 № 96 (звіт за 2025 рік); за 2026 рік — бланк наказу № 202, його електронного шаблону Держстат ще не опублікував: лише звіт «1-підприємництво» з кодами рядків; не пізніше 28 лютого")
            .from_year_start(&[TaxPeriodKind::Year], regforms::PreStart::Warn /* the turnovers of the year are of the books only */)
            .valid_from(kernel::period!(2025, 12))
            .valid_to(kernel::period!(2025, 12))
            // «не пізніше 28 лютого» року після звітного — норма бланка
            .deadline(
                &[TaxPeriodKind::Year],
                Term::DayOfNextYearInForce(ENTERPRISE_SURVEY_DEADLINE),
                "",
            )
            .source(enterprise_survey::CODE, json!({})),
        FormPackage::param,
    )
}

/// Fills S0400124 from [`survey_values`] with the answers of the accountant (the parameters of
/// the report).
pub fn fill_s0400124(ctx: &ReadCtx<'_>, req: &FillRequest) -> Result<Filled> {
    let inputs = inputs_of(&Value::Object(req.params.clone()))?;
    let no_data = inputs.no_data.clone();
    let f = survey_values(ctx, &req.org, req.period.year_of().get(), inputs)?;
    if f.edition != EDITION {
        return Err(Error::business(format!(
            "№ 1-підприємництво за {} рік подається за бланком {}: електронного шаблону цього бланка Держстат ще не опублікував — скористайтеся звітом «1-підприємництво» з кодами рядків",
            f.year, f.order
        )));
    }
    let mut out = if no_data.is_empty() {
        let (d, problems) = data_of(&f, &req.taxpayer.tin);
        problems
            .into_iter()
            .fold(Filled::new(d), Filled::error_text)
    } else {
        // For «Інформація щодо відсутності даних», write only the mark, the reason and the
        // identification (контроль № 189 шаблону).
        let mut d = FormData::new("S0400124");
        d.put(S0400124::EDRPOUF, req.taxpayer.tin.clone());
        d.put(S0400124::YY, Int::from(f.year));
        d.put(S0400124::ZERO_ZVIT, Int::from(1));
        let reason = match no_data.as_str() {
            "TERMINATED" => "Одиниця припинена або перебуває в стадії припинення",
            _ => {
                "Проведено чи проводиться реорганізація або передано виробничі фактори іншій одиниці"
            }
        };
        d.put(S0400124::REASON, reason.to_string());
        Filled::new(d)
    };
    for c in &f.checks {
        out = out.notice(Notice::new(
            SurveyNotice::BlankControl,
            format!("Контроль бланка: {c}"),
        ));
    }
    for n in &f.notices {
        out = out.notice(n.clone());
    }
    Ok(out.deadline(f.deadline))
}

/// Registers S0400124.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<regforms::RegForms>(regforms::registry::form(
        super::filed_by_legal_entities(s0400124_package()),
        fill_s0400124,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_is_valid() {
        let p = s0400124_package();
        assert!(p.problems().is_empty(), "{:?}", p.problems());
        assert!(p.params.iter().any(|f| f.name == "activityMonths"));
    }

    #[test]
    fn tags_of_the_cells() {
        assert_eq!(tag_of(3, "300", "5").as_deref(), Some("A300_5"));
        assert_eq!(tag_of(3, "300", "6").as_deref(), Some("A300_7"));
        assert_eq!(tag_of(3, "300", "17").as_deref(), Some("A300_18"));
        assert_eq!(tag_of(4, "441", "1").as_deref(), Some("A481"));
        assert_eq!(tag_of(4, "430", "1").as_deref(), Some("A430"));
        assert_eq!(tag_of(7, "700", "2").as_deref(), Some("A700_2"));
        assert_eq!(tag_of(8, "1140", "13").as_deref(), Some("A1140_13"));
        assert_eq!(tag_of(9, "5321", "2").as_deref(), Some("A5321_2"));
    }
}
