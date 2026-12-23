//! The address of an explanation subject: `<kind>:<path>`, where the path of a field is its
//! `fieldStates` path ([`crate::field_states`]).
//!
//! | kind | path | example |
//! |---|---|---|
//! | `field` | a header field, or `<table>/<row>/<field>` (rows from zero) | `field:avgDaily`, `field:taxes/3/pdfo` |
//! | `total` | a document total | `total:toPay` |
//! | `entry` | `<source>/<line>` of a GL entry of the document | `entry:primary/12` |
//! | `movement` | `<register>/<source>/<line>/<resource>` | `movement:payroll.taxes/primary/4/amount` |
//! | `step` | `<closing step>/<key>` on the closing document | `step:payroll.vacation_reserve/2026-03` |
//! | `cell` | `<row>/<column>` of a report: computed on demand, never stored | `cell:12/amount` |
//!
//! A row number is exact only within one version of the document.

use std::cmp::Ordering;
use std::fmt;

/// The kind of a subject.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SubjectKind {
    Field,
    Total,
    Entry,
    Movement,
    Step,
    Cell,
}

impl SubjectKind {
    pub const ALL: [SubjectKind; 6] = [
        SubjectKind::Field,
        SubjectKind::Total,
        SubjectKind::Entry,
        SubjectKind::Movement,
        SubjectKind::Step,
        SubjectKind::Cell,
    ];

    /// The prefix of the address (`field`).
    pub fn code(self) -> &'static str {
        match self {
            SubjectKind::Field => "field",
            SubjectKind::Total => "total",
            SubjectKind::Entry => "entry",
            SubjectKind::Movement => "movement",
            SubjectKind::Step => "step",
            SubjectKind::Cell => "cell",
        }
    }

    pub fn parse(code: &str) -> Option<SubjectKind> {
        SubjectKind::ALL.into_iter().find(|k| k.code() == code)
    }

    /// Whether an explanation of this kind is stored with the version of a document (a cell
    /// of a report is computed when it is read).
    pub fn is_stored(self) -> bool {
        self != SubjectKind::Cell
    }
}

/// The address of a subject, valid under the grammar of its kind.
///
/// ```
/// use engine::explain::Subject;
/// let s = Subject::cell("taxes", 3, "pdfo");
/// assert_eq!(s.to_string(), "field:taxes/3/pdfo");
/// assert_eq!(Subject::parse("field:taxes/3/pdfo"), Ok(s.clone()));
/// assert_eq!(s.field_path(), Some("taxes/3/pdfo"));
/// assert!(Subject::parse("field:taxes/03/pdfo").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Subject {
    kind: SubjectKind,
    path: String,
}

/// An identifier of a field, a table, a total or a resource: a Latin letter, then letters,
/// digits, `_`.
fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The form of a code of a source, a register or a closing step: lowercase Latin letters, digits
/// and `_`, in non-empty segments joined by `.` (`<space>.<name>` of a module code:
/// `closing.profit_tax`).
fn is_code(s: &str) -> bool {
    s.split('.').all(|seg| {
        !seg.is_empty()
            && seg
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    })
}

/// A number without leading zeros (`0`, `12`); `min` is the smallest value allowed.
fn is_number(s: &str, min: u64) -> bool {
    !s.is_empty()
        && s.chars().all(|c| c.is_ascii_digit())
        && (s == "0" || !s.starts_with('0'))
        && s.parse::<u64>().is_ok_and(|n| n >= min)
}

/// Whether `path` is a path of `kind`; `star` allows `*` for a row number (a pattern).
fn path_ok(kind: SubjectKind, path: &str, star: bool) -> bool {
    let parts: Vec<&str> = path.split('/').collect();
    let row = |s: &str, min: u64| is_number(s, min) || (star && s == "*");
    match kind {
        SubjectKind::Field => match parts.as_slice() {
            [field] => is_name(field),
            [table, n, field] => is_name(table) && row(n, 0) && is_name(field),
            _ => false,
        },
        SubjectKind::Total => matches!(parts.as_slice(), [key] if is_name(key)),
        SubjectKind::Entry => {
            matches!(parts.as_slice(), [source, n] if is_code(source) && row(n, 1))
        }
        SubjectKind::Movement => matches!(
            parts.as_slice(),
            [register, source, n, resource]
                if is_code(register) && is_code(source) && row(n, 1) && is_name(resource)
        ),
        SubjectKind::Step => {
            let Some((step, key)) = path.split_once('/') else {
                return false;
            };
            is_code(step) && !key.is_empty() && !key.chars().any(char::is_whitespace)
        }
        SubjectKind::Cell => {
            matches!(parts.as_slice(), [n, column] if row(n, 0) && is_name(column))
        }
    }
}

/// Why an address is not a subject (Ukrainian).
fn invalid(text: &str) -> String {
    format!(
        "«{text}» не є адресою предмета пояснення: очікується «field:<поле>», «field:<таблиця>/<рядок>/<поле>», «total:<підсумок>», «entry:<джерело>/<рядок>», «movement:<регістр>/<джерело>/<рядок>/<ресурс>», «step:<крок>/<ключ>» або «cell:<рядок>/<колонка>»"
    )
}

