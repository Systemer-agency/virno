//! Documents: model, type trait, movement sets and storage.

pub mod cost_columns;
pub mod damage;
pub mod fill;
pub mod hooks;
pub mod keys;
pub mod party;
pub mod party_pass;
pub mod posting;

pub use hooks::{DocChecks, DocView, Event, Phase};

use std::collections::HashSet;

use chrono::{Datelike, NaiveDate};
use indexmap::IndexMap;
use kernel::{Amount, Id, Moment, MomentBound, Qty};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::gl::GlEntry;
use crate::meta::DocumentTypeMeta;
use crate::platform::ledger::registers::{Recorder, RegMovement};
use crate::platform::sql::{self, Sql, SqlParams};
use crate::posting::PostingCtx;
use crate::typed::AnyItemRef;

/// An amount read from the stored body of a document. The text is always written by the engine,
/// so a value that does not parse means a damaged database: it is reported, never read as zero,
/// because a zero would silently change a tax figure.
pub fn stored_amount(text: &str, what: &str) -> Result<Amount> {
    text.parse().map_err(|_| {
        Error::internal(format!(
            "у збереженому документі некоректна сума «{text}» ({what}). Перевірте базу або відновіть її з резервної копії"
        ))
    })
}

/// The id held by a stored dimension of a register or a subconto of the books (`what` is its name
/// for the message), or `None` if blank. A posting always writes the text from a typed reference,
/// so a value that does not parse means a damaged database: it is reported, never read as «no
/// counterparty / no contract», because that would move a sum to another key.
pub fn stored_id(text: Option<&str>, what: &str) -> Result<Option<Id>> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => Id::parse(t).map(Some).map_err(|_| {
            Error::internal(format!(
                "у збережених облікових даних некоректний ідентифікатор «{t}» ({what}). Перевірте базу або відновіть її з резервної копії"
            ))
        }),
    }
}

/// The id held by a subconto of kind `kind` (`"expense_item"`, `"contract"` …) in the books, on
/// `account` if the reader knows it. Like [`stored_id`], but names the analytics by the label of
/// its kind: «аналітика «Статті витрат» рахунку 91». A posting writes a subconto from a typed
/// reference, so a text that is no id means a damaged database, never «no item / no contract».
/// Returns `None` if blank.
pub fn stored_subconto(
    app: &crate::App,
    kind: &str,
    account: Option<&str>,
    text: Option<&str>,
) -> Result<Option<Id>> {
    match text.map(str::trim).filter(|t| !t.is_empty()) {
        None => Ok(None),
        Some(t) => Id::parse(t).map(Some).or_else(|_| {
            let label = app
                .subconto_kind(kind)
                // saturate: the kinds of the core are registered; another one is named by its code
                .map_or(kind, |k| k.label.as_str());
            let what = match account {
                Some(a) => format!("аналітика «{label}» рахунку {a}"),
                None => format!("аналітика «{label}»"),
            };
            stored_id(Some(t), &what)
        }),
    }
}

/// The state of a document in the books besides its posting status (`businessState` of `doc.get`
/// and of the rows of `doc.list`). It is computed from the books on every read, not set by the
/// user.
// For example, an incoming tax invoice shows «Не підтверджена обліковими даними» while the first
// event does not cover its credit yet. The client shows the state in the form and in the journal
// with the tone of its `outcome`. [`DocumentType::business_state`]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct BusinessState {
    /// `UPPER_SNAKE` code of the state (`UNCONFIRMED`).
    pub code: String,
    pub label: String,
    /// What the state means for the accountant: `PENDING`, `ATTENTION`, `DONE` …
    pub outcome: crate::meta::ValueOutcome,
    /// One line of detail: the amounts, what changes the state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Posting status: a closed list of codes. The `CHECK` of `pri_core_documents.status` and the guard
/// «a posted document is not deleted» read its codes.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Default,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    crate::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[code_enum(closed)]
pub enum DocStatus {
    #[default]
    #[value(code = "DRAFT", label = "Чернетка")]
    Draft,
    #[value(code = "POSTED", label = "Проведено")]
    Posted,
}

/// The action of a version of a document (`pri_core_document_versions.action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum DocVersionAction {
    #[value(code = "SAVE")]
    Save,
    #[value(code = "POST")]
    Post,
    #[value(code = "UNPOST")]
    Unpost,
    #[value(code = "MARK_DELETED")]
    MarkDeleted,
    #[value(code = "UNMARK_DELETED")]
    UnmarkDeleted,
}

/// A document: the header fields, table parts and totals are stored as JSON, the rest as columns.
///
/// The JSON shape is the `Document` structure of the API. An unsaved document already has an `id`
/// (generated by `doc.new`); `doc.save` creates it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default = "Id::new")]
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub org: Id,
    #[serde(default)]
    pub number: String,
    pub date: NaiveDate,
    /// Sequence within the timeline; 0 for a new document (assigned on first save).
    #[serde(default)]
    pub seq: i64,
    #[serde(default)]
    pub status: DocStatus,
    #[serde(default)]
    pub deletion_mark: bool,
    /// Optimistic lock: the stored version this edit is based on (0 for new documents).
    #[serde(default)]
    pub version: i64,
    #[serde(default)]
    pub based_on: Option<Id>,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub header: Row,
    #[serde(default)]
    pub tables: IndexMap<String, Vec<Row>>,
    #[serde(default)]
    pub totals: Row,
}

impl Document {
    /// A blank draft (used by `doc.new` and in tests).
    pub fn new(doc_type: &str, org: Id, date: NaiveDate) -> Self {
        Document {
            id: Id::new(),
            doc_type: doc_type.to_string(),
            org,
            number: String::new(),
            date,
            seq: 0,
            status: DocStatus::Draft,
            deletion_mark: false,
            version: 0,
            based_on: None,
            comment: String::new(),
            header: Row::new(),
            tables: IndexMap::new(),
            totals: Row::new(),
        }
    }

    pub fn moment(&self) -> Moment {
        Moment::new(self.date, self.seq)
    }

    pub fn is_posted(&self) -> bool {
        self.status == DocStatus::Posted
    }

    /// Rows of a table part (empty when absent).
    pub fn rows(&self, table: &str) -> &[Row] {
        // saturate: a table the document does not fill has no rows
        self.tables.get(table).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Mutable rows of a table part (created when absent).
    pub fn rows_mut(&mut self, table: &str) -> &mut Vec<Row> {
        self.tables.entry(table.to_string()).or_default()
    }

    pub(crate) fn body(&self) -> Value {
        json!({"header": self.header, "tables": self.tables, "totals": self.totals})
    }

    pub(crate) fn recorder(&self) -> Recorder {
        Recorder::of(self)
    }
}

/// A write into a periodic information register made by posting (deleted on unpost/repost).
#[derive(Debug, Clone, PartialEq)]
pub struct InfoWrite {
    pub register: String,
    /// Organization of the record; `None` for global registers.
    pub org: Option<Id>,
    pub period: NaiveDate,
    pub dims: Vec<String>,
    pub value: Value,
}

/// The location in a valued register that a costing request writes off from: the values of the
/// location dimensions in their order (the warehouse for `stock`; the counterparty, the contract
/// and the kind for `consignment.stock_at_agents`). The register key that a request makes dirty is
/// the location followed by the item (the dimensions of a valued register are its location, its
/// item and its batch, in this order; `engine::stock::valued`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Loc(pub Vec<String>);

impl Loc {
    /// A location of one dimension (the warehouse of `stock`).
    pub fn one(value: impl ToString) -> Loc {
        Loc(vec![value.to_string()])
    }

    /// A location of several dimensions, in the order of the register.
    pub fn of<I, S>(values: I) -> Loc
    where
        I: IntoIterator<Item = S>,
        S: ToString,
    {
        Loc(values.into_iter().map(|v| v.to_string()).collect())
    }

    /// The values of the location dimensions.
    pub fn values(&self) -> &[String] {
        &self.0
    }

    /// The single value as an id (the warehouse of `stock`); `None` for a location of several
    /// dimensions. The value of a one-dimension location is a reference written by a posting, so a
    /// text that is no id means a damaged database and is an error ([`stored_id`]).
    pub fn id(&self) -> Result<Option<Id>> {
        match self.0.as_slice() {
            [one] => stored_id(Some(one), "вимір місця зберігання регістра"),
            _ => Ok(None),
        }
    }

    /// The stored form (`led_core_costing_requests.warehouse`): a location of one dimension is
    /// stored as its bare value (the warehouse of `stock`, so the stored requests of `stock` keep
    /// their form), a location of several dimensions as a JSON array of its values.
    pub fn encode(&self) -> String {
        match self.0.as_slice() {
            [one] if !one.starts_with('[') => one.clone(),
            // saturate: a list of strings always serializes
            _ => serde_json::to_string(&self.0).unwrap_or_default(),
        }
    }

    /// Parses a location from its stored form ([`Loc::encode`]).
    pub fn decode(text: &str) -> Loc {
        if text.starts_with('[')
            && let Ok(values) = serde_json::from_str::<Vec<String>>(text)
        {
            return Loc(values);
        }
        Loc(vec![text.to_string()])
    }

    /// The dimensions of the register key of a request at this location: the location, the
    /// item, an empty batch.
    pub fn key_dims(&self, item: &Id) -> Vec<Option<String>> {
        let mut dims: Vec<Option<String>> = self.0.iter().cloned().map(Some).collect();
        dims.push(Some(item.to_string()));
        dims.push(None);
        dims
    }
}

impl std::fmt::Display for Loc {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.encode())
    }
}

/// A request to write off a quantity from a valued register at cost. The calculator that values
/// such requests ([`crate::Calculator::values_costing_requests`]) computes the amount and writes
/// the derived movements of the register (−qty, −amount) and the entry
/// `Dt dr_account Ct cr_account`. The platform stores the requests (`led_core_costing_requests`).
/// The protocol of a register (its constructor and attributes) belongs to the register's service
/// (`engine::stock` for `stock`: `CostingRequest::new`, `transfer_to`, …;
/// `engine::stock::Valuation` for any valued register).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostingRequest {
    /// Register to write off from.
    pub register: String,
    /// Location of the register to write off from ([`Loc`]).
    pub location: Loc,
    pub item: Id,
    /// Quantity to write off (positive).
    pub qty: Qty,
    pub dr_account: String,
    pub dr_sub: [Option<String>; 3],
    /// Account of the register to credit.
    pub cr_account: String,
    pub content: String,
    /// 0 = assigned automatically (1..n per document).
    pub line_no: i64,
    /// Moment override; defaults to the document moment.
    pub moment: Option<Moment>,
    /// Extra data for the calculator, e.g. `{"transferTo": "<warehouse id>"}`.
    pub attrs: Option<Value>,
    /// The cost object and the dimension set of the debit, which the core resolves when it writes
    /// the request, so the calculator can copy them into its entry without knowing the document or
    /// the rules ([`crate::gl::GlEntry::dr_resolved_of`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) dr_carrier: Option<Id>,
    #[serde(skip)]
    pub(crate) dr_dims: Option<crate::platform::analytics::DimSetKey>,
    /// The values of analytics of the debit to resolve at the write (as of an entry,
    /// [`crate::gl::GlEntry::dr_by_kind`]): not stored.
    #[serde(skip)]
    pub(crate) hints: crate::platform::ledger::gl::SideHints,
}

impl CostingRequest {
    /// A request of `register`: write off `qty` of `item` from `location`,
    /// `Dt dr_account Ct cr_account`.
    pub fn of_register(
        register: &str,
        location: Loc,
        item: Id,
        qty: Qty,
        dr_account: &str,
        cr_account: &str,
    ) -> Self {
        CostingRequest {
            register: register.to_string(),
            location,
            item,
            qty,
            dr_account: dr_account.to_string(),
            dr_sub: Default::default(),
            cr_account: cr_account.to_string(),
            content: String::new(),
            line_no: 0,
            moment: None,
            attrs: None,
            dr_carrier: None,
            dr_dims: None,
            hints: Default::default(),
        }
    }

    /// The warehouse of a request of `stock` (a location of one dimension that is an id).
    pub fn warehouse(&self) -> Result<Option<Id>> {
        self.location.id()
    }

    pub fn dr_subs<I, S>(mut self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: ToString,
    {
        let mut out: [Option<String>; 3] = Default::default();
        for (i, v) in values.into_iter().take(3).enumerate() {
            let s = v.to_string();
            out[i] = if s.is_empty() { None } else { Some(s) };
        }
        self.dr_sub = out;
        self
    }

    /// Sets the values of the debit by the code of their kind (a subconto kind or a type of R). A
    /// value of a subconto kind of the debit account fills its slot now; the others go to the
    /// debit's cost object or dimension set when the request is written, as for an entry
    /// ([`crate::gl::GlEntry::dr_by_kind`]). Give the values after the debit account is final.
    pub fn dr_by_kind<'k>(
        self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: impl IntoIterator<Item = impl crate::analytics::doc::KindValue<'k>>,
    ) -> Self {
        match crate::analytics::Analytics::of(values) {
            Ok(v) => self.dr_analytics(chart, &v),
            Err(e) => {
                let mut s = self;
                s.hints.invalid_kind = Some(e.to_string());
                s
            }
        }
    }

    /// The analytics values of the debit ([`CostingRequest::dr_by_kind`]).
    pub fn dr_analytics(
        mut self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: &crate::analytics::Analytics,
    ) -> Self {
        let h = &mut self.hints;
        crate::platform::ledger::gl::place(
            chart,
            &self.dr_account,
            values.clone(),
            &mut h.dr,
            &mut self.dr_sub,
            &mut h.dr_placed,
        );
        self
    }

    /// Marks the request as coming from the row `line` of the document: that row's «Аналітика»
    /// block, which takes precedence over the header's, goes to the debit
    /// ([`crate::gl::GlEntry::from_line`]).
    pub fn from_line(mut self, line: crate::analytics::LineRef) -> Self {
        self.hints.line = Some(line);
        self
    }

    pub fn cr_account(mut self, account: &str) -> Self {
        self.cr_account = account.to_string();
        self
    }

    /// Sets the debit account of the cost entry from a typed value (`acc::X`, a `ChartAccount<K>`,
    /// an [`Account`](crate::typed::Account) read from a field) instead of a code string.
    pub fn dr(mut self, account: impl Into<crate::typed::Account>) -> Self {
        self.dr_account = account.into().code().to_string();
        self
    }

    /// The credit account (the account of the register) by its type ([`CostingRequest::dr`]).
    pub fn cr(self, account: impl Into<crate::typed::Account>) -> Self {
        let account = account.into();
        self.cr_account(account.code())
    }

    /// Sets the debit subconto from typed values ([`crate::gl::Subconto`]: `Ref<T>`,
    /// `Option<Ref<T>>`, a code), in the order the chart gives for the debit account.
    pub fn dr_subconto<I, S>(self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<crate::platform::ledger::gl::Subconto>,
    {
        let texts: Vec<String> = values
            .into_iter()
            .map(|v| {
                let sub: crate::platform::ledger::gl::Subconto = v.into();
                // saturate: a value of a subconto without a text shows it empty
                sub.text().map(str::to_string).unwrap_or_default()
            })
            .collect();
        self.dr_subs(texts)
    }

    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self
    }

    pub fn attrs(mut self, attrs: Value) -> Self {
        self.attrs = Some(attrs);
        self
    }

