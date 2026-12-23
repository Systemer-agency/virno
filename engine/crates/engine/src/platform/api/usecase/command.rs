//! Methods that write: [`Command`], [`Job`](super::Job), [`Admin`].
//!
//! **A [`Command`] writes.** Its effect is a required constant whose type has no «nothing» variant
//! ([`WriteEffect`]), so a command that writes nothing does not compile: such a method is a
//! [`super::Query`]. A command runs on the database writer, in the transaction of the call.
//!
//! **Its answer comes as a receipt and a response**. Under the writer, `execute` returns a
//! [`CommandReceipt`], built from a closed set of small types (identifiers, a version, a number, a
//! count, notices about the fields the call filled itself, a [`Secret`]). [`Command::respond`]
//! builds the full response (a document with the states of its fields, warnings, actions) on a
//! reader snapshot **after the commit**, when the writer is free. For a `requestId` the seal keeps
//! the receipt; a repeat passes the kept receipt to `respond` again, over the current state. A
//! receipt with a [`Secret`] is never kept: the database holds only the hash of a token, so a
//! repeat of such a call is rejected.
//!
//! **A long write is a [`Job`](super::Job)**: steps with a cursor, each a short transaction with
//! its own [`Hold`]. **A method over the database as a whole is an [`Admin`]**: it works on the
//! database file under an exclusive lease.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::job::Hold;
use super::{
    API_BASELINE, Access, AgentPolicy, Audience, AuditPolicy, Consent, Effect, ErrorCode,
    OutputSchema, Paging, Secret, Stability, Validate, Workflow,
};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::api::interactive::InteractiveReads;

/// What a [`Command`] changes (`x-effect`): [`Effect`] without «nothing», because a method that
/// changes nothing is a [`super::Query`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WriteEffect {
    /// Interface settings, drafts of a wizard.
    Preferences,
    /// Catalogs, drafts of documents, legislation parameters, the policy.
    Data,
    /// Entries of the general ledger and register movements (posting, closing).
    Ledger,
    /// Submissions, the register of tax invoices, approved statements.
    Reporting,
    /// Users, roles, sessions, agent tokens ([`Effect::Access`]).
    Access,
    /// The database or the server as a whole ([`Effect::Admin`]; `x-kind: ADMIN`).
    Admin,
    /// An action outside the program (a GitHub issue, the file manager).
    External,
}

impl WriteEffect {
    /// The effect as published (`x-effect`).
    pub const fn effect(self) -> Effect {
        match self {
            WriteEffect::Preferences => Effect::Preferences,
            WriteEffect::Data => Effect::Data,
            WriteEffect::Ledger => Effect::Ledger,
            WriteEffect::Reporting => Effect::Reporting,
            WriteEffect::Access => Effect::Access,
            WriteEffect::Admin => Effect::Admin,
            WriteEffect::External => Effect::External,
        }
    }
}

/// Who may call a [`Command`] with `dryRun: true` (`x-dryRun`). A dry run executes the same command
/// and rolls it back; its response carries the entries the command would post.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DryRun {
    /// No dry run: `dryRun: true` is 1001 on the field.
    #[default]
    Never,
    /// A person (and an agent token that may write).
    Person,
    /// Also a read-only agent token. Only a closed list of core methods allows this (saving and
    /// posting a document); the build rejects it elsewhere (`access::dry_run_findings`, D05).
    ReadToken,
}

#[doc(hidden)]
pub mod receipt_seal {
    /// Only the engine defines the leaf receipts; a composite receipt can be made only with
    /// [`crate::receipt!`], which checks that every field is a receipt.
    pub trait Sealed {}
}

/// The receipt of a [`Command`] (module docs): what the call wrote, as a closed set of small types
/// ([`kernel::Id`], a version or a count (`i64`, `u64`, `u32`, `usize`), `bool`, `()`,
/// [`kernel::Period`], a date, an amount or a rate that the write computed or replaced
/// ([`kernel::Amount`], [`kernel::Rate`]), [`DocNumber`], [`Code`], [`Notices`], [`Messages`],
/// [`Secret`], and `Option` and `Vec` of them) and structures of them made by [`crate::receipt!`].
/// The trait is sealed: a text, a JSON value or a document is not a receipt (`engine-seal`:
/// `command_output_not_receipt`).
pub trait CommandReceipt: Serialize + DeserializeOwned + receipt_seal::Sealed {
    /// Whether the receipt holds a [`Secret`]; such a receipt is never kept for a repeat of its
    /// `requestId`.
    const SECRET: bool = false;
    /// The type of the receipt in the closed set ([`RECEIPT_KINDS`], `x-receipt`).
    const KIND: &'static str;
}

