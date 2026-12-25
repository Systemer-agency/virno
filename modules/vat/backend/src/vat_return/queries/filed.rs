//! Filed revisions of the VAT return: what was submitted to the DPS, read back byte for byte from
//! the `regforms` journal of submissions.
//!
//! The filed revision of a period is the latest return J0200126 / F0200126 (звітна or звітна нова)
//! exported for it and not rejected; if clarifying calculations J0217026 / F0217026 for that period
//! were exported after it, it is column 5 of the latest of them (Порядок № 21 розд. VI п. 2: column
//! 4 of the next calculation is column 5 of the last one). Its annexes (Д1, Д2, Д3) are the
//! return's annexes with the storno rows of the calculations added (розд. VI п. 8).
//!
//! Line 16.1 of the next period is line 21 of the revision «for the carry»: a calculation whose
//! line 21 difference went to line 16.2 of its month's return (розд. VI п. 5, `carryMode = routed`)
//! does not change line 16.1.

use std::borrow::Cow;
use std::collections::BTreeMap;

use engine::prelude::*;
use kernel::Exact;
use regforms::FormData;
use regforms::journal::Submission;
use schemars::JsonSchema;
use serde::Serialize;

use engine::typed::{AnyDocRef, TypedRow};

use crate::vat_return::documents::vat_correction::{CarryMode, CorrectionFigures};
use crate::vat_return::domain::lines::{L20_2, LINES, Line, LineRef};

/// Main forms of the VAT return (legal entity, individual).
pub const DECLARATION_FORMS: &[&str] = &["J0200126", "F0200126"];
/// Main forms of the clarifying calculation.
pub const CORRECTION_FORMS: &[&str] = &["J0217026", "F0217026"];
/// Д1, Д2, Д3 of both kinds of payers.
pub const D1_FORMS: &[&str] = &["J0200526", "F0200426"];
pub const D2_FORMS: &[&str] = &["J0215226", "F0215226"];
pub const D3_FORMS: &[&str] = &["J0299826", "F0299826"];

/// What a revision comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "VatFiledSource")]
pub enum Source {
    Declaration,
    Correction,
}

/// One filed package: a return or a clarifying calculation with its annexes.
#[derive(Debug, Clone)]
pub struct Revision {
    pub source: Source,
    /// The period the return is for (of a calculation: the period it clarifies, HZYP / HZMP).
    pub period: Period,
    /// The main file in the journal.
    pub submission: Submission,
    /// The document `vat.correction` of a calculation.
    pub document: Option<Id>,
    /// `carryMode` of the calculation (`NONE`, `CHAIN`, `ROUTED`); blank for a return.
    pub carry_mode: Option<CarryMode>,
    /// The lines of the main file (of a calculation: column 5), `(base, vat)`.
    lines: BTreeMap<Line, (Amount, Amount)>,
    pub annexes: Vec<FormData>,
}

/// The tag of column 5 of a line in J0217026 by its tag in J0200126: the same name, but line 15 of
/// the return is line 15.1 of the calculation (`R150G…` → `R151G…`; the form of наказ № 400).
pub fn clarified_tag(of_return: &str) -> Cow<'_, str> {
    match of_return.strip_prefix("R150G") {
        Some(rest) => Cow::Owned(format!("R151G{rest}")),
        None => Cow::Borrowed(of_return),
    }
}

/// The lines of a filed main file. A value that is not a number is an error of the file: a zero in
/// its place would be column 4 of the next clarifying calculation.
fn lines_of_main(
    main: &FormData,
    source: Source,
) -> std::result::Result<BTreeMap<Line, (Amount, Amount)>, String> {
    let amount = |tag: Option<&str>| -> std::result::Result<Amount, String> {
        let Some(tag) = tag else {
            return Ok(Amount::ZERO);
        };
        let tag = match source {
            Source::Declaration => Cow::Borrowed(tag),
            Source::Correction => clarified_tag(tag),
        };
        Ok(match regforms::filed::number(main, &tag)? {
            Some(d) => Amount::new(d.decimal()),
            None => Amount::ZERO,
        })
    };
    let mut out = BTreeMap::new();
    for def in LINES {
        let base = amount(def.tag_base.map(|t| t.name()))?;
        let vat = amount(def.tag_vat.map(|t| t.name()))?;
        out.insert(def.line.clone(), (base, vat));
    }
    Ok(out)
}