    /// The request with the typed attribute `value` put under its key, its other attributes kept
    /// ([`crate::platform::ledger::attrs::with_attr`]).
    pub fn with<T: crate::platform::ledger::attrs::Attr>(mut self, value: &T) -> Self {
        self.attrs = Some(crate::platform::ledger::attrs::with_attr(
            self.attrs.take(),
            value,
        ));
        self
    }

    /// The typed attribute `T` of the request, or `None` if it has none; one that does not parse is
    /// error 1008 ([`crate::platform::ledger::attrs::attr_in`]).
    pub fn attr<T: crate::platform::ledger::attrs::Attr>(&self) -> Result<Option<T>> {
        crate::platform::ledger::attrs::attr_in(self.attrs.as_ref())
    }

    /// Whether the request carries the attribute `T`, without reading it.
    pub fn has<T: crate::platform::ledger::attrs::Attr>(&self) -> bool {
        crate::platform::ledger::attrs::has_attr::<T>(self.attrs.as_ref())
    }

    pub fn line(mut self, line_no: i64) -> Self {
        self.line_no = line_no;
        self
    }
}

/// A stored costing request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCostingRequest {
    pub id: i64,
    pub recorder_id: Id,
    pub org: Id,
    pub moment: Moment,
    pub request: CostingRequest,
}

impl StoredCostingRequest {
    /// The recorder of the request at the moment of the request: its document, the
    /// organization it is booked on (the derived rows the valuation writes for it).
    pub fn recorder(&self) -> Recorder {
        Recorder::new(self.recorder_id, self.org, self.moment)
    }
}

/// Result of `DocumentType::post`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MovementSet {
    pub gl: Vec<GlEntry>,
    pub regs: Vec<RegMovement>,
    pub costing: Vec<CostingRequest>,
    pub info: Vec<InfoWrite>,
    /// The authors ([`crate::platform::ledger::writer::author`]) of the first records of
    /// [`Self::info`]: the modules of the extensions that contributed them to the posting of
    /// another module's document, one per record in their order (`None` for an extension from the
    /// document type's own module). `Extension::contribute` puts its records before the owner's.
    /// Set by the platform only.
    pub(crate) info_by: Vec<Option<String>>,
}

impl MovementSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn entry(&mut self, e: GlEntry) -> &mut Self {
        self.gl.push(e);
        self
    }

    pub fn movement(&mut self, m: RegMovement) -> &mut Self {
        self.regs.push(m);
        self
    }

    pub fn cost(&mut self, c: CostingRequest) -> &mut Self {
        self.costing.push(c);
        self
    }

    pub fn info(&mut self, i: InfoWrite) -> &mut Self {
        self.info.push(i);
        self
    }

    pub fn extend(&mut self, other: MovementSet) {
        self.gl.extend(other.gl);
        self.regs.extend(other.regs);
        self.costing.extend(other.costing);
        // The authors of the records an extension contributed stay with their records (`info_by`
        // names the first records of `info`).
        if !other.info_by.is_empty() {
            self.info_by.resize(self.info.len(), None);
            self.info_by.extend(other.info_by);
        }
        self.info.extend(other.info);
    }

    pub fn is_empty(&self) -> bool {
        self.gl.is_empty()
            && self.regs.is_empty()
            && self.costing.is_empty()
            && self.info.is_empty()
    }
}

/// The day the operation of a document is booked on ([`DocumentType::booked_on`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookedOn {
    /// The date of the document (every document but a few).
    DocumentDate,
    /// Another day, not earlier than the date of the document, on which its movements are dated.
    Day(NaiveDate),
    /// Not known yet: the document cannot be posted until it is (a notice of offset without the
    /// day the counterparty received it); the period lock has no day to judge.
    NotYet,
}

/// Whether a document type can currently be entered «на підставі» a source document
/// (`doc.basedOnOption.list`, `doc.new`). Returned by [`DocumentType::based_on_check`].
///
/// * `available`: the menu item works; if `false`, `doc.new` fails with `reason` (1006) and the
///   client shows the reason (and the `alternative`) in a dialog.
/// * `needs_post`: the item works once the source is posted. [`BasedOnCheck::needs_post`] keeps the
///   item available, `doc.new` on an unposted source fails with `reason`, and the client offers
///   «Провести і створити». Ignored if the source is already posted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BasedOnCheck {
    pub available: bool,
    /// Why not, in Ukrainian, addressed to the user: what to do instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The source must be posted first (the client offers «Провести і створити»).
    #[serde(default)]
    pub needs_post: bool,
    /// The document type to enter instead (the action of the client's dialog).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<String>,
    /// Context label of the menu item instead of `meta.label`, e.g. «ПН отримувача послуг
    /// нерезидента (тип 14)».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The type does not apply to this source at all ([`BasedOnCheck::not_applicable`]): the menu
    /// «Ввести на підставі» leaves it out, and `doc.new` rejects it with the reason (e.g.
    /// «Авансовий звіт» and «Податкова накладна» on a payment of dividends).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

impl BasedOnCheck {
    /// The type can be entered on the source.
    pub fn available() -> Self {
        BasedOnCheck {
            available: true,
            ..Default::default()
        }
    }

    /// The type cannot be entered on the source; `reason` tells the user what to do instead.
    pub fn unavailable(reason: impl Into<String>) -> Self {
        BasedOnCheck {
            available: false,
            reason: Some(reason.into()),
            ..Default::default()
        }
    }

    /// The type is never entered on this source: not «not now» but «not for this operation» (a tax
    /// invoice on a payment of dividends). It is left out of the menu, and `doc.new` fails with
    /// `reason`. An item that the user could make available (by posting the source or filling a
    /// field) stays [`BasedOnCheck::unavailable`] with its reason.
    pub fn not_applicable(reason: impl Into<String>) -> Self {
        BasedOnCheck {
            available: false,
            reason: Some(reason.into()),
            hidden: true,
            ..Default::default()
        }
    }

    /// Requires the source to be posted first: the item stays available, but `doc.new` on an
    /// unposted source fails with the reason (set it with [`BasedOnCheck::reason`] or
    /// [`BasedOnCheck::unavailable`]).
    pub fn needs_post(mut self) -> Self {
        self.available = true;
        self.needs_post = true;
        self
    }

    /// The type to enter instead (a code of `meta.documentTypes`).
    pub fn with_alternative(mut self, doc_type: impl Into<String>) -> Self {
        self.alternative = Some(doc_type.into());
        self
    }

    /// The text shown to the user (for an unavailable item or one that needs posting).
    pub fn reason(mut self, reason: impl Into<String>) -> Self {
        self.reason = Some(reason.into());
        self
    }

    /// The menu label instead of the type's label.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// When a rule of [`RecalcRules`] runs relative to the type's own [`DocumentType::fill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecalcPhase {
    /// Before the type's fill: the rule takes back what it set earlier that no longer applies, so
    /// the type fills the field again (an item's rate returns to the line).
    Before,
    /// After the type's fill: the rule has the last word on what the type computed.
    After,
}

/// A rule of a layer above the platform applied to every document on every recalculation
/// (`doc.new`, `doc.recalculate`, `doc.save`, `doc.copy`), in both [`RecalcPhase`]s.
pub(crate) type RecalcRuleFn = std::sync::Arc<
    dyn Fn(&dyn crate::InteractiveReads, &mut Document, RecalcPhase) -> Result<()> + Send + Sync,
>;

/// The core's extension slot for the recalculation rules (`AppBuilder::slot_mut`). The accounting
/// core registers here the rules that hold for the documents of every module, in one place instead
/// of a copy in each module (the VAT rate of the lines, `engine::vat::apply_line_rates`). Internal
/// (`pub(crate)`), because a rule recalculates the documents of every module.
#[derive(Default)]
pub(crate) struct RecalcRules(pub(crate) Vec<RecalcRuleFn>);

/// The rule that fills a blank header field marked [`crate::meta::FieldMeta::fill_on_save`] when a
/// document is saved (`doc.save`). It gets the context of the write, the document as it is about to
/// be checked and recalculated, and the field. It may write (to create the value it puts in) and
/// returns what the user is told about it (`choiceNotices` of the response).
pub type SaveFillFn = std::sync::Arc<
    dyn Fn(
            &mut crate::ctx::WriteCtx<'_>,
            &mut Document,
            &crate::meta::FieldMeta,
        ) -> Result<Vec<crate::error::FieldError>>
        + Send
        + Sync,
>;

