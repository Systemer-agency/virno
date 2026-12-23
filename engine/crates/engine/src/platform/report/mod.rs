//! Report framework: the [`Report`] trait, results, columns, drill-downs and parameters, and the
//! platform's generic reports over the accumulation registers, the audit journal and the
//! reconciliation of the registers with their accounts ([`reconciliation`]). The basic GL reports
//! are in [`crate::accounting::reports`].

pub mod audit_journal;
mod cells;
pub mod reconciliation;
pub(crate) mod registers_report;
pub mod variants;

pub use reconciliation::{REGISTER_RECONCILIATION, RegisterReconciliation};
pub use registers_report::RegisterReport;

use chrono::NaiveDate;
use indexmap::IndexMap;
use kernel::{Amount, Id, Period, Qty};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::fields::{Fields, Row};
use crate::meta::ReportMeta;

pub use cells::ColumnKey;
// `ColumnKind` is declared below, next to `Column`.

/// Registers the platform's generic reports: over the registers, the audit journal and the
/// reconciliation of the registers with their accounts. The engine registers them after the basic
/// reports of the accounting core.
pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    // The reports of the general ledger and the journal of changes are restricted: the bricks
    // `gl_reports` and `audit` give them.
    app.report(RegisterReport).restricted();
    app.report(audit_journal::AuditJournal).restricted();
    app.report(RegisterReconciliation).restricted();
    app.build_step(drill_only_errors);
}

/// A report that opens only through a drill-down ([`ReportMeta::drill_only`]) has no menu
/// placement, neither its own nor one from the default layout.
fn drill_only_errors(app: &mut crate::app::AppBuilder, errors: &mut Vec<String>) {
    for (code, e) in &app.reports {
        if !e.meta.drill_only {
            continue;
        }
        let defaults = app
            .default_placements
            .iter()
            .filter(|(kind, c, _)| {
                *kind == crate::platform::meta::sections::ItemKind::Report && c == code
            })
            .map(|(_, _, p)| p);
        for p in e.meta.placements.iter().chain(defaults) {
            errors.push(format!(
                "report `{code}` opens only by a drill-down (`drill_only`) and cannot be placed \
                 in section `{}`",
                p.section
            ));
        }
    }
}

/// A report: metadata + a function of params.
#[engine_macros::scoped]
pub trait Report: Send + Sync {
    fn meta(&self) -> ReportMeta;
    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult>;
    /// Whether this run prints as an accounting register (the enterprise details and signatures in
    /// PDF and XLSX) although the report is not one by its metadata
    /// ([`ReportMeta::register_form`]): a report builder spec with `signatures`.
    fn prints_as_register(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> bool {
        false
    }
}

/// Column of a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "ReportColumn")]
pub struct Column {
    pub key: String,
    pub label: String,
    /// `string`, `text`, `amount`, `qty`, `price`, `rate`, `date`, `int`: inside the program, the
    /// lower-case code of a [`crate::meta::FieldKind`]; in the API it is the `FieldKind` value
    /// (`"AMOUNT"`, naming standard), accepted in either case.
    #[serde(
        rename = "type",
        serialize_with = "col_type_wire::serialize",
        deserialize_with = "col_type_wire::deserialize"
    )]
    #[schemars(
        with = "String",
        description = "Тип колонки — значення FieldKind: STRING, TEXT, AMOUNT, QTY, PRICE, RATE, DATE, INT"
    )]
    pub col_type: String,
    /// Group header over adjacent columns with the same `group` (two-tier header:
    /// «З кредиту рахунку 30 в дебет рахунків»). Absent → one-tier column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// Full caption of the column for a tooltip (e.g. the name of a corresponding account).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// What the column measures: a flow (turnovers; absent in the API) or a state (a balance, a
    /// remainder, a debt), which is shown in every row that has it, zero included
    /// ([`ColumnMeasure`]).
    #[serde(default, skip_serializing_if = "ColumnMeasure::is_flow")]
    pub measure: ColumnMeasure,
    /// For an amount in a foreign currency: the key of the column that holds the row's currency
    /// code. The column follows its currency column and is blank in hryvnia rows
    /// ([`ReportResult::arrange`]).
    #[serde(
        default,
        rename = "currencyOf",
        skip_serializing_if = "Option::is_none"
    )]
    pub currency_of: Option<String>,
}

/// What a report column measures («Подання сум у звітах»): one rule for every report, on screen, in
/// print and in XLSX.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReportColumnMeasure")]
pub enum ColumnMeasure {
    /// Turnovers, receipts, expenses, accruals: a zero is left blank.
    #[default]
    Flow,
    /// A balance, a remainder or a debt at a point in time. The cell is filled in every row that
    /// has the state («Сальдо на початок / на кінець», the running balance of a card, the balances
    /// of an account in the ОСВ), and a zero is shown as «0,00». A Dt/Kt pair shows a zero on the
    /// debit side ([`ReportRow::balance`]).
    State,
}

impl ColumnMeasure {
    pub fn is_flow(&self) -> bool {
        *self == ColumnMeasure::Flow
    }
}

/// The type of a report column: the codes that `Column::col_type` takes, so no column type is
/// written by hand (`#[column(kind = ColumnKind::Text)]`, [`Column::of_kind`]). Print, XLSX and the
/// client format a cell by it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnKind {
    /// Hryvnias or an amount in the currency of a `currencyOf` column.
    Amount,
    Qty,
    Price,
    /// An exchange rate.
    Rate,
    Decimal,
    Int,
    Date,
    /// A month (`2026-03`).
    Period,
    /// A short text (a code, a name).
    String,
    /// A long text (a description, wrapped).
    Text,
}

impl ColumnKind {
    /// The code of the type (`Column::col_type`).
    pub const fn code(self) -> &'static str {
        match self {
            ColumnKind::Amount => "amount",
            ColumnKind::Qty => "qty",
            ColumnKind::Price => "price",
            ColumnKind::Rate => "rate",
            ColumnKind::Decimal => "decimal",
            ColumnKind::Int => "int",
            ColumnKind::Date => "date",
            ColumnKind::Period => "period",
            ColumnKind::String => "string",
            ColumnKind::Text => "text",
        }
    }
}

