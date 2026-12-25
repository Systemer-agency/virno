//! Editions of the financial statement forms as data.
//!
//! An edition is a JSON package `statements/editions/<form>@<edition>.json` embedded into the
//! binary. It holds the lines of the form with their codes, labels and kinds; the mapping of the
//! chart of accounts (Наказ 291) to the lines; the formulas of the totals; the lines protected from
//! the rounding apportionment; the roots of the rounding (algorithm R); the control relations of
//! the form; the presentation step (1-м, 2-м, 1-мс, 2-мс: 0,1 тис. грн; forms 1–5: 1 тис. грн) and
//! the period of validity. A new edition of a form (наказ Мінфіну № 483 від 15.09.2026, from
//! 01.01.2027) is a new file, not new code.
//!
//! The edition of a period is the latest one with `validFrom ≤ periodTo ≤ validTo`; the accounting
//! policy option `statements.editionOverride` and the `edition` parameter of the reports pick one
//! by hand.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

/// Kind of a form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsFormKind")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FormKind {
    /// Balance sheet (Ф1, 1-м, 1-мс): balances at the beginning of the year and at the date.
    Balance,
    /// Income statement (Ф2, 2-м, 2-мс): turnovers of the period and of the same period of the
    /// previous year.
    Income,
    /// Cash flow statement, direct method (Ф3).
    CashFlow,
    /// Cash flow statement, indirect method (Ф3-н).
    CashFlowIndirect,
    /// Statement of changes in equity (Ф4): a table of rows by columns (графи 3–10).
    Equity,
    /// Notes to the annual statements (Ф5): several tables.
    Notes,
}

/// Set of statements (НП(С)БО 25 додатки 1, 2; НП(С)БО 1).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Hash,
    schemars::JsonSchema,
    engine::CodeEnum,
)]
#[schemars(rename = "StatementsFramework")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Framework {
    /// Micro enterprise: forms 1-мс, 2-мс (НП(С)БО 25, додаток 2).
    #[value(
        code = "MICRO",
        label = "фінансова звітність мікропідприємства (форми № 1-мс, № 2-мс)"
    )]
    Micro,
    /// Small enterprise: forms 1-м, 2-м (НП(С)БО 25, додаток 1).
    #[value(
        code = "SMALL",
        label = "фінансова звітність малого підприємства (форми № 1-м, № 2-м)"
    )]
    Small,
    /// Full set: forms 1–5 (НП(С)БО 1).
    #[value(code = "FULL", label = "повна фінансова звітність (форми № 1–5)")]
    Full,
}

impl Framework {
    /// The set of statements chosen in the card of the organization (`reportingFramework`).
    pub fn of(f: engine::core_catalogs::ReportingFramework) -> Framework {
        use engine::core_catalogs::ReportingFramework as R;
        match f {
            R::Micro => Framework::Micro,
            R::Small => Framework::Small,
            R::Full => Framework::Full,
        }
    }

    /// Balance sheet and income statement forms of the set.
    pub fn balance_form(self) -> &'static str {
        match self {
            Framework::Micro => "1-мс",
            Framework::Small => "1-м",
            Framework::Full => "1",
        }
    }

    pub fn income_form(self) -> &'static str {
        match self {
            Framework::Micro => "2-мс",
            Framework::Small => "2-м",
            Framework::Full => "2",
        }
    }
}

/// Normal side of a balance sheet line: an asset takes `debit − credit` of the balance parts
/// mapped to it, an equity or liability line (and a contra-asset memo such as 1012 «знос»)
/// takes `credit − debit`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[schemars(rename = "StatementsSide")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Side {
    #[default]
    Dr,
    Cr,
}

/// Kind of a line.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[schemars(rename = "StatementsLineKind")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineKind {
    /// Section title without a value.
    Header,
    /// Value from the mapping (balance parts, turnovers, cash flows, …).
    #[default]
    Accounts,
    /// A «у тому числі» line: has its own rules, is not a component of its parent, is rounded on
    /// its own and is not more than the rounded parent.
    Memo,
    /// Linear combination of other lines (`formula`).
    Formula,
    /// Signed result with a profit / loss pair (2090/2095, 2190/2195, 2290/2295, 2350/2355): the
    /// value is kept under `code` with its sign; the form shows a profit in `code` and a loss
    /// in `loss` as a positive number in parentheses.
    Result,
}