/// The types of command receipts (`x-receipt`), each with a short Ukrainian explanation for
/// `rpc.discover`. `FILE` is the file a query returns ([`super::Receipt::File`]).
pub const RECEIPT_KINDS: &[(&str, &str)] = &[
    ("NONE", "Порожня квитанція: зміну виконано"),
    ("FLAG", "Так або ні: чи змінилося щось"),
    ("NUMBER", "Число: версія, кількість змінених записів"),
    ("ID", "Ідентифікатор створеного чи зміненого об'єкта"),
    ("PERIOD", "Період, якого стосувалася зміна"),
    ("DATE", "Дата, яку встановила зміна"),
    ("AMOUNT", "Сума, яку обчислила чи замінила зміна"),
    ("RATE", "Ставка чи курс, які встановила зміна"),
    ("DOC_NUMBER", "Номер документа чи об'єкта"),
    (
        "CODE",
        "Короткий код: валюта, звіт, тип документа, токен агента",
    ),
    (
        "NOTICES",
        "Примітки до полів, які виклик заповнив сам, і попередження проведення",
    ),
    (
        "MESSAGES",
        "Помилки й причини, з яких виклик не виконав частину роботи (пропущений рядок файла, неперепроведений документ), пояснення обчисленого значення",
    ),
    // Not `SECRET`: the bug report and assistant tests (`bug_report`, `mcp`) forbid that word
    // anywhere in what a caller sees, because there it marks a leaked token.
    (
        "CREDENTIAL",
        "Секрет, що видається один раз (пароль, токен); повтор виклику не поверне його",
    ),
    ("LIST", "Перелік квитанцій"),
    ("RECORD", "Кілька полів-квитанцій (опис — у result)"),
    (
        "FILE",
        "Файл (друкована форма, звіт у PDF чи XLSX); вивантаження персональних даних записується в журнал",
    ),
];

macro_rules! leaf_receipts {
    ($($t:ty => $kind:literal),* $(,)?) => {$(
        impl receipt_seal::Sealed for $t {}
        impl CommandReceipt for $t {
            const KIND: &'static str = $kind;
        }
    )*};
}

leaf_receipts!(
    () => "NONE",
    bool => "FLAG",
    i64 => "NUMBER",
    u64 => "NUMBER",
    u32 => "NUMBER",
    usize => "NUMBER",
    kernel::Id => "ID",
    kernel::Period => "PERIOD",
    kernel::Amount => "AMOUNT",
    kernel::Rate => "RATE",
    chrono::NaiveDate => "DATE",
    DocNumber => "DOC_NUMBER",
    Code => "CODE",
    Notices => "NOTICES",
    Messages => "MESSAGES",
    // What `referenceData.apply` did with every set.
    crate::platform::reference::ApplyReport => "RECORD",
);

impl<T: CommandReceipt> receipt_seal::Sealed for Option<T> {}
impl<T: CommandReceipt> CommandReceipt for Option<T> {
    const SECRET: bool = T::SECRET;
    const KIND: &'static str = T::KIND;
}

impl<T: CommandReceipt> receipt_seal::Sealed for Vec<T> {}
impl<T: CommandReceipt> CommandReceipt for Vec<T> {
    const SECRET: bool = T::SECRET;
    const KIND: &'static str = "LIST";
}

impl<T: Serialize + DeserializeOwned> receipt_seal::Sealed for Secret<T> {}
impl<T: Serialize + DeserializeOwned> CommandReceipt for Secret<T> {
    const SECRET: bool = true;
    const KIND: &'static str = "CREDENTIAL";
}

/// A document or object number in a receipt («РН-000012»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct DocNumber(pub String);

/// A short code in a receipt that is not an id: the public id of an agent token (`agt_…`), a
/// currency, a report, a document type, a series of norms, a draft key. It is a code, not free
/// text: 1–64 characters of ASCII letters, digits and `_ . - :`, checked by the constructor and
/// when a kept receipt is read back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct Code(String);

impl Code {
    /// The most characters of a code.
    pub const MAX: usize = 64;