impl Column {
    /// A column of the given type ([`ColumnKind`]).
    pub fn of_kind(key: &str, label: &str, kind: ColumnKind) -> Self {
        Column::new(key, label, kind.code())
    }

    pub fn new(key: &str, label: &str, col_type: &str) -> Self {
        Column {
            key: key.to_string(),
            label: label.to_string(),
            col_type: col_type.to_ascii_lowercase(),
            group: None,
            hint: None,
            measure: ColumnMeasure::Flow,
            currency_of: None,
        }
    }

    /// Marks the column as a state (a balance, a remainder, a debt; [`ColumnMeasure::State`]):
    /// its cells are set with [`ReportRow::state`] / [`ReportRow::balance`].
    pub fn state(mut self) -> Self {
        self.measure = ColumnMeasure::State;
        self
    }

    /// Marks the column as an amount in the currency held by the column `key`
    /// ([`Column::currency_of`]).
    pub fn currency_of(mut self, key: impl AsRef<str>) -> Self {
        self.currency_of = Some(key.as_ref().to_string());
        self
    }

    pub fn is_state(&self) -> bool {
        self.measure == ColumnMeasure::State
    }

    /// Sets the group header (adjacent columns with equal groups share one header cell).
    pub fn group(mut self, group: impl Into<String>) -> Self {
        self.group = Some(group.into());
        self
    }

    /// Sets the tooltip text of the column.
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// The column type on the wire: the UPPER_SNAKE value of `FieldKind` (`"AMOUNT"`); inside the
/// program the lower-case code (`"amount"`) that the print forms and XLSX match on.
mod col_type_wire {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &str, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_ascii_uppercase())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        Ok(String::deserialize(d)?.to_ascii_lowercase())
    }
}

/// Visual style of a row.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReportRowStyle")]
pub enum RowStyle {
    #[default]
    Normal,
    Group,
    Total,
}

/// Conditional formatting of a row or a cell: the client picks colours for the light and the dark
/// theme, PDF and XLSX use fixed colours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReportCellStyle")]
pub enum CellStyle {
    /// Red text.
    Negative,
    Bold,
    /// Light yellow background.
    Highlight,
    /// Grey text.
    Muted,
    /// Green text.
    Good,
    /// Orange text.
    Warning,
}

/// Drill-down target of a cell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReportDrill")]
pub enum Drill {
    Report { code: String, params: Value },
    Document { id: Id },
}

impl Drill {
    pub fn report(code: &str, params: Value) -> Self {
        Drill::Report {
            code: code.to_string(),
            params,
        }
    }

    pub fn document(id: Id) -> Self {
        Drill::Document { id }
    }
}

/// The explanation of a cell's value: the subject of a stored document whose explanation computed
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "ReportExplainRef")]
pub struct ExplainRef {
    pub doc: Id,
    /// The address of the subject (`field:taxes/3/pdfo`).
    pub subject: String,
}

/// A row; `cells` keys match column keys. Zero amounts are usually omitted (shown blank).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportRow {
    pub level: u32,
    pub cells: Row,
    pub style: RowStyle,
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub drill: IndexMap<String, Drill>,
    /// The `drill` cells shown without link styling: they lead where the main cell of the row leads
    /// (its document, its number) and click the same way, but only the main cell is underlined, so
    /// a row of numbers does not look like a row of links ([`ReportRow::drill_row`]). Every key
    /// here has its `drill`; if absent, every drill cell is marked.
    #[serde(
        default,
        rename = "drillUnmarked",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub drill_unmarked: Vec<String>,
    /// Cell explanations by column key: the subject of a stored document whose explanation computed
    /// the value of the cell (served only by a build that presents explanations,
    /// [`ReportResult::without_explanations`]).
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub explain: IndexMap<String, ExplainRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ReportRow>,
    /// Formatting of the whole row (report builder conditional formatting).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<CellStyle>,
    /// Formatting of single cells by column key.
    #[serde(
        default,
        rename = "cellFormats",
        skip_serializing_if = "IndexMap::is_empty"
    )]
    pub cell_formats: IndexMap<String, CellStyle>,
}

impl ReportRow {
    pub fn new(level: u32) -> Self {
        ReportRow {
            level,
            ..Default::default()
        }
    }

    pub fn style(mut self, style: RowStyle) -> Self {
        self.style = style;
        self
    }

    /// Colours the cell `key` of the «Стан» column by the tone of the row
    /// ([`crate::Severity::state_word`]): «Прострочено» red, «Потребує дії» orange, «До відома»
    /// grey, the same on screen, in print and in XLSX. The word carries the meaning; the colour
    /// only repeats it.
    pub fn tone(mut self, key: impl AsRef<str>, severity: crate::Severity) -> Self {
        let style = match severity {
            crate::Severity::Error => CellStyle::Negative,
            crate::Severity::Warning => CellStyle::Warning,
            crate::Severity::Info => CellStyle::Muted,
        };
        self.cell_formats.insert(key.as_ref().to_string(), style);
        self
    }

    /// The cell `key` is explained by the subject `subject` of the document `doc` (a stored
    /// explanation, `platform::explain`): the client opens its card.
    pub fn explain(mut self, key: impl AsRef<str>, doc: Id, subject: impl Into<String>) -> Self {
        self.explain.insert(
            key.as_ref().to_string(),
            ExplainRef {
                doc,
                subject: subject.into(),
            },
        );
        self
    }

    /// Sets a cell to any JSON value.
    pub fn cell(mut self, key: &str, value: impl Serialize) -> Self {
        self.cells.put(key, value);
        self
    }

    /// Sets an amount cell; zero amounts are omitted.
    pub fn amount(mut self, key: &str, value: Amount) -> Self {
        if !value.is_zero() {
            self.cells.put(key, value);
        }
        self
    }

    /// Sets a quantity cell; zero quantities are omitted.
    pub fn qty(mut self, key: &str, value: Qty) -> Self {
        if !value.is_zero() {
            self.cells.put(key, value);
        }
        self
    }