impl Subject {
    /// Parses an address (`field:taxes/3/pdfo`); the error is the Ukrainian text of 1001.
    pub fn parse(text: &str) -> Result<Subject, String> {
        let (kind, path) = text.split_once(':').ok_or_else(|| invalid(text))?;
        let kind = SubjectKind::parse(kind).ok_or_else(|| invalid(text))?;
        if !path_ok(kind, path, false) {
            return Err(invalid(text));
        }
        Ok(Subject {
            kind,
            path: path.to_string(),
        })
    }

    fn checked(kind: SubjectKind, path: String) -> Subject {
        debug_assert!(path_ok(kind, &path, false), "{}:{path}", kind.code());
        Subject { kind, path }
    }

    /// A header field: `field:<name>`.
    pub fn field(name: impl AsRef<str>) -> Subject {
        Subject::checked(SubjectKind::Field, name.as_ref().to_string())
    }

    /// A cell of a table part: `field:<table>/<row>/<field>`, the row from zero
    /// (`Subject::cell(Payroll::F.taxes, 3, TaxLine::F.pdfo)`).
    pub fn cell(table: impl AsRef<str>, row: usize, field: impl AsRef<str>) -> Subject {
        let (table, field) = (table.as_ref(), field.as_ref());
        Subject::checked(SubjectKind::Field, format!("{table}/{row}/{field}"))
    }

    /// A total of the document: `total:<key>`.
    pub fn total(key: impl AsRef<str>) -> Subject {
        Subject::checked(SubjectKind::Total, key.as_ref().to_string())
    }

    /// A GL entry of the document: `entry:<source>/<line>`.
    pub fn entry(source: &str, line: i64) -> Subject {
        Subject::checked(SubjectKind::Entry, format!("{source}/{line}"))
    }

    /// A resource of a register movement: `movement:<register>/<source>/<line>/<resource>`.
    pub fn movement(register: &str, source: &str, line: i64, resource: &str) -> Subject {
        Subject::checked(
            SubjectKind::Movement,
            format!("{register}/{source}/{line}/{resource}"),
        )
    }

    /// A resource of a movement in the register of record `R`:
    /// `Subject::movement_of::<SettlementMove, _>("primary", 1, SettlementMove::F.amount)`. The
    /// type gives the register, and the resource is one of its fields.
    pub fn movement_of<R: crate::typed::RegisterRecord, T>(
        source: &str,
        line: i64,
        resource: crate::typed::FieldId<T, impl Sized>,
    ) -> Subject {
        Subject::movement(R::CODE, source, line, resource.name())
    }

    /// A closing step: `step:<code>/<key>`.
    pub fn step(code: &str, key: &str) -> Subject {
        Subject::checked(SubjectKind::Step, format!("{code}/{key}"))
    }

    pub fn kind(&self) -> SubjectKind {
        self.kind
    }

    /// The path after `<kind>:`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The path of `fieldStates` of a `field` subject (`taxes/3/pdfo`, `avgDaily`).
    pub fn field_path(&self) -> Option<&str> {
        (self.kind == SubjectKind::Field).then_some(self.path.as_str())
    }

    /// `(table, row, field)` of a cell of a table part.
    pub fn table_cell(&self) -> Option<(&str, usize, &str)> {
        if self.kind != SubjectKind::Field {
            return None;
        }
        let mut parts = self.path.split('/');
        let (Some(t), Some(n), Some(f), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return None;
        };
        Some((t, n.parse().ok()?, f))
    }

    /// The order of a document: by kind, then by the parts of the path, numbers as numbers
    /// (`taxes/2/pdfo` before `taxes/10/pdfo`).
    pub fn natural_cmp(&self, other: &Subject) -> Ordering {
        self.kind
            .cmp(&other.kind)
            .then_with(|| natural_cmp(&self.path, &other.path))
    }
}

/// [`Subject::natural_cmp`] of two paths.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut x = a.split('/');
    let mut y = b.split('/');
    loop {
        match (x.next(), y.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(p), Some(q)) => {
                let o = match (p.parse::<u64>(), q.parse::<u64>()) {
                    (Ok(m), Ok(n)) => m.cmp(&n).then_with(|| p.cmp(q)),
                    _ => p.cmp(q),
                };
                if o != Ordering::Equal {
                    return o;
                }
            }
        }
    }
}

impl fmt::Display for Subject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.code(), self.path)
    }
}

impl std::str::FromStr for Subject {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Subject::parse(s)
    }
}

/// A pattern of the addresses that a calculation rule explains on a document type
/// (`CalcRule::subject`): an address whose row number may be `*`, meaning every row of a column
/// (`field:taxes/*/pdfo`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SubjectPattern {
    kind: SubjectKind,
    path: String,
}

