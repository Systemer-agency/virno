//! Engine error type and its JSON-RPC mapping.

use chrono::NaiveDate;
use kernel::{KernelError, format_date_ua};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// One validation message, optionally bound to a field path such as `goods[2].qty`, and the code of
/// a 1001 message from a domain rule (`rule` is `null`), re-exported here from `rpc-kit`. A pointer
/// that a translation does not set is the field's [`PointerForm::Params`].
pub use rpc_kit::{BUSINESS_RULE, FieldError};

/// What the `pointer` of a 1001 message addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerForm {
    /// A document (`Document` JSON). The flat paths in document messages map to its parts:
    /// `counterparty` → `/header/counterparty`, `goods[2].qty` → `/tables/goods/2/qty`, the
    /// standard attributes `date` → `/date`.
    Document,
    /// The params of the request, or a catalog item (its paths are already `data.inn`,
    /// `name`): `codes[0].kind` → `/codes/0/kind`.
    Params,
}

/// The standard top-level keys of a `Document` (not header fields).
const DOCUMENT_KEYS: &[&str] = &[
    "id",
    "type",
    "number",
    "date",
    "org",
    "comment",
    "basedOn",
    "posted",
    "deletionMark",
    "version",
    "header",
    "tables",
    "totals",
];

impl PointerForm {
    /// The form of a request: a document for methods with `{doc}` and for the document
    /// operations by id (`doc.post`, `doc.unpost`, `doc.repost`, `doc.markDeleted`,
    /// `doc.copy`, `doc.version.restore`), the params otherwise.
    pub fn of(method: &str, params: &Value) -> Self {
        let doc_param = params.get("doc").is_some_and(Value::is_object);
        let by_id = matches!(
            method,
            "doc.post"
                | "doc.unpost"
                | "doc.repost"
                | "doc.markDeleted"
                | "doc.copy"
                | "doc.version.restore"
        ) && params.get("id").is_some();
        if doc_param || by_id {
            PointerForm::Document
        } else {
            PointerForm::Params
        }
    }

    /// The JSON Pointer (RFC 6901) of a field path in this form (`""` is the whole object).
    pub fn pointer(self, field: &str) -> String {
        let params = rpc_kit::field_pointer(field);
        if self == PointerForm::Params {
            return params;
        }
        let segs = rpc_kit::field_segments(field);
        let Some(first) = segs.first() else {
            return params;
        };
        let indexed = segs.get(1).is_some_and(|s| s.parse::<usize>().is_ok())
            && field
                .strip_prefix(first.as_str())
                .is_some_and(|rest| rest.starts_with('['));
        if indexed {
            format!("/tables{params}")
        } else if !DOCUMENT_KEYS.contains(&first.as_str()) {
            format!("/header{params}")
        } else {
            params
        }
    }
}

/// One shortage reported by negative balance control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortage {
    /// Human description of the key, e.g. «Склад: Основний; Номенклатура: Цукор».
    pub key: String,
    /// Resource label (e.g. «Кількість»).
    pub resource: String,
    /// Balance after the document (negative), in the wire format of the resource (`-8.000`).
    pub balance: String,
    /// The same balance as the accountant reads it in the message (`-8`, `-1 250,00`); not part of
    /// `error.data`. If empty, the message shows `balance`.
    #[serde(skip)]
    pub balance_text: String,
    /// Dimension values (ids/codes) by dimension name.
    pub dims: serde_json::Map<String, Value>,
    /// The later document that runs short when a receipt is removed, reduced or moved to a later
    /// date (unpost, deletion mark, repost); `None` for the document's own shortage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<ShortageDocument>,
}

/// A document named in a [`Shortage`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortageDocument {
    pub id: kernel::Id,
    /// «Реалізація товарів і послуг РН-000012 від 15.03.2026».
    pub title: String,
    pub date: NaiveDate,
}