    /// Sets the cell of a state column ([`ColumnMeasure::State`]): a balance or a remainder is
    /// kept when it is zero («0,00»), unlike [`ReportRow::amount`].
    pub fn state(mut self, key: &str, value: Amount) -> Self {
        self.cells.put(key, value);
        self
    }

    /// Sets the quantity cell of a state column (a remainder in units), zero included.
    pub fn state_qty(mut self, key: &str, value: Qty) -> Self {
        self.cells.put(key, value);
        self
    }

    /// Sets a Dt/Kt pair of state columns ([`put_balance`]): the sides that are not zero, and
    /// «0,00» on the debit side when both are zero.
    pub fn balance(mut self, dr_key: &str, cr_key: &str, dr: Amount, cr: Amount) -> Self {
        put_balance(&mut self.cells, dr_key, cr_key, dr, cr);
        self
    }

    /// [`ReportRow::balance`] of a net balance (Dt − Kt): a positive one on the debit side, a
    /// negative one on the credit side.
    pub fn net_balance(self, dr_key: &str, cr_key: &str, net: Amount) -> Self {
        let (dr, cr) = split_net(net);
        self.balance(dr_key, cr_key, dr, cr)
    }

    /// Sets the drill of the cell `key` (a column key, or `Row::F.<column>` of a `ReportRow`),
    /// marked as a link, as [`ReportRow::drill_cells`] marks it.
    pub fn drill(mut self, key: impl AsRef<str>, drill: Drill) -> Self {
        let key = key.as_ref();
        self.drill.insert(key.to_string(), drill);
        self.drill_unmarked.retain(|u| u != key);
        self
    }

    /// Sets the same drill on several cells, each marked as a link: for cells that lead to
    /// different places, or to another report (the turnover sheet, the remainders). For cells that
    /// lead where the main cell of the row leads, use [`ReportRow::drill_row`].
    pub fn drill_cells<K: AsRef<str>>(mut self, keys: &[K], drill: &Drill) -> Self {
        for k in keys {
            self.drill.insert(k.as_ref().to_string(), drill.clone());
            self.drill_unmarked.retain(|u| u != k.as_ref());
        }
        self
    }

    /// Sets the drill of a row: the main cell `main` (the document or number of the row) and the
    /// cells `rest` (its date, its numbers) all lead to `drill` and click the same way, but only
    /// the main cell is marked as a link. The rest go to `drillUnmarked`, so a row reads as one
    /// link rather than a row of underlined numbers.
    pub fn drill_row<K: AsRef<str>>(
        mut self,
        main: impl AsRef<str>,
        rest: &[K],
        drill: &Drill,
    ) -> Self {
        self = self.drill_cells(&[main.as_ref()], drill);
        for k in rest {
            let k = k.as_ref();
            if k == main.as_ref() {
                continue;
            }
            self.drill.insert(k.to_string(), drill.clone());
            if !self.drill_unmarked.iter().any(|u| u == k) {
                self.drill_unmarked.push(k.to_string());
            }
        }
        self
    }

    /// Removes the drill from the cells `keys` (for a report that does not show them). If the
    /// marked cell of a target is removed and unmarked cells of the same target remain, the first
    /// of them becomes the marked one, so the row keeps a visible link.
    pub fn undrill_cells<K: AsRef<str>>(&mut self, keys: &[K]) {
        for k in keys {
            let k = k.as_ref();
            let Some(gone) = self.drill.shift_remove(k) else {
                continue;
            };
            let was_marked = !self.drill_unmarked.iter().any(|u| u == k);
            self.drill_unmarked.retain(|u| u != k);
            if !was_marked {
                continue;
            }
            let still_marked = self
                .drill
                .iter()
                .any(|(key, d)| *d == gone && !self.drill_unmarked.contains(key));
            if still_marked {
                continue;
            }
            let heir = self
                .drill
                .iter()
                .find(|(_, d)| **d == gone)
                .map(|(key, _)| key.clone());
            if let Some(heir) = heir {
                self.drill_unmarked.retain(|u| *u != heir);
            }
        }
    }

    pub fn child(mut self, row: ReportRow) -> Self {
        self.children.push(row);
        self
    }

    /// Amount in a cell (zero when blank).
    pub fn amount_of(&self, key: &str) -> Amount {
        // saturate(own_value): the report built this cell in this call (`get_amount` itself reads a
        // blank one as zero, and a report leaves zero cells empty)
        self.cells.get_amount(key).unwrap_or(Amount::ZERO)
    }
}

/// A net balance (Dt − Kt) as a Dt/Kt pair: a positive one on the debit side, a negative one on
/// the credit side.
pub fn split_net(net: Amount) -> (Amount, Amount) {
    if net.is_negative() {
        (Amount::ZERO, -net)
    } else {
        (net, Amount::ZERO)
    }
}

/// Puts a Dt/Kt pair of state cells into `cells` (a row or the totals): each side that is not zero,
/// or a zero on the debit side if both are zero, so a closed balance reads «0,00» rather than
/// blank.
pub fn put_balance(cells: &mut Row, dr_key: &str, cr_key: &str, dr: Amount, cr: Amount) {
    if dr.is_zero() && cr.is_zero() {
        cells.put(dr_key, Amount::ZERO);
        cells.shift_remove(cr_key);
        return;
    }
    for (k, v) in [(dr_key, dr), (cr_key, cr)] {
        if v.is_zero() {
            cells.shift_remove(k);
        } else {
            cells.put(k, v);
        }
    }
}

/// Report result (the `ReportResult` structure of the API): the shared schema `ReportResult` of the
/// methods that return one (`report.run`, `payroll.payslip.get`,
/// [`crate::usecase::result_schema_of`]).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportResult {
    pub title: String,
    pub subtitle: String,
    pub columns: Vec<Column>,
    pub rows: Vec<ReportRow>,
    pub totals: Row,
    /// The notices above the table («Показано перші 5 000 рядків із …»), each in the shape of a
    /// document warning (`{field, message, code, cause, fix}`); [`ReportResult::notice`] adds a
    /// notice from a catalogue.
    #[serde(default, skip_serializing_if = "crate::notice::Notices::is_empty")]
    pub notices: crate::notice::Notices,
}