/// Tells why the rule of a [`crate::meta::FieldMeta::fill_on_save`] field left it blank. It gets
/// the context of a read, the document and the field and returns the reason (`None` if the rule has
/// none, and the type's own message stands). The posting reports it as the error of the field
/// (`stage_validate`), so the reason the save gave in `choiceNotices` and the error of «Провести»
/// are one text from one place: the rule that would not guess («Основний договір» is not filled in
/// while the counterparty has settlements under another contract).
pub type SaveBlankFn = std::sync::Arc<
    dyn Fn(&ReadCtx<'_>, &Document, &crate::meta::FieldMeta) -> Result<Option<String>>
        + Send
        + Sync,
>;

/// A [`crate::meta::FieldMeta::fill_on_save`] rule: how it fills the blank field and why it left it
/// blank.
#[derive(Clone)]
pub struct SaveFill {
    pub fill: SaveFillFn,
    pub why_blank: SaveBlankFn,
}

/// Returns the documents whose derived movements change when a document is sealed (posted,
/// unposted, marked for deletion), although it writes nothing on their keys. The accounting core
/// registers this for the uses of goods beyond the stock that a purchase covered: the tax invoice
/// of the purchase changes their liabilities under п. 198.5 ПКУ (`engine::vat::conditional`). The
/// arguments are the sealed version and the stored one before it (`None` for a new document or a
/// transition that keeps the body), because what the document referred to before may change too (a
/// tax invoice moved from one purchase to another).
pub type SealDependentsFn = std::sync::Arc<
    dyn Fn(&ReadCtx<'_>, &Document, Option<&Document>) -> Result<Vec<Id>> + Send + Sync,
>;

/// The extension slot for [`SealDependentsFn`]: after the seal, the movement keys of the documents
/// they return become dirty ([`crate::ctx::WriteCtx`], `seal`).
#[derive(Default)]
pub(crate) struct SealDependents(pub(crate) Vec<SealDependentsFn>);

/// The extension slot for the [`crate::meta::FieldMeta::fill_on_save`] rules, keyed by code
/// (`CoreBuilder::save_fill`).
#[derive(Default)]
pub(crate) struct SaveFills(pub(crate) indexmap::IndexMap<&'static str, SaveFill>);

/// The rule of a `fill_on_save` field; a rule that is not registered is an internal error.
fn save_fill_rule(
    app: &crate::App,
    doc: &Document,
    f: &crate::meta::FieldMeta,
    code: &str,
) -> Result<SaveFill> {
    app.slot::<SaveFills>()
        .and_then(|s| s.0.get(code))
        .cloned()
        .ok_or_else(|| {
            crate::error::Error::internal(format!(
                "поле «{}» документа «{}» заповнюється правилом «{code}», якого не зареєстровано",
                f.name, doc.doc_type
            ))
        })
}

/// Runs the rules for the blank `fill_on_save` header fields of `doc`, in the order of the fields,
/// and returns their notices. A field whose rule is not registered is an internal error.
pub(crate) fn fill_on_save(
    ctx: &mut crate::ctx::WriteCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &mut Document,
) -> Result<Vec<crate::error::FieldError>> {
    let mut notices = Vec::new();
    for f in &meta.fields {
        let Some(code) = f.fill_on_save else {
            continue;
        };
        if !crate::fields::Fields::is_blank(&doc.header, &f.name) {
            continue;
        }
        let rule = save_fill_rule(ctx.app(), doc, f, code)?;
        notices.extend((rule.fill)(ctx, doc, f)?);
    }
    Ok(notices)
}

/// The errors for the blank `fill_on_save` header fields of `doc` whose rule says why it left them
/// blank ([`SaveBlankFn`]): the posting reports them before the type's own message for the field.
pub(crate) fn blank_reasons(
    ctx: &ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &Document,
) -> Result<Vec<crate::error::FieldError>> {
    let mut out = Vec::new();
    for f in &meta.fields {
        let Some(code) = f.fill_on_save else {
            continue;
        };
        if !crate::fields::Fields::is_blank(&doc.header, &f.name) {
            continue;
        }
        let rule = save_fill_rule(ctx.app(), doc, f, code)?;
        if let Some(text) = (rule.why_blank)(ctx, doc, f)? {
            out.push(crate::error::FieldError::new(f.name.clone(), text));
        }
    }
    Ok(out)
}

/// Runs [`DocumentType::fill`] of `ty` between the [`RecalcRules`] rules: the only way the platform
/// recalculates a document.
pub(crate) fn recalc_with_rules(
    ctx: &dyn crate::InteractiveReads,
    ty: &dyn DocumentType,
    doc: &mut Document,
) -> Result<()> {
    let rules = ctx
        .app()
        .slot::<RecalcRules>()
        // saturate: a build without recalculation rules has none
        .map_or(&[][..], |r| &r.0[..]);
    // A generated row of a filled table that the accountant changed counts as entered from now on
    let filled = ty.filled_tables();
    fill::classify(filled, doc)?;
    // Derived fields that are not manual are derived before the type computes the amounts from
    // them, and only by their own rules: the type's recalculation and the core's rules leave them
    // as they are (`derived::guard_unchanged`).
    let derived_meta = ctx
        .app()
        .document_meta(&doc.doc_type)
        .filter(|m| crate::platform::meta::derived::has_derived(&m.fields, &m.tables));
    let before = match derived_meta {
        Some(m) => {
            let reads = crate::platform::api::interactive::platform_reads(ctx);
            // The stored version decides what was typed (a value it holds is stale).
            let stored = reads.document_opt(&doc.id)?;
            crate::platform::meta::derived::derive_form(
                reads,
                crate::platform::meta::derived::FormOf {
                    form: &m.code,
                    id: Some(doc.id),
                    based_on: doc.based_on,
                    org: Some(doc.org),
                    date: Some(doc.date),
                    code: None,
                },
                &m.fields,
                &m.tables,
                &mut doc.header,
                &mut doc.tables,
                stored
                    .as_ref()
                    .map(|s| crate::platform::meta::derived::StoredForm {
                        org: Some(s.org),
                        date: Some(s.date),
                        header: &s.header,
                        tables: &s.tables,
                    }),
            )?;
            Some(crate::platform::meta::derived::snapshot(
                &m.fields,
                &m.tables,
                &doc.header,
                &doc.tables,
            ))
        }
        None => None,
    };
    for rule in rules {
        rule(ctx, doc, RecalcPhase::Before)?;
    }
    ty.fill(ctx, doc)?;
    for rule in rules {
        rule(ctx, doc, RecalcPhase::After)?;
    }
    if let (Some(m), Some(before)) = (derived_meta, &before) {
        let after = crate::platform::meta::derived::snapshot(
            &m.fields,
            &m.tables,
            &doc.header,
            &doc.tables,
        );
        crate::platform::meta::derived::guard_unchanged(
            &format!("document `{}`", m.code),
            before,
            &after,
        )?;
    }
    // The parts and the presentation of the composite fields (engine::typed::composite).
    crate::platform::typed::composite::normalize_document(ctx.app(), doc)?;
    // The default values of the blocks «Аналітика» are filled at the input and stored: a repost
    // reads only the body.
    crate::platform::analytics::doc::fill_defaults(ctx, doc)?;
    // «Розподілити рядок» by the prices of the stages: the price of each part at the date, kept in
    // the body (situation Ґ)
    crate::platform::analytics::split::fill_stage_prices(ctx, doc)?;
    // What the recalculation derived in a generated row is its generated value.
    fill::restamp(filled, doc)?;
    Ok(())
}

/// The behaviour of a module's document type: its metadata, its posting and its owner's methods,
/// modeled on those of an extension: [`DocumentType::check`] in a [`Phase`], [`DocumentType::fill`],
/// [`DocumentType::view`] and [`DocumentType::after`]. Every method has a sensible default, so a type
/// that is not posted only needs `meta`.
///
/// The trait has no `warnings`, `validate`, `before_unpost`, `recalc`, `field_states` or
/// `after_transition`. A type that writes one of them does not compile, so the check it means is
/// never silently dropped.
///
/// ```
/// # use engine::prelude::*;
/// use engine::document::Phase;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn check(&self, _: &dyn BoundedReads, doc: &Document, phase: Phase, out: &mut DocChecks) -> Result<()> {
///         match phase {
///             Phase::Edit => {}
///             Phase::Commit | Phase::Withdraw => return Ok(()),
///         }
///         if doc.header.is_blank("note") {
///             // a warning is a notice of a catalogue
///             out.notice(
///                 engine::notice::Notice::new(
///                     engine::notice::PlatformNotice::ChoiceConditionUnmet,
///                     "Примітку не заповнено",
///                 )
///                 .at("note"),
///             );
///         }
///         Ok(())
///     }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn warnings(&self, _: &ReadCtx<'_>, _: &Document) -> Result<Vec<FieldError>> { Ok(Vec::new()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn validate(&self, _: &ReadCtx<'_>, _: &Document) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn before_unpost(&self, _: &ReadCtx<'_>, _: &Document) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn recalc(&self, _: &ReadCtx<'_>, _: &mut Document) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn field_states(&self, _: &ReadCtx<'_>, _: &Document) -> Result<Vec<(String, engine::field_states::FieldState)>> { Ok(Vec::new()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn after_transition(&self, _: &mut WriteCtx<'_>, _: &Document) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// The hooks of a draft — `new_draft`, `fields_changed`, `based_on_check`, `on_copy`, `fill`,
/// `fill_check` — read through `&dyn InteractiveReads`: a read bounded by a key, a page or an
/// index, so `doc.new`, `doc.recalculate` and `doc.copy` are `Fast` by type. A scan of the history
/// of the books does not compile there; it belongs to a command of the form (`SlowOnLargeData`:
/// «Заповнити», which the form also runs by itself on a new draft — `onNew` — and on an accepted
/// change of the fields it computes over — `onChange`) or, for what appears only when the document
/// is written (the number of a tax invoice in its month), to [`DocumentType::fill_on_save`]:
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn fill(&self, r: &dyn engine::InteractiveReads, _: &mut Document) -> Result<()> {
///         r.all_documents(&DocFilter::default())?;
///         Ok(())
///     }
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// struct T;
/// impl DocumentType for T {
///     fn meta(&self) -> DocumentTypeMeta {
///         DocumentTypeMeta::of("t", "Т", "Т")
///     }
///     fn new_draft(
///         &self,
///         r: &dyn engine::InteractiveReads,
///         _: &mut Document,
///         _: Option<&Document>,
///     ) -> Result<()> {
///         r.catalog_items("item", None)?;
///         Ok(())
///     }
/// }
/// ```
#[engine_macros::scoped]
pub trait DocumentType: Send + Sync {
    fn meta(&self) -> DocumentTypeMeta;

    /// Whether the document rules of the books skip this type. Only test stubs that imitate a
    /// document of another module by its entries alone skip them ([`crate::testing::FnDocument`]
    /// without `.checked()`). The method exists only in the tests (`cfg(test)` or the feature
    /// `test-stubs` in their `[dev-dependencies]`), so a production build cannot override it. The
    /// rules call [`skips_rules`].
    #[cfg(any(test, feature = "test-stubs"))]
    fn skips_invariants(&self) -> bool {
        false
    }

    /// Fills a new draft (`doc.new`): defaults and «ввести на підставі» from `based_on`.
    /// Engine defaults from field metadata are already applied.
    fn new_draft(
        &self,
        _r: &dyn crate::InteractiveReads,
        _doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        Ok(())
    }

    /// Reacts to the fields the user changed, for effects beyond copying attributes of a chosen
    /// object (`doc.recalculate {changed}`, after the field links and before
    /// [`DocumentType::fill`]): for example, while the tables of a document are empty, fills its
    /// rows from the base document chosen in a header field, as «на підставі» does
    /// (`customs_declaration.receipt`, `customer_return.sale`). Not called on save, so rows the
    /// user deleted are not filled back.
    fn fields_changed(
        &self,
        _r: &dyn crate::InteractiveReads,
        _doc: &mut Document,
        _changed: &[String],
    ) -> Result<()> {
        Ok(())
    }

    /// Whether this type can be entered «на підставі» `src` now (`doc.basedOnOption.list`,
    /// `doc.new`). Called only for a `src.doc_type` listed in `meta.based_on`, before
    /// [`DocumentType::new_draft`]. Keep it cheap: the client asks for every type of the menu.
    fn based_on_check(
        &self,
        _r: &dyn crate::InteractiveReads,
        _src: &Document,
    ) -> Result<BasedOnCheck> {
        Ok(BasedOnCheck::available())
    }

    /// Recomputes the derived totals of the document: the values that the accountant does not enter
    /// and the type derives from the events of its own posting or from the books at the document's
    /// moment (`totals.baseUah` / `totals.vatUah`, the hryvnia VAT base and VAT of a document in
    /// the currency of its contract, which change with the advance it offsets). The platform calls
    /// it before **every** posting (`doc.save {post}`, `doc.post`, the group repost `doc.repost`,
    /// the restore of a version), right before the validation of the posting, so that the stored
    /// totals and the movements written next come from the same events (the rule
    /// `engine.vat_events_match_document_totals` compares them). A type that derives them in
    /// [`DocumentType::fill`] calls the same code from both. Must change nothing but the derived
    /// totals.
    fn derive_totals(&self, _ctx: &ReadCtx<'_>, _doc: &mut Document) -> Result<()> {
        Ok(())
    }

    /// The table parts that a form command («Заповнити») fills and [`DocumentType::fill`] only
    /// keeps, with the key of their rows ([`fill::FilledTable`]). The rows have an origin
    /// ([`fill::RowOrigin`]), the fill returns only generated rows and the core merges them
    /// ([`fill::merge`]), so filling twice is the same as filling once, and a row the accountant
    /// changed survives it. [`DocumentType::explain_filled`] explains their values on saving
    /// (origin `FILL`). Empty if the type fills no table.
    fn filled_tables(&self) -> &'static [fill::FilledTable] {
        &[]
    }

    /// The type's form command «Заповнити» (`payroll.payrollAccrual.fill`). The core shows it as
    /// unavailable with the text of [`DocumentType::fill_check`] and rejects a press with the same
    /// error before the command runs (`DocInput::fill`): a command shown as enabled runs, and one
    /// shown as unavailable is rejected with its reason. `None` if the type has no such command.
    fn fill_command(&self) -> Option<&'static str> {
        None
    }

    /// Whether the command [`DocumentType::fill_command`] can run on `doc` now. This is the only
    /// place for the declared conditions of its rejection that are cheap to read (a blank month, a
    /// month nobody worked in, a form for another kind of organization; headers and keys, never the
    /// bodies of documents): the form shows the command as unavailable with the text of the error,
    /// and the core rejects a press with the error itself before the command runs
    /// (`DocInput::fill`; a field error stays the error of its field). Never a trial fill (a read
    /// does not recalculate: the budget of the reads). `Ok` means available: a rejection that no
    /// cheap condition detects is given by the command when pressed, with a kind from
    /// [`DocumentType::fill_press_refusals`]; an internal error is returned as an error, not as a
    /// rejection.
    fn fill_check(&self, _r: &dyn crate::InteractiveReads, _doc: &Document) -> Result<()> {
        Ok(())
    }

    /// The kinds (`data.kind` of the error 1006, `Error::refused`) of the rejections that the
    /// command [`DocumentType::fill_command`] gives when pressed and no cheap condition of
    /// [`DocumentType::fill_check`] predicts («nothing left to pay» according to the settlements of
    /// the month). These are the declared rejections of an available command (the property of the
    /// gate `fillRefusal`); any other rejection of an available command is a defect.
    fn fill_press_refusals(&self) -> &'static [&'static str] {
        &[]
    }

    /// Traces the filled values of [`DocumentType::filled_tables`] again on saving: calls the same
    /// filling code for the rows of the document and records the trace of every value it fills
    /// (`ctx.explain().put(Subject::cell(table, row, field), trace)`). The platform calls it when a
    /// filled table has changed since the stored version (otherwise the explanations of that
    /// version are carried over). A trace whose result differs from the value in the document is
    /// stored as «не відтворюється» with the number the filling gives. Must not change anything.
    fn explain_filled(&self, _ctx: &ReadCtx<'_>, _doc: &Document) -> Result<()> {
        Ok(())
    }

    /// Pure function: movements of the document. Must not write anything.
    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::default())
    }

    /// Called by `doc.copy` before `recalc`: `doc` is the new draft with the header, tables and
    /// comment of `source`. Clear fields that must not be copied (import keys, external
    /// numbers, registration data).
    fn on_copy(
        &self,
        _r: &dyn crate::InteractiveReads,
        _doc: &mut Document,
        _source: &Document,
    ) -> Result<()> {
        Ok(())
    }

    /// Additional read-only data shown with the document (`doc.get`, `doc.save`, `doc.new` …)
    /// in the `extra` field, e.g. the ЄРПН status of a tax invoice. Not stored: `extra` is
    /// ignored when the document is saved.
    fn extra_json(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
    ) -> Result<Option<Value>> {
        Ok(None)
    }

    /// The values that the metadata of the `MATRIX` table `table` declares (`rowColumns`,
    /// `rowTotals`, `colAttributes` of [`crate::meta::MatrixShape`]): every row of the matrix with
    /// its key (`rowsBy`) and those values, and every column with its key (`colsBy`) and its
    /// attributes. The type computes them with the same code as for its own reports (the totals of
    /// the timesheet, the norm of a day). The form gets them as `matrixInfo.<table>` with every
    /// response that carries the document (not with a call from code); a key the metadata does not
    /// declare is an internal error. `None` if there is nothing to show.
    fn matrix_info(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
        _table: &str,
    ) -> Result<Option<crate::meta::MatrixInfo>> {
        Ok(None)
    }

    /// The initial parameter values of the form command `method` for this document
    /// (`availableActions[].params`, [`crate::meta::DocumentCommand::params`]): what the command's
    /// dialog proposes from the data, such as the copy of the staffing table in force if there is
    /// one, or its placement otherwise. `None` means the defaults of the parameter fields. Called
    /// for an available command with parameters on every response with the document: keep it cheap.
    fn command_params(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
        _method: &str,
    ) -> Result<Option<Value>> {
        Ok(None)
    }

    /// The sign of the document total in the journal (`doc.list`): `-1` shows the total with «−»,
    /// for a document that decreases what its type records (a decreasing adjustment of a tax
    /// invoice shows «−514,02» in the journal, as in the registry of tax invoices and in розділ А
    /// of its form). The stored totals stay positive. If the value the sign is read from is
    /// damaged, the result is an error naming its field, not a sign.
    fn journal_sign(&self, _doc: &Document) -> Result<i32> {
        Ok(1)
    }

    /// The day the operation of the document is booked on, if it is not the date of the document
    /// ([`BookedOn`]): the period lock checks that day on saving, posting, unposting and marking
    /// for deletion (Закон № 996-XIV ст. 9 ч. 5: an operation is shown in the period it is made
    /// in). A unilateral notice of offset is made on the day the counterparty received it: dated in
    /// a closed month and received in an open one, it is an operation of the open month, and no row
    /// of the closed month changes. Default: the date of the document.
    fn booked_on(&self, _doc: &Document) -> Result<BookedOn> {
        Ok(BookedOn::DocumentDate)
    }

    /// The state of the document in the books besides its posting status ([`BusinessState`]):
    /// computed from the books on every read (`doc.get`, `doc.list`), never stored. Keep it cheap:
    /// the journal asks for it for every row of a page.
    fn business_state(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
    ) -> Result<Option<BusinessState>> {
        Ok(None)
    }

    /// Checks the document in a phase ([`hooks`]). [`Phase::Edit`] gives the warnings of every JSON
    /// of the document. [`Phase::Commit`] applies the business rules of stage 2 of posting
    /// (required fields and formats are already checked; the invariants of the structure and
    /// `check(Commit)` of the extensions follow). [`Phase::Withdraw`] runs before unposting and
    /// before a deletion mark (a document frozen by an external state: a tax invoice registered in
    /// ЄРПН). An error may be on any field of the document ([`DocChecks`]). The warnings of
    /// [`Phase::Edit`] do not block saving or posting: the document is accepted and the API returns
    /// `warnings: [{field, message}]` with it (`doc.get`, `doc.save`, …), after which the engine
    /// adds the field checks of the metadata ([`crate::meta::FieldMeta::check`]). Default: nothing
    /// to check.
    ///
    /// The reads are bounded ([`crate::posting::BoundedReads`]): a check that needs the history of
    /// the books or other documents (a scan) belongs in [`DocumentType::check_books`].
    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
        _phase: Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        Ok(())
    }

    /// Checks of the document that read the history of the books or other documents (the scans of
    /// [`crate::posting::PostingReads`]). They run only in the blocking phases, [`Phase::Commit`]
    /// (posting) and [`Phase::Withdraw`] (unposting, deletion mark), after [`DocumentType::check`]
    /// and into the same [`DocChecks`], never for the form of a document, whose reads are bounded
    /// (the cost of opening a document does not grow with the database). Default: nothing to check.
    fn check_books(
        &self,
        _r: &dyn crate::posting::PostingReads,
        _doc: &Document,
        _phase: Phase,
        _out: &mut DocChecks,
    ) -> Result<()> {
        Ok(())
    }

    /// Whether the withdrawal rule of this type ([`DocumentType::check_books`] in
    /// [`Phase::Withdraw`]) rejects because of the documents that refer to a document of the type
    /// («спершу скасуйте проведення коригування…»): an adjustment of a sale, a customs declaration
    /// for a receipt, an order resuming work after a suspension, the tax adjustments of a
    /// recalculation of the share, a refund after a demand. Such a rule reads its referrers by the
    /// key of the references (`BoundedReads::documents_referring`), so `availableActions` of a form
    /// and of a journal judges it as the write does, with no cache of rejections and nothing
    /// recomputed when another document is saved. Default: no.
    fn withdrawal_reads_referrers(&self) -> bool {
        false
    }

    /// Whether this type judges its saved versions ([`DocumentType::judge`]): the posting of the
    /// type rejects a document whose stored values lag behind the data they come from (payroll
    /// taxes that the cards and the other documents of the month no longer give), or whose
    /// calculation lags behind them (the average of Порядок № 100). Default: no judgement.
    fn judges(&self) -> bool {
        false
    }

    /// Judges the saved version `doc`: the rejection its posting will give (the exact text of the
    /// posting invariant) and a stale calculation, both from **one** trial computation. The core
    /// keeps the result as the verdict of the document (`drv_core_document_verdicts`,
    /// `platform::verdict::document`) with the classes of the input the judgement read, captured
    /// while it runs (no hand-written list of sources), and takes it again while the version is the
    /// same and none of them changed (of any date). The form (`doc.get`) and the closing read the
    /// same verdict. Called only when [`DocumentType::judges`].
    fn judge(
        &self,
        _r: &dyn crate::posting::PostingReads,
        _doc: &Document,
    ) -> Result<crate::DocJudgement> {
        Ok(crate::DocJudgement::default())
    }

    /// Recomputes the calculated fields of the document (row amounts, VAT, totals) on `doc.new`,
    /// `doc.recalculate`, `doc.copy` and before every save, between the recalculation rules of the
    /// core. On saving `r.explain()` is on: a calculation that builds its numbers with
    /// `r.explain().calc()` records the traces of the values it explains
    /// ([`crate::platform::explain`]); elsewhere the same code records nothing. Default: nothing to
    /// fill.
    fn fill(&self, _r: &dyn crate::InteractiveReads, _doc: &mut Document) -> Result<()> {
        Ok(())
    }

    /// Fills what appears only when the document is written, as the number of any document does:
    /// the number of a tax invoice in its month. It runs on `doc.save` and every other write of a
    /// document (the API, the generators, the import), never on `doc.new`, `doc.recalculate`,
    /// `doc.copy` or a form. A value that the form shows computed from the history of the books
    /// over its inputs does not belong here: it is a command of the form run on a new draft and on
    /// a change of those inputs ([`crate::meta::DocumentCommand::on_new`],
    /// [`crate::meta::DocumentCommand::on_change`]), so the accountant sees it before saving.
    /// Called after the save rules of the fields and the number, before [`Self::fill`] and the
    /// recalculation rules, so they compute over what it fills; `r` may scan (a form does not run
    /// scans). Default: nothing.
    fn fill_on_save(
        &self,
        _r: &dyn crate::posting::PostingReads,
        _doc: &mut Document,
    ) -> Result<()> {
        Ok(())
    }

    /// The states of the fields that depend on more than the form (`fieldStates` of `doc.get` and
    /// `doc.recalculate`, [`crate::field_states`]), by form-relative paths (`filing`, `rows`,
    /// `goods/0/price`). The type enforces them itself (`fill`, `check`). Default: the form alone.
    fn view(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _doc: &Document,
        _out: &mut DocView,
    ) -> Result<()> {
        Ok(())
    }

    /// Called in the transaction of a transition that replaces the movements of the document
    /// ([`Event::Posted`], including a repost, [`Event::Unposted`], or [`Event::Deleted`] for a
    /// deletion mark on a posted document), after its movements are written and the calculators
    /// have run, and before `after` of the extensions; `doc` has its new status. Keeps in step the
    /// data that a module derives from its posted documents outside the books, such as a catalog
    /// card that mirrors a status «на сьогодні» (the organization card of a single tax payer,
    /// `mod-fop`). It is part of the use case, so it may read [`WriteCtx::today`]; a calculator may
    /// not (`engine.calculator_reads_no_today`). It must not write movements, which belong to
    /// [`DocumentType::post`]. [`Event::Created`] never comes (a saved draft is no event of the
    /// books). Default: nothing to keep in step.
    fn after(&self, _tx: &mut WriteCtx<'_>, _doc: &Document, _event: Event) -> Result<()> {
        Ok(())
    }
}