/// Engine error. Every message is user-facing Ukrainian text.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum Error {
    /// Input does not pass validation (JSON-RPC code 1001).
    #[error("{}", rpc_kit::WireError::validation(.messages).message())]
    Validation { messages: Vec<FieldError> },
    /// The date belongs to a locked period (1002).
    #[error("Період закрито: дата заборони змін {}{}. Документи з датою {} змінювати не можна{}", format_date_ua(*.lock_date), lock_author_text(.by), format_date_ua(*.date), lock_hint_text(.hint))]
    PeriodLocked {
        date: NaiveDate,
        lock_date: NaiveDate,
        /// Who set the lock date and when (`«Анна Коваль, 12.04.2026 10:15»`);
        /// `None` when unknown.
        by: Option<String>,
        /// Explains why the operation touches the closed period and what to do, when the operation
        /// does not edit a document of that date (a registration in ЄРПН that books entries on the
        /// registration date). It is appended to the text, see [`Error::with_lock_hint`].
        hint: Option<String>,
    },
    /// Negative balance control failed (1003).
    #[error("{}", shortage_text(.register_label, .shortages))]
    InsufficientStock {
        register: String,
        register_label: String,
        shortages: Vec<Shortage>,
    },
    /// Object not found (1004).
    #[error("{message}")]
    NotFound {
        entity: String,
        id: String,
        message: String,
    },
    /// Version conflict (1005). `data` says who changed the object and when:
    /// `{kind:"CONFLICT", entity, id, currentVersion, yourVersion, changedBy, changedAt, action}`.
    #[error("{message}")]
    Conflict {
        message: String,
        data: Option<Value>,
    },
    /// Business rule violation that is not tied to a field (1006).
    #[error("{0}")]
    Business(String),
    /// A business rejection with data for the client (1006): `data.kind` names the case
    /// (`OTHER_SESSIONS`: other users are working in the database).
    #[error("{message}")]
    Refused { message: String, data: Value },
    /// Invalid RPC parameters (-32602; the text and the data are the kit's).
    #[error("{}", rpc_kit::WireError::invalid_params(.0).message())]
    InvalidParams(String),
    /// Unknown RPC method (-32601; the text and the data are the kit's).
    #[error("{}", rpc_kit::WireError::method_not_found(.0).message())]
    MethodNotFound(String),
    /// Unexpected failure (-32603; the text and the data are the kit's).
    #[error("{}", rpc_kit::WireError::internal(.0).message())]
    Internal(String),
    /// The call's transaction is lost: SQLite rolled it back by itself (`SQLITE_FULL`, an I/O
    /// error, a corrupt page…), a savepoint could not be rolled back, or the database itself
    /// failed. Every further statement of the call would run in autocommit, committing straight to
    /// the database, so nothing may continue: no loop over documents, rule runner or closing step
    /// catches it ([`Error::is_fatal`]), and the call ends with it. In the API it is −32603, like
    /// [`Error::Internal`].
    #[error("{}", rpc_kit::WireError::internal(.0).message())]
    Fatal(String),
    /// A bookkeeping rule is violated (1008): the operation would leave the database inconsistent
    /// (a register disagrees with the ledger), so the transaction is rolled back. It is a program
    /// defect, not a problem with the user's data.
    #[error("{}", crate::platform::integrity::integrity_text(.violations))]
    Integrity {
        violations: Vec<crate::platform::integrity::Violation>,
    },
    /// Not logged in, the session ended, the user is disabled or unknown (1007):
    /// the client shows the login screen.
    #[error("{message}")]
    Auth {
        kind: AuthErrorKind,
        message: String,
        /// Extra data of the kind (`reason`, `by` of an ended session).
        data: Option<Value>,
    },
    /// The database cannot accept the call now (1009): another connection or process has held its
    /// write lock longer than the wait allows (`BUSY`), or the database is being upgraded to the
    /// schema of this version (`UPGRADING`). Nothing was done: the client repeats the call with the
    /// same `requestId` after `retry_after_ms`.
    #[error("{}", .kind.message())]
    Busy { kind: BusyKind, retry_after_ms: u64 },
    /// A value stored in the database cannot be read as its field (1010). It was written by an
    /// earlier version or bypassing the API, so it is neither a bad call parameter (1001) nor a
    /// defect of the call. `messages` name the fields with their labels; the accountant opens the
    /// document (`doc.get` shows it with the field errors), fixes the fields and saves it. Posting,
    /// printing and documents created based on it reject it.
    #[error("{}", damaged_text(.messages))]
    Damaged {
        /// The document with the damaged stored value; `None` if the reader does not know it.
        document: Option<kernel::Id>,
        messages: Vec<FieldError>,
    },
}

/// The code of a [`FieldError`] of a damaged stored value ([`Error::Damaged`], `damaged` of a
/// row of the journal and of a document).
pub const DAMAGED: &str = "DAMAGED";

fn damaged_text(messages: &[FieldError]) -> String {
    let texts: Vec<&str> = messages.iter().map(|m| m.message.as_str()).collect();
    format!(
        "Збережене значення пошкоджено — виправте поле й запишіть. {}",
        texts.join("; ")
    )
}

/// `error.data.kind` of error 1009.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BusyKind {
    /// Another call or process holds the database write lock.
    #[value(code = "BUSY")]
    Busy,
    /// The migrations or seeders of this version are being applied to the database.
    #[value(code = "UPGRADING")]
    Upgrading,
    /// A trial run (a preview, a check, a dry run) stopped and gave up its writer to another
    /// waiting call ([`crate::platform::trial`]). Nothing was kept; the call is repeated when the
    /// database is free. The server retries such a message a few times itself before returning
    /// this.
    #[value(code = "GAVE_WAY")]
    GaveWay,
}

impl BusyKind {
    fn message(self) -> &'static str {
        match self {
            BusyKind::Busy => "База зайнята іншою операцією. Спробуйте ще раз",
            BusyKind::Upgrading => {
                "База оновлюється після оновлення програми. Зачекайте кілька хвилин: програма повторює запит сама"
            }
            BusyKind::GaveWay => {
                "Попередній розрахунок поступився записам інших користувачів бази. Спробуйте ще раз за кілька секунд"
            }
        }
    }

    /// The pause the client waits before the repeat (`data.retryAfterMs`).
    pub fn retry_after_ms(self) -> u64 {
        match self {
            BusyKind::Busy => 1_000,
            BusyKind::Upgrading => 3_000,
            BusyKind::GaveWay => 1_000,
        }
    }
}

/// `error.data.kind` of error 1007.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AuthErrorKind {
    #[value(code = "NOT_LOGGED_IN")]
    NotLoggedIn,
    #[value(code = "SESSION_ENDED")]
    SessionEnded,
    #[value(code = "USER_DISABLED")]
    UserDisabled,
    #[value(code = "UNKNOWN_USER")]
    UnknownUser,
    #[value(code = "WRONG_BASE")]
    WrongBase,
    /// The token of an agent does not allow the method: its access is `READ` and the method writes,
    /// or the method administers the program.
    #[value(code = "FORBIDDEN")]
    Forbidden,
}