/// Filter of balance parts or turnovers by the code of a subconto value (catalog item code).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsSubFilter")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubFilter {
    /// Kind of subconto (`tax`, `term`, `income_item`, `expense_item`, …).
    pub kind: String,
    /// Codes of the catalog items.
    pub codes: Vec<String>,
}

/// Sign of a turnover rule: income `credit − debit`, expense `debit − credit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsTurnoverSign")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TurnoverSign {
    Income,
    Expense,
}

/// Element of operating expenses (П(С)БО 16, п. 30).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    Hash,
    schemars::JsonSchema,
)]
#[schemars(rename = "StatementsElement")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Element {
    Materials,
    Labor,
    Social,
    Depreciation,
    Other,
}

/// A rule of a line value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsRule")]
#[serde(
    rename_all = "SCREAMING_SNAKE_CASE",
    tag = "source",
    deny_unknown_fields
)]
pub enum Rule {
    /// Balance parts of the accounts (memo and hidden lines of the balance sheet): `side` takes the
    /// debit parts, the credit parts or both (netted by the normal side of the line).
    #[serde(rename_all = "camelCase")]
    Balance {
        accounts: Vec<String>,
        #[serde(default)]
        exclude: Vec<String>,
        side: BalanceSide,
        #[serde(default)]
        sub: Option<SubFilter>,
    },
    /// Turnovers of the period without the closing entries against 79.
    #[serde(rename_all = "camelCase")]
    Turnover {
        accounts: Vec<String>,
        #[serde(default)]
        exclude: Vec<String>,
        sign: TurnoverSign,
        #[serde(default)]
        sub: Option<SubFilter>,
        /// Only against these corresponding accounts (any if empty).
        #[serde(default)]
        corr: Vec<String>,
        /// Not against these corresponding accounts (79 is always excluded).
        #[serde(default)]
        exclude_corr: Vec<String>,
    },
    /// Element of operating expenses (section II of 2-м, section III of Ф2).
    #[serde(rename_all = "camelCase")]
    Element { element: Element },
}

/// Which part of a balance a memo rule takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsBalanceSide")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BalanceSide {
    Dr,
    Cr,
    Net,
}

/// A line of a form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsLineDef")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LineDef {
    /// Code of the line (empty for a header).
    #[serde(default)]
    pub code: String,
    pub label: String,
    #[serde(default)]
    pub kind: LineKind,
    /// `assets` / `liabilities` for the balance sheet; free text for other forms.
    #[serde(default)]
    pub section: String,
    /// Normal side of a balance sheet line.
    #[serde(default)]
    pub normal: Side,
    /// Printed in parentheses, kept as a positive number.
    #[serde(default)]
    pub bracket: bool,
    /// Formula of a `formula` or `result` line: `1001-1002`, `1000+1005+1010`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The «інші» components of the formula, which take the rounding difference first («різниця
    /// переноситься на один із рядків-складових, бажано на рядок "інших" доходів або витрат
    /// відповідної формули»): 2190 → 2120, 2180.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    /// The components of the formula that take a rounding difference only after all the others (the
    /// registered capital 1400 in 1495).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub last: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Loss line of a `result` line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss: Option<String>,
    /// Label of the loss line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loss_label: Option<String>,
    /// Parent of a memo line (the memo is not more than the parent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// What fills the value of the line: the ledger (the default), nothing (a hidden helper line of
    /// a formula, an always empty line) or the accountant.
    #[serde(default, skip_serializing_if = "LineFill::is_ledger")]
    pub fill: LineFill,
    /// Indent level on the printed form.
    #[serde(default)]
    pub level: u8,
    /// The line may be negative (1420, 2290 and 2350 of 2-м, 2300): printed in parentheses.
    #[serde(default)]
    pub any_sign: bool,
    /// A remark on the line (e.g. «(перевірити) …»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// What fills the value of a line of a form.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[schemars(rename = "StatementsLineFill")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineFill {
    /// The ledger, by the map of the edition or the formula of the line.
    #[default]
    Ledger,
    /// A helper line of a formula: not printed, not exported.
    Hidden,
    /// A line of insurers, pension funds and banks: always empty.
    Blank,
    /// The accountant enters the value with a reason (`statements.manualLine.set`); it is zero
    /// without an entry. This is line 2310 of form 2-мс, whose content the ledger does not give
    /// (НП(С)БО 25 розд. III п. 2.7).
    Manual,
}

