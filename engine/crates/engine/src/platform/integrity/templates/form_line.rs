//! Т9 `FormLine`: the lines of a regulatory form agree with the books and with each other: the VAT
//! return with the turnovers of 641, the 4ДФ / Д1 with 641 / 642 / 651, the cash flow statement
//! with the balance sheet. Declared as data: the periods of an organization the forms are judged
//! for (the owner's function: the months of the returns, the reporting dates of the approved
//! statements), the comparisons ([`LineCheck`]: two sums of terms, equal or one within the other,
//! with a tolerance) over the terms ([`Term`]: lines of a form, balances and turnovers of accounts,
//! a balance of a register, the owner's value).
//!
//! A form is computed by its owner ([`FormSource`]: the engine does not know the forms, neither the
//! regulatory forms of `regforms` nor the statements of `mod-statements`) once per organization,
//! period and check ([`CheckCtx::shared`]), however many comparisons read it. The same holds for a
//! value of the books that several comparisons share (declare it as a form of the owner too).
//!
//! **The gate of the filing.** A rule of the reporting is checked when the form is filed or the
//! statements are approved (`Gate::Approve`): the filing calls [`FormLine::filing`] for the period
//! of the form, which splits the findings by the outcome the registry gives the rule (a blocking
//! outcome rejects the export, a warning becomes a remark of the package), and `integrity.start`
//! reports the rule for every period of its owner.
//!
//! The declarations: `vat.declaration_matches_ledger` (the liabilities and the credit of the VAT
//! return before rounding = the turnovers of 641 (ПДВ) of the month). The controls of the financial
//! statements (`mod-statements`, `PackageRule`) are rules of the same template over the controls
//! that the computation of the set already gives as data (X1–X12, the control relations of the
//! editions).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound};
use serde_json::{Map, Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, Invariant, InvariantKind};
use super::bounded::BookSide;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::closing::Link;
use crate::platform::ledger::gl::AccountQuery;
use crate::platform::ledger::registers::DimFilter;

/// The period of a form: `from..=to`; the balances are those at the end of `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Span {
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Words of the texts («березень 2026», «2026 рік»).
    pub label: String,
}

impl Span {
    /// A month.
    pub fn month(period: kernel::Period) -> Self {
        Span {
            from: period.first_day(),
            to: period.last_day(),
            label: period.label_ua(),
        }
    }
}