fn lock_author_text(by: &Option<String>) -> String {
    // saturate: a lock without an author shows none
    by.as_ref().map_or(String::new(), |b| format!(" ({b})"))
}

fn lock_hint_text(hint: &Option<String>) -> String {
    // saturate: a lock without a hint shows none
    hint.as_ref().map_or(String::new(), |h| format!(". {h}"))
}

fn shortage_text(label: &str, shortages: &[Shortage]) -> String {
    let details = shortages
        .iter()
        .map(|s| {
            let balance = if s.balance_text.is_empty() {
                &s.balance
            } else {
                &s.balance_text
            };
            match &s.document {
                Some(d) => format!(
                    "{} — {} після документа «{}»: {balance}",
                    s.key, s.resource, d.title
                ),
                None => format!("{} — {} після документа: {balance}", s.key, s.resource),
            }
        })
        .collect::<Vec<_>>()
        .join("; ");
    format!("Недостатньо залишку ({label}): {details}")
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The value a draft shows before posting (the hryvnia total of a currency document, the debt a
/// payment closes). `None` means a rule rejects the draft as it is now (a blank or wrong field, a
/// rate or a norm for the date not entered yet, a card that is gone, a locked period, a shortage),
/// and posting will say why. A failure of the database or of the program says nothing about the
/// draft, so it stays an error, never a blank total.
pub fn unless_refused<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(
            Error::Validation { .. }
            | Error::PeriodLocked { .. }
            | Error::InsufficientStock { .. }
            | Error::NotFound { .. }
            | Error::Business(_)
            | Error::Refused { .. },
        ) => Ok(None),
        Err(
            e @ (Error::Conflict { .. }
            | Error::InvalidParams(_)
            | Error::MethodNotFound(_)
            | Error::Internal(_)
            | Error::Fatal(_)
            | Error::Integrity { .. }
            | Error::Auth { .. }
            | Error::Busy { .. }
            | Error::Damaged { .. }),
        ) => Err(e),
    }
}

impl Error {
    /// Document-level validation error.
    pub fn validation(message: impl Into<String>) -> Self {
        Error::Validation {
            messages: vec![FieldError::new("", message)],
        }
    }