    /// The code `text`; an error when it is not one (module docs of [`Code`]).
    pub fn new(text: impl Into<String>) -> Result<Code> {
        let text = text.into();
        let ok = !text.is_empty()
            && text.len() <= Code::MAX
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b':'));
        if ok {
            Ok(Code(text))
        } else {
            Err(crate::error::Error::internal(format!(
                "«{text}» не є кодом квитанції (ASCII, без пробілів, до {} символів)",
                Code::MAX
            )))
        }
    }

    /// The code as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl<'de> serde::Deserialize<'de> for Code {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Code, D::Error> {
        let text = String::deserialize(d)?;
        Code::new(text).map_err(serde::de::Error::custom)
    }
}

/// The notices of a receipt: the fields the call filled itself (`choiceNotices`: «Основний
/// договір») and the warnings of a posting that read other documents, which the response cannot
/// compute again after the commit. They are kept with the receipt of a `requestId`.
///
/// They are made only from catalogue notices: from [`crate::notice::Notices`], a
/// [`crate::notice::Notice`] or an iterator of them. The field is private, so a text without a code
/// cannot reach the accountant through a receipt (`engine-seal`: `receipt_notices_by_hand`). A
/// command's errors and the reasons it skipped a row are [`Messages`], not warnings. A stored
/// receipt is read back the way [`crate::notice::Notices`] are: a notice without a code, or with a
/// code that no registered catalogue declares, is rejected. A receipt stored in an older form could
/// exist only in a database of an older build (a database of an older epoch is rejected, not
/// converted, and the receipt of a `requestId` lives 7 days), so no older format is read.
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Notices(crate::notice::Notices);

impl Notices {
    /// Notices the core already made of [`crate::notice::Notice`]s and kept as messages (the
    /// fields a save filled, the warnings of a posting or of a card): only the core makes them
    /// ([`crate::notice::Notices`]).
    pub(crate) fn made(list: Vec<crate::error::FieldError>) -> Notices {
        Notices(crate::notice::Notices::made(list))
    }

    /// The notices, to read them or to put them into an answer.
    pub fn notices(&self) -> &crate::notice::Notices {
        &self.0
    }

    /// The notices, taken out of the receipt.
    pub fn into_notices(self) -> crate::notice::Notices {
        self.0
    }
}

impl std::ops::Deref for Notices {
    type Target = crate::notice::Notices;
    fn deref(&self) -> &crate::notice::Notices {
        &self.0
    }
}

impl From<crate::notice::Notices> for Notices {
    fn from(n: crate::notice::Notices) -> Self {
        Notices(n)
    }
}

impl From<crate::notice::Notice> for Notices {
    fn from(n: crate::notice::Notice) -> Self {
        Notices(n.into())
    }
}

impl FromIterator<crate::notice::Notice> for Notices {
    fn from_iter<I: IntoIterator<Item = crate::notice::Notice>>(ns: I) -> Self {
        Notices(ns.into_iter().collect())
    }
}

/// The messages of a receipt that are not warnings: a command's errors, the reasons it left part of
/// its work undone (a row of a file it skipped, a document it could not post again, why a month
/// stayed open) and the explanation of a value it computed, each `{field, message, params}` like
/// the errors of the input. An error is not a catalogue notice (the catalogue covers warnings, and
/// a validation error is not one either), so it has its own type; a receipt's warning is
/// [`Notices`], made only from catalogue notices.
#[derive(Debug, Clone, Default, PartialEq, Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Messages(Vec<crate::error::FieldError>);

impl Messages {
    /// The messages `list`.
    pub fn new(list: Vec<crate::error::FieldError>) -> Messages {
        Messages(list)
    }

    /// No message.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The number of messages.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// The messages, in order.
    pub fn iter(&self) -> std::slice::Iter<'_, crate::error::FieldError> {
        self.0.iter()
    }

    /// The messages, taken out of the receipt.
    pub fn into_vec(self) -> Vec<crate::error::FieldError> {
        self.0
    }
}

impl FromIterator<crate::error::FieldError> for Messages {
    fn from_iter<I: IntoIterator<Item = crate::error::FieldError>>(it: I) -> Self {
        Messages(it.into_iter().collect())
    }
}