/// A form of the owner: its lines (code → value) for an organization and a period.
#[derive(Clone, Copy)]
pub struct FormSource {
    /// The code of the form, used as the key of the shared value (`vat_return`, `4df`).
    pub code: &'static str,
    pub compute: fn(&ReadCtx<'_>, &Id, &Span) -> Result<BTreeMap<String, Amount>>,
}

impl FormSource {
    /// The form lines, computed once per check.
    pub fn lines(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        span: &Span,
    ) -> Result<BTreeMap<String, Amount>> {
        let key = format!("form:{}:{org}:{}:{}", self.code, span.from, span.to);
        let value = ctx.shared(&key, || {
            let lines = (self.compute)(&ctx.read, org, span)?;
            Ok(json!(lines))
        })?;
        Ok(serde_json::from_value(value)?)
    }
}

/// A term of a sum.
#[derive(Clone, Copy)]
pub enum Term {
    /// The sum of these lines of a form (a line the form does not have counts as 0).
    Lines {
        form: FormSource,
        lines: &'static [&'static str],
    },
    /// The balance of accounts (with sub-accounts) on a side at the end of the period.
    Balance {
        accounts: &'static [&'static str],
        side: BookSide,
    },
    /// The turnover of accounts on a side for the period.
    Turnover {
        accounts: &'static [&'static str],
        side: BookSide,
    },
    /// The balance of an amount resource of a register at the end of the period.
    Register {
        register: &'static str,
        resource: &'static str,
    },
    /// The owner's value (an analytics filter, a correspondence: 641 (ПДВ) against 643).
    Custom(fn(&CheckCtx<'_>, &Id, &Span) -> Result<Amount>),
}

impl Term {
    pub fn value(&self, ctx: &CheckCtx<'_>, org: &Id, span: &Span) -> Result<Amount> {
        let at = MomentBound::end_of_day(span.to);
        Ok(match *self {
            Term::Lines { form, lines } => {
                let values = form.lines(ctx, org, span)?;
                lines
                    .iter()
                    // saturate: documented: a line the form has not is 0
                    .map(|l| values.get(*l).copied().unwrap_or_default())
                    .sum()
            }
            Term::Balance { accounts, side } => {
                let mut sum = Amount::ZERO;
                for a in accounts {
                    if ctx.chart.get(a).is_none() {
                        continue;
                    }
                    let net = ctx.read.account_net(org, &AccountQuery::new(a), at)?;
                    sum += match side {
                        BookSide::Debit => net,
                        BookSide::Credit => -net,
                    };
                }
                sum
            }
            Term::Turnover { accounts, side } => {
                let mut sum = Amount::ZERO;
                for a in accounts {
                    if ctx.chart.get(a).is_none() {
                        continue;
                    }
                    for r in ctx.read.account_turnovers(
                        org,
                        &AccountQuery::new(a),
                        span.from,
                        span.to,
                    )? {
                        sum += match side {
                            BookSide::Debit => r.dr,
                            BookSide::Credit => r.cr,
                        };
                    }
                }
                sum
            }
            Term::Register { register, resource } => ctx
                .read
                .balance_total(register, org, at, &DimFilter::new())?
                .amount(resource)?,
            Term::Custom(f) => f(ctx, org, span)?,
        })
    }
}

/// The value of a sum: `Σ sign × term`.
pub fn sum_of(ctx: &CheckCtx<'_>, org: &Id, span: &Span, terms: &[(i8, Term)]) -> Result<Amount> {
    let mut sum = Amount::ZERO;
    for (sign, t) in terms {
        let v = t.value(ctx, org, span)?;
        sum += if *sign < 0 { -v } else { v };
    }
    Ok(sum)
}

/// How the two sums of a comparison relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineRelation {
    Equal,
    /// `left ≤ right`.
    AtMost,
    /// `left ≥ right`.
    AtLeast,
}

/// One comparison of a rule: `left` (the form) against `right` (the books or another form).
#[derive(Clone, Copy)]
pub struct LineCheck {
    /// What is compared («податкові зобов'язання»): also the key of the finding.
    pub part: &'static str,
    /// Words of the texts about each side («рядки 1–7, з яких складається рядок 9»,
    /// «Кт 641 (ПДВ) Дт 643»).
    pub left_name: &'static str,
    pub right_name: &'static str,
    pub left: &'static [(i8, Term)],
    pub right: &'static [(i8, Term)],
    pub relation: LineRelation,
    /// The allowed difference (from rounding the lines of a form to whole hryvnias).
    pub tolerance: Amount,
}

impl LineCheck {
    /// `left = right` exactly.
    pub const fn equal(
        part: &'static str,
        left: &'static [(i8, Term)],
        right: &'static [(i8, Term)],
    ) -> Self {
        LineCheck {
            part,
            left_name: "",
            right_name: "",
            left,
            right,
            relation: LineRelation::Equal,
            tolerance: Amount::ZERO,
        }
    }

    pub const fn named(self, left_name: &'static str, right_name: &'static str) -> Self {
        LineCheck {
            left_name,
            right_name,
            ..self
        }
    }

    pub const fn relation(self, relation: LineRelation) -> Self {
        LineCheck { relation, ..self }
    }

    pub const fn tolerance(self, tolerance: Amount) -> Self {
        LineCheck { tolerance, ..self }
    }

    /// The difference if it breaks the relation beyond the tolerance; `None` if the comparison
    /// holds.
    pub fn breach(&self, left: Amount, right: Amount) -> Option<Amount> {
        let difference = left - right;
        let beyond = match self.relation {
            LineRelation::Equal => difference.abs() > self.tolerance,
            LineRelation::AtMost => difference > self.tolerance,
            LineRelation::AtLeast => -difference > self.tolerance,
        };
        beyond.then_some(difference)
    }
}

