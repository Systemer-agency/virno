//! «Розподілити рядок» is a platform action on a document row: the amount of one row goes to
//! several parts, each with its share and its full place. The place is an «Адреса витрат» (the
//! account, the analytics of the account, at most one cost object, the set) for an expense row, or
//! an «Аналітика» block for a revenue row.
//!
//! **Where it lives.** A row declares its target with `#[field(split)]` on its `CostAddress` or its
//! `Analytics` block. The platform adds the parts field [`SPLIT`] next to it ([`add_fields`],
//! `App::build`); the module neither declares nor reads it. The body of the row:
//!
//! ```json
//! "split": {"share": "MEASURE", "measure": "години підрядника",
//!           "parts": [{"expense": {"account": "23", "analytics": {"projects.project": "<А>"}}, "value": "100"},
//!                     {"expense": {"account": "23", "analytics": {"projects.project": "<Б>"}}, "value": "60"}]}
//! ```
//!
//! A part holds a value of the target under the target's key, so the target's own metadata check it
//! ([`errors`]).
//!
//! **What the share is** ([`SplitShare`], one for all the parts: the parts of one row never mix
//! kinds): weights or percents (between the values of a dimension on one account; arithmetic only),
//! the values of a measure (a direct expense between cost objects, or an expense between the
//! accounts of its functions: a measured base, НП(С)БО 16 п. 4, 12–15), or the prices of the stage
//! cost objects at the date (a revenue row between cost objects: the prices of the contract stages,
//! `cost_object_prices`, filled by the server, [`fill_stage_prices`]).
//!
//! **The posting** ([`expand`], one place for every document, before `doc::attach_blocks`): every
//! entry and costing request of the row that has a side where the places of the parts differ is
//! written N times. The target's side takes the part's place (a cost address: its account and
//! values; a block: its values), and the amount, the quantities and the currency amounts are split
//! by the largest remainder ([`Amount::allocate`], [`Qty::allocate`]), in part order. What the
//! place of the parts does not reach is not split: the settlement side (Кт 631
//! [контрагент · договір], the same in every part), the tax credit (Дт 641 / 644 Кт 631, one entry
//! for the row) and a stock receipt (Дт 20x, 22, 28, not the target of a split). The split takes
//! effect at posting and is never recomputed by the closing.

use std::collections::BTreeMap;

use kernel::{Amount, CurAmount, Decimal, Id, Qty};
use serde_json::{Map, Value};

use super::address::CostAddress;
use super::doc::{Analytics, LineRef};
use crate::error::{Error, FieldError, Result};
use crate::meta::{FieldKind, FieldMeta};
use crate::platform::ledger::accounts::Chart;
use crate::platform::typed::FieldValue;

/// The key of the parts in a row (the field that the platform adds next to the target).
pub const SPLIT: &str = "split";

/// At most so many parts («частин ≤ 20»).
pub const MAX_PARTS: usize = 20;

/// At least so many parts: one part is the row itself, not a split.
pub const MIN_PARTS: usize = 2;

/// The key of a part's number.
const VALUE: &str = "value";

/// The key of the share kind.
const SHARE: &str = "share";

/// The key of the measure name.
const MEASURE: &str = "measure";

/// The key of the parts.
const PARTS: &str = "parts";

/// Decimal places of a part's percent.
const PERCENT_SCALE: u32 = 2;

/// How the shares of a split are given, one kind for all the parts of the row. Whatever the kind,
/// posting splits in proportion to the part numbers ([`AnalyticsSplit::weights`]). The kind says
/// what the numbers are, what the document prints and which situation the input rules apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SplitShare {
    /// Weights (1 : 2): the parts in proportion to them (В).
    Weight,
    /// Percents with two decimals, exactly 100 in sum (В).
    Percent,
    /// The values of a named measure («години підрядника», «площа, м²»): the base of a direct
    /// expense between cost objects and of an expense between functions.
    Measure(String),
    /// The prices of the stage cost objects of the parts at the date of the document
    /// (`cost_object_prices`): a row of revenue between cost objects (Ґ); the server fills them.
    StagePrice,
}

impl SplitShare {
    /// The code on the wire.
    pub fn code(&self) -> &'static str {
        match self {
            SplitShare::Weight => "WEIGHT",
            SplitShare::Percent => "PERCENT",
            SplitShare::Measure(_) => "MEASURE",
            SplitShare::StagePrice => "STAGE_PRICE",
        }
    }

    /// The wording for the column of part numbers (print and warnings).
    pub fn label(&self) -> String {
        match self {
            SplitShare::Weight => "Частка (вага)".to_string(),
            SplitShare::Percent => "Відсоток".to_string(),
            SplitShare::Measure(m) => format!("База поділу: {m}"),
            SplitShare::StagePrice => "Ціна етапу без ПДВ".to_string(),
        }
    }

    /// The decimals a number of a part may have.
    fn scale(&self) -> u32 {
        match self {
            SplitShare::Weight | SplitShare::Measure(_) => Qty::SCALE,
            SplitShare::Percent => PERCENT_SCALE,
            SplitShare::StagePrice => Amount::SCALE,
        }
    }

    /// The codes on the wire, in order (the schema of the API, the client).
    pub const CODES: &'static [&'static str] = &["WEIGHT", "PERCENT", "MEASURE", "STAGE_PRICE"];
}

/// What the parts of a row replace: the cost address of a row of expenses or the block of a row
/// of revenue (the kind of the target field).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Address,
    Block,
}

impl TargetKind {
    /// The kind of the target field `f`, or `None` for a field that cannot be split.
    pub fn of(f: &FieldMeta) -> Option<Self> {
        match f.kind {
            FieldKind::CostAddress => Some(TargetKind::Address),
            FieldKind::Analytics => Some(TargetKind::Block),
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Amount
            | FieldKind::Qty
            | FieldKind::Price
            | FieldKind::Rate
            | FieldKind::Date
            | FieldKind::Period
            | FieldKind::Bool
            | FieldKind::Enum
            | FieldKind::Ref
            | FieldKind::Account
            | FieldKind::Composite
            | FieldKind::AnalyticsSplit => None,
        }
    }
}

/// The place of a part: where its amount goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartPlace {
    /// A full cost address: the account may differ between the parts (situation Г).
    Address(CostAddress),
    /// The values of the row's block (the account is that of the posting).
    Block(Analytics),
}

impl PartPlace {
    /// The analytics values of the place.
    pub fn analytics(&self) -> &Analytics {
        match self {
            PartPlace::Address(a) => &a.analytics,
            PartPlace::Block(b) => b,
        }
    }