impl SubjectPattern {
    /// Parses a pattern; the error is a Ukrainian text.
    pub fn parse(text: &str) -> Result<SubjectPattern, String> {
        let (kind, path) = text.split_once(':').ok_or_else(|| invalid(text))?;
        let kind = SubjectKind::parse(kind).ok_or_else(|| invalid(text))?;
        if !path_ok(kind, path, true) {
            return Err(invalid(text));
        }
        Ok(SubjectPattern {
            kind,
            path: path.to_string(),
        })
    }

    pub fn kind(&self) -> SubjectKind {
        self.kind
    }

    pub fn path(&self) -> &str {
        &self.path
    }

    /// Whether `subject` is one of the addresses of the pattern.
    pub fn matches(&self, subject: &Subject) -> bool {
        if self.kind != subject.kind {
            return false;
        }
        let mut p = self.path.split('/');
        let mut s = subject.path.split('/');
        loop {
            match (p.next(), s.next()) {
                (None, None) => return true,
                (Some("*"), Some(part)) if part.chars().all(|c| c.is_ascii_digit()) => {}
                (Some(a), Some(b)) if a == b => {}
                _ => return false,
            }
        }
    }
}

impl fmt::Display for SubjectPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.kind.code(), self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_grammar_of_every_kind() {
        for ok in [
            "field:avgDaily",
            "field:taxes/0/pdfo",
            "field:taxes/12/pdfo",
            "total:toPay",
            "entry:primary/12",
            "entry:fx_settlement/1",
            "entry:inventory.costing/1",
            "movement:payroll.taxes/primary/4/amount",
            "step:payroll.vacation_reserve/2026-03",
            "cell:12/amount",
        ] {
            let s = Subject::parse(ok).unwrap_or_else(|e| panic!("{ok}: {e}"));
            assert_eq!(s.to_string(), ok);
        }
        for bad in [
            "",
            "avgDaily",
            "fields:avgDaily",
            "field:",
            "field:taxes/pdfo",
            "field:taxes/01/pdfo",
            "field:taxes/-1/pdfo",
            "field:taxes/*/pdfo",
            "field:taxes/0/pdfo/x",
            "field:1abc",
            "field:avg daily",
            "total:to/pay",
            "entry:primary/0",
            "entry:Primary/1",
            "entry:primary",
            "movement:payroll.taxes/primary/4",
            "step:reserve",
            "step:reserve/",
            "step:reserve/a b",
            "step:closing./2026-03",
            "entry:.costing/1",
            "entry:inventory..costing/1",
            "cell:x/amount",
        ] {
            let e = Subject::parse(bad).expect_err(bad);
            assert!(e.contains("не є адресою предмета"), "{e}");
        }
    }

    #[test]
    fn patterns_match_every_row_of_a_column() {
        let p = SubjectPattern::parse("field:taxes/*/pdfo").unwrap();
        assert!(p.matches(&Subject::cell("taxes", 0, "pdfo")));
        assert!(p.matches(&Subject::cell("taxes", 41, "pdfo")));
        assert!(!p.matches(&Subject::cell("taxes", 1, "esv")));
        assert!(!p.matches(&Subject::cell("esv", 1, "pdfo")));
        assert!(!p.matches(&Subject::field("pdfo")));
        assert!(!p.matches(&Subject::total("pdfo")));
        let exact = SubjectPattern::parse("total:toPay").unwrap();
        assert!(exact.matches(&Subject::total("toPay")));
        assert!(SubjectPattern::parse("field:taxes/x/pdfo").is_err());
    }

    #[test]
    fn rows_are_ordered_as_numbers() {
        let mut v: Vec<Subject> = [
            "field:t/10/a",
            "total:x",
            "field:t/2/b",
            "field:b",
            "field:t/2/a",
        ]
        .iter()
        .map(|s| Subject::parse(s).unwrap())
        .collect();
        v.sort_by(Subject::natural_cmp);
        let texts: Vec<String> = v.iter().map(ToString::to_string).collect();
        assert_eq!(
            texts,
            [
                "field:b",
                "field:t/2/a",
                "field:t/2/b",
                "field:t/10/a",
                "total:x"
            ]
        );
    }

    proptest! {
        /// A built address is valid, reads back equal and names its cell.
        #[test]
        fn a_cell_reads_back(table in "[a-z][a-zA-Z0-9_]{0,8}", row in 0usize..100_000, field in "[a-z][a-zA-Z0-9]{0,8}") {
            let s = Subject::cell(&table, row, &field);
            let back = Subject::parse(&s.to_string()).unwrap();
            prop_assert_eq!(&back, &s);
            prop_assert_eq!(back.table_cell(), Some((table.as_str(), row, field.as_str())));
            let pattern = SubjectPattern::parse(&format!("field:{table}/*/{field}")).unwrap();
            prop_assert!(pattern.matches(&s));
        }

        /// Parsing never panics, and any string that parses prints back unchanged.
        #[test]
        fn parsing_is_total(text in "[a-z:/0-9*_A-Z -]{0,24}") {
            if let Ok(s) = Subject::parse(&text) {
                prop_assert_eq!(s.to_string(), text);
            }
        }
    }
}