impl LineFill {
    fn is_ledger(&self) -> bool {
        *self == LineFill::Ledger
    }
}

impl LineDef {
    pub fn has_value(&self) -> bool {
        self.kind != LineKind::Header && !self.code.is_empty()
    }
}

/// A mapping rule of the balance sheet: accounts starting with `prefix` (the longest prefix
/// wins; among rules of the same prefix a rule whose subconto filter matches wins).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsMapRule")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MapRule {
    pub prefix: String,
    /// Line of the debit part of the balance.
    #[serde(rename = "dr")]
    pub dr_line: String,
    /// Line of the credit part of the balance.
    #[serde(rename = "cr")]
    pub cr_line: String,
    /// Line of the part of the balance to be written off later than twelve months after the
    /// balance date, by the schedule of the deferral object (39; НП(С)БО 1 розд. I п. 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_current: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sub: Option<SubFilter>,
    /// A fallback by class for sub-accounts added by the user: warns «додайте правило в мапу».
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fallback: bool,
    /// A remark shown when the rule receives a balance (provisional mapping, «(перевірити)»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostic: Option<String>,
}

/// Severity of a control relation; its code is the serde form, as it appears in the results of the
/// controls.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    engine::CodeEnum,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
)]
#[code_enum(closed)]
#[schemars(rename = "StatementsControlSeverity")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ControlSeverity {
    #[value(code = "ERROR")]
    Error,
    #[value(code = "WARNING")]
    Warning,
    #[value(code = "INFO")]
    Info,
}

/// A control relation inside the form: `left op right`, sums of line codes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsControlDef")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlDef {
    pub id: String,
    pub severity: ControlSeverity,
    /// `1300 = 1900`, `1135 >= 1136`, `1165 >= 1166 + 1167`.
    pub expr: String,
    pub label: String,
}

/// A column of a table form (Ф4, Ф5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsColumnDef")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnDef {
    pub key: String,
    pub label: String,
    /// Formula over the other columns of the same row (`3+4+5+6+7-8-9`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default)]
    pub bracket: bool,
}

/// A table of a table form (Ф4: one; Ф5: one per section).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsTableDef")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableDef {
    /// Code of the table (Ф5 section: `I`, `II`, …).
    pub code: String,
    pub title: String,
    pub columns: Vec<ColumnDef>,
    pub rows: Vec<LineDef>,
    /// Rows rounded first in every column.
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub protected: Vec<String>,
    /// The table is printed in landscape.
    #[serde(default)]
    pub landscape: bool,
}

/// Part of the DPS XML a form fills (codes J09…).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsXmlDef")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct XmlDef {
    /// Code of the DPS form (`J0901107`).
    pub form: String,
    /// Tag column of the first and the second value column (`G3`, `G4`).
    pub columns: Vec<String>,
}