    /// The account of the place (for a cost address only).
    pub fn account(&self) -> Option<&str> {
        match self {
            PartPlace::Address(a) => Some(a.account.code()),
            PartPlace::Block(_) => None,
        }
    }
}

/// A part of a split row: its place and its number (a weight, a percent, the value of the
/// measure or the price of the stage, by [`SplitShare`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitPart {
    pub place: PartPlace,
    /// The part's number according to [`SplitShare`]; read it with [`SplitPart::value`].
    value: Decimal,
}

impl SplitPart {
    /// The weight, the percent, the value of the measure or the price of the stage, by the
    /// [`SplitShare`] of the split.
    pub fn value(&self) -> Decimal {
        self.value
    }
}

/// The parts of a row split by «Розподілити рядок».
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyticsSplit {
    pub share: SplitShare,
    pub parts: Vec<SplitPart>,
}

impl AnalyticsSplit {
    /// The part numbers, in order: the weights of the proportion.
    pub fn weights(&self) -> Vec<Decimal> {
        self.parts.iter().map(|p| p.value).collect()
    }

    /// `total` split between the parts in proportion to their numbers by the largest remainder:
    /// the parts add up to `total` exactly, the parts in their order.
    pub fn amounts(&self, total: Amount) -> Result<Vec<Amount>> {
        Amount::allocate(total, &self.weights()).map_err(split_error)
    }

    /// `total` in its currency, as [`AnalyticsSplit::amounts`].
    pub fn cur_amounts(&self, total: CurAmount) -> Result<Vec<CurAmount>> {
        Ok(self
            .amounts(total.amount())?
            .into_iter()
            .map(|a| CurAmount::new(a, total.currency()))
            .collect())
    }

    /// The quantity `total` of a row (a costing request, the quantity of an entry), as
    /// [`AnalyticsSplit::amounts`].
    pub fn qtys(&self, total: Qty) -> Result<Vec<Qty>> {
        Qty::allocate(total, &self.weights()).map_err(split_error)
    }

    /// The parts of a row as stored in its body (`target` is the key of the target field). An
    /// absent or `null` value means no split. The shape of every part is checked, and the first
    /// error stops the read (form validation returns them all, [`shape_errors`]).
    pub fn read(
        target: &str,
        kind: TargetKind,
        key: &str,
        v: Option<&Value>,
    ) -> Result<Option<Self>> {
        let mut errors = Vec::new();
        let split = read_into(target, kind, key, v, &mut errors);
        match errors.into_iter().next() {
            Some(e) => Err(Error::field(e.field, e.message)),
            None => Ok(split),
        }
    }

    /// The split's JSON as stored in a body.
    pub fn to_json(&self, target: &str) -> Value {
        let mut out = Map::new();
        out.insert(SHARE.into(), Value::String(self.share.code().into()));
        if let SplitShare::Measure(m) = &self.share {
            out.insert(MEASURE.into(), Value::String(m.clone()));
        }
        let parts = self
            .parts
            .iter()
            .map(|p| {
                let mut part = Map::new();
                let place = match &p.place {
                    PartPlace::Address(a) => a.write_value(),
                    PartPlace::Block(b) => b.write_value(),
                };
                part.insert(target.to_string(), place);
                part.insert(VALUE.into(), Value::String(p.value.normalize().to_string()));
                Value::Object(part)
            })
            .collect();
        out.insert(PARTS.into(), Value::Array(parts));
        Value::Object(out)
    }
}

fn split_error(e: kernel::KernelError) -> Error {
    if matches!(e, kernel::KernelError::ZeroWeights) {
        Error::validation("Розподіл рядка: частки частин у сумі дають нуль")
    } else {
        Error::internal(format!("розподіл рядка: {e}"))
    }
}

/// The path of a part `i` of the split `key` (`services[3].split`): `services[3].split.parts[1]`.
pub fn part_path(key: &str, i: usize) -> String {
    format!("{key}.{PARTS}[{i}]")
}

/// Reads the split `v` under `key` and pushes what is wrong with its shape into `errors` (each
/// error on the field at its path); parts with a broken shape are left out.
fn read_into(
    target: &str,
    kind: TargetKind,
    key: &str,
    v: Option<&Value>,
    errors: &mut Vec<FieldError>,
) -> Option<AnalyticsSplit> {
    let map = match v {
        None | Some(Value::Null) => return None,
        Some(Value::Object(map)) => map,
        Some(_) => {
            errors.push(FieldError::new(
                key,
                "розподіл рядка — вид часток і перелік частин",
            ));
            return None;
        }
    };
    for k in map.keys() {
        if ![SHARE, MEASURE, PARTS].contains(&k.as_str()) {
            errors.push(FieldError::new(
                format!("{key}.{k}"),
                format!("Невідоме поле «{k}» розподілу рядка"),
            ));
        }
    }
    let measure = match map.get(MEASURE) {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.trim().to_string()),
        Some(_) => {
            errors.push(FieldError::new(
                format!("{key}.{MEASURE}"),
                "вимірник — назва бази поділу («години підрядника», «площа, м²»)",
            ));
            None
        }
    };
    let share = match map.get(SHARE).and_then(Value::as_str) {
        Some("WEIGHT") => Some(SplitShare::Weight),
        Some("PERCENT") => Some(SplitShare::Percent),
        Some("STAGE_PRICE") => Some(SplitShare::StagePrice),
        Some("MEASURE") => match measure.as_deref() {
            Some(m) if !m.is_empty() => Some(SplitShare::Measure(m.to_string())),
            _ => {
                errors.push(FieldError::new(
                    format!("{key}.{MEASURE}"),
                    "вкажіть вимірник бази поділу («години підрядника», «площа, м²»)",
                ));
                None
            }
        },
        _ => {
            errors.push(FieldError::new(
                format!("{key}.{SHARE}"),
                "оберіть, як задано частки: вагами, відсотками, базою поділу чи цінами етапів",
            ));
            None
        }
    };
    if measure.as_deref().is_some_and(|m| !m.is_empty())
        && share
            .as_ref()
            .is_some_and(|s| !matches!(s, SplitShare::Measure(_)))
    {
        errors.push(FieldError::new(
            format!("{key}.{MEASURE}"),
            "вимірник задають лише для розподілу за базою поділу",
        ));
    }
    let raw_parts = match map.get(PARTS) {
        Some(Value::Array(parts)) => parts.as_slice(),
        None | Some(Value::Null) => &[],
        Some(_) => {
            errors.push(FieldError::new(
                format!("{key}.{PARTS}"),
                "частини розподілу — перелік",
            ));
            &[]
        }
    };
    let mut parts = Vec::with_capacity(raw_parts.len());
    for (i, raw) in raw_parts.iter().enumerate() {
        let path = part_path(key, i);
        let Value::Object(part) = raw else {
            errors.push(FieldError::new(&path, "частина розподілу — місце й частка"));
            continue;
        };
        for k in part.keys() {
            if k != target && k != VALUE {
                errors.push(FieldError::new(
                    format!("{path}.{k}"),
                    format!("Невідоме поле «{k}» частини розподілу"),
                ));
            }
        }
        let place_path = format!("{path}.{target}");
        let place = match kind {
            TargetKind::Address => match CostAddress::read_value(&place_path, part.get(target)) {
                Ok(Some(a)) => Some(PartPlace::Address(a)),
                Ok(None) => {
                    errors.push(FieldError::new(
                        format!("{place_path}.{}", crate::meta::ADDRESS_ACCOUNT),
                        "вкажіть рахунок частини",
                    ));
                    None
                }
                Err(e) => {
                    errors.extend(e.field_errors());
                    None
                }
            },
            TargetKind::Block => match Analytics::read_block(&place_path, part.get(target)) {
                Ok(b) => Some(PartPlace::Block(b)),
                Err(e) => {
                    errors.extend(e.field_errors());
                    None
                }
            },
        };
        let value_path = format!("{path}.{VALUE}");
        let text = match part.get(VALUE) {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
            Some(Value::Number(n)) => Some(n.to_string()),
            None | Some(Value::Null) | Some(Value::String(_)) => None,
            Some(_) => Some(String::new()),
        };
        let parsed = text.map(|t| t.parse::<Decimal>());
        if let Some(Err(_)) = parsed {
            errors.push(FieldError::new(
                &value_path,
                "частка частини — не число: вкажіть число, більше за нуль",
            ));
            continue;
        }
        let value = match parsed {
            Some(Ok(v)) => Some(v),
            Some(Err(_)) | None => None,
        };
        let value = match (value, &share) {
            // The prices of the stages are filled by the server ([`fill_stage_prices`]): a part
            // without its price yet is reported by [`errors`] with the object named.
            (None, Some(SplitShare::StagePrice)) => Some(Decimal::ZERO),
            (None, _) => {
                errors.push(FieldError::new(
                    &value_path,
                    "вкажіть частку частини — число, більше за нуль",
                ));
                None
            }
            (Some(v), _) => Some(v),
        };
        if let (Some(place), Some(value)) = (place, value) {
            parts.push(SplitPart { place, value });
        }
    }
    let share = share?;
    (parts.len() == raw_parts.len()).then_some(AnalyticsSplit { share, parts })
}