    /// Validation error bound to a field path.
    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Error::Validation {
            messages: vec![FieldError::new(field, message)],
        }
    }

    /// Validation error from a list of messages; `Ok(())` when the list is empty.
    pub fn check(messages: Vec<FieldError>) -> Result<()> {
        if messages.is_empty() {
            Ok(())
        } else {
            Err(Error::Validation { messages })
        }
    }

    pub fn not_found(
        entity: impl Into<String>,
        id: impl ToString,
        message: impl Into<String>,
    ) -> Self {
        Error::NotFound {
            entity: entity.into(),
            id: id.to_string(),
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Error::Conflict {
            message: message.into(),
            data: None,
        }
    }

    /// A version conflict with its data (who changed the object and when).
    pub fn conflict_with(message: impl Into<String>, data: Value) -> Self {
        Error::Conflict {
            message: message.into(),
            data: Some(data),
        }
    }

    /// Error 1007 of a kind with its message.
    pub fn auth(kind: AuthErrorKind, message: impl Into<String>) -> Self {
        Error::Auth {
            kind,
            message: message.into(),
            data: None,
        }
    }

    /// A `PeriodLocked` error with the explanation `hint` (why the operation touches the closed
    /// period, what to do); any other error is returned as is.
    pub fn with_lock_hint(self, hint: impl Into<String>) -> Self {
        if let Error::PeriodLocked {
            date,
            lock_date,
            by,
            ..
        } = self
        {
            Error::PeriodLocked {
                date,
                lock_date,
                by,
                hint: Some(hint.into()),
            }
        } else {
            self
        }
    }

    pub fn business(message: impl Into<String>) -> Self {
        Error::Business(message.into())
    }

    /// 1006 with `data` (an object with its own `kind`).
    pub fn refused(message: impl Into<String>, data: Value) -> Self {
        Error::Refused {
            message: message.into(),
            data,
        }
    }

    pub fn internal(message: impl ToString) -> Self {
        Error::Internal(message.to_string())
    }

    /// A lost transaction or a failed database ([`Error::Fatal`]).
    pub fn fatal(message: impl ToString) -> Self {
        Error::Fatal(message.to_string())
    }

    /// Whether the error ends the call, no matter who catches it: [`Error::Fatal`] (the transaction
    /// is lost and every further write would commit on its own) or 1009 `GAVE_WAY` (a trial run
    /// stopped for a waiting writer, and its interrupted write rolled the transaction back,
    /// [`crate::platform::trial`]). A loop that collects the errors of its items into a list (a
    /// repost, an import, a batch, the rule runner) returns this one instead
    /// (`WriteCtx::try_savepoint` hands it over separately).
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Error::Fatal(_)
                | Error::Busy {
                    kind: BusyKind::GaveWay,
                    ..
                }
        )
    }

    /// Whether the error is a rule's answer to the call data, shown to the user as a rejection (a
    /// business rule, 1006, or field errors, 1001), rather than a failure of the program or the
    /// database. The «Ввести на підставі» menu shows the rejection of a type's draft as the reason
    /// on its item (`ReadCtx::based_on_options`); any other error fails the call.
    pub fn is_refusal(&self) -> bool {
        matches!(
            self,
            Error::Business(_) | Error::Refused { .. } | Error::Validation { .. }
        )
    }

    /// 1009 of a kind with its pause before the repeat.
    pub fn busy(kind: BusyKind) -> Self {
        Error::Busy {
            kind,
            retry_after_ms: kind.retry_after_ms(),
        }
    }

    /// Turns a 1009 `BUSY` into 1009 `UPGRADING` (the lock was held by a database upgrade); returns
    /// any other error as is.
    pub fn while_upgrading(self) -> Self {
        if let Error::Busy {
            kind: BusyKind::Busy,
            ..
        } = self
        {
            Error::busy(BusyKind::Upgrading)
        } else {
            self
        }
    }

    /// JSON-RPC error code (the numbers are taken in the table of `rpc-kit`).
    pub fn code(&self) -> i64 {
        rpc_kit::ToWire::to_wire(self).code()
    }

    /// Machine-readable kind used in `error.data.kind`: an `UPPER_SNAKE` value of the protocol,
    /// like the kinds of 1007 (`NOT_LOGGED_IN`).
    pub fn kind(&self) -> &'static str {
        match self {
            Error::Validation { .. } => "VALIDATION",
            Error::PeriodLocked { .. } => "PERIOD_LOCKED",
            Error::InsufficientStock { .. } => "INSUFFICIENT_STOCK",
            Error::NotFound { .. } => "NOT_FOUND",
            Error::Conflict { .. } => "CONFLICT",
            Error::Business(_) => "BUSINESS",
            Error::Refused { .. } => "BUSINESS",
            Error::InvalidParams(_) => "INVALID_PARAMS",
            Error::MethodNotFound(_) => "METHOD_NOT_FOUND",
            Error::Internal(_) | Error::Fatal(_) => "INTERNAL",
            Error::Auth { kind, .. } => kind.code(),
            Error::Integrity { .. } => "INTEGRITY",
            Error::Busy { kind, .. } => kind.code(),
            Error::Damaged { .. } => "DAMAGED",
        }
    }

    /// Turns the field errors of an unreadable stored value into [`Error::Damaged`] of `document`,
    /// because a validation error from reading the database is not a parameter error (1001). Other
    /// errors are unchanged.
    pub fn damaged_in(self, document: Option<kernel::Id>) -> Self {
        match self {
            Error::Validation { messages } => Error::Damaged {
                document,
                messages: messages.into_iter().map(|m| m.with_code(DAMAGED)).collect(),
            },
            other @ (Error::PeriodLocked { .. }
            | Error::InsufficientStock { .. }
            | Error::NotFound { .. }
            | Error::Conflict { .. }
            | Error::Business(_)
            | Error::Refused { .. }
            | Error::InvalidParams(_)
            | Error::MethodNotFound(_)
            | Error::Internal(_)
            | Error::Fatal(_)
            | Error::Integrity { .. }
            | Error::Auth { .. }
            | Error::Busy { .. }
            | Error::Damaged { .. }) => other,
        }
    }

    /// `error.data` payload.
    pub fn data(&self) -> Value {
        match rpc_kit::ToWire::to_wire(self).data() {
            Some(data) => data.clone(),
            // Only −32700 and −32600 of the envelope go without `data`: no error of the engine.
            None => Value::Null,
        }
    }

    /// Prefixes every validation message field with `prefix` (used for nested structures).
    pub fn with_field_prefix(self, prefix: &str) -> Self {
        let Error::Validation { messages } = self else {
            return self;
        };
        Error::Validation {
            messages: messages
                .into_iter()
                .map(|m| FieldError {
                    field: if m.field.is_empty() {
                        prefix.to_string()
                    } else {
                        format!("{prefix}.{}", m.field)
                    },
                    // The pointer of the inner structure no longer points to the value.
                    pointer: None,
                    ..m
                })
                .collect(),
        }
    }

    /// Fills in the missing `pointer` of every validation message for the request form (the RPC
    /// dispatcher calls it with [`PointerForm::of`]).
    pub fn with_pointers(self, form: PointerForm) -> Self {
        let Error::Validation { messages } = self else {
            return self;
        };
        Error::Validation {
            messages: messages
                .into_iter()
                .map(|m| match m.pointer {
                    Some(_) => m,
                    None => {
                        let p = form.pointer(&m.field);
                        m.with_pointer(p)
                    }
                })
                .collect(),
        }
    }
}

/// The bookkeeping error codes: numbers that the `rpc-kit` table assigns to the application.
const PERIOD_LOCKED: rpc_kit::Code = rpc_kit::Code::application::<1002>();
const INSUFFICIENT_STOCK: rpc_kit::Code = rpc_kit::Code::application::<1003>();
const INTEGRITY: rpc_kit::Code = rpc_kit::Code::application::<1008>();
const DAMAGED_CODE: rpc_kit::Code = rpc_kit::Code::application::<1010>();