/// What the finding's message is about.
#[derive(Clone)]
pub struct LineBreach<'a> {
    pub span: &'a Span,
    pub check: &'a LineCheck,
    pub left: Amount,
    pub right: Amount,
    /// `left − right`.
    pub difference: Amount,
}

/// The periods of an organization in the area of a check.
pub type Spans = fn(&CheckCtx<'_>, &Id, &Area) -> Result<Vec<Span>>;

/// The findings of a filing, split by the outcome of the rule ([`FormLine::filing`]): the texts
/// (with the fix) that reject the filing and the remarks of the package. They are the findings of
/// the rule `code` (its own catalogue), so a remark of the package carries that code
/// (`regforms::Filled::filing`), not a code from a catalogue of notices. Only [`FormLine::filing`]
/// creates one (the fields are private), so a module cannot put its own text in it, with no code or
/// with a code other than the rule's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Filing {
    /// The code of the rule; empty for a rule the application has not registered (no findings).
    code: &'static str,
    errors: Vec<String>,
    warnings: Vec<String>,
}

impl Filing {
    /// The code of the rule; empty if there are no findings because the application has not
    /// registered the rule.
    pub fn code(&self) -> &'static str {
        self.code
    }

    /// The texts that refuse the filing.
    pub fn errors(&self) -> &[String] {
        &self.errors
    }

    /// The remarks of the package.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Adds the findings of the same rule for another period (for a form covering several months);
    /// each remark is kept once per text.
    pub fn merge(&mut self, other: Filing) {
        debug_assert!(
            self.code.is_empty() || other.code.is_empty() || self.code == other.code,
            "the findings of two rules: {} and {}",
            self.code,
            other.code
        );
        if self.code.is_empty() {
            self.code = other.code;
        }
        self.errors.extend(other.errors);
        for w in other.warnings {
            if !self.warnings.contains(&w) {
                self.warnings.push(w);
            }
        }
    }

    /// Sorts the remarks by their text, so a form covering several months lists them in a stable
    /// order.
    pub fn sort_warnings(&mut self) {
        self.warnings.sort();
    }

    /// Removes and returns the remarks (for a form that exports them only on the accountant's
    /// confirmation).
    pub fn take_warnings(&mut self) -> Vec<String> {
        std::mem::take(&mut self.warnings)
    }

    /// The code of the rule, the texts that reject the filing and the remarks.
    pub fn into_parts(self) -> (&'static str, Vec<String>, Vec<String>) {
        (self.code, self.errors, self.warnings)
    }
}