/// Whether the rules of the books skip documents of this type: only a test stub
/// ([`DocumentType::skips_invariants`], tests only); always `false` in a production build.
pub fn skips_rules(ty: &dyn DocumentType) -> bool {
    #[cfg(any(test, feature = "test-stubs"))]
    {
        ty.skips_invariants()
    }
    #[cfg(not(any(test, feature = "test-stubs")))]
    {
        let _ = ty;
        false
    }
}

pub(crate) const DOC_COLS: &str = "id, type, org_id, number, date, seq, status, deletion_mark, version, body, based_on_id, comment";

/// [`DOC_COLS`] for the documents joined as `d` (the documents that refer to a base, found by the
/// index of the links: `links::index::referring_posted`).
pub(crate) const DOC_COLS_OF_D: &str = "d.id, d.type, d.org_id, d.number, d.date, d.seq, d.status, \
    d.deletion_mark, d.version, d.body, d.based_on_id, d.comment";

/// The index that a read of a filter's documents names (`INDEXED BY`; the page, the count and the
/// existence check alike). The query chooses the index, not the planner: without the `ANALYZE`
/// statistics SQLite breaks a tie between the organization index and the type index by the order
/// they were created in, and the documents of some types of an organization read every document of
/// the organization (`golden_tests::plans`). With types it is the index of the type (also for the
/// page of a journal of one type); with the organization alone, the index of its dates.
fn documents_index(app: &crate::app::App, f: &DocFilter) -> Sql {
    // A key of search with a value uses its own index (the documents that hold the value, a page by
    // the moment); the index of the type or of the organization would read all of their documents
    // and compare the bodies.
    let key = f.where_.iter().find_map(|k| {
        k.cond
            .needs_value()
            .then(|| app.doc_header_key(&k.field))
            .flatten()
    });
    if let Some(key) = key {
        return crate::sql!(" INDEXED BY {}", sql::key_index(key).sql_text());
    }
    // A key of a row with a value (form B): the documents by their ids from the index of the keys
    // (`id IN (…)`), the planner's choice of the primary key.
    if f.where_
        .iter()
        .any(|k| k.cond.needs_value() && k.field.contains('.'))
    {
        return Sql::lit("");
    }
    Sql::lit(
        match (
            f.org.is_some(),
            f.types.as_ref().is_some_and(|t| !t.is_empty()),
        ) {
            (_, true) => " INDEXED BY pri_core_documents__ix_type",
            (true, false) => " INDEXED BY pri_core_documents__ix_org_date",
            (false, false) => "",
        },
    )
}

/// The query of [`ReadCtx::documents_of_period`]: `?1` is the type, `?2` the organization, `?3..?4`
/// the dates. `(date, seq)` is unique (the sequence is the counter of the documents), so the index
/// gives the order too. The index is named (`INDEXED BY`): without the `ANALYZE` statistics SQLite
/// may take `pri_core_documents__ix_org_date` (the organization × the period, every type) for the
/// order, and with them whichever index they favour. By
/// `pri_core_documents__ix_type (type, org_id, date, seq)` the read is the type × the organization
/// × the period in any database (the test `documents_of_period_reads_by_the_index_of_the_type`).
fn documents_of_period_sql() -> String {
    format!(
        "SELECT {DOC_COLS} FROM pri_core_documents INDEXED BY pri_core_documents__ix_type \
         WHERE type = ?1 AND org_id = ?2 \
         AND date >= ?3 AND date <= ?4 AND status = ?5 AND deletion_mark = 0 \
         ORDER BY date, seq"
    )
}

/// [`DOC_COLS`] with the header and the totals of the body instead of the body
/// ([`ReadCtx::all_document_heads`]).
pub(crate) const DOC_HEAD_COLS: &str = concat!(
    "id, type, org_id, number, date, seq, status, deletion_mark, version, ",
    store::body_part!("header"),
    ", ",
    store::body_part!("totals"),
    ", based_on_id, comment"
);

/// What [`ReadCtx::query_documents`] reads of a document.
#[derive(Clone, Copy)]
enum Read {
    Whole,
    Heads,
}

/// A document read from [`DOC_HEAD_COLS`]: the header and the totals as [`row_to_doc`] returns them
/// (an absent part is empty; the query treats a part that is not an object as absent), without
/// tables.
pub(crate) fn row_to_head(r: &rusqlite::Row<'_>) -> rusqlite::Result<Document> {
    // An object of the body as its JSON text (`NULL` for anything else: not a header).
    let part = |i: usize| -> rusqlite::Result<Row> {
        Ok(match r.get::<_, rusqlite::types::Value>(i)? {
            // The query returns only an object (`store::body_part!`), so one that does not parse
            // means a damaged row.
            rusqlite::types::Value::Text(t) => {
                serde_json::from_str::<Row>(&t).map_err(|_| damaged_body(i))?
            }
            rusqlite::types::Value::Null
            | rusqlite::types::Value::Integer(_)
            | rusqlite::types::Value::Real(_)
            | rusqlite::types::Value::Blob(_) => Row::default(),
        })
    };
    Ok(Document {
        id: r.get(0)?,
        doc_type: r.get(1)?,
        org: r.get(2)?,
        number: r.get(3)?,
        date: r.get(4)?,
        seq: r.get(5)?,
        status: store::codes::read(r, 6)?,
        deletion_mark: r.get(7)?,
        version: r.get(8)?,
        header: part(9)?,
        totals: part(10)?,
        based_on: r.get(11)?,
        comment: r.get(12)?,
        tables: IndexMap::new(),
    })
}

/// A stored body (or a part of it) with the wrong shape. The platform writes every body as a JSON
/// object of its parts, so this is a damaged row: a read error, not an empty document.
fn damaged_body(column: usize) -> rusqlite::Error {
    crate::error::DamagedRow::at(column, "тіло документа")
}

/// A part of a stored body. Absent or null means empty (a document without that part); anything
/// else is read strictly ([`damaged_body`]).
fn body_part<T: serde::de::DeserializeOwned + Default>(
    body: &Value,
    key: &str,
) -> rusqlite::Result<T> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(T::default()),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| damaged_body(9)),
    }
}

pub(crate) fn row_to_doc(r: &rusqlite::Row<'_>) -> rusqlite::Result<Document> {
    let body: String = r.get(9)?;
    let body: Value = serde_json::from_str(&body).map_err(|_| damaged_body(9))?;
    // A run of a calculator reads the cards its documents name (`Reads::ANY_POSTED`).
    crate::platform::verdict::capture::note_document_named(&body);
    Ok(Document {
        id: r.get(0)?,
        doc_type: r.get(1)?,
        org: r.get(2)?,
        number: r.get(3)?,
        date: r.get(4)?,
        seq: r.get(5)?,
        status: store::codes::read(r, 6)?,
        deletion_mark: r.get(7)?,
        version: r.get(8)?,
        based_on: r.get(10)?,
        comment: r.get(11)?,
        header: body_part(&body, "header")?,
        tables: body_part(&body, "tables")?,
        totals: body_part(&body, "totals")?,
    })
}

/// Largest timeline position (`seq`) a user may give a document; the range above it is
/// reserved for system documents placed at the end of a day (e.g. the month closing).
pub const MAX_USER_SEQ: i64 = i64::MAX / 2;

/// Page size of `doc.list` when the client gives none.
pub const DOC_LIST_DEFAULT_LIMIT: i64 = 100;
/// Largest page `doc.list` returns at once.
pub const DOC_LIST_MAX_LIMIT: i64 = 10_000;

/// Filter of [`ReadCtx::documents`].
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocFilter {
    #[serde(default)]
    pub org: Option<Id>,
    #[serde(default)]
    pub types: Option<Vec<String>>,
    #[serde(default)]
    pub from: Option<NaiveDate>,
    #[serde(default)]
    pub to: Option<NaiveDate>,
    #[serde(default)]
    pub status: Option<DocStatus>,
    #[serde(default)]
    pub search: Option<String>,
    /// The deal party of the header (`party.settles`, `party::deal_sql`: the index of the parties).
    #[serde(default)]
    pub counterparty: Option<Id>,
    /// Any party of the header or of the rows (a counterparty or an employee, any role;
    /// `party::party_sql`: the index of the parties).
    #[serde(default)]
    pub party: Option<Id>,
    /// The role of [`DocFilter::party`]; without `party`, any filled party with this role.
    #[serde(default)]
    pub party_role: Option<String>,
    #[serde(default)]
    pub include_deleted: Option<bool>,
    /// Chronological order (by moment) instead of newest first.
    #[serde(default)]
    pub ascending: bool,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    /// Selects the page after this moment in the order by the moment (`doc.list {after}`, the
    /// cursor of the journal). Unlike an `offset`, it neither repeats nor hides a row of the next
    /// page when a document is added in the meantime. Only with the order by the moment.
    #[serde(default)]
    pub after: Option<(NaiveDate, i64)>,
    /// Conditions on the keys of search of the header (`#[field(key)]`). Each reads the index of
    /// its key (`store::keys::DocHeaderKey`); a field that is not a key of every type of the list
    /// is rejected (1001 «поле не індексоване»). Code builds them from the typed keys
    /// (`Header::K.sale.eq(&id)`), the API from `where`.
    #[serde(default, rename = "where")]
    pub where_: Vec<crate::typed::KeyFilter>,
    /// Only these documents (`Some(empty)` matches nothing).
    #[serde(default)]
    pub ids: Option<HashSet<Id>>,
    /// Never these documents.
    #[serde(default)]
    pub ids_not: HashSet<Id>,
    /// Sort key of the journal (`doc.list {orderBy}`); `None` sorts by moment. `ascending` sets the
    /// direction (newest first by default). Ties are broken by the moment in the same direction, so
    /// pages of `limit/offset` follow the order of the full list.
    #[serde(default)]
    pub order_by: Option<DocOrderBy>,
}

/// Sort keys of `doc.list`, in the order of the API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DocOrderBy {
    #[value(code = "DATE")]
    Date,
    #[value(code = "NUMBER")]
    Number,
    #[value(code = "TYPE")]
    Type,
    #[value(code = "COUNTERPARTY")]
    Counterparty,
    #[value(code = "TOTAL")]
    Total,
    #[value(code = "STATUS")]
    Status,
    #[value(code = "COMMENT")]
    Comment,
    /// The author: who created the document (the column «Автор»).
    #[value(code = "AUTHOR")]
    Author,
    /// The kind of the operation, by its label (`FieldRole::Operation`, «Вид операції»).
    #[value(code = "OPERATION")]
    Operation,
    /// The moment the document was created («Дата створення»).
    #[value(code = "CREATED_AT")]
    CreatedAt,
    /// The author of the last change («Змінив»).
    #[value(code = "CHANGED_BY")]
    ChangedBy,
}

/// Counts the documents of `f` from the fold of the documents (`drv_core_doc_counts`): the rows of
/// its organization and types, minus those marked for deletion if the filter leaves them out
/// ([`DocFilter::counted_by_type`]).
fn doc_count(folds: &crate::platform::ledger::folds::Folds<'_>, f: &DocFilter) -> Result<i64> {
    let mut p = SqlParams::new();
    let mut conds = vec!["1".to_string()];
    if let Some(o) = &f.org {
        conds.push(format!("org_id = {}", p.push(*o)));
    }
    if let Some(ts) = f.types.as_ref().filter(|t| !t.is_empty()) {
        let phs: Vec<String> = ts.iter().map(|t| p.push(t.clone())).collect();
        conds.push(format!("type IN ({})", phs.join(", ")));
    }
    // saturate: an optional parameter: deleted documents are shown unless asked otherwise
    let value = if f.include_deleted.unwrap_or(true) {
        "docs"
    } else {
        "docs - deleted"
    };
    let refs = p.refs();
    Ok(folds
        .conn()
        .prepare_cached(&format!(
            "SELECT COALESCE(SUM({value}), 0) FROM drv_core_doc_counts WHERE {}",
            conds.join(" AND ")
        ))?
        .query_row(refs.as_slice(), |r| r.get(0))?)
}