/// The extra data of a code of the books, in the order of its keys.
fn extra<const N: usize>(pairs: [(&str, Value); N]) -> serde_json::Map<String, Value> {
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

/// The error as the client receives it: protocol and general codes are built with the kit's
/// constructors (with the kit's `data`), and bookkeeping codes (1002, 1003, 1008) carry the
/// engine's data.
impl rpc_kit::ToWire for Error {
    fn to_wire(&self) -> rpc_kit::WireError {
        use rpc_kit::WireError as W;
        let message = self.to_string();
        match self {
            Error::Validation { messages } => W::validation(messages),
            Error::PeriodLocked {
                date,
                lock_date,
                by,
                hint,
            } => {
                let mut more = extra([
                    ("date", json!(date)),
                    ("lockDate", json!(lock_date)),
                    ("lockedBy", json!(by)),
                ]);
                if let Some(h) = hint {
                    more.insert("hint".into(), json!(h));
                }
                W::application(PERIOD_LOCKED, self.kind(), message, more)
            }
            Error::InsufficientStock {
                register,
                shortages,
                ..
            } => W::application(
                INSUFFICIENT_STOCK,
                self.kind(),
                message,
                extra([
                    ("register", json!(register)),
                    ("shortages", json!(shortages)),
                ]),
            ),
            Error::NotFound { entity, id, .. } => W::not_found(entity, id, message),
            Error::Conflict { data, .. } => W::conflict(message, data.clone()),
            Error::Business(_) => W::business(message),
            Error::Refused { data, .. } => W::refused(message, data.clone()),
            Error::InvalidParams(detail) => W::invalid_params(detail),
            Error::MethodNotFound(method) => W::method_not_found(method),
            Error::Internal(detail) | Error::Fatal(detail) => W::internal(detail),
            Error::Integrity { violations } => W::application(
                INTEGRITY,
                self.kind(),
                message,
                extra([("violations", json!(violations))]),
            ),
            Error::Auth { kind, data, .. } => W::auth(kind.code(), message, data.as_ref()),
            Error::Busy {
                kind,
                retry_after_ms,
            } => W::busy(kind.code(), message, *retry_after_ms),
            Error::Damaged { document, messages } => {
                let mut more = extra([("messages", json!(messages))]);
                if let Some(d) = document {
                    more.insert("document".into(), json!(d));
                }
                W::application(DAMAGED_CODE, self.kind(), message, more)
            }
        }
    }
}

thread_local! {
    /// Counts writes that SQLite rejected on this thread because the connection was read-only
    /// (`SQLITE_READONLY`), when the error is converted into [`Error`]. The read-only guard of
    /// `DocumentType::post` ([`crate::PostingCtx::build`]) compares the count before and after the
    /// call, so a write is reported even if `post()` swallowed the error.
    static READONLY_REFUSALS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Number of refused writes on this thread so far (see [`READONLY_REFUSALS`]).
pub(crate) fn readonly_refusals() -> u64 {
    READONLY_REFUSALS.with(std::cell::Cell::get)
}

/// The error of a statement the guard refused: a refused write counts as a write attempt of
/// read-only code ([`readonly_refusals`]), a refused read of a table of another module does not.
pub(crate) fn refused_statement(r: crate::platform::write_guard::Refused) -> Error {
    if r.write {
        READONLY_REFUSALS.with(|c| c.set(c.get() + 1));
    }
    Error::Internal(r.text)
}

/// SQLite's message for a second document with a taken number.
/// `pri_core_documents__ix_number_unique` is a column index, so the message names its columns
/// rather than the index (only an expression index is named, `index '…'`). The test
/// `lifecycle::a_taken_number_past_the_check_is_the_field_error` gets it from SQLite itself.
const NUMBER_TAKEN: &str = "UNIQUE constraint failed: pri_core_documents.number, pri_core_documents.org_id, \
     pri_core_documents.type, pri_core_documents.year";

/// A stored row that the platform wrote itself but that does not have the expected shape: a
/// document body, catalog item data or a report variant (read strictly, not as a silent empty
/// value). A row mapper raises it with [`DamagedRow::at`]; the call's error says in words what is
/// damaged, without the stored text or the parser message (they could quote the data) and without a
/// column index.
#[derive(Debug)]
#[repr(transparent)]
pub struct DamagedRow(&'static str);

impl DamagedRow {
    /// A row mapper error: column `column` holds a damaged `what` («тіло документа»).
    pub fn at(column: usize, what: &'static str) -> rusqlite::Error {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(DamagedRow(what)),
        )
    }
}

impl std::fmt::Display for DamagedRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "пошкоджений запис бази ({}). Відновіть базу з резервної копії або зверніться до підтримки",
            self.0
        )
    }
}