/// What a field error reads for its paths (an error of a field, or the messages of a validation).
trait FieldErrors {
    fn field_errors(self) -> Vec<FieldError>;
}

impl FieldErrors for Error {
    fn field_errors(self) -> Vec<FieldError> {
        if let Error::Validation { messages } = self {
            messages
        } else {
            vec![FieldError::new("", self.to_string())]
        }
    }
}

/// The target of a split in a table of a form: the field `#[field(split)]` of its rows.
#[derive(Debug, Clone, Copy)]
pub struct Target<'m> {
    pub field: &'m FieldMeta,
    pub kind: TargetKind,
}

/// The target of the rows of `fields` (a form table), if one of them is split.
pub fn target_of(fields: &[FieldMeta]) -> Option<Target<'_>> {
    fields
        .iter()
        .find(|f| f.split)
        .and_then(|f| TargetKind::of(f).map(|kind| Target { field: f, kind }))
}

/// Adds the parts field to a table with a split target (`App::build`); the module declares only
/// `#[field(split)]` on its cost address or block. The declaration checks go into `errors`: a split
/// field is a cost address or a block in a table row, one per table, and a header is never split.
pub(crate) fn add_fields(
    what: &str,
    header: &[FieldMeta],
    tables: &mut [crate::meta::TableMeta],
    errors: &mut Vec<String>,
) {
    for f in header.iter().filter(|f| f.split) {
        errors.push(format!(
            "{what}: field `{}` of the header is split; «Розподілити рядок» is an action over a row of a table",
            f.name
        ));
    }
    for t in tables.iter_mut() {
        let split: Vec<&FieldMeta> = t.fields.iter().filter(|f| f.split).collect();
        let Some(first) = split.first() else {
            continue;
        };
        if split.len() > 1 {
            errors.push(format!(
                "{what}, table `{}`: several fields are split (`{}`); a row has one place to split",
                t.name,
                split
                    .iter()
                    .map(|f| f.name.as_str())
                    .collect::<Vec<_>>()
                    .join("`, `")
            ));
        }
        if TargetKind::of(first).is_none() {
            errors.push(format!(
                "{what}, table `{}`: the split field `{}` is neither a cost address nor a block «Аналітика»",
                t.name, first.name
            ));
            continue;
        }
        if first.analytics_of.is_some() {
            errors.push(format!(
                "{what}, table `{}`: the split block `{}` is of the side of an account; a block by side is not split",
                t.name, first.name
            ));
        }
        if t.fields.iter().any(|f| f.name == SPLIT) {
            errors.push(format!(
                "{what}, table `{}`: a field `{SPLIT}` is the platform's (the parts of «Розподілити рядок»)",
                t.name
            ));
            continue;
        }
        t.fields.push(
            FieldMeta::new(SPLIT, "Розподіл", FieldKind::AnalyticsSplit)
                .hint("Частини рядка з місцем витрат і часткою. На екрані рядок ще не ділиться: частини задають через API"),
        );
    }
}

/// A split row of a document: the table, the index, the target and the parts.
#[derive(Debug, Clone)]
pub(crate) struct SplitRow<'m> {
    pub(crate) line: LineRef,
    pub(crate) target: Target<'m>,
    pub(crate) split: AnalyticsSplit,
}

impl SplitRow<'_> {
    /// The split's path in a field error (`services[3].split`).
    pub(crate) fn path(&self) -> String {
        self.line.path(SPLIT)
    }

    /// The path of the place of part `i` (`services[3].split.parts[1].expense`).
    pub(crate) fn place_path(&self, i: usize) -> String {
        format!("{}.{}", part_path(&self.path(), i), self.target.field.name)
    }

    /// The path of the analytics block of part `i`: for a cost address, its `analytics`; for a
    /// block, the block itself (required types are reported there).
    pub(crate) fn block_path(&self, i: usize) -> String {
        match self.target.kind {
            TargetKind::Address => format!("{}.analytics", self.place_path(i)),
            TargetKind::Block => self.place_path(i),
        }
    }
}