/// An edition of a form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsEdition")]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Edition {
    /// Code of the form: `1-м`, `2-м`, `1-мс`, `2-мс`, `1`, `2`, `3`, `3-н`, `4`, `5`.
    pub form: String,
    /// Code of the edition: `2026.1`, `2027.1`, `2013.1`.
    pub edition: String,
    pub kind: FormKind,
    pub framework: Framework,
    /// «Баланс (Звіт про фінансовий стан)».
    pub title: String,
    /// Title on the printed form with its number: «1. Баланс».
    pub print_title: String,
    /// Code by ДКУД (empty when unknown — «(перевірити)»).
    #[serde(default)]
    pub dkud: String,
    /// The lines of the reference to the approved form (the top right corner of the form).
    pub appendix: Vec<String>,
    /// The act that approved the form (and its changes).
    pub norm: String,
    /// The first period end the edition applies to.
    pub valid_from: NaiveDate,
    /// The last period end the edition applies to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub valid_to: Option<NaiveDate>,
    /// Presentation step in hryvnias: 100 (0,1 тис. грн) or 1000 (1 тис. грн).
    pub step: u32,
    /// Unit of measure printed in the form header.
    pub unit: String,
    /// Whether the lines were checked against the official form (`verified: false` if not).
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub roots: Vec<String>,
    #[serde(default)]
    pub protected: Vec<String>,
    #[serde(default)]
    pub lines: Vec<LineDef>,
    #[serde(default)]
    pub map: Vec<MapRule>,
    #[serde(default)]
    pub tables: Vec<TableDef>,
    #[serde(default)]
    pub controls: Vec<ControlDef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub xml: Option<XmlDef>,
    /// Remarks on the edition.
    #[serde(default)]
    pub notes: Vec<String>,
}

/// One term of a formula: sign and line code.
pub type Term = (i64, String);

/// Parses a formula: `1001-1002`, `+2000+2120`, `3+4+5-8-9`. Codes are digits and dots.
pub fn parse_formula(text: &str) -> Result<Vec<Term>, String> {
    let mut out = Vec::new();
    let mut pending: Option<i64> = None;
    let mut code = String::new();
    for ch in text.chars().filter(|c| !c.is_whitespace()) {
        match ch {
            '+' | '-' => {
                if !code.is_empty() {
                    // saturate: a term without a sign before it is added
                    out.push((pending.unwrap_or(1), std::mem::take(&mut code)));
                } else if pending.is_some() {
                    return Err(format!("у формулі «{text}» два знаки поспіль"));
                }
                pending = Some(if ch == '-' { -1 } else { 1 });
            }
            c if c.is_ascii_alphanumeric() || c == '.' => code.push(c),
            c => return Err(format!("у формулі «{text}» недопустимий символ «{c}»")),
        }
    }
    if code.is_empty() {
        return Err(format!("формула «{text}» закінчується знаком або порожня"));
    }
    // saturate: a term without a sign before it is added
    out.push((pending.unwrap_or(1), code));
    Ok(out)
}

/// Comparison of a control relation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[schemars(rename = "StatementsOp")]
pub enum Op {
    Eq,
    Ge,
    Le,
}

/// Parses a control expression into `(left, op, right)`.
pub fn parse_control(expr: &str) -> Result<(Vec<Term>, Op, Vec<Term>), String> {
    for (token, op) in [(">=", Op::Ge), ("<=", Op::Le), ("=", Op::Eq)] {
        if let Some((l, r)) = expr.split_once(token) {
            return Ok((parse_formula(l)?, op, parse_formula(r)?));
        }
    }
    Err(format!("у контролі «{expr}» немає порівняння (=, >=, <=)"))
}

impl Edition {
    /// `<form>@<edition>`, the mapping version shown on the reports.
    pub fn id(&self) -> String {
        format!("{}@{}", self.form, self.edition)
    }

    pub fn applies_to(&self, period_end: NaiveDate) -> bool {
        self.valid_from <= period_end && self.valid_to.is_none_or(|to| period_end <= to)
    }

    pub fn line(&self, code: &str) -> Option<&LineDef> {
        self.lines.iter().find(|l| l.code == code)
    }

    /// Lines with values in form order.
    pub fn value_lines(&self) -> impl Iterator<Item = &LineDef> {
        self.lines.iter().filter(|l| l.has_value())
    }

    pub fn formula(&self, code: &str) -> Option<Vec<Term>> {
        self.line(code)
            .and_then(|l| l.formula.as_deref())
            // saturate: a formula of the edition parses (the editions are checked by their tests);
            // none means no formula
            .and_then(|f| parse_formula(f).ok())
    }