impl std::error::Error for DamagedRow {}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        // A damaged row of the platform (a strict read): what is damaged, in words.
        if let rusqlite::Error::FromSqlConversionFailure(_, _, inner) = &e
            && let Some(damaged) = inner.downcast_ref::<DamagedRow>()
        {
            return Error::Internal(damaged.to_string());
        }
        // The database lock did not become free within `busy_timeout` (or a read snapshot went
        // stale): the call did nothing and can be repeated, so this is 1009, not an internal
        // failure.
        if store::is_busy(&e) {
            return Error::busy(BusyKind::Busy);
        }
        // The guard of the number (`pri_core_documents__ix_number_unique`) behind
        // `check_number_free`: the accountant's message on the field, not an internal failure.
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ConstraintViolation)
            && e.to_string().contains(NUMBER_TAKEN)
        {
            return Error::field(
                "number",
                "Такий внутрішній № уже має інший документ цього виду за цей рік. Вкажіть інший номер",
            );
        }
        // A duplicate card search key: its index rejects it on every write path (an import, a
        // seeder, a batch), and it becomes an error on the key field.
        if let Some(index) = store::keys::violated_index(&e)
            && let Some(key) = crate::platform::storage::tables::CARD_KEYS
                .iter()
                .find(|k| crate::platform::storage::tables::CATALOG_ITEMS.index(k.what) == index)
        {
            return Error::field(
                format!("data.{}", key.field),
                "Таке значення вже має інший запис довідника (не позначений на вилучення)",
            );
        }
        // A duplicate cash order number within its kind and year (rejected by its index).
        if let Some(index) = store::keys::violated_index(&e)
            && index
                == crate::platform::storage::tables::DOCUMENTS
                    .index(crate::platform::storage::tables::CASH_ORDER_NUMBER.what)
        {
            return Error::field(
                crate::platform::storage::tables::CASH_ORDER_NUMBER.field,
                "Цей номер касового ордера цього виду за цей рік уже має інший документ. Очистіть поле й присвойте номер знову",
            );
        }
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly) {
            READONLY_REFUSALS.with(|c| c.set(c.get() + 1));
        }
        // A raw write to a core table outside the platform's write API, or a read or write of
        // another module's table (`crate::platform::write_guard`). Inside `DocumentType::post`,
        // such a write counts as a write attempt, like a rejection by the read-only connection.
        if let Some(r) = crate::platform::write_guard::refusal(&e) {
            return refused_statement(r);
        }
        // A trial run stopped its statement to give way to a writer (`platform::trial`): the
        // transaction may be rolled back already, the call ends with 1009 `GAVE_WAY`.
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted)
            && crate::platform::trial::stopped()
        {
            return Error::busy(BusyKind::GaveWay);
        }
        // The database itself failed: after these errors SQLite may have rolled the transaction
        // back by itself, so no further statement of the call can be trusted.
        if matches!(
            e.sqlite_error_code(),
            Some(
                rusqlite::ErrorCode::DiskFull
                    | rusqlite::ErrorCode::SystemIoFailure
                    | rusqlite::ErrorCode::DatabaseCorrupt
                    | rusqlite::ErrorCode::NotADatabase
            )
        ) {
            return Error::Fatal(format!("збій бази даних: {e}"));
        }
        Error::Internal(format!("помилка бази даних: {e}"))
    }
}