/// The split rows of `doc` (a table with a target, a row with parts). A malformed body is an error
/// of its field (validation reports them all before a posting reads this).
pub(crate) fn rows_of<'m>(
    meta: &'m crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
) -> Result<Vec<SplitRow<'m>>> {
    let mut out = Vec::new();
    for t in &meta.tables {
        let Some(target) = target_of(&t.fields) else {
            continue;
        };
        let table: &'static str = static_name(&t.name);
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            let line = LineRef::new(table, i);
            if let Some(split) = AnalyticsSplit::read(
                &target.field.name,
                target.kind,
                &line.path(SPLIT),
                row.get(SPLIT),
            )? {
                out.push(SplitRow {
                    line,
                    target,
                    split,
                });
            }
        }
    }
    Ok(out)
}

/// The name of a table as `LineRef` keeps it: the tables of the metadata live as long as the
/// application (`App` is built once), so the name is interned once per table.
fn static_name(name: &str) -> &'static str {
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<Vec<&'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(|| Mutex::new(Vec::new()));
    // A poisoned lock holds the same names: a panic elsewhere does not change them.
    let mut names = names
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(n) = names.iter().find(|n| **n == name) {
        return n;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.push(leaked);
    leaked
}

/// What is wrong with the splits of `doc` (1001 with the paths of the parts): the shape; 2 to 20
/// parts; every number above zero with the decimal places of its kind; percents summing to exactly
/// 100; a cost address part checked by the target's metadata (its account and required parts); with
/// stage prices, each part a cost object that has a price at the date; a revenue row split between
/// cost objects only by stage prices. Values of the organization's types are checked with the
/// blocks (`doc::block_errors`).
pub(crate) fn errors(
    ctx: &crate::ctx::ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
    check_required: bool,
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    let mut org = None;
    for t in &meta.tables {
        let Some(target) = target_of(&t.fields) else {
            continue;
        };
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            let key = format!("{}[{i}].{SPLIT}", t.name);
            let mut shape = Vec::new();
            let split = read_into(
                &target.field.name,
                target.kind,
                &key,
                row.get(SPLIT),
                &mut shape,
            );
            out.extend(shape);
            let Some(split) = split else {
                continue;
            };
            let n = split.parts.len();
            if !(MIN_PARTS..=MAX_PARTS).contains(&n) {
                out.push(FieldError::new(
                    format!("{key}.{PARTS}"),
                    format!("розподіл рядка — від {MIN_PARTS} до {MAX_PARTS} частин, а не {n}"),
                ));
            }
            let scale = split.share.scale();
            for (p, part) in split.parts.iter().enumerate() {
                let path = format!("{}.{VALUE}", part_path(&key, p));
                if split.share == SplitShare::StagePrice {
                    // Filled by the server; a part without its price is named below.
                    continue;
                }
                if !part.value.is_sign_positive() || part.value.is_zero() {
                    out.push(FieldError::new(
                        &path,
                        "частка частини — число, більше за нуль",
                    ));
                } else if part.value.normalize().scale() > scale {
                    out.push(FieldError::new(
                        &path,
                        format!("частка частини — не більше {scale} знаків після коми"),
                    ));
                }
            }
            if split.share == SplitShare::Percent {
                let sum: Decimal = split.parts.iter().map(|p| p.value).sum();
                if sum != Decimal::ONE_HUNDRED {
                    out.push(FieldError::new(
                        format!("{key}.{PARTS}"),
                        format!(
                            "відсотки частин у сумі — рівно 100 %, а тут {} %",
                            sum.normalize()
                        ),
                    ));
                }
            }
            // A cost address part: the target field's own checks.
            if target.kind == TargetKind::Address {
                for p in 0..n {
                    let Some(place) = row
                        .get(SPLIT)
                        .and_then(|s| s.get(PARTS))
                        .and_then(|ps| ps.get(p))
                        .and_then(|part| part.get(&target.field.name))
                    else {
                        continue;
                    };
                    let mut values = crate::fields::Row::new();
                    values.insert(target.field.name.clone(), place.clone());
                    crate::platform::meta::validation::validate_values(
                        ctx,
                        std::slice::from_ref(target.field),
                        &values,
                        &part_path(&key, p),
                        None,
                        check_required,
                        &mut out,
                    )?;
                }
            }
            // The cost objects of the parts: the stages of a revenue and their prices (Ґ).
            let Some(port) = super::resolve::port_of(ctx.app()) else {
                continue;
            };
            if org.is_none() {
                org = Some(super::resolve::OrgAnalytics::read(
                    ctx, port, &doc.org, doc.date,
                )?);
            }
            let Some(org) = org.as_ref() else { continue };
            let objects: Vec<Option<Id>> = split
                .parts
                .iter()
                .map(|p| org.cost_object_of(p.place.analytics()))
                .collect();
            let differ = objects.windows(2).any(|w| w[0] != w[1]);
            if split.share == SplitShare::StagePrice {
                for (p, object) in objects.iter().enumerate() {
                    let path = format!("{}.{VALUE}", part_path(&key, p));
                    match object {
                        None => out.push(FieldError::new(
                            &path,
                            "за цінами етапів ділять між об'єктами витрат: вкажіть об'єкт витрат частини",
                        )),
                        Some(o) => {
                            if stage_price(ctx, &doc.org, crate::typed::AnyItemRef(*o), doc.date)?.is_none() {
                                let name = ctx.repr(&o.to_string())?;
                                out.push(FieldError::new(
                                    &path,
                                    format!(
                                        "для об'єкта витрат «{name}» на дату документа ціну не задано: ціну об'єкта витрат поки задають лише через API (analytics.price.set)"
                                    ),
                                ));
                            }
                        }
                    }
                }
            } else if target.kind == TargetKind::Block && differ {
                // A revenue row split between cost objects changes the revenue of each, so it uses
                // the prices of the contract stages, not an arbitrary share.
                out.push(FieldError::new(
                    format!("{key}.{SHARE}"),
                    "дохід рядка між об'єктами витрат ділиться лише за цінами етапів (ціна об'єкта витрат на дату документа), а не довільною часткою",
                ));
            }
        }
    }
    Ok(out)
}

