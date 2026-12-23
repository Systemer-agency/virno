//! The controls of an enterprise's set of statements as rules of the registry (Т9 `FormLine`):
//! every rule claims the controls between the forms (`queries::package`: X1–X12) and the
//! diagnostics of the forms (the control relations of the editions, the negative assets, …) of its
//! family. A rule that blocks the approval (`Outcome::Business`) claims the items of severity
//! «помилка», a warning rule those of severity «попередження»; [`EDITION_LINE_CONTROLS`] also
//! claims every other error of a form, so the approval refuses exactly what the set reports as an
//! error.
//!
//! The set is computed once per check and date ([`CheckCtx::shared`]) and read by every rule.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::{Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level};
use engine::{Outcome, RuleMeta};
use serde::{Deserialize, Serialize};

use super::{Dates, REPORTING, RNP1, SINCE, reporting_dates, strict};
use crate::model::edition::ControlSeverity;
use crate::queries::package::package;

/// A rule over the set of statements.
#[derive(Clone, Copy)]
pub struct PackageRule {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    /// The controls between the forms (`X1`, …).
    pub controls: &'static [&'static str],
    /// The diagnostic codes of the forms and of the set.
    pub diagnostics: &'static [&'static str],
    /// Whether the rule also claims every error of a form that no other rule claims.
    pub rest: bool,
    /// The report a finding links to (the form of the control).
    pub report: &'static str,
    pub meta: fn(RuleMeta) -> RuleMeta,
}

/// The code of the rule that claims the remaining errors of the forms.
pub const EDITION_LINE_CONTROLS: &str = "statements.edition_line_controls";

/// A control between the forms of the set, as the rules read it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SetControl {
    pub id: String,
    pub ok: bool,
    pub severity: ControlSeverity,
    pub message: String,
}

/// A diagnostic of a form in the set as the rules read it (`form` is `None` for a diagnostic of the
/// set itself): the parts that a rule's finding takes from it. The finding has the code of its
/// rule, so the set keeps the code of the diagnostic only to choose the rule.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct SetDiagnostic {
    pub form: Option<String>,
    pub severity: Severity,
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub cause: Option<String>,
    #[serde(default)]
    pub fix: Option<String>,
    #[serde(default)]
    pub link: Option<engine::closing::Link>,
}

impl SetDiagnostic {
    /// The parts of `d`, a diagnostic of the form `form`.
    fn of(form: Option<String>, d: &Diagnostic) -> SetDiagnostic {
        SetDiagnostic {
            form,
            severity: d.severity(),
            code: d.code().to_string(),
            message: d.message.clone(),
            cause: d.cause.clone(),
            fix: d.fix.clone(),
            link: d.link.clone(),
        }
    }
}

/// The set of statements of a date as the rules read it: the controls and the diagnostics.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct EvaluatedSet {
    pub controls: Vec<SetControl>,
    pub diagnostics: Vec<SetDiagnostic>,
}

/// The JSON of a structure (a key or the details of a finding, the shared set of a check).
fn value_of<T: Serialize>(t: &T) -> Result<Value> {
    serde_json::to_value(t).map_err(|e| Error::internal(e.to_string()))
}

/// The set of statements for `date` as the rules read it: the controls and the diagnostics.
fn evaluated(ctx: &CheckCtx<'_>, org: &Id, date: NaiveDate, strict: bool) -> Result<EvaluatedSet> {
    let set = ctx.shared(&format!("statements:{org}:{date}"), || {
        let p = package(&ctx.read, org, date, None);
        let p = if strict {
            p?
        } else {
            // Without an edition of the forms for the year, the statements are not computed.
            match engine::unless_refused(p)? {
                Some(p) => p,
                None => return value_of(&EvaluatedSet::default()),
            }
        };
        let mut diagnostics = Vec::new();
        for f in &p.forms {
            for d in &f.diagnostics {
                diagnostics.push(SetDiagnostic::of(Some(f.edition.form.clone()), d));
            }
        }
        for d in &p.diagnostics {
            diagnostics.push(SetDiagnostic::of(None, d));
        }
        let controls = p
            .controls
            .iter()
            .map(|c| SetControl {
                id: c.id.to_string(),
                ok: c.ok,
                severity: c.severity,
                message: c.message.clone(),
            })
            .collect();
        value_of(&EvaluatedSet {
            controls,
            diagnostics,
        })
    })?;
    serde_json::from_value(set).map_err(|e| Error::internal(e.to_string()))
}