/// The declaration of a form rule (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct FormLine {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub spans: Spans,
    pub checks: &'static [LineCheck],
    pub message: fn(&LineBreach<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub link: Option<fn(&Id, &LineBreach<'_>) -> Link>,
    pub finish: Option<fn(Finding, &LineBreach<'_>) -> Finding>,
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(b: &LineBreach<'_>) -> String {
    format!(
        "{}: {} ({}) — {}, а {} — {} (різниця {})",
        b.span.label,
        b.check.part,
        b.check.left_name,
        b.left,
        b.check.right_name,
        b.right,
        b.difference
    )
}

impl FormLine {
    pub const fn new(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        spans: Spans,
    ) -> Self {
        FormLine {
            code,
            label,
            norm,
            spans,
            checks: &[],
            message: default_message,
            cause: "",
            fix: "",
            link: None,
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn checks(self, checks: &'static [LineCheck]) -> Self {
        FormLine { checks, ..self }
    }

    pub const fn message(self, message: fn(&LineBreach<'_>) -> String) -> Self {
        FormLine { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        FormLine { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        FormLine { fix, ..self }
    }

    pub const fn link(self, link: fn(&Id, &LineBreach<'_>) -> Link) -> Self {
        FormLine {
            link: Some(link),
            ..self
        }
    }

    pub const fn finish(self, finish: fn(Finding, &LineBreach<'_>) -> Finding) -> Self {
        FormLine {
            finish: Some(finish),
            ..self
        }
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        FormLine { meta, ..self }
    }

    /// The findings of the rule for one period of an organization.
    pub fn findings(&self, ctx: &CheckCtx<'_>, org: &Id, span: &Span) -> Result<Vec<Finding>> {
        let mut out = Vec::new();
        for check in self.checks {
            let left = sum_of(ctx, org, span, check.left)?;
            let right = sum_of(ctx, org, span, check.right)?;
            let Some(difference) = check.breach(left, right) else {
                continue;
            };
            let b = LineBreach {
                span,
                check,
                left,
                right,
                difference,
            };
            let mut key = Map::new();
            key.insert("part".into(), json!(check.part));
            key.insert("date".into(), json!(span.to));
            let mut f = Finding::new((self.message)(&b))
                .org(*org)
                .at(span.to)
                .key(Value::Object(key))
                .magnitude(difference.abs().decimal())
                .details(json!({
                    "part": check.part,
                    "left": left,
                    "right": right,
                    "difference": difference,
                    "from": span.from,
                    "to": span.to,
                }));
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
            }
            if !self.fix.is_empty() {
                f = f.fix(self.fix);
            }
            if let Some(link) = self.link {
                f = f.link(link(org, &b));
            }
            out.push(match self.finish {
                Some(finish) => finish(f, &b),
                None => f,
            });
        }
        Ok(out)
    }

    /// The gate of the filing: the findings for the period of a form being filed or approved, split
    /// by the outcome the registry gives the rule (`BUSINESS` / `BUG` reject the filing, `WARN` /
    /// `INFO` make a remark). A rule the application has not registered gives nothing.
    pub fn filing(&self, read: &ReadCtx<'_>, org: &Id, span: &Span) -> Result<Filing> {
        let registry = read.app().rule_registry();
        let Some(i) = registry.position(self.code) else {
            return Ok(Filing::default());
        };
        let blocks = registry.meta(i).outcome.blocks();
        let ctx = CheckCtx::new(*read)?;
        let texts: Vec<String> = self
            .findings(&ctx, org, span)?
            .into_iter()
            .map(|f| match &f.fix {
                Some(fix) => format!("{} {fix}", f.message),
                None => f.message,
            })
            .collect();
        Ok(if blocks {
            Filing {
                code: self.code,
                errors: texts,
                warnings: Vec::new(),
            }
        } else {
            Filing {
                code: self.code,
                errors: Vec::new(),
                warnings: texts,
            }
        })
    }
}

impl Invariant for FormLine {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> super::super::DeclaredNames {
        let mut names = super::super::DeclaredNames::new();
        for check in self.checks {
            for (_, term) in check.left.iter().chain(check.right) {
                names = match *term {
                    Term::Balance { accounts, .. } | Term::Turnover { accounts, .. } => {
                        names.accounts(accounts)
                    }
                    Term::Register { register, resource } => {
                        names.register(register, &[resource], &[])
                    }
                    // The lines of a form are its data (`FormSource::compute`).
                    Term::Lines { .. } | Term::Custom(_) => names,
                };
            }
        }
        names
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self))
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for span in (self.spans)(ctx, org, area)? {
            out.extend(self.findings(ctx, org, &span)?);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_comparison_holds_within_its_relation_and_tolerance() {
        let eq = LineCheck::equal("x", &[], &[]);
        assert_eq!(eq.breach(a("10"), a("10")), None);
        assert_eq!(eq.breach(a("10"), a("9")), Some(a("1")));
        let rounded = eq.tolerance(a("0.50"));
        assert_eq!(rounded.breach(a("10.40"), a("10")), None);
        let at_most = eq.relation(LineRelation::AtMost);
        assert_eq!(at_most.breach(a("9"), a("10")), None);
        assert_eq!(at_most.breach(a("11"), a("10")), Some(a("1")));
        let at_least = eq.relation(LineRelation::AtLeast);
        assert_eq!(at_least.breach(a("11"), a("10")), None);
        assert_eq!(at_least.breach(a("9"), a("10")), Some(a("-1")));
    }
}