impl DocFilter {
    /// Whether the filter names only the organization, the types and the deletion mark, so that its
    /// total comes from the per-type fold of the documents (`drv_core_doc_counts`).
    pub(crate) fn counted_by_type(&self) -> bool {
        self.from.is_none()
            && self.to.is_none()
            && self.status.is_none()
            && self.search.as_deref().is_none_or(|s| s.trim().is_empty())
            && self.counterparty.is_none()
            && self.party.is_none()
            && self.party_role.is_none()
            && self.where_.is_empty()
            && self.ids.is_none()
            && self.ids_not.is_empty()
            && self.after.is_none()
    }

    /// Adds the resolved choice conditions of a document picker (`doc.list {choice}`): the
    /// organization, header fields, ids, status and the latest date. Deleted documents are
    /// never offered (I6).
    pub fn apply_conds(&mut self, conds: &crate::choice::ListConds) {
        // The field refers to documents of one type (`customer_return.sale` →
        // `trade.sales_invoice`), so the picker shows only those, regardless of the `types` the
        // client sends.
        if let Some(t) = &conds.doc_type {
            match &self.types {
                Some(ts) if !ts.is_empty() && !ts.contains(t) => self.ids = Some(HashSet::new()),
                _ => self.types = Some(vec![t.clone()]),
            }
        }
        if conds.nothing {
            self.ids = Some(HashSet::new());
        }
        if conds.org.is_some() {
            self.org = conds.org;
        }
        // The conditions of the choice on the header of the offered documents apply to their keys
        // (a predicate of a choice over a field that is no key stops `App::build`); a field that a
        // document never wrote reads as its default (`data_defaults`).
        use crate::typed::{KeyCond, KeyFilter};
        for (k, v) in &conds.data_in {
            let blank = conds.data_defaults.get(k).is_some_and(|d| v.contains(d));
            self.where_.push(KeyFilter::named(
                k.clone(),
                if blank {
                    KeyCond::InOrBlank(v.clone())
                } else {
                    KeyCond::In(v.clone())
                },
            ));
        }
        for (k, v) in &conds.data_not_in {
            let blank = conds.data_defaults.get(k).is_some_and(|d| v.contains(d));
            self.where_.push(KeyFilter::named(
                k.clone(),
                if blank {
                    KeyCond::NotInNorBlank(v.clone())
                } else {
                    KeyCond::NotIn(v.clone())
                },
            ));
        }
        crate::catalog::merge_ids(&mut self.ids, conds.ids.as_ref());
        self.ids_not.extend(conds.ids_not.iter().copied());
        if let Some(s) = conds.status {
            match self.status {
                Some(own) if own != s => self.ids = Some(HashSet::new()),
                _ => self.status = Some(s),
            }
        }
        if let Some(d) = conds.date_to {
            // saturate: with no earlier bound, the bound of the conditions applies
            self.to = Some(self.to.map_or(d, |t| t.min(d)));
        }
        self.include_deleted = Some(false);
    }
}