/// The warnings of the splits of `doc` (`warnings` of `doc.get`, `doc.save`, `doc.recalculate`;
/// they do not block):
///
/// * parts with different cost objects on an account with the cost object ceiling, or with
///   different accounts, without a measured base: «потрібна база поділу» (НП(С)БО 16 п. 4, 12–14;
///   whether the shares of a written order are enough is an open question, so until then it is a
///   warning);
/// * an overhead item split between cost objects by a row: overheads go to 91 and the closing
///   allocates them (НП(С)БО 16 п. 16).
pub(crate) fn warnings(
    ctx: &crate::ctx::ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
) -> Result<Vec<FieldError>> {
    let Ok(rows) = rows_of(meta, doc) else {
        // A body out of shape: the validation reports it.
        return Ok(Vec::new());
    };
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let Some(port) = super::resolve::port_of(ctx.app()) else {
        return Ok(Vec::new());
    };
    let org = super::resolve::OrgAnalytics::read(ctx, port, &doc.org, doc.date)?;
    let chart = ctx.chart()?;
    let mut out = Vec::new();
    for r in rows.iter().filter(|r| r.target.kind == TargetKind::Address) {
        let parts = &r.split.parts;
        let objects: Vec<Option<Id>> = parts
            .iter()
            .map(|p| {
                p.place
                    .account()
                    .filter(|a| (port.ceiling)(&chart, a).cost_object())
                    .and_then(|_| org.cost_object_of(p.place.analytics()))
            })
            .collect();
        let objects_differ = objects.windows(2).any(|w| w[0] != w[1]);
        let accounts_differ = parts
            .windows(2)
            .any(|w| w[0].place.account() != w[1].place.account());
        let measured = matches!(r.split.share, SplitShare::Measure(_));
        if (objects_differ || accounts_differ) && !measured {
            let between = if objects_differ {
                "між об'єктами витрат"
            } else {
                "між рахунками витрат"
            };
            out.push(FieldError::new(
                format!("{}.{SHARE}", r.path()),
                format!(
                    "Розподіл {between} — за базою поділу: оберіть «За базою поділу», вкажіть вимірник (години, площа, кількість) і його значення за частинами (НП(С)БО 16 п. 4, 12–14); частки «на око» первинним обґрунтуванням не є"
                ),
            ));
        }
        if objects_differ {
            for (p, part) in parts.iter().enumerate() {
                if (port.closing_allocates)(ctx, part.place.analytics())? {
                    out.push(FieldError::new(
                        r.place_path(p),
                        "Загальновиробничі витрати рядком між об'єктами витрат не діляться: проведіть рядок на 91 за підрозділом — їх розподілить закриття місяця базою облікової політики (НП(С)БО 16 п. 16)",
                    ));
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// The price of the stage cost object `object` in `org` at `date` (`cost_object_prices`, without
/// VAT). `None` if no price is in force or it is not above zero.
pub(crate) fn stage_price(
    r: &dyn crate::posting::BoundedReads,
    org: &Id,
    object: crate::typed::AnyItemRef,
    date: chrono::NaiveDate,
) -> Result<Option<Amount>> {
    Ok(super::prices::price_at(r, org, object, date)?.filter(|p| p.is_positive()))
}

/// Fills the stage prices in the splits of `doc` by [`SplitShare::StagePrice`] at the document date
/// (`doc.new`, `doc.recalculate`, `doc.save`): the number of every part is the price of its cost
/// object, and a part without a price keeps zero (validation names it). The prices are stored in
/// the body, so reposting reads only the body and a later price changes no past entry.
pub(crate) fn fill_stage_prices(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &mut crate::document::Document,
) -> Result<()> {
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    let Some(port) = super::resolve::port_of(app) else {
        return Ok(());
    };
    let mut org = None;
    for t in &meta.tables {
        let Some(target) = target_of(&t.fields) else {
            continue;
        };
        let Some(rows) = doc.tables.get_mut(&t.name) else {
            continue;
        };
        for (i, row) in rows.iter_mut().enumerate() {
            let key = format!("{}[{i}].{SPLIT}", t.name);
            let mut shape = Vec::new();
            let Some(mut split) = read_into(
                &target.field.name,
                target.kind,
                &key,
                row.get(SPLIT),
                &mut shape,
            ) else {
                continue;
            };
            if split.share != SplitShare::StagePrice || !shape.is_empty() {
                continue;
            }
            if org.is_none() {
                org = Some(super::resolve::OrgAnalytics::read(
                    ctx, port, &doc.org, doc.date,
                )?);
            }
            let Some(org) = org.as_ref() else { continue };
            let mut changed = false;
            for part in &mut split.parts {
                let price = match org.cost_object_of(part.place.analytics()) {
                    Some(object) => {
                        stage_price(ctx, &doc.org, crate::typed::AnyItemRef(object), doc.date)?
                    }
                    None => None,
                };
                // saturate: a stage without a price in force keeps zero; `errors` rejects the split
                // and names the object
                let value = price.map_or(Decimal::ZERO, Amount::decimal);
                if part.value != value {
                    part.value = value;
                    changed = true;
                }
            }
            if changed {
                row.insert(SPLIT.to_string(), split.to_json(&target.field.name));
            }
        }
    }
    Ok(())
}

/// The part amounts of the split rows of `doc` for the dialog's «Сума» hint (`splitAmounts` of
/// `doc.recalculate` and `doc.get`). By table, one entry per row in row order: the «Сума» field
/// (`amount`) of a split row, split the way posting splits an amount (by the server, never by the
/// client), or `null` for a row without a split or without the amount. Posting splits each of its
/// entries itself; the hint shows the split of the row's own amount.
pub(crate) fn amounts_of(
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
) -> Result<BTreeMap<String, Vec<Option<Vec<Amount>>>>> {
    let mut out: BTreeMap<String, Vec<Option<Vec<Amount>>>> = BTreeMap::new();
    let Ok(rows) = rows_of(meta, doc) else {
        return Ok(out);
    };
    for r in rows {
        let table = r.line.table();
        let Some(row) = doc
            .tables
            .get(table)
            .and_then(|rows| rows.get(r.line.index()))
        else {
            continue;
        };
        // saturate: a row whose «Сума» is not a number gets no hint; document validation reports
        // the amount
        let amount = match row.get(AMOUNT) {
            // saturate: the same, a text
            Some(Value::String(s)) => s.trim().parse::<Amount>().ok(),
            // saturate: the same for a JSON number
            Some(Value::Number(n)) => n.to_string().parse::<Amount>().ok(),
            _ => None,
        };
        let Some(amount) = amount else { continue };
        if r.split.weights().iter().copied().sum::<Decimal>().is_zero() {
            continue;
        }
        let slots = out
            .entry(table.to_string())
            .or_insert_with(|| vec![None; doc.rows(table).len()]);
        if let Some(slot) = slots.get_mut(r.line.index()) {
            *slot = Some(r.split.amounts(amount)?);
        }
    }
    Ok(out)
}

/// The text of a split for the accountant (a row cell, a printed field, the change history):
/// «розподілено: 3 частини», or empty text if it is not a split.
pub(crate) fn text(v: &Value) -> String {
    let Some(n) = v.get(PARTS).and_then(Value::as_array).map(Vec::len) else {
        return String::new();
    };
    if n == 0 {
        return String::new();
    }
    let word = match (n % 10, n % 100) {
        (1, r) if r != 11 => "частина",
        (2..=4, r) if !(12..=14).contains(&r) => "частини",
        _ => "частин",
    };
    format!("розподілено: {n} {word}")
}

/// A split row as the appendix «Розподіл рядків» prints it (Закон № 996-XIV ст. 9 ч. 2: the content
/// and volume of the operation, that is, the parts, their shares or base values, the name of the
/// measure and the amounts).
#[derive(Debug, Clone, PartialEq)]
pub struct AppendixRow {
    /// The table's label («Послуги»).
    pub table: String,
    /// The row number, counted from 1.
    pub row: usize,
    /// The name of the row's first reference (the item).
    pub item: String,
    /// The column of part numbers ([`SplitShare::label`]).
    pub share: String,
    /// The name of the measure of a base.
    pub measure: Option<String>,
    /// The row's «Сума» amount, or `None` if the row has none.
    pub amount: Option<Amount>,
    pub parts: Vec<AppendixPart>,
}

/// A part of an [`AppendixRow`].
#[derive(Debug, Clone, PartialEq)]
pub struct AppendixPart {
    /// The account and the value names of the place («23, Інші витрати, Цех № 1, Альфа»).
    pub place: String,
    /// The weight, percent, measure value or stage price; read it with [`AppendixPart::value`].
    value: Decimal,
    /// The part's share of the row's «Сума».
    pub amount: Option<Amount>,
}

impl AppendixPart {
    /// The weight, the percent, the value of the measure or the price of the stage.
    pub fn value(&self) -> Decimal {
        self.value
    }
}

/// The split rows of `doc` for the appendix «Розподіл рядків», in table and row order; empty if the
/// document splits no row.
pub fn appendix(
    ctx: &crate::ctx::ReadCtx<'_>,
    doc: &crate::document::Document,
) -> Result<Vec<AppendixRow>> {
    let Some(meta) = ctx.app().document_meta(&doc.doc_type) else {
        return Ok(Vec::new());
    };
    let amounts = amounts_of(meta, doc)?;
    let mut out = Vec::new();
    for r in rows_of(meta, doc)? {
        let Some(table) = meta.tables.iter().find(|t| t.name == r.line.table()) else {
            continue;
        };
        let Some(row) = doc.rows(&table.name).get(r.line.index()) else {
            continue;
        };
        let item = match table.fields.iter().find(|f| f.kind == FieldKind::Ref) {
            Some(f) => match row
                .get(&f.name)
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
            {
                Some(id) => ctx.repr(id)?,
                None => String::new(),
            },
            None => String::new(),
        };
        let shares = amounts
            .get(r.line.table())
            .and_then(|rows| rows.get(r.line.index()))
            .and_then(Option::as_ref);
        let mut parts = Vec::with_capacity(r.split.parts.len());
        for (i, p) in r.split.parts.iter().enumerate() {
            let (kind, value) = match &p.place {
                PartPlace::Address(a) => (FieldKind::CostAddress, a.write_value()),
                PartPlace::Block(b) => (FieldKind::Analytics, b.write_value()),
            };
            parts.push(AppendixPart {
                place: super::doc::block_text(ctx, kind, &value)?,
                value: p.value,
                amount: shares.and_then(|s| s.get(i)).copied(),
            });
        }
        out.push(AppendixRow {
            table: table.label.clone(),
            row: r.line.index() + 1,
            item,
            share: r.split.share.label(),
            measure: match &r.split.share {
                SplitShare::Measure(m) => Some(m.clone()),
                SplitShare::Weight | SplitShare::Percent | SplitShare::StagePrice => None,
            },
            amount: shares.map(|s| s.iter().copied().sum()),
            parts,
        });
    }
    Ok(out)
}

/// The field «Сума» of a row the hint of the parts splits.
const AMOUNT: &str = "amount";

/// Which sides of an entry the place of the parts replaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Sides {
    dr: bool,
    cr: bool,
}

impl Sides {
    fn any(self) -> bool {
        self.dr || self.cr
    }
}

/// The sides of an entry (or of the debit of a costing request, where `cr` is `None`) that the
/// parts of `row` reach. For a cost address, it is the side on the account of the row's address
/// (the posting put the address there). For a block, it is a side that a value differing between
/// the parts goes to (a slot of the account, or a type the organization's rules allow on the
/// account within its ceiling). A side the parts do not reach keeps one entry: the settlements, the
/// tax credit.
fn sides_of(
    r: &SplitRow<'_>,
    row_account: Option<&str>,
    reaches: &dyn Fn(&str, &str) -> bool,
    dr: &str,
    cr: Option<&str>,
) -> Sides {
    match r.target.kind {
        TargetKind::Address => {
            let on = |account: &str| row_account.is_some_and(|a| a == account);
            Sides {
                dr: on(dr),
                cr: cr.is_some_and(on),
            }
        }
        TargetKind::Block => {
            let differing = differing_types(&r.split);
            let on = |account: &str| differing.iter().any(|ty| reaches(account, ty));
            Sides {
                dr: on(dr),
                cr: cr.is_some_and(on),
            }
        }
    }
}

/// The types whose values differ between the parts (a type absent from a part differs too).
fn differing_types(split: &AnalyticsSplit) -> Vec<String> {
    let mut types: Vec<String> = Vec::new();
    for p in &split.parts {
        for (ty, _) in p.place.analytics().iter() {
            if !types.iter().any(|t| t == ty.as_str()) {
                types.push(ty.as_str().to_string());
            }
        }
    }
    types.retain(|ty| {
        let first = split
            .parts
            .first()
            .and_then(|p| p.place.analytics().get(ty));
        split
            .parts
            .iter()
            .any(|p| p.place.analytics().get(ty) != first)
    });
    types
}

/// The part an entry or a costing request was written for: the values of its place (they replace
/// those of the row's block) and the path of its block (a required type is reported there).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PartHint {
    pub(crate) values: Analytics,
    pub(crate) block: String,
    /// The part replaces the block of the row (a split block); a part of a cost address is put on
    /// its side by [`expand`] itself.
    pub(crate) of_block: bool,
}

/// Writes the entries and costing requests of the split rows of `doc` by parts (see the module
/// documentation). `set` is changed in place: every split entry is replaced at its position by its
/// parts, in part order, and a part whose amounts are all zero is left out (a split of 0,01 between
/// three parts). A split row whose parts reach no entry or costing request that the posting wrote
/// from it is rejected (1001 on its `split`), because the row would be posted whole while the
/// document shows the parts. Called by `doc::attach_blocks` before the blocks go to the sides;
/// nothing is read for a document without a split row.
pub(crate) fn expand(
    ctx: &crate::ctx::ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
    chart: &Chart,
    set: &mut crate::document::MovementSet,
) -> Result<()> {
    let rows = rows_of(meta, doc)?;
    if rows.is_empty() {
        return Ok(());
    }
    // A block needs to know whether a type reaches an account (by the organization's rules at the
    // date).
    let org = match super::resolve::port_of(ctx.app()) {
        Some(port) if rows.iter().any(|r| r.target.kind == TargetKind::Block) => Some((
            port,
            super::resolve::OrgAnalytics::read(ctx, port, &doc.org, doc.date)?,
        )),
        Some(_) | None => None,
    };
    let reaches = |account: &str, ty: &str| match &org {
        Some((port, org)) => org.takes(port, chart, account, ty),
        None => !super::resolve::beyond_slots(chart, account, ty),
    };
    let row_of = |line: &LineRef| rows.iter().position(|r| r.line == *line);
    // By split row: whether the posting wrote anything from it, and whether its parts reached it.
    let mut written = vec![false; rows.len()];
    let mut reached = vec![false; rows.len()];
    // The account of the cost address of the row (the side the posting put the address on).
    let address_account = |r: &SplitRow<'_>| -> Option<String> {
        doc.tables
            .get(r.line.table())
            .and_then(|rows| rows.get(r.line.index()))
            .and_then(|row| {
                // saturate: the address was validated before the posting (`validate_document`);
                // one that does not read splits no side
                CostAddress::read_value(&r.target.field.name, row.get(&r.target.field.name))
                    // saturate: validated before the posting, as above
                    .ok()
                    .flatten()
            })
            .map(|a| a.account.code().to_string())
    };
    let mut gl = Vec::with_capacity(set.gl.len());
    for e in std::mem::take(&mut set.gl) {
        let Some(at) = e.hints.line.as_ref().and_then(row_of) else {
            gl.push(e);
            continue;
        };
        let r = &rows[at];
        written[at] = true;
        let account = address_account(r);
        let sides = sides_of(
            r,
            account.as_deref(),
            &reaches,
            e.dr.code(),
            Some(e.cr.code()),
        );
        if !sides.any() {
            gl.push(e);
            continue;
        }
        reached[at] = true;
        gl.extend(split_entry(chart, r, sides, e)?);
    }
    set.gl = gl;
    let mut costing = Vec::with_capacity(set.costing.len());
    for c in std::mem::take(&mut set.costing) {
        let Some(at) = c.hints.line.as_ref().and_then(row_of) else {
            costing.push(c);
            continue;
        };
        let r = &rows[at];
        written[at] = true;
        let account = address_account(r);
        if !sides_of(r, account.as_deref(), &reaches, &c.dr_account, None).dr {
            costing.push(c);
            continue;
        }
        reached[at] = true;
        costing.extend(split_request(chart, r, c)?);
    }
    set.costing = costing;
    // A split whose parts reach no entry of its row would post the row whole while the document and
    // its appendix show the parts, so it is rejected (every part is a separate posting).
    let errors: Vec<FieldError> = rows
        .iter()
        .enumerate()
        .filter(|(at, _)| written[*at] && !reached[*at])
        .map(|(_, r)| {
            FieldError::new(
                r.path(),
                "Частини розподілу не доходять до жодної проводки рядка: аналітика, що різниться між частинами, на рахунках проводок рядка не ведеться (правила організації на дату документа) — розподіл нічого б не змінив",
            )
        })
        .collect();
    Error::check(errors)
}

/// Puts the place of `part` on a side. For a cost address, its account and values replace those of
/// the row's address (the slots of the old account are cleared and filled by the values on the new
/// one). For a block, its values replace those of the row's block ([`PartHint`]).
fn place_side(
    chart: &Chart,
    part: &SplitPart,
    account: &mut crate::platform::typed::Account,
    slots: &mut [Option<String>; 3],
    hints: &mut Analytics,
    placed: &mut Option<String>,
) {
    if let PartPlace::Address(address) = &part.place {
        *account = address.account.clone();
        *slots = Default::default();
        *hints = Analytics::new();
        *placed = None;
        crate::platform::ledger::gl::place(
            chart,
            address.account.code(),
            address.analytics.clone(),
            hints,
            slots,
            placed,
        );
    }
}

/// The entries of the parts of `e` (see the module documentation).
fn split_entry(
    chart: &Chart,
    r: &SplitRow<'_>,
    sides: Sides,
    e: crate::gl::GlEntry,
) -> Result<Vec<crate::gl::GlEntry>> {
    let split = &r.split;
    let amounts = split.amounts(e.amount)?;
    let dr_qty = e.dr_qty.map(|q| split.qtys(q)).transpose()?;
    let cr_qty = e.cr_qty.map(|q| split.qtys(q)).transpose()?;
    let dr_cur = e.dr_cur.map(|c| split.cur_amounts(c)).transpose()?;
    let cr_cur = e.cr_cur.map(|c| split.cur_amounts(c)).transpose()?;
    let mut out = Vec::with_capacity(split.parts.len());
    for (i, part) in split.parts.iter().enumerate() {
        let mut p = e.clone();
        p.amount = amounts[i];
        p.dr_qty = dr_qty.as_ref().map(|q| q[i]);
        p.cr_qty = cr_qty.as_ref().map(|q| q[i]);
        p.dr_cur = dr_cur.as_ref().map(|c| c[i]);
        p.cr_cur = cr_cur.as_ref().map(|c| c[i]);
        let all_zero = p.amount.is_zero()
            && p.dr_qty.is_none_or(Qty::is_zero)
            && p.cr_qty.is_none_or(Qty::is_zero)
            && p.dr_cur.is_none_or(|c| c.amount().is_zero())
            && p.cr_cur.is_none_or(|c| c.amount().is_zero());
        if all_zero {
            continue;
        }
        let h = &mut p.hints;
        if sides.dr {
            place_side(
                chart,
                part,
                &mut p.dr,
                &mut p.dr_sub,
                &mut h.dr,
                &mut h.dr_placed,
            );
            h.dr_block = Some(r.block_path(i));
        }
        if sides.cr {
            place_side(
                chart,
                part,
                &mut p.cr,
                &mut p.cr_sub,
                &mut h.cr,
                &mut h.cr_placed,
            );
            h.cr_block = Some(r.block_path(i));
        }
        h.part = Some(PartHint {
            values: part.place.analytics().clone(),
            block: r.block_path(i),
            of_block: r.target.kind == TargetKind::Block,
        });
        out.push(p);
    }
    Ok(out)
}

/// The costing requests of the parts of `c`: the quantity is split like the amounts («запит
/// собівартості рядка списання ділиться так само»), and the debit takes the part's place.
fn split_request(
    chart: &Chart,
    r: &SplitRow<'_>,
    c: crate::CostingRequest,
) -> Result<Vec<crate::CostingRequest>> {
    let split = &r.split;
    let qtys = split.qtys(c.qty)?;
    let mut out = Vec::with_capacity(split.parts.len());
    for (i, part) in split.parts.iter().enumerate() {
        if qtys[i].is_zero() {
            continue;
        }
        let mut p = c.clone();
        p.qty = qtys[i];
        if let PartPlace::Address(address) = &part.place {
            p.dr_account = address.account.code().to_string();
            p.dr_sub = Default::default();
            p.hints.dr = Analytics::new();
            p.hints.dr_placed = None;
            crate::platform::ledger::gl::place(
                chart,
                address.account.code(),
                address.analytics.clone(),
                &mut p.hints.dr,
                &mut p.dr_sub,
                &mut p.hints.dr_placed,
            );
        }
        p.hints.dr_block = Some(r.block_path(i));
        p.hints.part = Some(PartHint {
            values: part.place.analytics().clone(),
            block: r.block_path(i),
            of_block: r.target.kind == TargetKind::Block,
        });
        out.push(p);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn dec(s: &str) -> Decimal {
        s.parse().unwrap()
    }

    fn block(n: u128) -> PartPlace {
        PartPlace::Block(Analytics::of([("user.t1", Some(Id::from_u128(n)))]).unwrap())
    }

    fn split(share: SplitShare, values: &[&str]) -> AnalyticsSplit {
        AnalyticsSplit {
            share,
            parts: values
                .iter()
                .enumerate()
                .map(|(i, v)| SplitPart {
                    place: block(i as u128 + 1),
                    value: dec(v),
                })
                .collect(),
        }
    }

    #[test]
    fn the_examples_of_the_methodology_split_by_the_largest_remainder() {
        // А: 100 000,00 × 100 / 160 and × 60 / 160
        let a = split(
            SplitShare::Measure("години підрядника".into()),
            &["100", "60"],
        );
        assert_eq!(
            a.amounts(dec("100000.00").into()).unwrap(),
            vec![Amount::new(dec("62500.00")), Amount::new(dec("37500.00"))]
        );
        // В: 20 000,00 by 50 / 30 / 20 %
        let v = split(SplitShare::Percent, &["50", "30", "20"]);
        assert_eq!(
            v.amounts(Amount::new(dec("20000.00"))).unwrap(),
            ["10000.00", "6000.00", "4000.00"].map(|s| Amount::new(dec(s)))
        );
        // 10 000,00 by 1 : 2 gives 3 333,33 and 6 666,67 (the leftover unit goes to the larger
        // remainder)
        let w = split(SplitShare::Weight, &["1", "2"]);
        assert_eq!(
            w.amounts(Amount::new(dec("10000.00"))).unwrap(),
            ["3333.33", "6666.67"].map(|s| Amount::new(dec(s)))
        );
    }

    #[test]
    fn the_body_reads_back_what_it_writes() {
        let s = split(SplitShare::Measure("площа, м²".into()), &["40", "60"]);
        let json = s.to_json("analytics");
        let back = AnalyticsSplit::read(
            "analytics",
            TargetKind::Block,
            "services[0].split",
            Some(&json),
        )
        .unwrap()
        .unwrap();
        assert_eq!(back, s);
        assert_eq!(json["share"], "MEASURE");
        assert_eq!(json["measure"], "площа, м²");
        assert_eq!(json["parts"][1]["value"], "60");
    }

    #[test]
    fn a_broken_body_names_the_field_of_each_fault() {
        let v = serde_json::json!({
            "share": "MEASURE",
            "parts": [{"analytics": {}, "value": "x"}, {"analytics": {}, "value": "2", "oops": 1}],
        });
        let mut errors = Vec::new();
        let s = read_into(
            "analytics",
            TargetKind::Block,
            "services[3].split",
            Some(&v),
            &mut errors,
        );
        assert!(s.is_none());
        let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert!(fields.contains(&"services[3].split.measure"), "{fields:?}");
        assert!(
            fields.contains(&"services[3].split.parts[0].value"),
            "{fields:?}"
        );
        assert!(
            fields.contains(&"services[3].split.parts[1].oops"),
            "{fields:?}"
        );
    }

    #[test]
    fn the_types_that_differ_between_the_parts_are_split() {
        let same = Id::from_u128(9);
        let s = AnalyticsSplit {
            share: SplitShare::Weight,
            parts: vec![
                SplitPart {
                    place: PartPlace::Block(
                        Analytics::of([
                            ("user.t1", Some(Id::from_u128(1))),
                            ("user.t2", Some(same)),
                        ])
                        .unwrap(),
                    ),
                    value: dec("1"),
                },
                SplitPart {
                    place: PartPlace::Block(
                        Analytics::of([
                            ("user.t1", Some(Id::from_u128(2))),
                            ("user.t2", Some(same)),
                        ])
                        .unwrap(),
                    ),
                    value: dec("1"),
                },
            ],
        };
        assert_eq!(differing_types(&s), vec!["user.t1".to_string()]);
    }

    proptest! {
        /// The largest remainder method: the parts add up to the amount to the kopeck, every part
        /// is less than a kopeck from its exact share, and the same parts give the same split.
        #[test]
        fn the_parts_add_up_to_the_row_and_the_order_is_fixed(
            total in 0i64..10_000_000_000,
            weights in prop::collection::vec(1u32..100_000, MIN_PARTS..=MAX_PARTS),
        ) {
            let s = AnalyticsSplit {
                share: SplitShare::Weight,
                parts: weights
                    .iter()
                    .enumerate()
                    .map(|(i, w)| SplitPart { place: block(i as u128), value: Decimal::from(*w) })
                    .collect(),
            };
            let total = Amount::new(Decimal::new(total, 2));
            let parts = s.amounts(total).unwrap();
            prop_assert_eq!(parts.iter().copied().sum::<Amount>(), total);
            let sum: Decimal = weights.iter().map(|w| Decimal::from(*w)).sum();
            for (p, w) in parts.iter().zip(&weights) {
                let exact = total.decimal() * Decimal::from(*w) / sum;
                prop_assert!((p.decimal() - exact).abs() < Decimal::new(1, 2));
            }
            prop_assert_eq!(s.amounts(total).unwrap(), parts);
        }
    }
}