/// The key and the details of a finding of a control between the forms.
#[derive(Serialize)]
struct ControlKey<'a> {
    date: NaiveDate,
    control: &'a str,
}

/// The details of a finding from a form diagnostic.
#[derive(Serialize)]
struct DiagnosticDetails<'a> {
    date: NaiveDate,
    code: &'a str,
    form: Option<&'a str>,
}

/// The key of a finding of a diagnostic of a form: its details and its number in the set.
#[derive(Serialize)]
struct DiagnosticKey<'a> {
    #[serde(flatten)]
    details: DiagnosticDetails<'a>,
    n: usize,
}

/// The parameters of a finding's link: line forms take the date, annual ones the end of the year
/// (the parameter keys of both).
#[derive(Serialize)]
struct LinkParams<'a> {
    org: &'a Id,
    date: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
}

/// Every code that a rule of the registry claims by name (the rest go to
/// [`EDITION_LINE_CONTROLS`]).
fn claimed() -> Vec<&'static str> {
    RULES
        .iter()
        .filter(|r| !r.rest)
        .flat_map(|r| r.diagnostics.iter().copied())
        .collect()
}

impl PackageRule {
    /// The severity of the items the rule claims: errors for a blocking rule.
    fn severity(&self) -> ControlSeverity {
        if (self.meta)(RuleMeta::of(self)).outcome.blocks() {
            ControlSeverity::Error
        } else {
            ControlSeverity::Warning
        }
    }
}

impl Invariant for PackageRule {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        (self.meta)(RuleMeta::of(self))
            .area(REPORTING)
            .level(Level::L4)
            .gate(Gate::Approve)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            // The set of statements is made for a quarter or a year (the light review of «Перевірка
            // обліку» runs it live at those dates only).
            .quarterly()
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for date in reporting_dates(ctx, org, area, Dates::Approved)? {
            let set = evaluated(ctx, org, date, strict(area))?;
            out.extend(self.findings(org, date, &set));
        }
        Ok(())
    }
}

impl PackageRule {
    /// The rule's findings in the set of statements for `date` (`evaluated`).
    pub fn findings(&self, org: &Id, date: NaiveDate, set: &EvaluatedSet) -> Vec<Finding> {
        let severity = self.severity();
        let others = if self.rest { claimed() } else { Vec::new() };
        let link = |date: NaiveDate| Link::Report {
            code: self.report.into(),
            params: value_of(&LinkParams {
                org,
                date,
                from: Period::of(date).year_start().first_day(),
                to: date,
            })
            // saturate: a key made of plain fields always serializes
            .unwrap_or_default(),
        };
        let mut out = Vec::new();
        for c in &set.controls {
            let id = c.id.as_str();
            if c.ok || !self.controls.contains(&id) || c.severity != severity {
                continue;
            }
            // saturate: a key made of plain fields always serializes
            let key = value_of(&ControlKey { date, control: id }).unwrap_or_default();
            out.push(
                Finding::new(c.message.as_str())
                    .key(key.clone())
                    .at(date)
                    .link(link(date))
                    .details(key),
            );
        }
        for (n, d) in set.diagnostics.iter().enumerate() {
            let wanted = match d.severity {
                Severity::Error => severity == ControlSeverity::Error,
                Severity::Warning => severity == ControlSeverity::Warning,
                Severity::Info => false,
            };
            let mine = self.diagnostics.contains(&d.code.as_str())
                || (self.rest
                    && d.severity == Severity::Error
                    && !others.contains(&d.code.as_str()));
            if !wanted || !mine {
                continue;
            }
            let details = || DiagnosticDetails {
                date,
                code: &d.code,
                form: d.form.as_deref(),
            };
            let mut f = Finding::new(d.message.clone())
                .key(
                    value_of(&DiagnosticKey {
                        details: details(),
                        n,
                    })
                    // saturate: a key made of plain fields always serializes
                    .unwrap_or_default(),
                )
                .at(date)
                // saturate: a key made of plain fields always serializes
                .link(d.link.clone().unwrap_or_else(|| link(date)))
                // saturate: details of plain fields always serialize
                .details(value_of(&details()).unwrap_or_default());
            if let Some(cause) = &d.cause {
                f = f.cause(cause.clone());
            }
            if let Some(fix) = &d.fix {
                f = f.fix(fix.clone());
            }
            out.push(f);
        }
        out
    }
}