impl Revision {
    /// `(base, vat)` of a line of the form (whole hryvnias, zero when absent).
    pub fn line(&self, code: &(impl LineRef + ?Sized)) -> (Amount, Amount) {
        code.line()
            .and_then(|l| self.lines.get(&l).copied())
            // saturate: a line the form of the return does not have was filed as nothing
            .unwrap_or((Amount::ZERO, Amount::ZERO))
    }

    pub fn vat(&self, code: &(impl LineRef + ?Sized)) -> Amount {
        self.line(code).1
    }

    /// The package's annex whose code is one of `codes`.
    pub fn annex(&self, codes: &[&str]) -> Option<&FormData> {
        self.annexes
            .iter()
            .find(|a| codes.contains(&a.code.as_str()))
    }

    /// «Декларація за вересень 2026, подана 20.10.2026» / «уточнюючий розрахунок УР-000001 від
    /// 05.11.2026»: the accountant knows a return by its period and date, not by its file name
    /// (which the «Подання» journal has).
    pub fn describe(&self, ctx: &dyn engine::BoundedReads) -> Result<String> {
        let filed = |what: &str| {
            format!(
                "{what} {}",
                crate::model::rates::ua_date(self.submission.d_fill)
            )
        };
        let document = match (self.source, self.document) {
            (Source::Correction, Some(id)) => ctx.document_opt(&id)?,
            _ => None,
        };
        let period = self.period.label_ua();
        Ok(match (self.source, document) {
            (_, Some(d)) => format!(
                "уточнюючий розрахунок {} від {}",
                d.number,
                crate::model::rates::ua_date(d.date)
            ),
            (Source::Correction, None) => {
                filed(&format!("уточнюючий розрахунок за {period}, поданий"))
            }
            (Source::Declaration, None) => filed(&format!("декларація за {period}, подана")),
        })
    }
}

/// Every filed package of an organization, in export order.
#[derive(Debug, Clone, Default)]
pub struct Filed {
    pub revisions: Vec<Revision>,
}

/// The period of a filed main file. A calculation whose period does not read is an error: left out
/// it would be a calculation never filed.
fn period_of_main(
    s: &Submission,
    data: &FormData,
    source: Source,
) -> std::result::Result<Period, String> {
    match source {
        Source::Declaration => Ok(s.period.end()),
        Source::Correction => {
            let part = |tag: &str| -> std::result::Result<Exact, String> {
                regforms::filed::number(data, tag)?.ok_or_else(|| {
                    format!(
                        "у файлі {} немає періоду, що уточнюється ({tag})",
                        data.code
                    )
                })
            };
            let (y, m) = (
                part("HZYP")?.decimal().normalize(),
                part("HZMP")?.decimal().normalize(),
            );
            let wrong = || {
                format!(
                    "у файлі {} хибний період, що уточнюється: {m}.{y}",
                    data.code
                )
            };
            let year: i32 = y.to_string().parse().map_err(|_| wrong())?;
            let month: u32 = m.to_string().parse().map_err(|_| wrong())?;
            Period::new(year, month).map_err(|_| wrong())
        }
    }
}

impl Filed {
    /// Reads the journal. `before_document`: only the packages exported before the first
    /// package of that clarifying calculation (what it clarifies, without itself and later ones).
    pub fn load(
        ctx: &dyn engine::BoundedReads,
        org: &Id,
        before_document: Option<AnyDocRef>,
    ) -> Result<Filed> {
        // An application without the journal of submissions (the `regforms` module) has filed
        // nothing.
        if !regforms::in_app(ctx.app()) {
            return Ok(Filed::default());
        }
        let mut forms: Vec<&str> = DECLARATION_FORMS.to_vec();
        forms.extend_from_slice(CORRECTION_FORMS);
        let packages = regforms::journal::filed_packages(ctx, org, &forms)?;
        let mut revisions = Vec::new();
        for files in packages {
            let Some((main_sub, main_bytes)) = files.first() else {
                continue;
            };
            if before_document.is_some() && main_sub.doc_id == before_document.map(|d| d.id()) {
                break;
            }
            let source = if CORRECTION_FORMS.contains(&main_sub.form.as_str()) {
                Source::Correction
            } else {
                Source::Declaration
            };
            let damaged = |e: String| {
                Error::internal(format!("файл журналу подань {}: {e}", main_sub.file_name))
            };
            let main = regforms::filed::read_form(&main_sub.form, main_bytes).map_err(damaged)?;
            let period = period_of_main(main_sub, &main, source).map_err(damaged)?;
            let lines = lines_of_main(&main, source).map_err(damaged)?;
            let mut annexes = Vec::new();
            for (s, b) in files.iter().skip(1) {
                if s.role == regforms::Role::Annex {
                    annexes.push(
                        regforms::filed::read_form(&s.form, b)
                            .map_err(|e| Error::internal(format!("файл журналу подань: {e}")))?,
                    );
                }
            }
            let carry_mode = match (source, main_sub.doc_id) {
                (Source::Correction, Some(id)) => match ctx.document_opt(&id)? {
                    Some(d) => d.header.read(CorrectionFigures::F.carry_mode)?,
                    None => None,
                },
                _ => None,
            };
            revisions.push(Revision {
                source,
                period,
                submission: main_sub.clone(),
                document: main_sub.doc_id,
                carry_mode,
                lines,
                annexes,
            });
        }
        Ok(Filed { revisions })
    }