    pub fn table(&self, code: &str) -> Option<&TableDef> {
        self.tables.iter().find(|t| t.code == code)
    }

    /// Display name: «форма № 1-м (видання 2026.1)».
    pub fn display(&self) -> String {
        format!("форма № {} (видання {})", self.form, self.edition)
    }

    /// The mapping rule of a balance part of `account` whose subconto codes are `codes` (kind →
    /// code): the longest prefix wins, and among the rules of that prefix a rule with a matching
    /// subconto filter beats one without a filter.
    pub fn map_rule(
        &self,
        account: &str,
        mut sub_code: impl FnMut(&str) -> Option<String>,
    ) -> Option<&MapRule> {
        match self.try_map_rule(account, |kind| {
            Ok::<_, std::convert::Infallible>(sub_code(kind))
        }) {
            Ok(rule) => rule,
            Err(never) => match never {},
        }
    }

    /// Like [`Edition::map_rule`], but reading a subconto code may fail; the failure is returned,
    /// not treated as a rule that does not match.
    pub fn try_map_rule<E>(
        &self,
        account: &str,
        mut sub_code: impl FnMut(&str) -> std::result::Result<Option<String>, E>,
    ) -> std::result::Result<Option<&MapRule>, E> {
        let mut best: Option<&MapRule> = None;
        for r in &self.map {
            if !account.starts_with(&r.prefix) {
                continue;
            }
            if let Some(f) = &r.sub {
                match sub_code(&f.kind)? {
                    Some(code) if f.codes.contains(&code) => {}
                    _ => continue,
                }
            }
            let better = match best {
                None => true,
                Some(b) => {
                    r.prefix.len() > b.prefix.len()
                        || (r.prefix.len() == b.prefix.len() && r.sub.is_some() && b.sub.is_none())
                }
            };
            if better {
                best = Some(r);
            }
        }
        Ok(best)
    }

    /// Kinds of subconto some rule of `account` filters on.
    pub fn map_sub_kinds(&self, account: &str) -> BTreeSet<&str> {
        self.map
            .iter()
            .filter(|r| account.starts_with(&r.prefix))
            .filter_map(|r| r.sub.as_ref().map(|s| s.kind.as_str()))
            .collect()
    }

    /// Problems of the definition: unknown lines in formulas, rules and controls, duplicate
    /// codes, map rules to lines that are not account lines, protected and root lines that do
    /// not exist. A loaded edition has none (tested); the list is shown to the reviewer.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let id = self.id();
        if self.step != 100 && self.step != 1000 {
            out.push(format!(
                "{id}: крок подання {} (має бути 100 або 1000)",
                self.step
            ));
        }
        let codes = check_lines(&id, &self.lines, "", &mut out);
        for r in &self.map {
            for code in [&r.dr_line, &r.cr_line].into_iter().chain(&r.non_current) {
                match self.line(code) {
                    Some(l) if l.kind == LineKind::Accounts => {}
                    Some(_) => out.push(format!(
                        "{id}: правило {} веде на рядок {code}, який не є рядком рахунків",
                        r.prefix
                    )),
                    None => out.push(format!(
                        "{id}: правило {} веде на невідомий рядок {code}",
                        r.prefix
                    )),
                }
            }
        }
        for code in self.roots.iter().chain(&self.protected) {
            if !codes.contains(code.as_str()) {
                out.push(format!(
                    "{id}: рядок {code} (корінь або захищений) невідомий"
                ));
            }
        }
        for c in &self.controls {
            match parse_control(&c.expr) {
                Ok((l, _, r)) => {
                    for (_, code) in l.iter().chain(&r) {
                        if !codes.contains(code.as_str()) {
                            out.push(format!(
                                "{id}: контроль {} посилається на невідомий рядок {code}",
                                c.id
                            ));
                        }
                    }
                }
                Err(e) => out.push(format!("{id}: контроль {}: {e}", c.id)),
            }
        }
        for t in &self.tables {
            let scope = format!(", таблиця {}", t.code);
            let rows = check_lines(&id, &t.rows, &scope, &mut out);
            let keys: BTreeSet<&str> = t.columns.iter().map(|c| c.key.as_str()).collect();
            for c in &t.columns {
                if let Some(f) = &c.formula {
                    match parse_formula(f) {
                        Ok(terms) => {
                            for (_, k) in terms {
                                if !keys.contains(k.as_str()) {
                                    out.push(format!(
                                        "{id}{scope}: формула графи {} посилається на невідому графу {k}",
                                        c.key
                                    ));
                                }
                            }
                        }
                        Err(e) => out.push(format!("{id}{scope}: графа {}: {e}", c.key)),
                    }
                }
            }
            for code in t.roots.iter().chain(&t.protected) {
                if !rows.contains(code.as_str()) {
                    out.push(format!("{id}{scope}: рядок {code} невідомий"));
                }
            }
        }
        out
    }
}