impl ReadCtx<'_> {
    /// A document by id as the books show it: a posted one with the cost columns of its entries
    /// ([`cost_columns`]); `None` if missing.
    pub fn document_opt(&self, id: &Id) -> Result<Option<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "document_opt");
        let mut doc = self.stored_document_opt(id)?;
        if let Some(d) = doc.as_mut() {
            self.lay_posted_costs(std::slice::from_mut(d), Read::Whole)?;
        }
        Ok(doc)
    }

    /// A document by id as it is stored: the body its last save wrote, with the estimate of the
    /// cost columns from its fill. The writes of the lifecycle of a document (a save, a posting, an
    /// unposting, a mark) read it this way, so they never store the figures of the books.
    pub(crate) fn stored_document_opt(&self, id: &Id) -> Result<Option<Document>> {
        let doc = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {DOC_COLS} FROM pri_core_documents WHERE id = ?1"
            ))?
            .query_row([id], row_to_doc)
            .optional()?;
        // The read class for a judgement: the type of the document (every type if it is not found,
        // `platform::verdict::capture::own`).
        if let Some(d) = &doc {
            self.documents_read(&d.doc_type, &d.org);
        }
        Ok(doc)
    }

    /// [`ReadCtx::stored_document_opt`]; `NotFound` when missing.
    pub(crate) fn stored_document(&self, id: &Id) -> Result<Document> {
        self.stored_document_opt(id)?
            .ok_or_else(|| Error::not_found("document", id, format!("Документ {id} не знайдено")))
    }

    /// A judgement read the documents of `types` of `org` (`platform::verdict::capture`).
    pub(crate) fn documents_of_types_read(&self, types: &[&str], org: &Id) {
        let types: Vec<String> = types.iter().map(|t| (*t).to_string()).collect();
        crate::platform::verdict::capture::note_documents(
            self.capture_key(),
            Some(&types),
            Some(org),
        );
    }

    /// A judgement read a document of `doc_type` of `org` (`platform::verdict::capture`).
    pub(crate) fn documents_read(&self, doc_type: &str, org: &Id) {
        crate::platform::verdict::capture::note_documents(
            self.capture_key(),
            Some(std::slice::from_ref(&doc_type.to_string())),
            Some(org),
        );
    }

    /// The head of a document by id ([`Read::Heads`]: the header and the totals, no table
    /// parts): the walks over many documents (the tree of related documents).
    pub fn document_head_opt(&self, id: &Id) -> Result<Option<Document>> {
        let mut doc = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {DOC_HEAD_COLS} FROM pri_core_documents WHERE id = ?1"
            ))?
            .query_row([id], row_to_head)
            .optional()?;
        if let Some(d) = doc.as_mut() {
            self.lay_posted_costs(std::slice::from_mut(d), Read::Heads)?;
        }
        Ok(doc)
    }

    /// Document by id; `NotFound` when missing.
    pub fn document(&self, id: &Id) -> Result<Document> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "document");
        self.document_opt(id)?
            .ok_or_else(|| Error::not_found("document", id, format!("Документ {id} не знайдено")))
    }

    /// Title like «Реалізація товарів і послуг РН-000012 від 15.03.2026».
    pub fn document_title(&self, id: &Id) -> Result<Option<String>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "document_title");
        let row: Option<(String, String, NaiveDate, Id)> = self
            .conn()
            .prepare_cached(
                "SELECT type, number, date, org_id FROM pri_core_documents WHERE id = ?1",
            )?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .optional()?;
        if let Some((t, _, _, org)) = &row {
            self.documents_read(t, org);
        }
        Ok(row.map(|(t, n, d, _)| {
            let label = self
                .app()
                .document_meta(&t)
                .map(|m| m.label.clone())
                // saturate: a type the build does not have is named by its code
                .unwrap_or(t);
            format!("{label} {n} від {}", kernel::format_date_ua(d))
        }))
    }

    /// Every document matching a filter, ignoring `limit`/`offset` (for aggregations and
    /// recalculations, which must never see a truncated list).
    pub fn all_documents(&self, f: &DocFilter) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "all_documents");
        let filter = DocFilter {
            limit: None,
            offset: None,
            ..f.clone()
        };
        // No `COUNT(*)`: the total of an unpaged list is its length.
        Ok(self.query_documents(&filter, false, Read::Whole)?.0)
    }

    /// [`ReadCtx::all_documents`] with the header and the totals only (`tables` empty), so an
    /// aggregation over many documents that needs no rows does not read and parse them (ΣНакл of
    /// the VAT module sums `totals.vat` of every registered tax invoice of the organization at
    /// every registration).
    pub fn all_document_heads(&self, f: &DocFilter) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "all_document_heads");
        let filter = DocFilter {
            limit: None,
            offset: None,
            ..f.clone()
        };
        Ok(self.query_documents(&filter, false, Read::Heads)?.0)
    }

    /// Who created and who changed each document of `ids`, and when, with the names of the
    /// users: one query by the ids (a page of a journal).
    pub(crate) fn document_stamps(
        &self,
        ids: &std::collections::HashSet<Id>,
    ) -> Result<Vec<DocStampRow>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut p = crate::platform::sql::SqlParams::new();
        let of_page = p.ids_in("d.id", ids, false);
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT d.id, d.created_by, cu.name, d.created_at, d.updated_by, uu.name, d.updated_at
             FROM pri_core_documents d
             LEFT JOIN pri_core_users cu ON cu.id = d.created_by
             LEFT JOIN pri_core_users uu ON uu.id = d.updated_by
             WHERE {of_page}"
        ))?;
        let rows = stmt.query_map(p.refs().as_slice(), |r| {
            Ok(DocStampRow {
                id: r.get(0)?,
                created_by: r.get(1)?,
                created_by_name: r.get(2)?,
                created_at: r.get(3)?,
                updated_by: r.get(4)?,
                updated_by_name: r.get(5)?,
                updated_at: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The heads (header and totals, no rows) of one page of a filter, with its limit and offset
    /// kept, without the total.
    pub(crate) fn document_heads_paged(&self, f: &DocFilter) -> Result<(Vec<Document>, i64)> {
        self.query_documents(f, false, Read::Heads)
    }

    /// The SQLite plan of the page of documents of `f` (the details of `EXPLAIN QUERY PLAN` for the
    /// exact query [`ReadCtx::documents`] runs). It is for the test «the query of a key reads its
    /// index» (`golden_tests` `key_plans`).
    #[doc(hidden)]
    pub fn documents_query_plan(&self, f: &DocFilter) -> Result<Vec<String>> {
        let mut p = SqlParams::new();
        let where_sql = self.documents_where(f, &mut p)?.sql_text().to_string();
        let indexed = documents_index(self.app(), f).sql_text().to_string();
        let order = self.documents_order(f, &mut p)?.sql_text().to_string();
        // saturate: no limit is SQL `LIMIT -1` (every row), as in the read of the page
        let limit = f.limit.map_or(-1, |l| l.max(1));
        let refs = p.refs();
        let mut stmt = self.conn().prepare(&format!(
            "EXPLAIN QUERY PLAN SELECT {DOC_COLS} FROM pri_core_documents{indexed} WHERE {where_sql} \
             ORDER BY {order} LIMIT {}",
            sql::int(limit)
        ))?;
        let rows = stmt.query_map(refs.as_slice(), |r| r.get::<_, String>(3))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The documents of a filter, newest first unless `ascending`. `with_total` runs the `COUNT(*)`
    /// of the filter (otherwise the total is the number of documents returned); `read` selects the
    /// whole body or only the header and the totals.
    fn query_documents(
        &self,
        f: &DocFilter,
        with_total: bool,
        read: Read,
    ) -> Result<(Vec<Document>, i64)> {
        // The read class for a judgement: the types of the filter, of its organization (without
        // one, of every organization, which is never kept); a search reads the names of the cards
        // too.
        let key = self.capture_key();
        // Its own reads on the connection are part of what it notes (so an engine call of it is not
        // an unclassified read).
        let _own =
            crate::platform::verdict::capture::own(key, crate::platform::verdict::Kind::Document);
        crate::platform::verdict::capture::note_documents(key, f.types.as_deref(), f.org.as_ref());
        if f.search.as_deref().is_some_and(|s| !s.trim().is_empty()) {
            crate::platform::verdict::capture::note_every_card(key);
        }
        let mut p = SqlParams::new();
        let where_sql = self.documents_where(f, &mut p)?.sql_text().to_string();
        let where_params = p.values.len();
        let indexed = documents_index(self.app(), f).sql_text().to_string();
        let order = self.documents_order(f, &mut p)?.sql_text().to_string();
        let refs = p.refs();
        let total: Option<i64> = if with_total {
            Some(
                self.conn()
                    .prepare_cached(&format!(
                        "SELECT COUNT(*) FROM pri_core_documents{indexed} WHERE {where_sql}"
                    ))?
                    .query_row(&refs[..where_params], |r| r.get(0))?,
            )
        } else {
            None
        };
        // LIMIT -1 is "no limit" in SQLite.
        // saturate: no limit — every row (-1 for SQLite LIMIT)
        let limit = f.limit.map_or(-1, |l| l.max(1));
        // saturate: an optional parameter: from the first row
        let offset = f.offset.unwrap_or(0).max(0);
        let cols = match read {
            Read::Whole => DOC_COLS,
            Read::Heads => DOC_HEAD_COLS,
        };
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {cols} FROM pri_core_documents{indexed} WHERE {where_sql} ORDER BY {order} LIMIT {} OFFSET {}",
            sql::int(limit),
            sql::int(offset)
        ))?;
        let mut docs: Vec<Document> = match read {
            Read::Whole => stmt
                .query_map(refs.as_slice(), row_to_doc)?
                .collect::<rusqlite::Result<_>>()?,
            Read::Heads => stmt
                .query_map(refs.as_slice(), row_to_head)?
                .collect::<rusqlite::Result<_>>()?,
        };
        // The cost columns of the posted documents of the page from their entries.
        self.lay_posted_costs(&mut docs, read)?;
        // saturate: if no count was asked for, the count of the page
        let total = total.unwrap_or(kernel::count::len_i64(docs.len()));
        Ok((docs, total))
    }

    /// The `WHERE` of a filter of [`ReadCtx::documents`], with its params pushed to `p`; `1` if
    /// there is no condition.
    fn documents_where(&self, f: &DocFilter, p: &mut SqlParams) -> Result<Sql> {
        let mut conds: Vec<String> = Vec::new();
        if let Some(o) = &f.org {
            let ph = p.push(*o);
            conds.push(format!("org_id = {ph}"));
        }
        if let Some(types) = &f.types
            && !types.is_empty()
        {
            let phs: Vec<String> = types.iter().map(|t| p.push(t.clone())).collect();
            conds.push(format!("type IN ({})", phs.join(",")));
        }
        if let Some(d) = f.from {
            let ph = p.push(d);
            conds.push(format!("date >= {ph}"));
        }
        if let Some(d) = f.to {
            let ph = p.push(d);
            conds.push(format!("date <= {ph}"));
        }
        // The cursor of the journal: the rows after the moment, in the direction of the order.
        if let Some((d, seq)) = f.after {
            let (d, seq) = (p.push(d), p.push(seq));
            let op = if f.ascending { ">" } else { "<" };
            conds.push(format!("(date, seq) {op} ({d}, {seq})"));
        }
        if let Some(s) = f.status {
            let ph = p.push(s.code().to_string());
            conds.push(format!("status = {ph}"));
        }
        // saturate: an optional parameter: deleted documents are shown unless asked otherwise
        if !f.include_deleted.unwrap_or(true) {
            conds.push("deletion_mark = 0".into());
        }
        if let Some(cp) = &f.counterparty {
            // The deal party by its role, not by the name: the index of the parties.
            conds.push(
                party::deal_sql(self.app(), f.org.as_ref(), crate::typed::AnyItemRef(*cp), p)
                    .sql_text()
                    .to_string(),
            );
        }
        if f.party.is_some() || f.party_role.is_some() {
            let id = f.party.map(|v| v.to_string());
            conds.push(
                party::party_sql(
                    self.app(),
                    f.org.as_ref(),
                    f.types.as_deref(),
                    id.as_deref(),
                    f.party_role.as_deref(),
                    p,
                )
                .sql_text()
                .to_string(),
            );
        }
        for k in &f.where_ {
            conds.push(self.key_condition(f, k, p)?.sql_text().to_string());
        }
        if let Some(ids) = &f.ids {
            conds.push(p.ids_in("id", ids, false));
        }
        if !f.ids_not.is_empty() {
            conds.push(p.ids_in("id", &f.ids_not, true));
        }
        if let Some(s) = f.search.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            // Case and the kind of the apostrophe do not matter, `%` and `_` are literal
            // (`kernel::search`).
            let ph = p.push(kernel::search::like_contains(s));
            // Match the name of the party through the index of the searched texts of the cards.
            let deal = party::deal_named_sql(self.app(), f.org.as_ref(), s, p)
                .map_or_else(|| "0".to_string(), |d| d.sql_text().to_string());
            conds.push(format!(
                // sql-text: the placeholder of `p` and the party fragment (`party::deal_named_sql`,
                // the card text generator)
                "(usearch(number) LIKE {ph} ESCAPE '\\' OR usearch(comment) LIKE {ph} ESCAPE '\\' OR {deal})"
            ));
        }
        let where_sql = if conds.is_empty() {
            "1".to_string()
        } else {
            conds.join(" AND ")
        };
        // sql-text: the conditions composed above of the columns, the helpers of `sql` and the placeholders of `p`
        Ok(crate::sql!("{where_sql}"))
    }

    /// The first document of a filter in its order (`LIMIT 1`, no count).
    pub fn first_document(&self, f: &DocFilter) -> Result<Option<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "first_document");
        let filter = DocFilter {
            limit: Some(1),
            offset: Some(0),
            ..f.clone()
        };
        Ok(self
            .query_documents(&filter, false, Read::Whole)?
            .0
            .into_iter()
            .next())
    }

    /// Whether a document matches the filter (`EXISTS`: no count, no body).
    pub fn document_exists(&self, f: &DocFilter) -> Result<bool> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "document_exists");
        let mut p = SqlParams::new();
        let where_sql = self.documents_where(f, &mut p)?.sql_text().to_string();
        let indexed = documents_index(self.app(), f).sql_text().to_string();
        let refs = p.refs();
        Ok(self
            .conn()
            .prepare_cached(&format!(
                "SELECT EXISTS(SELECT 1 FROM pri_core_documents{indexed} WHERE {where_sql})"
            ))?
            .query_row(refs.as_slice(), |r| r.get(0))?)
    }

    /// A page of the documents of a filter with its total. The page follows `limit` and `offset`;
    /// the total is exact for a list without a condition and counted up to
    /// [`crate::usecase::TOTAL_BOUND`] for a filtered one («понад 10 000»).
    pub fn documents_page(&self, f: &DocFilter) -> Result<crate::usecase::Page<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "documents_page");
        let (items, _) = self.query_documents(f, false, Read::Whole)?;
        let total = self.documents_total(f)?;
        Ok(crate::usecase::Page { items, total })
    }

    /// The total of [`ReadCtx::documents_page`].
    ///
    /// If the only conditions are the organization, the types and the deletion mark, the total is
    /// exact, taken from the fold of the documents (`drv_core_doc_counts`).
    pub(crate) fn documents_total(&self, f: &DocFilter) -> Result<crate::usecase::Total> {
        use crate::usecase::{TOTAL_PROBE, Total};
        let count = |n: i64| {
            usize::try_from(n)
                .map(kernel::count::len_u64)
                .map_err(|_| Error::internal(format!("від'ємна кількість документів {n}")))
        };
        // The total of the list, not of the rows after the cursor.
        let whole = DocFilter {
            after: None,
            ..f.clone()
        };
        let f = &whole;
        // With no condition other than the organization, the types and the deletion mark, the exact
        // total is a sum over the fold of the documents (`drv_core_doc_counts`), not a count of
        // every document on every call.
        if f.counted_by_type() {
            let folds = self.folds()?;
            return Ok(Total::Exact(count(doc_count(&folds, f)?)?));
        }
        let mut p = SqlParams::new();
        let where_sql = self.documents_where(f, &mut p)?.sql_text().to_string();
        let indexed = documents_index(self.app(), f).sql_text().to_string();
        let refs = p.refs();
        let n: i64 = self
            .conn()
            .prepare_cached(&format!(
                "SELECT COUNT(*) FROM (SELECT 1 FROM pri_core_documents{indexed} WHERE {where_sql} LIMIT {})",
                sql::int(TOTAL_PROBE)
            ))?
            .query_row(refs.as_slice(), |r| r.get(0))?;
        Ok(Total::bounded(count(n)?))
    }

    /// The condition of a header key of search on the documents of `f`. It uses the texts of the
    /// key ([`store::keys::DocHeaderKey`]: its expression and the condition of its partial index),
    /// so the planner takes its index. A field that is not a key of every type of the list (of any
    /// type, without a list) is rejected, because filtering by a field that is not indexed would
    /// read the bodies of the documents.
    fn key_condition(
        &self,
        f: &DocFilter,
        k: &crate::typed::KeyFilter,
        p: &mut SqlParams,
    ) -> Result<Sql> {
        use crate::typed::KeyCond;
        let app = self.app();
        if k.field.contains('.') {
            return self.row_key_condition(f, k, p);
        }
        let declaring: Vec<&str> = app
            .document_metas()
            .filter(|m| m.fields.iter().any(|x| x.name == k.field && x.key))
            .map(|m| m.code.as_str())
            .collect();
        let types = f.types.as_ref().filter(|t| !t.is_empty());
        let key = app
            .doc_header_key(&k.field)
            .filter(|_| !declaring.is_empty())
            .filter(|_| types.is_none_or(|ts| ts.iter().all(|t| declaring.contains(&t.as_str()))));
        let Some(key) = key else {
            return Err(Error::field(
                "where",
                format!(
                    "За полем «{}» відбір недоступний: поле не індексоване",
                    k.field
                ),
            ));
        };
        if matches!(&k.cond, KeyCond::In(vs) if vs.is_empty()) {
            return Ok(Sql::lit("0"));
        }
        let expr = sql::key_expr(key);
        let e = expr.sql_text();
        // Narrow to the documents of the types that declared the key. For a reference these are the
        // types of the list or, without a list, those that declared it (its index holds every
        // type); for another key, the types of its index.
        let of_types = if !key.is_reference() {
            sql::key_types(key)
        } else if types.is_some() {
            Sql::lit("1")
        } else {
            let phs: Vec<String> = declaring.iter().map(|t| p.push(t.to_string())).collect();
            crate::sql!("type IN ({})", phs.join(", "))
        };
        // A filled value is looked up in the partial index (its condition is repeated as a text, so
        // the planner takes it); blank values are not in the index.
        let filled = |value: Sql| {
            let t = of_types.sql_text();
            crate::sql!(
                "{} AND {} AND {t}",
                sql::key_condition(key).sql_text(),
                value.sql_text()
            )
        };
        let bound = |p: &mut SqlParams, v: &Value| p.push(crate::platform::sql::sql_scalar(v));
        Ok(match &k.cond {
            KeyCond::Eq(v) if !v.is_null() => {
                let ph = bound(p, v);
                filled(crate::sql!("{e} = {ph}"))
            }
            KeyCond::AtLeast(v) | KeyCond::AtMost(v) if v.is_null() => {
                return Err(Error::field(
                    "where",
                    format!("Межа відбору за полем «{}» не заповнена", k.field),
                ));
            }
            KeyCond::AtLeast(v) => {
                let ph = bound(p, v);
                filled(crate::sql!("{e} >= {ph}"))
            }
            KeyCond::AtMost(v) => {
                let ph = bound(p, v);
                filled(crate::sql!("{e} <= {ph}"))
            }
            KeyCond::In(vs) => {
                let cond = p.json_in(e, vs, false);
                filled(crate::sql!("{cond}"))
            }
            KeyCond::Eq(_) | KeyCond::Blank => {
                crate::sql!("{} AND {e} IS NULL", of_types.sql_text())
            }
            KeyCond::NotIn(vs) => {
                let cond = p.json_in(e, vs, true);
                crate::sql!("{} AND {cond}", of_types.sql_text())
            }
            KeyCond::InOrBlank(vs) => {
                let cond = p.json_in(e, vs, false);
                crate::sql!("{} AND ({cond} OR {e} IS NULL)", of_types.sql_text())
            }
            KeyCond::NotInNorBlank(vs) => {
                let cond = p.json_in(e, vs, true);
                crate::sql!("{} AND ({e} IS NOT NULL AND {cond})", of_types.sql_text())
            }
        })
    }

    /// The condition of a row key of search (`<table>.<field>`, form B) on the documents of `f`:
    /// the ids of the documents whose rows hold the value. A reference to a catalog is looked up in
    /// the document reference index (`drv_core_document_refs`), any other value in the row key
    /// index (`drv_core_document_keys`). The list must name the organization and the types, each of
    /// which must have the path as a key; a reference is compared by equality only.
    fn row_key_condition(
        &self,
        f: &DocFilter,
        k: &crate::typed::KeyFilter,
        p: &mut SqlParams,
    ) -> Result<Sql> {
        use crate::typed::KeyCond;
        let app = self.app();
        let refuse = || {
            Error::field(
                "where",
                format!(
                    "За полем «{}» відбір недоступний: поле не індексоване",
                    k.field
                ),
            )
        };
        let types = f
            .types
            .as_ref()
            .filter(|t| !t.is_empty())
            .ok_or_else(refuse)?;
        let org = f.org.as_ref().ok_or_else(refuse)?;
        let keyed = |of: &dyn Fn(&str) -> bool| types.iter().all(|t| of(t));
        // Use the row key index (`storage::tables::DOCUMENT_KEYS`) or the document reference index
        // (`DOCUMENT_REFS`).
        let ranges = keyed(&|t| app.row_value_keys_of(t).contains(&k.field));
        if !ranges && !keyed(&|t| app.row_keys_of(t).contains(&k.field)) {
            return Err(refuse());
        }
        let table = if ranges {
            "drv_core_document_keys"
        } else {
            "drv_core_document_refs"
        };
        let column = if ranges { "value" } else { "item_id" };
        let cmp = match &k.cond {
            KeyCond::In(vs) if vs.is_empty() => return Ok(Sql::lit("0")),
            KeyCond::Eq(v) if !v.is_null() => {
                format!("{column} = {}", p.push(crate::platform::sql::sql_scalar(v)))
            }
            KeyCond::In(vs) => p.json_in(column, vs, false),
            KeyCond::AtLeast(v) if ranges && !v.is_null() => {
                format!(
                    "{column} >= {}",
                    p.push(crate::platform::sql::sql_scalar(v))
                )
            }
            KeyCond::AtMost(v) if ranges && !v.is_null() => {
                format!(
                    "{column} <= {}",
                    p.push(crate::platform::sql::sql_scalar(v))
                )
            }
            KeyCond::Eq(_)
            | KeyCond::AtLeast(_)
            | KeyCond::AtMost(_)
            | KeyCond::NotIn(_)
            | KeyCond::InOrBlank(_)
            | KeyCond::NotInNorBlank(_)
            | KeyCond::Blank => {
                return Err(Error::field(
                    "where",
                    format!(
                        "За полем рядка «{}» відбір лише за заповненим значенням{}",
                        k.field,
                        if ranges {
                            ": дорівнює, одне з, не менше, не більше"
                        } else {
                            ": дорівнює або одне з"
                        }
                    ),
                ));
            }
        };
        let org_ph = p.push(org.to_string());
        let type_phs: Vec<String> = types.iter().map(|t| p.push(t.clone())).collect();
        let field = p.push(k.field.clone());
        Ok(crate::sql!(
            "id IN (SELECT doc_id FROM {table} WHERE org_id = {org_ph} AND type IN ({}) \
             AND field = {field} AND {cmp})",
            type_phs.join(", ")
        ))
    }

    /// `ORDER BY` of [`ReadCtx::documents`]: the sort key, then the moment in the same direction;
    /// empty values of the key go last in both directions.
    fn documents_order(&self, f: &DocFilter, p: &mut SqlParams) -> Result<Sql> {
        let dir = sql::dir(f.ascending);
        // All documents of some types (no limit): `+date` keeps the planner off the index
        // `pri_core_documents__ix_org_date`, which it would take for the order and then walk every
        // document of the organization (196 readings of 16 thousand documents in the payroll check
        // of a full database). It then uses the index of the type (`pri_core_documents__ix_type`)
        // and sorts the few documents of those types. The rows and their order are the same; a page
        // of a journal (with a limit) keeps the order of the index and stops early.
        let by_type = f.limit.is_none() && f.types.as_ref().is_some_and(|t| !t.is_empty());
        let plus = if by_type { "+" } else { "" };
        let moment = format!("{plus}date {dir}, seq {dir}");
        let Some(key) = f.order_by else {
            return Ok(crate::sql!("{moment}"));
        };
        let by = match key {
            DocOrderBy::Date => return Ok(crate::sql!("{moment}")),
            DocOrderBy::Number => format!("ukey(number) {dir}"),
            DocOrderBy::Status => format!("status {dir}"),
            DocOrderBy::Comment => format!("(comment = '') ASC, ukey(comment) {dir}"),
            DocOrderBy::Author | DocOrderBy::ChangedBy => {
                let who = if key == DocOrderBy::Author {
                    "created_by"
                } else {
                    "updated_by"
                };
                let a = format!(
                    "(SELECT ukey(u.name) FROM pri_core_users u WHERE u.id = pri_core_documents.{who})"
                );
                format!("{a} IS NULL ASC, {a} {dir}")
            }
            DocOrderBy::CreatedAt => format!("created_at {dir}"),
            DocOrderBy::Operation => {
                // By the label the journal shows (`operation$`), in the Ukrainian order; a document
                // without an operation last.
                let mut labels: Vec<(String, String, String, String)> = Vec::new();
                for m in self.app().document_metas() {
                    let Some(f) = m.operation_field() else {
                        continue;
                    };
                    for v in f.enum_values.iter().flatten() {
                        labels.push((
                            crate::catalog::uk_sort_key(&v.label),
                            m.code.clone(),
                            f.name.clone(),
                            v.value.clone(),
                        ));
                    }
                }
                if labels.is_empty() {
                    return Ok(crate::sql!("{moment}"));
                }
                labels.sort();
                // One rank per label: the same name in two kinds of documents («Оплата
                // постачальнику» of the bank and of the cash desk) is one group, ordered by the
                // moment.
                let mut by_type: Vec<(String, String, Vec<sql::Sql>)> = Vec::new();
                let mut rank = 0usize;
                let mut last_label: Option<String> = None;
                for (label, code, field, value) in labels {
                    if last_label.as_ref().is_some_and(|l| *l != label) {
                        rank += 1;
                    }
                    last_label = Some(label);
                    let arm = crate::sql!("WHEN {} THEN {}", p.push(value), sql::int(rank));
                    match by_type.iter_mut().find(|(c, _, _)| *c == code) {
                        Some((_, _, arms)) => arms.push(arm),
                        None => by_type.push((code, field, vec![arm])),
                    }
                }
                let mut types = Vec::new();
                for (code, field, values) in by_type {
                    // The operation of the type, read in the page query by the generator of the
                    // keys.
                    let Some(at) = sql::header_value("pri_core_documents", &field) else {
                        continue;
                    };
                    let values = sql::Sql::join(values, " ");
                    types.push(crate::sql!(
                        "WHEN {} THEN (CASE {} {} END)",
                        p.push(code),
                        at.sql_text(),
                        values.sql_text()
                    ));
                }
                let o = format!("(CASE type {} END)", sql::Sql::join(types, " ").sql_text());
                format!("{o} IS NULL ASC, {o} {dir}")
            }
            DocOrderBy::Total => {
                // The sum of a document: `total`, or `amount` of a type without VAT (the text of
                // the generator, `store::totals_value!`).
                const TOTAL: &str = store::totals_value!("total");
                const AMOUNT: &str = store::totals_value!("amount");
                let t = format!("COALESCE({TOTAL}, {AMOUNT})");
                // A posted document with a cost column sorts by the sum of its entries.
                match cost_columns::order_total_sql(self.app(), p) {
                    Some(by) => {
                        let by = by.sql_text().to_string();
                        format!("({t}) IS NULL ASC, {by} {dir}")
                    }
                    None => format!("({t}) IS NULL ASC, CAST({t} AS REAL) {dir}"),
                }
            }
            DocOrderBy::Counterparty => {
                let deal = party::deal_party_sql(self.app(), p).sql_text().to_string();
                let c = format!(
                    "(SELECT ukey(c.name) FROM pri_core_catalog_items c WHERE c.id = {deal})"
                );
                format!("{c} IS NULL ASC, {c} {dir}")
            }
            DocOrderBy::Type => {
                // By the label the journal shows, in the Ukrainian order.
                let mut labels: Vec<(String, String)> = self
                    .app()
                    .document_metas()
                    .map(|m| (crate::catalog::uk_sort_key(&m.label), m.code.clone()))
                    .collect();
                labels.sort();
                let arms: Vec<String> = labels
                    .into_iter()
                    .enumerate()
                    .map(|(i, (_, code))| format!("WHEN {} THEN {}", p.push(code), sql::int(i)))
                    .collect();
                format!("(CASE type {} END) {dir}", arms.join(" "))
            }
        };
        Ok(crate::sql!("{by}, {moment}"))
    }

    /// The posted documents of the type `doc_type` of `org` dated `from..=to`, not marked for
    /// deletion, in the order of the books. Reads by the index `(type, org_id, date, seq)`, so the
    /// cost is bounded by the organization × the type × the period (the dividends of a year, the
    /// payroll documents of a month), never by all the documents of the database.
    pub fn documents_of_period(
        &self,
        org: &Id,
        doc_type: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "documents_of_period");
        self.documents_read(doc_type, org);
        let mut stmt = self.conn().prepare_cached(&documents_of_period_sql())?;
        let rows = stmt.query_map(
            params![doc_type, org, from, to, DocStatus::Posted.sql()],
            row_to_doc,
        )?;
        let mut docs: Vec<Document> = rows.collect::<rusqlite::Result<_>>()?;
        self.lay_posted_costs(&mut docs, Read::Whole)?;
        Ok(docs)
    }

    /// Documents created «на підставі» the given one.
    pub fn documents_based_on(&self, id: &Id) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "documents_based_on");
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {DOC_COLS} FROM pri_core_documents WHERE based_on_id = ?1 ORDER BY date, seq"
        ))?;
        let rows = stmt.query_map([id], row_to_doc)?;
        let mut docs: Vec<Document> = rows.collect::<rusqlite::Result<_>>()?;
        self.lay_posted_costs(&mut docs, Read::Whole)?;
        Ok(docs)
    }

    /// The costing requests of an organization after a bound, in moment order, optionally only of
    /// one location (for `stock`, the warehouse as [`Loc::one`]) and one item.
    pub fn costing_requests(
        &self,
        org: &Id,
        location: Option<&Loc>,
        item: Option<AnyItemRef>,
        after: Option<MomentBound>,
    ) -> Result<Vec<StoredCostingRequest>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "costing_requests");
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let mut conds = vec![format!("org_id = {o}")];
        if let Some(l) = location {
            let ph = p.push(l.encode());
            conds.push(format!("warehouse = {ph}"));
        } else if item.is_some() {
            // For an item at every location, use the index `led_core_costing_requests__ix_key`
            // (organization, location, item): one seek per location (a recursive MIN, which stands
            // in for the skip scan that databases without ANALYZE do not get), then the item at
            // each. `item = ?` alone would read every request of the organization (143 readings of
            // 60 000 requests in a re-closing of a full database). `warehouse` is NOT NULL, so the
            // rows are the same.
            conds.push(format!(
                "warehouse IN (WITH RECURSIVE w(x) AS (SELECT MIN(warehouse) FROM led_core_costing_requests \
                 WHERE org_id = {o} UNION ALL SELECT (SELECT MIN(warehouse) FROM led_core_costing_requests \
                 WHERE org_id = {o} AND warehouse > x) FROM w WHERE x IS NOT NULL) SELECT x FROM w)"
            ));
        }
        if let Some(i) = item {
            let ph = p.push(i.id());
            conds.push(format!("item = {ph}"));
        }
        if let Some(a) = after {
            conds.push(p.excluded(a, ""));
        }
        self.query_costing(
            &crate::sql!(
                "WHERE {} ORDER BY date, seq, recorder_id, line_no",
                conds.join(" AND ")
            ),
            &p,
        )
    }

    /// Costing requests of an organization at one location of a valued register and one item,
    /// after a bound, in moment order.
    pub fn costing_requests_at(
        &self,
        org: &Id,
        register: &str,
        location: &Loc,
        item: AnyItemRef,
        after: Option<MomentBound>,
    ) -> Result<Vec<StoredCostingRequest>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "costing_requests_at");
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let r = p.push(register.to_string());
        let l = p.push(location.encode());
        let i = p.push(item.id());
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        let mut conds = vec![format!(
            "org_id = {o} AND register = {r} AND warehouse = {l} AND item = {i}"
        )];
        if let Some(a) = after {
            conds.push(p.excluded(a, ""));
        }
        self.query_costing(
            &crate::sql!(
                "WHERE {} ORDER BY date, seq, recorder_id, line_no",
                conds.join(" AND ")
            ),
            &p,
        )
    }

    /// Costing requests of a document.
    pub fn recorder_costing_requests(&self, recorder: &Id) -> Result<Vec<StoredCostingRequest>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "recorder_costing_requests",
        );
        let mut p = SqlParams::new();
        let ph = p.push(*recorder);
        self.query_costing(
            &crate::sql!("WHERE recorder_id = {ph} ORDER BY line_no"),
            &p,
        )
    }

    fn query_costing(&self, tail: &Sql, p: &SqlParams) -> Result<Vec<StoredCostingRequest>> {
        let _own = crate::platform::verdict::capture::own(
            self.capture_key(),
            crate::platform::verdict::Kind::Movements,
        );
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT id, recorder_id, line_no, register, org_id, date, seq, warehouse, item, qty, dr_account,
                    dr_sub1, dr_sub2, dr_sub3, cr_account, content, attrs, return_of, dr_carrier, dr_dims
               FROM led_core_costing_requests {}",
            tail.sql_text()
        ))?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            let attrs: Option<String> = r.get(16)?;
            let moment = Moment::new(r.get(5)?, r.get(6)?);
            Ok(StoredCostingRequest {
                id: r.get(0)?,
                recorder_id: r.get(1)?,
                org: r.get(4)?,
                moment,
                request: CostingRequest {
                    register: r.get(3)?,
                    location: Loc::decode(&r.get::<_, String>(7)?),
                    item: r.get(8)?,
                    qty: r.get(9)?,
                    dr_account: r.get(10)?,
                    dr_sub: [r.get(11)?, r.get(12)?, r.get(13)?],
                    cr_account: r.get(14)?,
                    content: r.get(15)?,
                    line_no: r.get(2)?,
                    moment: Some(moment),
                    attrs: join_return_of(attrs, r.get(17)?)?,
                    dr_carrier: r.get(18)?,
                    dr_dims: r.get(19)?,
                    hints: Default::default(),
                },
            })
        })?;
        let rows: Vec<StoredCostingRequest> = rows.collect::<rusqlite::Result<_>>()?;
        // The requests are the movements of their register to be valued: a judgement that read them
        // is judged again when a request of the register changes.
        if crate::platform::verdict::capture::active(self.capture_key()) {
            let read: std::collections::BTreeSet<(&str, &Id)> = rows
                .iter()
                .map(|r| (r.request.register.as_str(), &r.org))
                .collect();
            for (register, org) in read {
                crate::platform::verdict::capture::note_movements(
                    self.capture_key(),
                    register,
                    org,
                );
            }
        }
        Ok(rows)
    }

    /// The lock date of an organization (documents dated on or before it are read-only). Inside an
    /// explicit operation on a locked period (the closing run of a month,
    /// `WriteCtx::with_period_key`) the days of the operation are open: the lock date is the day
    /// before them.
    pub fn lock_date(&self, org: &Id) -> Result<Option<NaiveDate>> {
        Ok(crate::platform::integrity::effective_lock(
            self.period_key,
            org,
            self.stored_lock_date(org)?,
        ))
    }

    /// The lock date of an organization as stored (`pri_core_period_locks`), without the explicit
    /// operation of this call.
    pub fn stored_lock_date(&self, org: &Id) -> Result<Option<NaiveDate>> {
        // The read class for a judgement: the lock date, every change of which is marked `Lock`
        // (`period.lock.set`).
        let _class = crate::platform::verdict::capture::typed(
            self.capture_key(),
            crate::platform::verdict::Input::any_date(crate::platform::verdict::What::Class(
                crate::platform::ledger::writer::InputClass::Lock,
            )),
        );
        Ok(self
            .conn()
            .prepare_cached("SELECT lock_date FROM pri_core_period_locks WHERE org_id = ?1")?
            .query_row([org], |r| r.get(0))
            .optional()?)
    }

    /// Date of a new draft of the organization (`doc.new`, `doc.copy`) when the caller gives
    /// none: today, or the first open day when today is inside the closed period (otherwise the
    /// very first save of the draft would fail with `PeriodLocked`).
    pub fn default_document_date(&self, org: &Id) -> Result<NaiveDate> {
        let today = self.today();
        Ok(match self.lock_date(org)? {
            // saturate: the day after a lock date in range exists
            Some(lock) if today <= lock => lock.succ_opt().unwrap_or(today),
            _ => today,
        })
    }

    /// Validates an explicit timeline position of a document (`doc.save {timeSeq}`): it must be
    /// positive, below the range reserved for system documents and not occupied by another
    /// document, so moments stay unique.
    pub fn check_time_seq(&self, doc: &Id, seq: i64) -> Result<i64> {
        if !(1..=MAX_USER_SEQ).contains(&seq) {
            return Err(Error::field(
                "timeSeq",
                format!(
                    "Позиція документа в хронології має бути цілим числом від 1 до {MAX_USER_SEQ}"
                ),
            ));
        }
        let other: Option<Id> = self
            .conn()
            .prepare_cached(
                "SELECT id FROM pri_core_documents WHERE seq = ?1 AND id <> ?2 LIMIT 1",
            )?
            .query_row(params![seq, doc], |r| r.get(0))
            .optional()?;
        if let Some(other) = other {
            let title = self
                .document_title(&other)?
                .unwrap_or_else(|| other.to_string());
            return Err(Error::field(
                "timeSeq",
                format!("Позицію {seq} у хронології вже займає документ «{title}»"),
            ));
        }
        Ok(seq)
    }

    /// The day on which `doc` is booked, as the period lock checks it
    /// ([`DocumentType::booked_on`]): the date of the document, or the day its type books it on;
    /// `None` if it is not booked yet.
    pub fn booked_day(&self, doc: &Document) -> Result<Option<NaiveDate>> {
        let Ok(ty) = self.app().document_type(&doc.doc_type) else {
            return Ok(Some(doc.date));
        };
        Ok(match ty.booked_on(doc)? {
            BookedOn::DocumentDate => Some(doc.date),
            BookedOn::Day(d) => Some(d.max(doc.date)),
            BookedOn::NotYet => None,
        })
    }

    /// [`ReadCtx::check_period_open`] for the day the document is booked on
    /// ([`ReadCtx::booked_day`]); a document that is not booked yet has nothing to check.
    pub fn check_document_period_open(&self, doc: &Document) -> Result<()> {
        match self.booked_day(doc)? {
            Some(day) => self.check_period_open(&doc.org, day),
            None => Ok(()),
        }
    }

    /// Fails with `PeriodLocked` when `date` is within the locked period.
    pub fn check_period_open(&self, org: &Id, date: NaiveDate) -> Result<()> {
        if let Some(lock) = self.lock_date(org)?
            && date <= lock
        {
            let by = crate::audit::lock_author(self, org)?
                .map(|(name, at)| format!("{name}, {}", crate::audit::diff::when_text(&at)));
            return Err(Error::PeriodLocked {
                date,
                lock_date: lock,
                by,
                hint: None,
            });
        }
        Ok(())
    }

    /// Date of another document of the type with this number in the year of the organization.
    /// A document marked for deletion keeps its number: it can be restored.
    pub(crate) fn document_with_number(
        &self,
        org: &Id,
        doc_type: &str,
        year: i32,
        number: &str,
        except: Option<crate::platform::typed::AnyDocRef>,
    ) -> Result<Option<NaiveDate>> {
        // The whole key of `pri_core_documents__ix_number_unique` (the number, the organization,
        // the type, the year the code writes with the date): one row at most, found by the key.
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT date FROM pri_core_documents
                 WHERE number = ?1 AND org_id = ?2 AND type = ?3 AND year = ?4 AND id <> ?5",
            )?
            .query_row(
                params![
                    number,
                    org,
                    doc_type,
                    year,
                    // saturate: with no document to exclude, none is excluded
                    except.map(|d| d.id().to_string()).unwrap_or_default()
                ],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// The numbering of a document type of an organization in a year (the table
    /// `pri_core_numbering`): the last number the program gave and the start the accountant set
    /// ([`WriteCtx::set_numbering_start`]). `None` means that no number has been given yet or no
    /// start is set (numbering starts at 1).
    pub fn numbering_of(&self, org: &Id, doc_type: &str, year: i32) -> Result<Numbering> {
        // An aggregate always returns one row: NULL, NULL if the program has given no number for
        // the year and no start is set.
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MAX(last), MAX(first_number) FROM pri_core_numbering
                  WHERE org_id = ?1 AND doc_type = ?2 AND year = ?3",
            )?
            .query_row(params![org, doc_type, year], |r| {
                Ok(Numbering {
                    last: r.get(0)?,
                    start: r.get(1)?,
                })
            })?)
    }
}