    /// A period's revisions from its latest return on (a «звітна нова» replaces the earlier return;
    /// the calculations exported before it clarified the replaced one).
    pub fn of(&self, period: Period) -> Vec<&Revision> {
        let of: Vec<&Revision> = self
            .revisions
            .iter()
            .filter(|r| r.period == period)
            .collect();
        let start = of
            .iter()
            .rposition(|r| r.source == Source::Declaration)
            // saturate: no return filed: the calculations from the start
            .unwrap_or(0);
        of.into_iter().skip(start).collect()
    }

    /// The filed revision of a period (column 4 of the next calculation).
    pub fn latest(&self, period: Period) -> Option<&Revision> {
        self.of(period).last().copied()
    }

    /// The revision whose line 21 goes into line 16.1 of the next period: the latest one that is
    /// not a calculation routed to line 16.2.
    pub fn for_carry(&self, period: Period) -> Option<&Revision> {
        self.of(period)
            .into_iter()
            .rev()
            .find(|r| r.carry_mode != Some(CarryMode::Routed))
    }

    /// Whether the period has a filed return.
    pub fn is_filed(&self, period: Period) -> bool {
        self.latest(period).is_some()
    }

    /// The annexes of `codes` of a period summed over the return and its calculations (all of
    /// them, or only those that are not routed when `carry_only`).
    pub fn annexes_of(&self, period: Period, codes: &[&str], carry_only: bool) -> Vec<&FormData> {
        self.of(period)
            .into_iter()
            .filter(|r| !carry_only || r.carry_mode != Some(CarryMode::Routed))
            .filter_map(|r| r.annex(codes))
            .collect()
    }

    /// Line 20.2 summed over the filed revisions exported through `date`, except those of `skip`.
    /// Each period counts once, with its latest revision as of that day (ΣВідшкод, п. 200¹.3 ПКУ).
    pub fn refunds_through(&self, date: Date, skip: Option<Period>) -> Amount {
        let mut by_period: std::collections::BTreeMap<Period, Amount> = Default::default();
        for r in &self.revisions {
            if r.submission.d_fill > date || Some(r.period) == skip {
                continue;
            }
            by_period.insert(r.period, r.vat(&L20_2));
        }
        by_period.values().copied().sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vat_return::domain::lines::{L15, L17};
    use regforms::FieldValue;

    fn form(code: &str, values: &[(&str, &str)]) -> FormData {
        let mut d = FormData::new(code);
        for (tag, text) in values {
            d.set(tag, FieldValue::Text((*text).to_string()));
        }
        d
    }

    fn a(n: i64) -> Amount {
        Amount::from_int(n)
    }

    #[test]
    fn line_15_of_a_calculation_is_its_line_15_1() {
        let ret = form(
            "J0200126",
            &[("R150GA", "-3000"), ("R150GB", "-600"), ("R170GB", "5400")],
        );
        let lines = lines_of_main(&ret, Source::Declaration).unwrap();
        assert_eq!(lines[&L15], (a(-3000), a(-600)));
        assert_eq!(lines[&L17], (a(0), a(5400)));
        let calc = form(
            "J0217026",
            &[("R151GA", "-3000"), ("R151GB", "-600"), ("R170GB", "5400")],
        );
        let lines = lines_of_main(&calc, Source::Correction).unwrap();
        assert_eq!(lines[&L15], (a(-3000), a(-600)));
        assert_eq!(lines[&L17], (a(0), a(5400)));
    }

    #[test]
    fn a_line_that_is_no_number_is_an_error_of_the_file() {
        let d = form("J0200126", &[("R170GB", "5 400")]);
        assert_eq!(
            lines_of_main(&d, Source::Declaration),
            Err("у файлі J0200126 в полі R170GB не число: «5 400»".to_string())
        );
    }
}