fn check_lines<'a>(
    id: &str,
    lines: &'a [LineDef],
    scope: &str,
    out: &mut Vec<String>,
) -> BTreeSet<&'a str> {
    let mut codes = BTreeSet::new();
    for l in lines.iter().filter(|l| l.has_value()) {
        if !codes.insert(l.code.as_str()) {
            out.push(format!("{id}{scope}: рядок {} повторюється", l.code));
        }
        if let Some(loss) = &l.loss
            && !codes.insert(loss.as_str())
        {
            out.push(format!("{id}{scope}: рядок {loss} повторюється"));
        }
    }
    for l in lines.iter().filter(|l| l.has_value()) {
        match (&l.kind, &l.formula) {
            (LineKind::Formula | LineKind::Result, None) => {
                out.push(format!("{id}{scope}: рядок {} без формули", l.code))
            }
            (_, Some(f)) => match parse_formula(f) {
                Ok(terms) => {
                    for (_, c) in &terms {
                        if !codes.contains(c.as_str()) {
                            out.push(format!(
                                "{id}{scope}: формула рядка {} посилається на невідомий рядок {c}",
                                l.code
                            ));
                        }
                    }
                    for o in l.others.iter().chain(&l.last) {
                        if !terms.iter().any(|(_, c)| c == o) {
                            out.push(format!(
                                "{id}{scope}: рядок {o} (бере різницю округлення) не є складовою формули рядка {}",
                                l.code
                            ));
                        }
                    }
                }
                Err(e) => out.push(format!("{id}{scope}: рядок {}: {e}", l.code)),
            },
            (_, None) if !l.others.is_empty() || !l.last.is_empty() => out.push(format!(
                "{id}{scope}: рядок {} має рядки, що беруть різницю округлення, але не має формули",
                l.code
            )),
            _ => {}
        }
        if l.kind == LineKind::Result && l.loss.is_none() {
            out.push(format!("{id}{scope}: рядок {} без рядка збитку", l.code));
        }
        if let Some(p) = &l.parent
            && !codes.contains(p.as_str())
        {
            out.push(format!(
                "{id}{scope}: батьківський рядок {p} рядка {} невідомий",
                l.code
            ));
        }
    }
    codes
}

macro_rules! editions {
    ($($file:literal),* $(,)?) => {
        &[$(($file, include_str!(concat!("editions/", $file)))),*]
    };
}

/// The embedded edition packages.
const SOURCES: &[(&str, &str)] = editions![
    "1-m@2026.1.json",
    "2-m@2026.1.json",
    "1-m@2027.1.json",
    "2-m@2027.1.json",
    "1-ms@2026.1.json",
    "2-ms@2026.1.json",
    "1-ms@2027.1.json",
    "2-ms@2027.1.json",
    "1@2013.1.json",
    "2@2013.1.json",
    "3@2013.1.json",
    "3-n@2013.1.json",
    "4@2013.1.json",
    "5@2013.1.json",
];