impl ReportResult {
    pub fn new(
        title: impl Into<String>,
        subtitle: impl Into<String>,
        columns: Vec<Column>,
    ) -> Self {
        ReportResult {
            title: title.into(),
            subtitle: subtitle.into(),
            columns,
            rows: Vec::new(),
            totals: Row::new(),
            notices: crate::notice::Notices::default(),
        }
    }

    /// A notice of a catalogue above the table: its text with its code, cause and action.
    pub fn notice(&mut self, n: crate::notice::Notice) {
        self.notices.put(n);
    }

    /// Notices of a catalogue above the table ([`ReportResult::notice`]).
    pub fn notices(&mut self, ns: impl IntoIterator<Item = crate::notice::Notice>) {
        for n in ns {
            self.notice(n);
        }
    }

    /// The totals of the report from a structure (`#[derive(ReportTotals)]`): its
    /// cells over the totals already set.
    pub fn set_totals<T: crate::typed::ReportTotalsValues>(&mut self, totals: &T) {
        for (k, v) in totals.cells() {
            self.totals.insert(k, v);
        }
    }

    /// Depth-first iterator over all rows (including children).
    pub fn all_rows(&self) -> Vec<&ReportRow> {
        fn walk<'a>(rows: &'a [ReportRow], out: &mut Vec<&'a ReportRow>) {
            for r in rows {
                out.push(r);
                walk(&r.children, out);
            }
        }
        let mut out = Vec::new();
        walk(&self.rows, &mut out);
        out
    }

    /// First row (at any depth) whose `key` cell equals `value`.
    pub fn find_row(&self, key: &str, value: &str) -> Option<&ReportRow> {
        self.all_rows()
            .into_iter()
            .find(|r| r.cells.get(key).and_then(Value::as_str) == Some(value))
    }

    /// Total amount by key (zero when absent).
    pub fn total(&self, key: &str) -> Amount {
        // saturate(own_value): the report built this total in this call (`get_amount` itself reads
        // a blank one as zero, and a report leaves zero totals empty)
        self.totals.get_amount(key).unwrap_or(Amount::ZERO)
    }

    /// The report without the explanation subjects of its cells (`rows[].explain`): the response of
    /// a build that does not present explanations (the port `explain::Explanations`). The module
    /// still names them, but the build has no card to open them.
    pub fn without_explanations(mut self) -> Self {
        fn strip(rows: &mut [ReportRow]) {
            for r in rows {
                r.explain.clear();
                strip(&mut r.children);
            }
        }
        strip(&mut self.rows);
        self
    }

    /// The report without the links from its cells to their breakdowns (`drill` of every row, at
    /// any depth): the compact response of `report.run {drill: false}`. The rows, cells and totals
    /// are unchanged.
    pub fn without_drill(mut self) -> Self {
        fn strip(rows: &mut [ReportRow]) {
            for r in rows {
                r.drill.clear();
                r.drill_unmarked.clear();
                strip(&mut r.children);
            }
        }
        strip(&mut self.rows);
        self
    }

    /// Applies the presentation rule for foreign currency amounts, used on every report before it
    /// is shown, printed or exported ([`Arranged`]): a column with `currencyOf` follows its
    /// currency column («Валюта → Сума у валюті → Сума, грн»: the amount in the currency is the
    /// primary value, the hryvnia amount its translation, П(С)БО 21 п. 5–6); its cell is blank in
    /// hryvnia rows (or rows without a currency); its total is kept only if every row that has it
    /// is in one and the same foreign currency. A `currencyOf` that names no column of the report
    /// changes nothing ([`ReportResult::presentation_problems`] reports it).
    pub fn arrange(mut self) -> Self {
        let linked: Vec<(String, String)> = self
            .columns
            .iter()
            .filter_map(|c| Some((c.key.clone(), c.currency_of.clone()?)))
            .filter(|(_, cur)| self.columns.iter().any(|c| &c.key == cur))
            .collect();
        if linked.is_empty() {
            return self;
        }
        for (key, cur) in &linked {
            let pos = self.columns.iter().position(|c| &c.key == key);
            let Some(pos) = pos else { continue };
            let col = self.columns.remove(pos);
            let at = self
                .columns
                .iter()
                .position(|c| &c.key == cur)
                // saturate: a column not of the report is added at its end
                .map_or(self.columns.len(), |i| i + 1);
            // Several amounts of one currency keep their order after it.
            let at = self.columns[at..]
                .iter()
                .take_while(|c| c.currency_of.as_deref() == Some(cur.as_str()))
                .count()
                + at;
            self.columns.insert(at, col);
        }
        fn walk(rows: &mut [ReportRow], linked: &[(String, String)], seen: &mut Vec<Seen>) {
            for r in rows {
                for (i, (key, cur)) in linked.iter().enumerate() {
                    if !r.cells.contains_key(key) {
                        continue;
                    }
                    // saturate: a row without the code of the column has an empty one
                    let code = r.cells.get(cur).and_then(Value::as_str).unwrap_or("");
                    let code = code.trim();
                    if code.is_empty() || code == crate::platform::ledger::info::UAH {
                        r.cells.shift_remove(key);
                        r.undrill_cells(&[key]);
                        seen[i].blanked = true;
                    } else {
                        seen[i].codes.insert(code.to_string());
                    }
                }
                walk(&mut r.children, linked, seen);
            }
        }
        #[derive(Default, Clone)]
        struct Seen {
            blanked: bool,
            codes: std::collections::BTreeSet<String>,
        }
        let mut seen = vec![Seen::default(); linked.len()];
        walk(&mut self.rows, &linked, &mut seen);
        for ((key, _), s) in linked.iter().zip(seen) {
            if s.blanked || s.codes.len() > 1 {
                self.totals.shift_remove(key);
            }
        }
        self
    }

    /// Violations of the presentation rules for report columns, for the checks run over every
    /// report: a column named as a balance, a remainder or a debt that is not a state; a state
    /// column that is not a number; a `currencyOf` that names no column or is on a column that is
    /// not an amount; a «Сальдо …» / «Залишок …» row of the totals with every state and amount cell
    /// blank (a zero balance must read «0,00»); a cell left without link styling (`drillUnmarked`)
    /// that has no drill, or whose row has no marked cell with a value that leads to the same place
    /// (the row would click with nothing underlined); two columns with the same caption (the reader
    /// cannot tell them apart); a text cell with a value as the program stores it: a date
    /// `2026-03-14`, a sum `120000.00` after its name, or a word of the program (`primary`).
    pub fn presentation_problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        for c in &self.columns {
            let caption = format!(
                "{}{}",
                c.group
                    .as_deref()
                    .map(|g| format!("{g} / "))
                    // saturate: a column without a group has no prefix
                    .unwrap_or_default(),
                c.label
            );
            if names_a_state(&caption) && !c.is_state() && is_number_type(&c.col_type) {
                out.push(format!(
                    "колонка `{}` «{caption}» — стан (сальдо, залишок, борг), а не оборот: позначте її `Column::state()`",
                    c.key
                ));
            }
            if c.is_state() && !is_number_type(&c.col_type) {
                out.push(format!(
                    "колонка `{}` «{caption}» позначена станом, але має тип `{}`",
                    c.key, c.col_type
                ));
            }
            if let Some(cur) = &c.currency_of {
                if c.col_type != "amount" {
                    out.push(format!(
                        "колонка `{}`: `currencyOf` на колонці типу `{}`",
                        c.key, c.col_type
                    ));
                }
                if !self.columns.iter().any(|o| &o.key == cur) {
                    out.push(format!(
                        "колонка `{}`: `currencyOf` `{cur}` — немає такої колонки",
                        c.key
                    ));
                }
            }
        }
        let numbers: Vec<&str> = self
            .columns
            .iter()
            .filter(|c| is_number_type(&c.col_type))
            .map(|c| c.key.as_str())
            .collect();
        for r in self.all_rows() {
            if r.style != RowStyle::Total {
                continue;
            }
            let Some(label) = r
                .cells
                .values()
                .filter_map(Value::as_str)
                .find(|t| starts_a_state_row(t))
            else {
                continue;
            };
            if !numbers.iter().any(|k| r.cells.contains_key(*k)) {
                out.push(format!(
                    "рядок «{label}» без жодної суми: нульове сальдо показується як 0,00 (`ReportRow::balance` / `state`)"
                ));
            }
        }
        for r in self.all_rows() {
            out.extend(unmarked_drill_problems(r, &self.columns));
        }
        for (i, c) in self.columns.iter().enumerate() {
            if self.columns[..i]
                .iter()
                .any(|o| o.group == c.group && o.label == c.label)
            {
                out.push(format!(
                    "колонка `{}`: назва «{}» вже є в іншої колонки — їх не розрізнити",
                    c.key, c.label
                ));
            }
            if !matches!(c.col_type.as_str(), "string" | "text") {
                continue;
            }
            // One example of a column is enough: the rows of a report are written by one code.
            let stored = self
                .all_rows()
                .into_iter()
                .filter_map(|r| r.cells.get(&c.key)?.as_str())
                .find(|t| is_stored_value(t));
            if let Some(text) = stored {
                out.push(format!(
                    "колонка `{}` «{}» показує значення так, як воно зберігається: «{text}»",
                    c.key, c.label
                ));
            }
        }
        out
    }
}