impl<'a> IntoIterator for &'a Messages {
    type Item = &'a crate::error::FieldError;
    type IntoIter = std::slice::Iter<'a, crate::error::FieldError>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

/// A composite receipt: a structure whose every field is a [`CommandReceipt`] (checked at compile
/// time), serialized in camelCase.
///
/// ```
/// engine::receipt! {
///     /// What `doc.save` wrote.
///     pub struct Saved {
///         pub id: engine::kernel::Id,
///         pub version: i64,
///         pub notices: engine::usecase::Notices,
///     }
/// }
/// ```
#[macro_export]
macro_rules! receipt {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident {
            $( $(#[$fmeta:meta])* $fvis:vis $field:ident : $ty:ty ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug,
            Clone,
            $crate::usecase::receipt_serde::Serialize,
            $crate::usecase::receipt_serde::Deserialize,
        )]
        #[serde(rename_all = "camelCase", crate = "engine::usecase::receipt_serde")]
        $vis struct $name {
            $( $(#[$fmeta])* $fvis $field : $ty ),*
        }

        impl $crate::usecase::receipt_seal::Sealed for $name {}

        impl $crate::usecase::CommandReceipt for $name {
            const SECRET: bool = false $( || <$ty as $crate::usecase::CommandReceipt>::SECRET )*;
            // A structure that holds a secret counts as a secret given once
            // (`user.agentToken.create`): the caller learns from `x-receipt` that a repeat will not
            // return it again.
            const KIND: &'static str = if <Self as $crate::usecase::CommandReceipt>::SECRET {
                "CREDENTIAL"
            } else {
                "RECORD"
            };
        }
    };
}

/// A deserialization of a [`Secret`] always fails: a receipt with a secret is never kept, so it is
/// never read back (module docs).
impl<'de, T> serde::Deserialize<'de> for Secret<T> {
    fn deserialize<D: serde::Deserializer<'de>>(
        _deserializer: D,
    ) -> std::result::Result<Self, D::Error> {
        Err(serde::de::Error::custom(
            "секрет не зберігається для повтору виклику",
        ))
    }
}

/// A method that changes data (module docs).
pub trait Command: Send + Sync + 'static {
    /// The JSON-RPC method, `<prefix>[.<entity>].<verb>` in camelCase.
    const NAME: &'static str;
    /// One Ukrainian sentence of what the method does (OpenRPC `summary`): no params, no
    /// `→ result`, at most 120 characters, no full stop (`descriptions_are_summaries`).
    const DESCRIPTION: &'static str;
    /// Markdown details (OpenRPC `description`): norms (ст., п.), limits, the mark «**(перевірити)**».
    const DETAILS: &'static str = "";
    /// The access the method needs, required.
    const ACCESS: Access;
    /// Whether an agent token may call the method ([`AgentPolicy`], `x-agent`).
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    /// What the method changes (`x-effect`), required: a command without an effect does not
    /// compile (`engine-seal`: `command_without_effect`).
    const EFFECT: WriteEffect;
    /// How long a call may hold the database writer ([`Hold`], `x-hold`). A user's call gets
    /// [`Hold::Click`]; closing a month gets [`Hold::Long`] (a closed list of the core:
    /// [`super::LongHold`] has no constructor outside the engine, `engine-seal`:
    /// `long_hold_in_module`). [`Hold::Step`] is only for a step of a [`Job`](super::Job): a
    /// command with it does not build (a compile-time assert: `cargo build` rejects it,
    /// `cargo check` does not evaluate it). A call over the budget of its class is logged by the
    /// server as a warning and counted in `/health` (`crate::platform::steps::holds`).
    const HOLD: Hold = Hold::Click;
    /// Who may run it with `dryRun: true` (`x-dryRun`).
    const DRY_RUN: DryRun = DryRun::Never;
    /// Labels of the input fields for validation messages.
    const LABELS: &'static [(&'static str, &'static str)] = &[];
    /// Hints of the params when the label is not enough.
    const HINTS: &'static [(&'static str, &'static str)] = &[];
    /// Who the method is for (`x-audience`).
    const AUDIENCE: Audience = Audience::Public;
    /// How settled the method is (`x-stability`).
    const STABILITY: Stability = Stability::Stable;
    /// The version since which the method has this name (`x-since`).
    const SINCE: &'static str = API_BASELINE;
    /// Where the method fits in a business flow (`x-workflow`).
    const WORKFLOW: Workflow = Workflow::NONE;
    /// How the method pages its result (`x-paging`).
    const PAGING: Option<Paging> = None;
    /// The title template for a long call.
    const TITLE: Option<&'static str> = None;
    /// The calculation rules whose numbers the method computes (`x-calcRules`).
    const RULES: &'static [&'static str] = &[];
    /// The journal of changes: [`AuditPolicy::Auto`] unless the method only writes drafts or
    /// interface settings.
    const AUDIT: AuditPolicy = AuditPolicy::Auto;
    /// The group of the operation in the journal; `None` derives it from the method name.
    const AUDIT_KIND: Option<crate::audit::AuditKind> = None;
    /// A method that uploads files in its param `files`: what the journal keeps of its params.
    const AUDIT_FILES: Option<(&'static [&'static str], &'static str)> = None;
    /// The errors the method returns besides the global ones.
    const ERRORS: &'static [ErrorCode] = &[];
    /// What the user is asked before the call ([`Consent`]): a question (`x-confirmText`) for an
    /// action that can be undone the ordinary way, and the question plus the reason
    /// (`x-irreversible`) for one that cannot.
    const CONSENT: Consent = Consent::None;
    /// Set when the method has no screen and is only for agents and integrations; the Ukrainian
    /// text says why (`x-apiOnly`). A writing method with the audience [`Audience::Public`] must be
    /// a command of the metadata, be called by a screen of the client or declare this. The golden
    /// test `usecases_have_targets` enforces it with no list of exceptions, and also fails a method
    /// that declares this but has a screen.
    const API_ONLY: Option<&'static str> = None;
    /// Paths of the secret params (such as a password the caller supplies).
    const SECRET_PARAMS: &'static [&'static str] = &[];
    /// The message that rejects a repeat of a call whose receipt holds a [`Secret`] (1005).
    const SECRET_REPEAT: &'static str =
        "Секрет уже видано цим запитом; повторіть дію з новим requestId";
    type Input: Validate;
    /// The receipt (module docs).
    type Output: CommandReceipt;

    /// The write, in the transaction of the call under the writer.
    fn execute(&self, input: Self::Input, ctx: &mut WriteCtx<'_>) -> Result<Self::Output>;

    /// Builds the full response of the call from its receipt, reading a snapshot after the commit
    /// (and again for a repeat of its `requestId`, over the current state). By default it returns
    /// the receipt itself.
    fn respond(&self, done: &Self::Output, ctx: &dyn InteractiveReads) -> Result<Value> {
        let _ = ctx;
        Ok(serde_json::to_value(done)?)
    }

    /// The tables of the result for `rpc.discover`.
    fn output() -> Option<OutputSchema> {
        None
    }

    /// The JSON Schema of the result (of [`Command::respond`]).
    fn result_schema() -> Option<Value> {
        None
    }

    /// The Ukrainian title of the operation in the journal; with `None` it is derived from the
    /// records.
    fn audit_title(&self, _input: &Self::Input) -> Option<String> {
        None
    }
}