#[expect(
    clippy::panic,
    reason = "the editions are files of the binary (`include_str!`); one that is not an edition is an error of the build, caught by the unit tests of this module on the first `all()`"
)]
static EDITIONS: LazyLock<Vec<Edition>> = LazyLock::new(|| {
    SOURCES
        .iter()
        .map(|(file, text)| {
            serde_json::from_str::<Edition>(text)
                .unwrap_or_else(|e| panic!("видання {file} некоректне: {e}"))
        })
        .collect()
});

/// Every embedded edition.
pub fn all() -> &'static [Edition] {
    &EDITIONS
}

/// Canonical code of a form from user input (`1-м`, `1м`, `1m`, `ф1`, `f1`, `1`, `3-н`, …).
pub fn form_code(text: &str) -> Option<&'static str> {
    let t: String = text
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| !matches!(c, ' ' | '№'))
        .collect();
    let t = t
        .trim_start_matches("форма")
        .trim_start_matches("ф")
        .trim_start_matches('f')
        .replace('m', "м")
        .replace('s', "с")
        .replace('n', "н");
    let code = match t.as_str() {
        "1-м" | "1м" => "1-м",
        "2-м" | "2м" => "2-м",
        "1-мс" | "1мс" => "1-мс",
        "2-мс" | "2мс" => "2-мс",
        "1" => "1",
        "2" => "2",
        "3" => "3",
        "3-н" | "3н" => "3-н",
        "4" => "4",
        "5" => "5",
        _ => return None,
    };
    Some(code)
}

/// The edition of `form` that applies to a period ending `period_end`, or the one named by
/// `override_edition`.
pub fn select(
    form: &str,
    period_end: NaiveDate,
    override_edition: Option<&str>,
) -> Result<&'static Edition, String> {
    let of_form: Vec<&Edition> = all().iter().filter(|e| e.form == form).collect();
    if of_form.is_empty() {
        return Err(format!("Невідома форма фінансової звітності «{form}»"));
    }
    if let Some(ed) = override_edition.filter(|s| !s.trim().is_empty()) {
        return of_form
            .iter()
            .find(|e| e.edition == ed.trim())
            .copied()
            .ok_or_else(|| {
                format!(
                    "Форма № {form} не має видання {ed}: доступні {}",
                    of_form
                        .iter()
                        .map(|e| e.edition.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            });
    }
    of_form
        .iter()
        .filter(|e| e.applies_to(period_end))
        .max_by_key(|e| e.valid_from)
        .copied()
        .ok_or_else(|| {
            format!(
                "Для форми № {form} немає видання, чинного на {}",
                kernel::format_date_ua(period_end)
            )
        })
}

/// Edition by `form@edition`.
pub fn by_id(id: &str) -> Option<&'static Edition> {
    all().iter().find(|e| e.id() == id)
}