/// Whether a text cell shows a value as the program stores it rather than in readable form: a date
/// `2026-03-14`, an amount `Сума: 120000.00`, an internal program identifier (`primary`,
/// `inventory.costing`). A КВЕД class after its name (`62.01`) is a code, not an amount.
fn is_stored_value(text: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let date = |s: &str| {
        let mut parts = s.split('-');
        let (y, m, d) = (parts.next(), parts.next(), parts.next());
        parts.next().is_none()
            && [(y, 4), (m, 2), (d, 2)]
                .iter()
                .all(|(p, n)| p.is_some_and(|p| p.len() == *n && digits(p)))
    };
    let sum = |s: &str| {
        s.trim_start_matches('-')
            .split_once('.')
            .is_some_and(|(whole, part)| {
                digits(whole) && digits(part) && !(whole.len() == 2 && part.len() == 2)
            })
    };
    let word = text.len() > 2
        && text.starts_with(|c: char| c.is_ascii_lowercase())
        && text
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '.'));
    word || text
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '(' | ')'))
        .any(date)
        || text
            .split("; ")
            .filter_map(|part| part.rsplit_once(": "))
            .any(|(_, v)| sum(v))
}

/// Violations of the rule of one marked cell per row ([`ReportRow::drill_row`]): an unmarked cell
/// without a drill, or one whose row has no marked cell with a value, in a column of the report,
/// that leads to the same place.
fn unmarked_drill_problems(r: &ReportRow, columns: &[Column]) -> Vec<String> {
    let mut out = Vec::new();
    if r.drill_unmarked.is_empty() {
        return out;
    }
    let label = columns
        .iter()
        .filter(|c| !is_number_type(&c.col_type))
        .filter_map(|c| r.cells.get(&c.key).and_then(Value::as_str))
        .find(|t| !t.is_empty());
    let label = match label {
        Some(l) => format!("рядок «{l}»"),
        None => "рядок без назви".to_string(),
    };
    let shown = |k: &str| {
        columns.iter().any(|c| c.key == k)
            && r.cells
                .get(k)
                .is_some_and(|v| !v.is_null() && v.as_str() != Some(""))
    };
    for k in &r.drill_unmarked {
        let Some(target) = r.drill.get(k) else {
            out.push(format!(
                "{label}: клітинка `{k}` у `drillUnmarked` без розшифровки"
            ));
            continue;
        };
        let marked = r
            .drill
            .iter()
            .any(|(m, d)| d == target && !r.drill_unmarked.contains(m) && shown(m));
        if !marked {
            out.push(format!(
                "{label}: клітинка `{k}` веде туди ж, куди головна, але головної клітинки зі значенням у рядку немає (`ReportRow::drill_row`)"
            ));
        }
    }
    out
}

