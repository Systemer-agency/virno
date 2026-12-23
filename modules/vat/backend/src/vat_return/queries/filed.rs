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

use engine::prelude::*;
use regforms::FormData;
use regforms::journal::Submission;
use schemars::JsonSchema;
use serde::Serialize;

use engine::typed::{AnyDocRef, TypedRow};

use crate::vat_return::documents::vat_correction::{CarryMode, CorrectionFigures};
use crate::vat_return::domain::lines::{L20_2, LineRef, def_of};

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
    /// Values of the main file (of a calculation: column 5 under the tags of the return).
    pub main: FormData,
    pub annexes: Vec<FormData>,
}

fn amount_of(d: &FormData, tag: &str) -> Amount {
    regforms::filed::number(d, tag)
        .map(Amount::new)
        // saturate: a tag missing from the filed form is zero (the form leaves a zero blank)
        .unwrap_or(Amount::ZERO)
}

impl Revision {
    /// `(base, vat)` of a line of the form (whole hryvnias, zero when absent).
    pub fn line(&self, code: &(impl LineRef + ?Sized)) -> (Amount, Amount) {
        let Some(def) = code.line().and_then(|l| def_of(&l)) else {
            return (Amount::ZERO, Amount::ZERO);
        };
        (
            def.tag_base
                .map(|t| amount_of(&self.main, t.name()))
                // saturate: a tag missing from the filed form is zero (the form leaves a zero
                // blank)
                .unwrap_or(Amount::ZERO),
            def.tag_vat
                .map(|t| amount_of(&self.main, t.name()))
                // saturate: a tag missing from the filed form is zero (the form leaves a zero
                // blank)
                .unwrap_or(Amount::ZERO),
        )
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

fn period_of_main(s: &Submission, data: &FormData, source: Source) -> Option<Period> {
    match source {
        Source::Declaration => Some(s.period.end()),
        Source::Correction => {
            let y = regforms::filed::number(data, "HZYP")?;
            let m = regforms::filed::number(data, "HZMP")?;
            Period::new(
                y.normalize().to_string().parse().ok()?,
                m.normalize().to_string().parse().ok()?,
            )
            // saturate: a filed calculation without a valid period is none
            .ok()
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
            let main = regforms::filed::read_form(&main_sub.form, main_bytes)
                .map_err(|e| Error::internal(format!("файл журналу подань: {e}")))?;
            let Some(period) = period_of_main(main_sub, &main, source) else {
                continue;
            };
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
                main,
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