impl From<store::Error> for Error {
    fn from(e: store::Error) -> Self {
        match e {
            // A database created by a newer version is for the user to resolve (update the program
            // or open another database), not an internal failure. Likewise a backup name that is
            // already taken: the user picks another one.
            store::Error::NewerSchema { .. }
            | store::Error::OldFormat { .. }
            | store::Error::NewerFormat { .. }
            | store::Error::NewerRelease { .. }
            | store::Error::EarlierTestBuild
            | store::Error::ForeignCode(_)
            | store::Error::DamagedCatalog(_)
            | store::Error::AlteredSchema
            | store::Error::BackupExists(_)
            | store::Error::Refused(_) => Error::Business(e.to_string()),
            store::Error::Sqlite(e) => e.into(),
            store::Error::Migration { ref source, .. } if store::is_busy(source) => {
                Error::busy(BusyKind::Upgrading)
            }
            // A migration of a module refused by the guard of the tables: the text of the guard.
            store::Error::Migration { ref id, ref source } => {
                match crate::platform::write_guard::refusal(source) {
                    Some(r) => Error::Internal(format!("Помилка міграції «{id}»: {}", r.text)),
                    None => Error::Internal(e.to_string()),
                }
            }
            store::Error::DuplicateMigration(_)
            | store::Error::UndeclaredSchemaChange { .. }
            | store::Error::Io(_) => Error::Internal(e.to_string()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Internal(format!("помилка JSON: {e}"))
    }
}

impl From<KernelError> for Error {
    fn from(e: KernelError) -> Self {
        Error::validation(e.to_string())
    }
}

/// The Ukrainian text of a parameter deserialization error (`serde_json` reports in English), from
/// the kit's only translation ([`rpc_kit::shape::serde_error_text`]), which object params read by
/// their types use too.
pub fn invalid_params_text(e: &serde_json::Error) -> String {
    rpc_kit::shape::serde_error_text(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_of_a_draft_is_no_value_and_a_failure_stays_an_error() {
        assert_eq!(unless_refused(Ok(7)), Ok(Some(7)));
        for refusal in [
            Error::validation("поле не заповнено"),
            Error::business("курсу на дату немає"),
            Error::not_found("currency", "USD", "Валюту не знайдено"),
        ] {
            assert_eq!(unless_refused::<i32>(Err(refusal)), Ok(None));
        }
        for failure in [
            Error::internal("disk I/O error"),
            Error::Fatal("database disk image is malformed".into()),
            Error::busy(BusyKind::GaveWay),
            Error::Damaged {
                document: None,
                messages: Vec::new(),
            },
        ] {
            assert_eq!(
                unless_refused::<i32>(Err(failure.clone())),
                Err(failure.clone())
            );
        }
    }

    #[test]
    fn codes_follow_the_contract() {
        assert_eq!(Error::validation("x").code(), 1001);
        let d = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
        assert_eq!(
            Error::PeriodLocked {
                date: d,
                lock_date: d,
                by: None,
                hint: None
            }
            .code(),
            1002
        );
        assert_eq!(
            Error::InsufficientStock {
                register: "stock".into(),
                register_label: "Склад".into(),
                shortages: vec![]
            }
            .code(),
            1003
        );
        assert_eq!(Error::not_found("document", "1", "x").code(), 1004);
        assert_eq!(Error::conflict("x").code(), 1005);
        assert_eq!(Error::business("x").code(), 1006);
        // A database of a newer version is for the user to resolve, not an internal error.
        let newer: Error = store::Error::NewerSchema {
            unknown: vec!["x_9999".into()],
        }
        .into();
        assert_eq!(newer.code(), 1006);
        // A database of a newer format epoch: the same, with the epoch in the text.
        let newer_format: Error = store::Error::NewerFormat { epoch: 9 }.into();
        assert_eq!(newer_format.code(), 1006);
        assert!(
            newer_format
                .to_string()
                .contains("Базу створено новішою версією програми (формат 9"),
            "{newer_format}"
        );
        // A database of an earlier test build of the epoch: text for the user, with no cause in it.
        let earlier: Error = store::Error::EarlierTestBuild.into();
        assert_eq!(earlier.code(), 1006);
        assert!(
            earlier
                .to_string()
                .starts_with("Базу створено попередньою тестовою версією програми"),
            "{earlier}"
        );
        // A taken backup name: the user picks another one; I/O errors stay internal.
        let taken: Error = store::Error::BackupExists("copy.db".into()).into();
        assert_eq!(taken.code(), 1006);
        assert!(taken.to_string().contains("змініть назву"), "{taken}");
        let io: Error = store::Error::Io(std::io::Error::other("disk")).into();
        assert_eq!(io.code(), -32603);
        assert_eq!(Error::InvalidParams("x".into()).code(), -32602);
        assert_eq!(Error::MethodNotFound("x".into()).code(), -32601);
        assert_eq!(Error::internal("x").code(), -32603);
        assert_eq!(Error::busy(BusyKind::Busy).code(), 1009);
    }

    #[test]
    fn a_held_lock_is_1009_busy_not_an_internal_error() {
        let busy = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        );
        let e: Error = busy.into();
        assert_eq!(e.code(), 1009);
        assert_eq!(
            e.to_string(),
            "База зайнята іншою операцією. Спробуйте ще раз"
        );
        assert_eq!(e.data(), json!({"kind": "BUSY", "retryAfterMs": 1000}));
        // A stale snapshot looks the same to the client.
        for code in [
            rusqlite::ffi::SQLITE_BUSY_SNAPSHOT,
            rusqlite::ffi::SQLITE_BUSY_TIMEOUT,
        ] {
            let e: Error =
                rusqlite::Error::SqliteFailure(rusqlite::ffi::Error::new(code), None).into();
            assert_eq!(e.kind(), "BUSY", "{code}");
        }
        // A locked table without a shared cache is a defect inside one connection: a repeat does
        // not cure it.
        let locked: Error = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_LOCKED),
            None,
        )
        .into();
        assert_eq!(locked.code(), -32603);
        // The UNIQUE index of the numbers is the accountant's message on the field.
        let unique = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE),
            Some(NUMBER_TAKEN.into()),
        );
        let e: Error = unique.into();
        assert_eq!(e.code(), 1001);
        assert_eq!(e.data()["messages"][0]["field"], "number");
        // Through the storage layer too.
        let e: Error = store::Error::Sqlite(rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            None,
        ))
        .into();
        assert_eq!(e.code(), 1009);
        let up = e.while_upgrading();
        assert_eq!(
            up.data(),
            json!({"kind": "UPGRADING", "retryAfterMs": 3000})
        );
        assert!(up.to_string().contains("База оновлюється"), "{up}");
        // other failures stay unchanged
        assert_eq!(Error::internal("x").while_upgrading().code(), -32603);
    }

    #[test]
    fn parameter_errors_are_translated() {
        #[derive(Debug, serde::Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        #[expect(
            dead_code,
            reason = "the fields are read only by the derive (the test checks the error texts)"
        )]
        struct P {
            org: String,
            method: Method,
            #[serde(default)]
            count: Option<i32>,
            #[serde(default)]
            date: Option<NaiveDate>,
            #[serde(default)]
            id: Option<uuid::Uuid>,
        }
        #[derive(Debug, serde::Deserialize)]
        #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
        enum Method {
            Fifo,
            Average,
        }
        let text = |v: Value| invalid_params_text(&serde_json::from_value::<P>(v).unwrap_err());
        assert_eq!(
            text(json!({"method": "FIFO"})),
            "не заповнено параметр «org»"
        );
        assert_eq!(
            text(json!({"org": "o", "method": "lifo"})),
            "недопустиме значення «lifo» (допустимі: FIFO, AVERAGE)"
        );
        assert_eq!(
            text(json!({"org": "o", "method": "FIFO", "extra": 1})),
            "невідомий параметр «extra»"
        );
        assert_eq!(
            text(json!({"org": 5, "method": "FIFO"})),
            "некоректний тип значення (очікується рядок)"
        );
        assert_eq!(
            text(json!({"org": "o", "method": "FIFO", "count": "x"})),
            "некоректний тип значення (очікується ціле число)"
        );
        assert_eq!(
            text(json!({"org": "o", "method": "FIFO", "date": "31.12.2026"})),
            "некоректна дата (очікується РРРР-ММ-ДД)"
        );
        assert_eq!(
            text(json!({"org": "o", "method": "FIFO", "id": "abc"})),
            "некоректний ідентифікатор"
        );
    }

    #[test]
    fn messages_are_human_readable() {
        let e = Error::Validation {
            messages: vec![FieldError::new("a", "Перше"), FieldError::new("b", "Друге")],
        };
        assert_eq!(e.to_string(), "Перше; Друге");
        assert_eq!(
            e.data(),
            json!({"kind":"VALIDATION","messages":[
                {"field":"a","message":"Перше","code":"BUSINESS_RULE","rule":null,"params":null,"pointer":"/a"},
                {"field":"b","message":"Друге","code":"BUSINESS_RULE","rule":null,"params":null,"pointer":"/b"}
            ]})
        );
        let d = NaiveDate::from_ymd_opt(2026, 3, 15).unwrap();
        let l = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
        assert_eq!(
            Error::PeriodLocked {
                date: d,
                lock_date: l,
                by: None,
                hint: None
            }
            .to_string(),
            "Період закрито: дата заборони змін 31.03.2026. Документи з датою 15.03.2026 змінювати не можна"
        );
        assert_eq!(
            Error::MethodNotFound("x.y".into()).to_string(),
            "Метод «x.y» не знайдено"
        );
    }

    /// The engine's `kind()` matches what the kit puts in `data.kind` for the general and protocol
    /// codes; every engine code is a number in the `rpc-kit` table with its owner.
    #[test]
    fn the_wire_form_comes_from_the_kit() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
        let errors = [
            Error::validation("x"),
            Error::PeriodLocked {
                date: d,
                lock_date: d,
                by: None,
                hint: None,
            },
            Error::InsufficientStock {
                register: "stock".into(),
                register_label: "Склад".into(),
                shortages: vec![],
            },
            Error::not_found("document", "1", "x"),
            Error::conflict("x"),
            Error::business("x"),
            Error::InvalidParams("x".into()),
            Error::MethodNotFound("x".into()),
            Error::internal("x"),
            Error::Integrity { violations: vec![] },
            Error::auth(AuthErrorKind::NotLoggedIn, "x"),
            Error::busy(BusyKind::Busy),
        ];
        for e in &errors {
            assert_eq!(e.data()["kind"], e.kind(), "{e:?}");
            let owner = rpc_kit::owner_of(e.code());
            let books = matches!(e.code(), 1002 | 1003 | 1008);
            let expected = if books {
                rpc_kit::Owner::Application
            } else if e.code() < 0 {
                rpc_kit::Owner::Protocol
            } else {
                rpc_kit::Owner::Kit
            };
            assert_eq!(owner, Some(expected), "{e:?}");
            assert_eq!(rpc_kit::ToWire::to_wire(e).message(), e.to_string());
        }
        assert_eq!(
            Error::InvalidParams("x".into()).to_string(),
            "Некоректні параметри: x"
        );
        assert_eq!(Error::internal("x").to_string(), "Внутрішня помилка: x");
        // The extra data of 1007 keeps its keys, with the kind added after them.
        let forbidden = Error::Auth {
            kind: AuthErrorKind::Forbidden,
            message: "x".into(),
            data: Some(json!({"method": "m", "reason": "LOCAL_ONLY"})),
        };
        assert_eq!(
            forbidden.data().to_string(),
            r#"{"method":"m","reason":"LOCAL_ONLY","kind":"FORBIDDEN"}"#
        );
        let hinted = Error::PeriodLocked {
            date: d,
            lock_date: d,
            by: Some("Анна".into()),
            hint: Some("h".into()),
        };
        assert_eq!(
            hinted.data().to_string(),
            r#"{"kind":"PERIOD_LOCKED","date":"2026-03-31","lockDate":"2026-03-31","lockedBy":"Анна","hint":"h"}"#
        );
    }

    #[test]
    fn field_prefix() {
        let e = Error::field("qty", "Погано").with_field_prefix("goods[1]");
        assert_eq!(
            e,
            Error::Validation {
                messages: vec![FieldError::new("goods[1].qty", "Погано")]
            }
        );
        assert!(Error::check(vec![]).is_ok());
    }

    #[test]
    fn pointers_of_forms() {
        let doc = PointerForm::Document;
        assert_eq!(doc.pointer(""), "");
        assert_eq!(doc.pointer("counterparty"), "/header/counterparty");
        assert_eq!(doc.pointer("goods[2].qty"), "/tables/goods/2/qty");
        assert_eq!(doc.pointer("date"), "/date");
        assert_eq!(doc.pointer("header.x"), "/header/x");
        let params = PointerForm::Params;
        assert_eq!(params.pointer("codes[0].kind"), "/codes/0/kind");
        assert_eq!(
            params.pointer("data.children[1].name"),
            "/data/children/1/name"
        );
        assert_eq!(params.pointer("a/b~c"), "/a~1b~0c");
        assert_eq!(
            PointerForm::of("doc.save", &json!({"doc": {"type": "x"}})),
            PointerForm::Document
        );
        assert_eq!(
            PointerForm::of("doc.post", &json!({"id": "x"})),
            PointerForm::Document
        );
        assert_eq!(
            PointerForm::of("doc.list", &json!({"from": "x"})),
            PointerForm::Params
        );
        let e = Error::field("goods[0].qty", "Погано")
            .with_pointers(PointerForm::Document)
            .data();
        assert_eq!(e["messages"][0]["pointer"], "/tables/goods/0/qty");
        assert_eq!(e["messages"][0]["code"], BUSINESS_RULE);
    }
}