/// The context of an operation on the whole database under an exclusive lease (recreating it,
/// replacing it from a copy). It gives the database connection outside the transaction of a call.
pub struct AdminCtx<'a> {
    pub(crate) app: &'a crate::App,
    pub(crate) conn: &'a mut rusqlite::Connection,
    pub(crate) actor: &'a crate::Actor,
}

impl<'a> AdminCtx<'a> {
    /// The application.
    pub fn app(&self) -> &'a crate::App {
        self.app
    }

    /// Who makes the call.
    pub fn actor(&self) -> &'a crate::Actor {
        self.actor
    }

    /// The database connection, outside the transaction of a call (for the core's operations on the
    /// whole database).
    pub fn conn(&mut self) -> &mut rusqlite::Connection {
        self.conn
    }
}

/// A method that works on the whole database (module docs): `system.reset`.
pub trait Admin: Send + Sync + 'static {
    /// See [`Command::NAME`].
    const NAME: &'static str;
    /// See [`Command::DESCRIPTION`].
    const DESCRIPTION: &'static str;
    /// See [`Command::ACCESS`].
    const ACCESS: Access;
    /// See [`Command::CONSENT`].
    const CONSENT: Consent = Consent::None;
    type Input: Validate;
    type Output: CommandReceipt;
    fn execute(&self, input: Self::Input, ctx: &mut AdminCtx<'_>) -> Result<Self::Output>;
}