fn np1(article: &str) -> Basis {
    Basis::verified("НП(С)БО 1", article, RNP1.0, RNP1.1, RNP1.2)
}

/// The blocking rules name the approval of the statements as the operation they stop and the
/// cases that prove it; the warnings name the cases where they appear.
fn blocking(m: RuleMeta) -> RuleMeta {
    m.outcome(Outcome::Business)
        .legal_paths(&[engine::closing::MONTH_CLOSING])
        .violation_test(UNIT_CASE)
}

/// The unit test that proves that every control maps to its rule.
const UNIT_CASE: &str = "modules/statements/backend/src/rules/invariants/package_rules.rs::every_failed_control_is_a_finding_of_its_rule";

fn warning(m: RuleMeta) -> RuleMeta {
    m.outcome(Outcome::Warn)
}

/// The rules in the order of the catalogue.
pub const RULES: &[PackageRule] = &[
    PackageRule {
        code: "statements.cf_cash_eq_bs",
        label: "Звіт про рух грошових коштів: залишок коштів на початок і кінець року (рядки 3405, 3415) дорівнює рядку 1165 балансу",
        norm: "НП(С)БО 1, додаток 1: форма № 1 (рядок 1165 «Гроші та їх еквіваленти»), форми № 3, № 3-н (рядки 3405, 3415)",
        controls: &["X1"],
        diagnostics: &["statements.cash_flow_balance_mismatch"],
        report: "statements.cash_flow_statement",
        rest: false,
        meta: |m| {
            blocking(m.norm(np1(
                "дод. 1, ф. № 1 (р. 1165), ф. № 3, № 3-н (р. 3405, 3415)",
            )))
        },
    },
    PackageRule {
        code: "statements.profit_eq_retained_change",
        label: "Чистий прибуток (рядок 2350) дорівнює зміні нерозподіленого прибутку (рядок 1420) з урахуванням розподілу прибутку",
        norm: "НП(С)БО 1, додаток 1: форма № 1 (рядок 1420), форма № 2 (рядок 2350), форма № 4; Інструкція № 291 рах. 44; виправлення помилок минулих років — НП(С)БО 6 (норму ще звіряємо)",
        controls: &["X2"],
        diagnostics: &[],
        report: "statements.income_statement",
        rest: false,
        meta: |m| {
            warning(
                m.norm(np1("дод. 1, ф. № 1 (р. 1420), ф. № 2 (р. 2350)"))
                    .also(Basis::verified("Інструкція № 291", "рах. 44", 2025, 12, 23))
                    .also(Basis::new("НП(С)БО 6", "п. 4")),
            )
        },
    },
    PackageRule {
        code: "statements.cf_indirect_eq_is",
        label: "Звіт про рух грошових коштів (непрямий метод): рядок 3500 = 2290 − 2295, рядок 3540 = 2250 звіту про фінансові результати",
        norm: "НП(С)БО 1, додаток 1: форма № 3-н (рядки 3500, 3540), форма № 2 (рядки 2250, 2290)",
        controls: &["X7"],
        diagnostics: &[],
        report: "statements.cash_flow_statement",
        rest: false,
        meta: |m| blocking(m.norm(np1("дод. 1, ф. № 3-н (р. 3500, 3540), ф. № 2"))),
    },
    PackageRule {
        code: "statements.equity_links",
        label: "Звіт про власний капітал: чистий прибуток (рядок 4100 графа 7) дорівнює рядку 2350, залишок на кінець року — рядкам капіталу балансу",
        norm: "НП(С)БО 1, додаток 1: форма № 4 (рядки 4100, 4300), форма № 2 (рядок 2350), форма № 1 (рядки 1400–1495)",
        controls: &["X3"],
        diagnostics: &["statements.equity_end_mismatch"],
        report: "statements.equity_statement",
        rest: false,
        meta: |m| blocking(m.norm(np1("дод. 1, ф. № 4 (р. 4100, 4300), ф. № 1, № 2"))),
    },
    PackageRule {
        code: "statements.oci_matches_equity",
        label: "Звіт про власний капітал: інший сукупний дохід (рядок 4110 графа 10) дорівнює рядку 2460",
        norm: "НП(С)БО 1, додаток 1: форма № 4 (рядок 4110), форма № 2 (рядок 2460)",
        controls: &["X4"],
        diagnostics: &[],
        report: "statements.equity_statement",
        rest: false,
        meta: |m| warning(m.norm(np1("дод. 1, ф. № 4 (р. 4110), ф. № 2 (р. 2460)"))),
    },
    PackageRule {
        code: "statements.notes_links",
        label: "Примітки до річної фінансової звітності (форма № 5) відповідають рядкам балансу і звіту про фінансові результати",
        norm: "НП(С)БО 1 розд. IV п. 3 (розкриття інформації в примітках), додаток 1; форма № 5 — наказ Мінфіну № 302 (норму ще звіряємо)",
        controls: &["X8", "X9"],
        diagnostics: &[],
        report: "statements.statement_notes",
        rest: false,
        meta: |m| {
            warning(
                m.norm(np1("розд. IV п. 3"))
                    .also(Basis::new("наказ Мінфіну № 302", "форма № 5")),
            )
        },
    },
    PackageRule {
        code: "statements.profit_tax_return_matches_is",
        label: "Рядки 01 і 02 декларації з податку на прибуток відповідають доходам і фінансовому результату до оподаткування звіту про фінансові результати",
        norm: "ПКУ пп. 134.1.1 (об'єкт — фінансовий результат до оподаткування за даними фінансової звітності); НП(С)БО 1, додаток 1, форма № 2",
        controls: &["X11"],
        diagnostics: &[],
        report: "statements.income_statement",
        rest: false,
        meta: |m| {
            blocking(
                m.norm(Basis::verified(
                    "Податковий кодекс України",
                    "пп. 134.1.1",
                    2026,
                    11,
                    1,
                ))
                .also(np1("дод. 1, ф. № 2")),
            )
        },
    },
    PackageRule {
        code: "statements.framework_by_category",
        label: "Склад фінансової звітності не простіший, ніж дозволяє категорія підприємства",
        norm: "Закон № 996-XIV ст. 2 (категорії підприємств), ст. 11 ч. 2–3 (склад фінансової звітності за категорією)",
        controls: &["X12"],
        diagnostics: &[],
        report: "statements.balance_sheet",
        rest: false,
        meta: |m| blocking(m.norm(Basis::new("Закон № 996-XIV", "ст. 11 ч. 2–3"))),
    },
    PackageRule {
        code: "statements.lines_match_ledger",
        label: "Рядки звітності відповідають даним обліку: активи не від'ємні, кожен рахунок із сальдо потрапляє в рядок",
        norm: "Закон № 996-XIV ст. 11 ч. 1 (звітність — на підставі даних обліку); НП(С)БО 1 розд. IV п. 3 абз. 2 (згортання статей неприпустиме), додаток 1",
        controls: &[],
        diagnostics: &["statements.negative_asset_balance"],
        report: "statements.balance_sheet",
        rest: false,
        meta: |m| {
            blocking(
                m.norm(Basis::verified(
                    "Закон № 996-XIV",
                    "ст. 11 ч. 1",
                    2026,
                    4,
                    1,
                ))
                .also(np1("розд. IV п. 3 абз. 2")),
            )
        },
    },
    PackageRule {
        code: "statements.comparatives_complete",
        label: "Порівняльні показники попереднього періоду розподілено за рядками форми поточного року",
        norm: "НП(С)БО 1 розд. III п. 4–5 (зіставність: інформація попереднього періоду)",
        controls: &[],
        diagnostics: &["statements.comparatives_split_required"],
        report: "statements.balance_sheet",
        rest: false,
        meta: |m| blocking(m.norm(np1("розд. III п. 4–5"))),
    },
    PackageRule {
        code: "statements.comparatives_eq_prior_approved",
        label: "Порівняльні показники дорівнюють затвердженій звітності попереднього року",
        norm: "НП(С)БО 1 розд. III п. 4–5 (зіставність: інформація попереднього періоду)",
        controls: &[],
        diagnostics: &[
            "statements.comparatives_differ_from_ledger",
            "statements.comparatives_changed",
            "statements.comparative_changed_after_filing",
        ],
        report: "statements.balance_sheet",
        rest: false,
        meta: |m| warning(m.norm(np1("розд. III п. 4–5"))),
    },
    PackageRule {
        code: "statements.cash_flow_items_classified",
        label: "Кожен рух грошових коштів має статтю руху коштів; внутрішні переміщення взаємно виключаються",
        norm: "НП(С)БО 1, додаток 1, форма № 3 (рух коштів за видами діяльності)",
        controls: &[],
        diagnostics: &[
            "statements.cash_flow_item_missing",
            "statements.cash_flow_internal_mismatch",
        ],
        report: "statements.cash_flow_statement",
        rest: false,
        meta: |m| warning(m.norm(np1("дод. 1, ф. № 3"))),
    },
    PackageRule {
        code: "statements.elements_match_nature",
        label: "Відрахування на соціальні заходи за елементами (рядок 2510) дорівнюють ЄСВ, віднесеному на витрати, разом з ЄСВ-частиною нарахованого забезпечення",
        norm: "НП(С)БО 16 «Витрати» п. 24 (відрахування на соціальні заходи); НП(С)БО 1, додаток 1, форма № 2 розділ III (рядок 2510); МР № 433 п. 3.37 (внутрішній оборот не включається)",
        controls: &[],
        diagnostics: &[crate::queries::compute::ELEMENTS_MATCH_NATURE],
        report: "statements.income_statement",
        rest: false,
        meta: |m| {
            warning(
                m.norm(np1("дод. 1, ф. № 2 (р. 2510)"))
                    .also(Basis::new("НП(С)БО 16", "п. 24"))
                    .also(Basis::new("МР № 433", "п. 3.37")),
            )
        },
    },
    PackageRule {
        code: EDITION_LINE_CONTROLS,
        label: "Контрольні співвідношення рядків форм звітності виконуються",
        norm: "НП(С)БО 1, додаток 1 (форми); контрольні співвідношення — наказ Мінфіну № 476 (норму ще звіряємо)",
        controls: &[],
        diagnostics: &["statements.control_failed"],
        report: "statements.balance_sheet",
        rest: true,
        meta: |m| {
            blocking(m.norm(np1("дод. 1")).also(Basis::new(
                "наказ Мінфіну № 476",
                "контрольні співвідношення",
            )))
        },
    },
];

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    for r in RULES {
        m.rule(*r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(code: &str) -> &'static PackageRule {
        RULES.iter().find(|r| r.code == code).unwrap()
    }

    /// The violation case of the blocking rules of the set (the public API computes the forms from
    /// one ledger, so data cannot make the controls between them fail): every failed control and
    /// every error of a form is a finding of exactly one rule, with its severity; an error that no
    /// rule names goes to `statements.edition_line_controls`.
    #[test]
    fn every_failed_control_is_a_finding_of_its_rule() {
        let org = Id::new();
        let date = NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let diag = |severity: Severity, code: &str, text: &str| {
            SetDiagnostic::of(
                Some("1".into()),
                &engine::testing::diagnostic(severity, code, text),
            )
        };
        let control = |id: &str, ok: bool, severity: ControlSeverity, message: &str| SetControl {
            id: id.into(),
            ok,
            severity,
            message: message.into(),
        };
        let set = EvaluatedSet {
            controls: vec![
                control(
                    "X1",
                    false,
                    ControlSeverity::Error,
                    "Контроль X1: … — не виконується",
                ),
                control(
                    "X3",
                    false,
                    ControlSeverity::Error,
                    "Контроль X3: … — не виконується",
                ),
                control(
                    "X4",
                    false,
                    ControlSeverity::Warning,
                    "Контроль X4: … — не виконується",
                ),
                control(
                    "X7",
                    false,
                    ControlSeverity::Error,
                    "Контроль X7: … — не виконується",
                ),
                control(
                    "X11",
                    false,
                    ControlSeverity::Error,
                    "Контроль X11: … — не виконується",
                ),
                control(
                    "X12",
                    false,
                    ControlSeverity::Error,
                    "Контроль X12: … — не виконується",
                ),
                control(
                    "X2",
                    true,
                    ControlSeverity::Warning,
                    "Контроль X2: … — виконано",
                ),
            ],
            diagnostics: vec![
                diag(
                    Severity::Error,
                    "statements.negative_asset_balance",
                    "Рахунок 283 має кредитове сальдо",
                ),
                diag(Severity::Error, "statements.control_failed", "1300 = 1900"),
                diag(
                    Severity::Warning,
                    "statements.control_failed",
                    "1165 ≥ 1166 + 1167",
                ),
                diag(
                    Severity::Error,
                    "statements.equity_end_mismatch",
                    "4300 ≠ 1495",
                ),
                diag(
                    Severity::Error,
                    "statements.comparatives_split_required",
                    "розкладіть рядки",
                ),
                diag(Severity::Error, "some_new_error", "нова помилка форми"),
                diag(
                    Severity::Warning,
                    "statements.cash_flow_item_missing",
                    "без статті",
                ),
            ],
        };
        let texts = |code: &str| -> Vec<String> {
            rule(code)
                .findings(&org, date, &set)
                .into_iter()
                .map(|f| f.message)
                .collect()
        };
        assert_eq!(
            texts("statements.cf_cash_eq_bs"),
            ["Контроль X1: … — не виконується"]
        );
        assert_eq!(
            texts("statements.equity_links"),
            ["Контроль X3: … — не виконується", "4300 ≠ 1495"]
        );
        assert_eq!(
            texts("statements.oci_matches_equity"),
            ["Контроль X4: … — не виконується"]
        );
        assert_eq!(
            texts("statements.cf_indirect_eq_is"),
            ["Контроль X7: … — не виконується"]
        );
        assert_eq!(
            texts("statements.profit_tax_return_matches_is"),
            ["Контроль X11: … — не виконується"]
        );
        assert_eq!(
            texts("statements.framework_by_category"),
            ["Контроль X12: … — не виконується"]
        );
        assert!(texts("statements.profit_eq_retained_change").is_empty());
        assert_eq!(
            texts("statements.lines_match_ledger"),
            ["Рахунок 283 має кредитове сальдо"]
        );
        assert_eq!(
            texts("statements.comparatives_complete"),
            ["розкладіть рядки"]
        );
        assert_eq!(
            texts("statements.cash_flow_items_classified"),
            ["без статті"]
        );
        // The errors of the editions and every error that no rule names; a warning of an edition
        // control is not a rule.
        assert_eq!(
            texts(EDITION_LINE_CONTROLS),
            ["1300 = 1900", "нова помилка форми"]
        );
    }
}