/// Codes of every value line of an edition, with their table code for table forms.
pub fn codes(e: &Edition) -> BTreeMap<String, &LineDef> {
    let mut out = BTreeMap::new();
    for l in e.value_lines() {
        out.insert(l.code.clone(), l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn every_edition_loads_without_problems() {
        assert_eq!(all().len(), SOURCES.len());
        let mut ids = BTreeSet::new();
        for e in all() {
            assert!(ids.insert(e.id()), "duplicate {}", e.id());
            let p = e.problems();
            assert!(p.is_empty(), "{}: {p:#?}", e.id());
        }
    }

    /// The files of the editions are named in Latin letters (no file in the repository has a name
    /// outside ASCII). This applies to the file names only: the edition ids that databases, the API
    /// and the XML know stay those of the forms (`1-м@2026.1`, `3-н@2013.1`).
    #[test]
    fn the_files_are_latin_and_the_ids_of_the_editions_are_the_forms() {
        let latin = |form: &str| form.replace("мс", "ms").replace('м', "m").replace('н', "n");
        for ((file, _), e) in SOURCES.iter().zip(all()) {
            assert!(file.is_ascii(), "{file}");
            assert_eq!(*file, format!("{}@{}.json", latin(&e.form), e.edition));
        }
        let ids: BTreeSet<String> = all().iter().map(Edition::id).collect();
        for id in [
            "1-м@2026.1",
            "1-м@2027.1",
            "2-м@2026.1",
            "2-м@2027.1",
            "1-мс@2026.1",
            "1-мс@2027.1",
            "2-мс@2026.1",
            "2-мс@2027.1",
            "3-н@2013.1",
            "1@2013.1",
        ] {
            assert!(ids.contains(id), "{id} not among {ids:?}");
        }
        assert!(
            ids.iter()
                .all(|id| !id.contains("-m") && !id.contains("-n")),
            "{ids:?}"
        );
    }

    #[test]
    fn formulas_parse() {
        assert_eq!(
            parse_formula("1001-1002").unwrap(),
            vec![(1, "1001".to_string()), (-1, "1002".to_string())]
        );
        assert_eq!(
            parse_formula(" +2000 + 2120 ").unwrap(),
            vec![(1, "2000".to_string()), (1, "2120".to_string())]
        );
        assert_eq!(
            parse_formula("1020.1+1021-1022").unwrap()[0],
            (1, "1020.1".to_string())
        );
        assert!(parse_formula("1000+").is_err());
        assert!(parse_formula("").is_err());
        assert!(parse_formula("1000*2").is_err());
        let (l, op, r) = parse_control("1165 >= 1166 + 1167").unwrap();
        assert_eq!(op, Op::Ge);
        assert_eq!(l.len(), 1);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn edition_by_period_end() {
        // 2026.1 up to 31.12.2026 inclusive, 2027.1 from Q1 2027
        assert_eq!(
            select("1-м", d("2026-12-31"), None).unwrap().edition,
            "2026.1"
        );
        assert_eq!(
            select("1-м", d("2026-03-31"), None).unwrap().edition,
            "2026.1"
        );
        assert_eq!(
            select("1-м", d("2027-03-31"), None).unwrap().edition,
            "2027.1"
        );
        assert_eq!(
            select("2-мс", d("2027-12-31"), None).unwrap().edition,
            "2027.1"
        );
        assert_eq!(
            select("1", d("2026-12-31"), None).unwrap().edition,
            "2013.1"
        );
        assert_eq!(
            select("2-м", d("2026-12-31"), Some("2027.1"))
                .unwrap()
                .edition,
            "2027.1"
        );
        assert!(select("2-м", d("2026-12-31"), Some("2030.1")).is_err());
        assert!(select("7", d("2026-12-31"), None).is_err());
    }

    #[test]
    fn steps_follow_c13() {
        // 1-м, 2-м, 1-мс and 2-мс use 0,1 тис. грн; Ф1–Ф5 use 1 тис. грн.
        for e in all() {
            let want = match e.framework {
                Framework::Full => 1000,
                Framework::Small | Framework::Micro => 100,
            };
            assert_eq!(e.step, want, "{}", e.id());
        }
    }

    #[test]
    fn form_codes() {
        assert_eq!(form_code("1-м"), Some("1-м"));
        assert_eq!(form_code("1m"), Some("1-м"));
        assert_eq!(form_code("2-МС"), Some("2-мс"));
        assert_eq!(form_code("2ms"), Some("2-мс"));
        assert_eq!(form_code("ф1"), Some("1"));
        assert_eq!(form_code("Форма № 3-н"), Some("3-н"));
        assert_eq!(form_code("f4"), Some("4"));
        assert_eq!(form_code("6"), None);
    }

    #[test]
    fn map_rule_longest_prefix_and_subconto() {
        let e = select("1", d("2026-12-31"), None).unwrap();
        let none = |_: &str| None;
        assert_eq!(e.map_rule("281", none).unwrap().dr_line, "1104");
        assert_eq!(e.map_rule("286", none).unwrap().dr_line, "1200");
        assert_eq!(e.map_rule("471", none).unwrap().cr_line, "1660");
        let long = |k: &str| (k == "term").then(|| "long".to_string());
        assert_eq!(e.map_rule("471", long).unwrap().cr_line, "1520");
        assert!(e.map_rule("00", none).is_none());
    }
}