/// The numbering of a document type of an organization in a year ([`ReadCtx::numbering_of`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Numbering {
    /// The last number of the sequence the program gave (`ПКО-000017` → 17).
    pub last: Option<i64>,
    /// «Початковий номер»: the first number of the sequence in the program; lower numbers belong to
    /// the program the books came from. `None` means start from 1.
    pub start: Option<i64>,
}

impl Numbering {
    /// The first number of the sequence: the start, else 1.
    pub fn first(self) -> i64 {
        match self.start {
            Some(start) => start.max(1),
            None => 1,
        }
    }
}

impl WriteCtx<'_> {
    /// Sets «Початковий номер» of the numbering of a document type of an organization in a year:
    /// the next number the program gives is `start`, and the check for gaps counts from it. The
    /// caller checks that no number of the sequence at or above `start` is taken
    /// ([`crate::usecase`] `numbering.start.set`); the counter goes back to `start - 1`.
    pub fn set_numbering_start(
        &mut self,
        org: &Id,
        doc_type: &str,
        year: i32,
        start: i64,
    ) -> Result<()> {
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "INSERT INTO pri_core_numbering(org_id, doc_type, year, last, first_number)
                 VALUES (?1, ?2, ?3, ?4 - 1, ?4)
                 ON CONFLICT(org_id, doc_type, year)
                 DO UPDATE SET last = excluded.last, first_number = excluded.first_number",
                params![org, doc_type, year, start],
            )
        })?;
        Ok(())
    }

    /// Next value of a named counter (starts at 1).
    pub fn next_counter(&mut self, name: &str) -> Result<i64> {
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_counters(name, value) VALUES (?1, 1) ON CONFLICT(name) DO UPDATE SET value = value + 1",
            [name],
        )
        })?;
        Ok(self
            .conn()
            .prepare_cached("SELECT value FROM pri_core_counters WHERE name = ?1")?
            .query_row([name], |r| r.get(0))?)
    }

    /// Takes the next number of a registered document type for the year of `date` (the type's
    /// prefix and 6 digits) from the same sequence that `doc.save` uses to number new documents.
    /// Another module uses it to number a paper document that belongs to the sequence without
    /// creating a document of the type: the cash receipt order for a Z-report keeps the cash book
    /// numbering continuous (п. 39 розд. IV Положення НБУ № 148). Every call takes a new number.
    pub fn next_document_number(
        &mut self,
        org: &Id,
        doc_type: &str,
        date: NaiveDate,
    ) -> Result<String> {
        use chrono::Datelike;
        let prefix = self
            .app()
            .document_meta(doc_type)
            .ok_or_else(|| {
                Error::not_found(
                    "documentType",
                    doc_type,
                    format!("Невідомий тип документа «{doc_type}»"),
                )
            })?
            .number_prefix
            .clone();
        self.require_org(org)?;
        self.next_number(org, doc_type, date.year(), &prefix)
    }

    /// Next free document number for (org, type, year): `prefix` + 6 digits. Numbers an
    /// accountant has already typed by hand are skipped.
    pub(crate) fn next_number(
        &mut self,
        org: &Id,
        doc_type: &str,
        year: i32,
        prefix: &str,
    ) -> Result<String> {
        loop {
            crate::platform::write_guard::platform_write(|| {
                self.conn().execute(
                    "INSERT INTO pri_core_numbering(org_id, doc_type, year, last) VALUES (?1, ?2, ?3, 1)
                 ON CONFLICT(org_id, doc_type, year) DO UPDATE SET last = last + 1",
                    params![org, doc_type, year],
                )
            })?;
            let n: i64 = self
                .conn()
                .prepare_cached(
                    "SELECT last FROM pri_core_numbering WHERE org_id = ?1 AND doc_type = ?2 AND year = ?3",
                )?
                .query_row(params![org, doc_type, year], |r| r.get(0))?;
            let number = format!("{prefix}{n:06}");
            if self
                .document_with_number(org, doc_type, year, &number, None)?
                .is_none()
            {
                return Ok(number);
            }
        }
    }

    /// Inserts the row of a new document. Its author is the actor of the call (the version written
    /// next confirms it, [`WriteCtx::record_doc_version`]); `year` is the year of its date, part of
    /// the key of its number.
    pub(crate) fn insert_document_row(&mut self, doc: &Document) -> Result<()> {
        self.integrity_before_document_write(&doc.id, false)?;
        let now = now_ts();
        let author = self.actor().user_id;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            &format!("INSERT INTO pri_core_documents({DOC_COLS}, created_at, updated_at, created_by, updated_by, year) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13,?14,?14,?15)"),
            params![
                doc.id,
                doc.doc_type,
                doc.org,
                doc.number,
                doc.date,
                doc.seq,
                doc.status.code(),
                doc.deletion_mark,
                doc.version,
                doc.body().to_string(),
                doc.based_on,
                doc.comment,
                now,
                author,
                doc.date.year()
            ],
        )
        })?;
        self.note_document(&doc.doc_type, &doc.org, doc.date);
        // The organization's count of documents by type (`drv_core_doc_counts`).
        self.note_total(crate::platform::ledger::totals::TotalDelta::Doc(
            crate::platform::ledger::totals::DocCount {
                org: doc.org,
                doc_type: doc.doc_type.clone(),
                docs: 1,
                deleted: i64::from(doc.deletion_mark),
            },
        ));
        // Writes the document's projections (the keys of the parties and of the month) in the same
        // transaction.
        crate::platform::storage::projection::write_object(
            self.conn(),
            self.app(),
            crate::platform::storage::projection::Object::Document(doc),
        )?;
        Ok(())
    }

    /// Notes the change `Document(type)` of the organization from the document date.
    fn note_document(&mut self, doc_type: &str, org: &Id, date: NaiveDate) {
        self.tx_changes_mut().note(
            crate::platform::ledger::writer::Scope::Org(*org),
            crate::platform::ledger::writer::InputClass::Document(doc_type.to_string()),
            date.into(),
        );
    }

    pub(crate) fn update_document_row(&mut self, doc: &Document) -> Result<()> {
        self.integrity_before_document_write(&doc.id, true)?;
        // The organization and the date the document had: a change of either changes what was read
        // from the old one too.
        let before: Option<(Id, NaiveDate, bool)> = self
            .conn()
            .prepare_cached(
                "SELECT org_id, date, deletion_mark FROM pri_core_documents WHERE id = ?1",
            )?
            .query_row([&doc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "UPDATE pri_core_documents SET org_id=?2, number=?3, date=?4, seq=?5, status=?6, deletion_mark=?7, version=?8,
               body=?9, based_on_id=?10, comment=?11, updated_at=?12, year=?13 WHERE id=?1",
            params![
                doc.id,
                doc.org,
                doc.number,
                doc.date,
                doc.seq,
                doc.status.code(),
                doc.deletion_mark,
                doc.version,
                doc.body().to_string(),
                doc.based_on,
                doc.comment,
                now_ts(),
                doc.date.year()
            ],
        )
        })?;
        match before {
            Some((org, date, _)) if org != doc.org => {
                self.note_document(&doc.doc_type, &org, date);
                self.note_document(&doc.doc_type, &doc.org, doc.date);
            }
            Some((_, date, _)) => self.note_document(&doc.doc_type, &doc.org, date.min(doc.date)),
            None => self.note_document(&doc.doc_type, &doc.org, doc.date),
        }
        // Keep the count of documents by organization and type (`drv_core_doc_counts`) in step with
        // a move to another organization or a deletion mark.
        if let Some((org, _, marked)) = before
            && (org != doc.org || marked != doc.deletion_mark)
        {
            use crate::platform::ledger::totals::{DocCount, TotalDelta};
            self.note_total(TotalDelta::Doc(DocCount {
                org,
                doc_type: doc.doc_type.clone(),
                docs: -1,
                deleted: -i64::from(marked),
            }));
            self.note_total(TotalDelta::Doc(DocCount {
                org: doc.org,
                doc_type: doc.doc_type.clone(),
                docs: 1,
                deleted: i64::from(doc.deletion_mark),
            }));
        }
        // Writes the document's projections (the keys of the parties and of the month) in the same
        // transaction.
        crate::platform::storage::projection::write_object(
            self.conn(),
            self.app(),
            crate::platform::storage::projection::Object::Document(doc),
        )?;
        Ok(())
    }

    /// Writes version `doc.version` with its author and operation. A body equal to the previous
    /// version's (a repost without changes) is stored once: the new row has `body = ''` and
    /// `same_as` = the version that has the body.
    pub(crate) fn insert_version_from(
        &mut self,
        doc: &Document,
        action: DocVersionAction,
        restored_from: Option<i64>,
    ) -> Result<()> {
        let op = self.audit_op_id()?;
        let body = serde_json::to_string(doc)?;
        let prev: Option<(i64, String, Option<i64>)> = self
            .conn()
            .prepare_cached(
                "SELECT version, body, same_as FROM pri_core_document_versions WHERE doc_id = ?1
                 ORDER BY version DESC LIMIT 1",
            )?
            .query_row([doc.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        let same_as = match prev {
            Some((v, prev_body, prev_same)) => {
                let (src, src_body) = match (prev_body.is_empty(), prev_same) {
                    (true, Some(src)) => {
                        let b: String = self
                            .conn()
                            .prepare_cached(
                                "SELECT body FROM pri_core_document_versions WHERE doc_id = ?1 AND version = ?2",
                            )?
                            .query_row(params![doc.id, src], |r| r.get(0))?;
                        (src, b)
                    }
                    _ => (v, prev_body),
                };
                let same = serde_json::from_str::<Document>(&src_body)
                    // saturate: a source body that does not parse is not the same (the copy is written)
                    .ok()
                    .is_some_and(|mut p| {
                        p.version = doc.version;
                        // saturate: a document always serializes; the comparison only skips an unchanged write
                        serde_json::to_string(&p).ok().as_deref() == Some(body.as_str())
                    });
                same.then_some(src)
            }
            None => None,
        };
        let user = self.actor().user_id;
        // The author of the version is the module of the document's type together with the module's
        // version (the authorship of a write, `ledger::writer::author`).
        let author = self.document_author(&doc.doc_type)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_document_versions(doc_id, version, status, action, body, changed_at, user_id,
                                      op_id, same_as, restored_from, deletion_mark, author)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                doc.id,
                doc.version,
                doc.status.code(),
                action.code(),
                if same_as.is_some() { "" } else { body.as_str() },
                now_ts(),
                user,
                op,
                same_as,
                restored_from,
                // The deletion mark of the version is stored as a column, not read from its body.
                doc.deletion_mark,
                author
            ],
        )
        })?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_documents SET updated_by = ?2,
                    created_by = CASE WHEN ?3 = 1 THEN ?2 ELSE created_by END
             WHERE id = ?1",
                params![doc.id, user, doc.version],
            )
        })?;
        Ok(())
    }
}