fn is_number_type(t: &str) -> bool {
    matches!(t, "amount" | "qty" | "price" | "decimal" | "int")
}

/// A caption of a state column: «Сальдо …», «Залишок …», «Борг на …», «Поточне сальдо».
fn names_a_state(caption: &str) -> bool {
    let c = caption.to_lowercase();
    c.contains("сальдо")
        || c.starts_with("залишок")
        || c.contains("/ залишок")
        || c.starts_with("борг на")
}

/// A label of a row of the state: «Сальдо на початок», «Залишок на кінець періоду».
fn starts_a_state_row(text: &str) -> bool {
    text.starts_with("Сальдо на") || text.starts_with("Залишок на")
}

/// A registered report: its results go through [`ReportResult::arrange`], so `report.run`, the
/// print forms and the XLSX export show the columns by the same rule (`AppBuilder::report` wraps
/// every report).
pub struct Arranged<R>(pub R);

impl<R: Report> Report for Arranged<R> {
    fn meta(&self) -> ReportMeta {
        self.0.meta()
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        Ok(self.0.run(ctx, params)?.arrange())
    }

    fn prints_as_register(&self, ctx: &ReadCtx<'_>, params: &Value) -> bool {
        self.0.prints_as_register(ctx, params)
    }
}

/// Typed access to report params.
pub struct Params<'a>(pub &'a Row);

impl Params<'_> {
    pub fn org(&self) -> Result<Id> {
        self.0.req_id("org", "Організація")
    }

    /// `from`/`to` (both required); fails when `from > to`.
    pub fn range(&self) -> Result<(NaiveDate, NaiveDate)> {
        let from = self.0.req_date("from", "Початок періоду")?;
        let to = self.0.req_date("to", "Кінець періоду")?;
        if from > to {
            return Err(Error::field("from", "Початок періоду пізніший за кінець"));
        }
        Ok((from, to))
    }

    pub fn row(&self) -> &Row {
        self.0
    }
}

/// Converts report params into an object.
pub fn params_object(params: &Value) -> Result<Row> {
    match params {
        Value::Object(m) => Ok(m.clone()),
        Value::Null => Ok(Row::new()),
        Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => Err(
            Error::InvalidParams("параметри звіту мають бути об'єктом".into()),
        ),
    }
}

/// «01.01.2026–31.03.2026».
pub fn period_subtitle(from: NaiveDate, to: NaiveDate) -> String {
    format!(
        "{}–{}",
        kernel::format_date_ua(from),
        kernel::format_date_ua(to)
    )
}

/// «Березень 2025».
pub fn month_label(d: NaiveDate) -> String {
    let label = Period::of(d).label_ua();
    let mut chars = label.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => label,
    }
}

/// Standard params of period reports.
pub fn period_params() -> Vec<crate::meta::FieldMeta> {
    use crate::meta::FieldMeta;
    vec![
        FieldMeta::reference("org", "Організація", "organization").required(),
        FieldMeta::date("from", "Початок періоду").required(),
        FieldMeta::date("to", "Кінець періоду").required(),
    ]
}