/// The key in the attributes of a costing request that names the document whose goods a customer
/// return brings back (the sale). It is stored as the indexed column `return_of` of
/// `led_core_costing_requests` and read back into the attributes.
pub const COSTING_RETURN_OF: &str = "returnOf";

/// The attributes of a costing request as stored (without [`COSTING_RETURN_OF`]) and the
/// document of the column `return_of`.
pub(in crate::platform) fn split_return_of(
    attrs: Option<&Value>,
) -> (Option<String>, Option<String>) {
    let Some(Value::Object(map)) = attrs else {
        return (attrs.map(Value::to_string), None);
    };
    let mut map = map.clone();
    let of = match map.remove(COSTING_RETURN_OF) {
        Some(Value::String(s)) => Some(s),
        Some(other) => {
            // Not a document: kept in the attributes as it came.
            map.insert(COSTING_RETURN_OF.to_string(), other);
            None
        }
        None => None,
    };
    let rest = if map.is_empty() && of.is_some() {
        None
    } else {
        Some(Value::Object(map).to_string())
    };
    (rest, of)
}

/// The attributes of a stored costing request with [`COSTING_RETURN_OF`] of its column; stored
/// attributes that are not JSON are an error of the read (the writer stores a JSON value).
fn join_return_of(
    attrs: Option<String>,
    return_of: Option<String>,
) -> rusqlite::Result<Option<Value>> {
    let attrs: Option<Value> = attrs
        .map(|a| {
            serde_json::from_str(&a).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(16, rusqlite::types::Type::Text, e.into())
            })
        })
        .transpose()?;
    let Some(of) = return_of else {
        return Ok(attrs);
    };
    let mut map = match attrs {
        Some(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    map.insert(COSTING_RETURN_OF.to_string(), Value::String(of));
    Ok(Some(Value::Object(map)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::Amount;

    #[test]
    fn the_columns_of_d_are_the_columns_of_a_document() {
        let of_d: Vec<String> = DOC_COLS.split(", ").map(|c| format!("d.{c}")).collect();
        assert_eq!(DOC_COLS_OF_D.split(", ").collect::<Vec<_>>(), of_d);
    }

    #[test]
    fn documents_of_period_reads_by_the_index_of_the_type() {
        let t = crate::testing::TestApp::new();
        let plan: Vec<String> = t
            .conn
            .prepare(&format!(
                "EXPLAIN QUERY PLAN {}",
                super::documents_of_period_sql()
            ))
            .unwrap()
            .query_map(
                rusqlite::params!["t", "o", "2026-01-01", "2026-01-31", "POSTED"],
                |r| r.get::<_, String>(3),
            )
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // The type × the organization × the range of dates, in the order of the index: no other
        // step (no sort, no other index).
        assert_eq!(
            plan,
            [
                "SEARCH pri_core_documents USING INDEX pri_core_documents__ix_type \
              (type=? AND org_id=? AND date>? AND date<?)"
            ],
        );
    }

    #[test]
    fn document_json_shape_and_defaults() {
        let org = Id::from_u128(9);
        let v = json!({"type": "x", "org": org, "date": "2026-03-01", "header": {"a": 1}, "tables": {"t": [{"q": "1"}]}});
        let d: Document = serde_json::from_value(v).unwrap();
        assert_eq!(d.status, DocStatus::Draft);
        assert_eq!(d.version, 0);
        assert_eq!(d.seq, 0);
        assert_eq!(d.rows("t").len(), 1);
        assert!(d.rows("missing").is_empty());
        let back = serde_json::to_value(&d).unwrap();
        for key in [
            "id",
            "type",
            "org",
            "number",
            "date",
            "seq",
            "status",
            "deletionMark",
            "version",
            "basedOn",
            "comment",
            "header",
            "tables",
            "totals",
        ] {
            assert!(back.get(key).is_some(), "{key}");
        }
        assert_eq!(back["status"], "DRAFT");
        assert_eq!(
            d.body(),
            json!({"header": {"a": 1}, "tables": {"t": [{"q": "1"}]}, "totals": {}})
        );
        let mut d2 = Document::new("x", org, kernel::parse_date("2026-03-02").unwrap());
        d2.seq = 7;
        assert_eq!(
            d2.moment(),
            Moment::new(kernel::parse_date("2026-03-02").unwrap(), 7)
        );
        d2.rows_mut("new").push(Row::new());
        assert_eq!(d2.rows("new").len(), 1);
    }

    #[test]
    fn movement_set_and_costing_request() {
        let (w, i) = (Id::new(), Id::new());
        let c =
            CostingRequest::of_register("stock", Loc::one(w), i, Qty::from_int(2), "902", "281")
                .dr_subs([i])
                .cr_account("201")
                .content("Собівартість")
                .attrs(json!({"transferTo": "x"}))
                .line(4);
        assert_eq!(c.register, "stock");
        assert_eq!(
            (c.warehouse().unwrap(), c.location.encode()),
            (Some(w), w.to_string())
        );
        let at = Loc::of([w.to_string(), i.to_string(), "COMMISSION".to_string()]);
        assert_eq!(Loc::decode(&at.encode()), at);
        assert_eq!(at.id().unwrap(), None);
        assert_eq!(Loc::decode(&w.to_string()), Loc::one(w));
        assert_eq!(at.key_dims(&i).len(), 5);
        assert_eq!(c.cr_account, "201");
        assert_eq!(c.dr_sub[0], Some(i.to_string()));
        assert_eq!(c.line_no, 4);
        let mut set = MovementSet::new();
        assert!(set.is_empty());
        set.cost(c)
            .entry(GlEntry::new("92", "311", Amount::from_int(1)));
        let mut other = MovementSet::new();
        other.movement(RegMovement::receipt("stock"));
        set.extend(other);
        assert_eq!((set.gl.len(), set.regs.len(), set.costing.len()), (1, 1, 1));
        assert!(!set.is_empty());
    }
}

/// Who created a document and who changed it last, as stored ([`ReadCtx::document_stamps`]).
#[derive(Debug, Clone)]
pub(crate) struct DocStampRow {
    pub id: String,
    pub created_by: Option<String>,
    pub created_by_name: Option<String>,
    pub created_at: String,
    pub updated_by: Option<String>,
    pub updated_by_name: Option<String>,
    pub updated_at: String,
}