/// JSON with the standard params `{org, from, to}` plus extras.
pub fn std_params(org: &Id, from: NaiveDate, to: NaiveDate, extra: Value) -> Value {
    let mut v = json!({"org": org, "from": from, "to": to});
    if let (Some(obj), Value::Object(e)) = (v.as_object_mut(), extra) {
        for (k, val) in e {
            if !val.is_null() {
                obj.insert(k, val);
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_builder_omits_zero_amounts_and_serializes_drill() {
        let id = Id::from_u128(1);
        let row = ReportRow::new(1)
            .style(RowStyle::Group)
            .cell("account", "361")
            .amount("openDr", Amount::ZERO)
            .amount("closeDr", Amount::from_int(5))
            .qty("qty", Qty::ZERO)
            .drill("closeDr", Drill::document(id))
            .child(ReportRow::new(2).cell("name", "x"));
        let v = serde_json::to_value(&row).unwrap();
        assert_eq!(
            v,
            json!({"level": 1, "cells": {"account": "361", "closeDr": "5.00"}, "style": "GROUP",
                   "drill": {"closeDr": {"kind": "DOCUMENT", "id": "00000000-0000-0000-0000-000000000001"}},
                   "children": [{"level": 2, "cells": {"name": "x"}, "style": "NORMAL"}]})
        );
        assert_eq!(row.amount_of("closeDr"), Amount::from_int(5));
        assert_eq!(row.amount_of("openDr"), Amount::ZERO);
        let drill = Drill::report("account_card", json!({"account": "361"}));
        assert_eq!(
            serde_json::to_value(drill).unwrap(),
            json!({"kind": "REPORT", "code": "account_card", "params": {"account": "361"}})
        );
    }

    #[test]
    fn column_group_and_hint_are_serialized_only_when_set() {
        let plain = Column::new("a", "A", "amount");
        assert_eq!(
            serde_json::to_value(&plain).unwrap(),
            json!({"key": "a", "label": "A", "type": "AMOUNT"})
        );
        let grouped = Column::new("cr_30", "30", "AMOUNT")
            .group("З кредиту рахунку 30 в дебет рахунків")
            .hint("Готівка");
        assert_eq!(
            serde_json::to_value(&grouped).unwrap(),
            json!({"key": "cr_30", "label": "30", "type": "AMOUNT",
                   "group": "З кредиту рахунку 30 в дебет рахунків", "hint": "Готівка"})
        );
        let back: Column =
            serde_json::from_value(json!({"key": "a", "label": "A", "type": "amount"})).unwrap();
        assert_eq!(back, plain);
    }

    #[test]
    fn result_helpers() {
        let mut r = ReportResult::new("T", "S", vec![Column::new("a", "A", "string")]);
        r.rows.push(
            ReportRow::new(0)
                .cell("a", "x")
                .child(ReportRow::new(1).cell("a", "y")),
        );
        r.totals.put("sum", Amount::from_int(3));
        assert_eq!(r.all_rows().len(), 2);
        assert_eq!(r.find_row("a", "y").unwrap().level, 1);
        assert!(r.find_row("a", "z").is_none());
        assert_eq!(r.total("sum"), Amount::from_int(3));
        assert_eq!(r.total("none"), Amount::ZERO);
        let org = Id::from_u128(2);
        let d = |s: &str| kernel::parse_date(s).unwrap();
        assert_eq!(
            std_params(
                &org,
                d("2026-01-01"),
                d("2026-01-31"),
                json!({"account": "361", "sub1": null})
            ),
            json!({"org": org, "from": "2026-01-01", "to": "2026-01-31", "account": "361"})
        );
        assert_eq!(
            period_subtitle(d("2026-01-01"), d("2026-03-31")),
            "01.01.2026–31.03.2026"
        );
        let p = json!({"org": org, "from": "2026-02-01", "to": "2026-01-01"});
        let row = params_object(&p).unwrap();
        assert!(Params(&row).range().is_err());
        assert!(params_object(&json!(5)).is_err());
    }

    #[test]
    fn a_state_keeps_its_zero_and_a_balance_pair_shows_it_on_the_debit_side() {
        let a = Amount::from_int;
        let row = ReportRow::new(0)
            .state("balance", Amount::ZERO)
            .balance("openDr", "openCr", Amount::ZERO, Amount::ZERO)
            .balance("closeDr", "closeCr", Amount::ZERO, a(7))
            .net_balance("balDr", "balCr", a(-3))
            .balance("bothDr", "bothCr", a(1), a(2));
        assert_eq!(
            serde_json::to_value(&row.cells).unwrap(),
            json!({"balance": "0.00", "openDr": "0.00", "closeCr": "7.00", "balCr": "3.00",
                   "bothDr": "1.00", "bothCr": "2.00"})
        );
        let mut totals = Row::new();
        totals.put("closeCr", a(1));
        put_balance(
            &mut totals,
            "closeDr",
            "closeCr",
            Amount::ZERO,
            Amount::ZERO,
        );
        assert_eq!(
            serde_json::to_value(&totals).unwrap(),
            json!({"closeDr": "0.00"})
        );
        assert_eq!(split_net(a(5)), (a(5), Amount::ZERO));
        assert_eq!(split_net(a(-5)), (Amount::ZERO, a(5)));
    }

    #[test]
    fn measure_and_currency_of_are_on_the_wire_only_when_set() {
        let col = Column::new("closeDr", "Дт", "amount")
            .group("Сальдо на кінець")
            .state();
        assert_eq!(
            serde_json::to_value(&col).unwrap(),
            json!({"key": "closeDr", "label": "Дт", "type": "AMOUNT",
                   "group": "Сальдо на кінець", "measure": "STATE"})
        );
        let cur = Column::new("curAmount", "Сума у валюті", "amount").currency_of("currency");
        assert_eq!(
            serde_json::to_value(&cur).unwrap(),
            json!({"key": "curAmount", "label": "Сума у валюті", "type": "AMOUNT",
                   "currencyOf": "currency"})
        );
        let back: Column = serde_json::from_value(
            json!({"key": "closeDr", "label": "Дт", "type": "AMOUNT", "group": "Сальдо на кінець", "measure": "STATE"}),
        )
        .unwrap();
        assert_eq!(back, col);
    }

    fn money(currency: &str, uah: i64, cur: i64) -> ReportRow {
        ReportRow::new(0)
            .cell("currency", currency)
            .amount("amount", Amount::from_int(uah))
            .amount("curAmount", Amount::from_int(cur))
            .drill("curAmount", Drill::document(Id::from_u128(1)))
    }

    #[test]
    fn an_amount_in_a_currency_follows_its_currency_and_is_blank_for_the_hryvnia() {
        let columns = vec![
            Column::new("account", "Рахунок", "string"),
            Column::new("currency", "Валюта", "string"),
            Column::new("amount", "Сума, грн", "amount"),
            Column::new("curAmount", "Сума у валюті", "amount").currency_of("currency"),
        ];
        let mut r = ReportResult::new("T", "", columns.clone());
        r.rows.push(money("USD", 4200, 100));
        r.rows.push(money("UAH", 10, 10).child(money("", 5, 5)));
        r.totals.put("curAmount", Amount::from_int(115));
        let r = r.arrange();
        let keys: Vec<&str> = r.columns.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys, ["account", "currency", "curAmount", "amount"]);
        assert_eq!(r.rows[0].amount_of("curAmount"), Amount::from_int(100));
        assert!(!r.rows[1].cells.contains_key("curAmount"));
        assert!(!r.rows[1].drill.contains_key("curAmount"));
        assert!(!r.rows[1].children[0].cells.contains_key("curAmount"));
        assert_eq!(r.rows[1].amount_of("amount"), Amount::from_int(10));
        // A total over hryvnias and dollars means nothing.
        assert!(!r.totals.contains_key("curAmount"));

        // With one foreign currency, its total stays.
        let mut usd = ReportResult::new("T", "", columns.clone());
        usd.rows.push(money("USD", 4200, 100));
        usd.rows.push(money("USD", 420, 10));
        usd.totals.put("curAmount", Amount::from_int(110));
        assert_eq!(usd.arrange().total("curAmount"), Amount::from_int(110));

        // Two foreign currencies: no total.
        let mut mixed = ReportResult::new("T", "", columns);
        mixed.rows.push(money("USD", 4200, 100));
        mixed.rows.push(money("EUR", 4600, 100));
        mixed.totals.put("curAmount", Amount::from_int(200));
        assert!(!mixed.arrange().totals.contains_key("curAmount"));
    }

    #[test]
    fn a_currency_of_without_its_column_changes_nothing() {
        let mut r = ReportResult::new(
            "T",
            "",
            vec![
                Column::new("amount", "Сума, грн", "amount"),
                Column::new("curAmount", "Сума у валюті", "amount").currency_of("currency"),
            ],
        );
        r.rows.push(money("UAH", 1, 1));
        let arranged = r.clone().arrange();
        assert_eq!(arranged, r);
        assert_eq!(
            r.presentation_problems(),
            ["колонка `curAmount`: `currencyOf` `currency` — немає такої колонки"]
        );
    }

    #[test]
    fn a_drill_row_marks_only_its_main_cell() {
        let doc = Drill::document(Id::from_u128(1));
        let row = ReportRow::new(0)
            .cell("document", "Накладна № 1")
            .amount("qty", Amount::from_int(2))
            .amount("sum", Amount::from_int(5))
            .drill_row("document", &["qty", "sum", "document"], &doc);
        assert_eq!(
            serde_json::to_value(&row).unwrap(),
            json!({"level": 0, "cells": {"document": "Накладна № 1", "qty": "2.00", "sum": "5.00"},
                   "style": "NORMAL",
                   "drill": {"document": {"kind": "DOCUMENT", "id": "00000000-0000-0000-0000-000000000001"},
                             "qty": {"kind": "DOCUMENT", "id": "00000000-0000-0000-0000-000000000001"},
                             "sum": {"kind": "DOCUMENT", "id": "00000000-0000-0000-0000-000000000001"}},
                   "drillUnmarked": ["qty", "sum"]})
        );
        // A cell set again by `drill_cells` or `drill` is marked again.
        let again = row.clone().drill_cells(&["sum"], &doc);
        assert_eq!(again.drill_unmarked, ["qty"]);
        let elsewhere = row.clone().drill("qty", Drill::document(Id::from_u128(2)));
        assert_eq!(elsewhere.drill_unmarked, ["sum"]);
        // The compact answer has neither.
        let mut r = ReportResult::new("T", "", vec![]);
        r.rows.push(row);
        let bare = r.without_drill();
        assert!(bare.rows[0].drill.is_empty() && bare.rows[0].drill_unmarked.is_empty());
    }

    #[test]
    fn taking_the_drill_off_the_main_cell_marks_the_next_one() {
        let doc = Drill::document(Id::from_u128(1));
        let mut row =
            ReportRow::new(0)
                .cell("dr", "361")
                .drill_row("document", &["date", "dr", "cr"], &doc);
        row.undrill_cells(&["date", "document"]);
        let keys: Vec<&str> = row.drill.keys().map(String::as_str).collect();
        assert_eq!(keys, ["dr", "cr"]);
        assert_eq!(row.drill_unmarked, ["cr"]);
        // An unmarked cell is removed on its own.
        row.undrill_cells(&["cr"]);
        assert!(row.drill_unmarked.is_empty());
        assert!(row.drill.contains_key("dr"));
    }

    #[test]
    fn presentation_problems_name_an_unmarked_drill_without_its_main_cell() {
        let doc = Drill::document(Id::from_u128(1));
        let mut r = ReportResult::new(
            "T",
            "",
            vec![
                Column::new("document", "Документ", "string"),
                Column::new("sum", "Сума", "amount"),
            ],
        );
        // The main cell has a value: fine.
        r.rows.push(
            ReportRow::new(0)
                .cell("document", "Накладна № 1")
                .amount("sum", Amount::from_int(5))
                .drill_row("document", &["sum"], &doc),
        );
        // The main cell is blank.
        r.rows.push(
            ReportRow::new(0)
                .amount("sum", Amount::from_int(7))
                .drill_row("document", &["sum"], &doc),
        );
        // An unmarked key without its drill.
        let mut odd = ReportRow::new(0).cell("document", "Акт");
        odd.drill_unmarked.push("sum".into());
        r.rows.push(odd);
        assert_eq!(
            r.presentation_problems(),
            [
                "рядок без назви: клітинка `sum` веде туди ж, куди головна, але головної клітинки зі значенням у рядку немає (`ReportRow::drill_row`)",
                "рядок «Акт»: клітинка `sum` у `drillUnmarked` без розшифровки",
            ]
        );
    }

    #[test]
    fn presentation_problems_name_equal_captions_and_stored_values() {
        for text in [
            "2026-03-14",
            "з 2026-03-14, наказ № 5",
            "Сума з ПДВ: 120000.00; ПДВ: 20 000,00",
            "primary",
            "inventory.costing",
        ] {
            assert!(is_stored_value(text), "{text}");
        }
        for text in [
            "",
            "14.03.2026",
            "Сума з ПДВ: 120 000,00",
            "Основний КВЕД: 62.01",
            "Ф-2026-03",
            "10.71 Виробництво хліба",
            "kg",
            "MacBook Air 13",
        ] {
            assert!(!is_stored_value(text), "{text}");
        }
        let mut r = ReportResult::new(
            "T",
            "",
            vec![
                Column::new("document", "Документ", "string"),
                Column::new("cost", "Собівартість", "amount"),
                Column::new("costState", "Собівартість", "string"),
                Column::new("other", "Собівартість", "amount").group("План"),
            ],
        );
        r.rows
            .push(ReportRow::new(0).cell("document", "2026-03-14"));
        assert_eq!(
            r.presentation_problems(),
            [
                "колонка `document` «Документ» показує значення так, як воно зберігається: «2026-03-14»",
                "колонка `costState`: назва «Собівартість» вже є в іншої колонки — їх не розрізнити",
            ]
        );
    }

    #[test]
    fn presentation_problems_name_unmarked_states_and_blank_balance_rows() {
        let mut r = ReportResult::new(
            "T",
            "",
            vec![
                Column::new("document", "Документ", "string"),
                Column::new("debit", "Дебет", "amount"),
                Column::new("balDr", "Дт", "amount").group("Сальдо"),
                Column::new("rest", "Залишок, грн", "amount").state(),
                Column::new("note", "Примітка", "string").state(),
            ],
        );
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .cell("document", "Сальдо на кінець")
                .amount("balDr", Amount::ZERO),
        );
        r.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .cell("document", "Сальдо на початок")
                .state("rest", Amount::ZERO),
        );
        assert_eq!(
            r.presentation_problems(),
            [
                "колонка `balDr` «Сальдо / Дт» — стан (сальдо, залишок, борг), а не оборот: позначте її `Column::state()`",
                "колонка `note` «Примітка» позначена станом, але має тип `string`",
                "рядок «Сальдо на кінець» без жодної суми: нульове сальдо показується як 0,00 (`ReportRow::balance` / `state`)",
            ]
        );
    }
}
