//! The notice catalogue: every warning, rule error or remark that the program shows the accountant
//! is a bookkeeping rule with a code, the condition it fires on, the norm it comes from and the
//! action that fixes it (or the mark «інформаційне»). The accounting scenarios that prove it (one
//! where it fires and one where it does **not**) are not part of the declaration: the knowledge
//! base maps the code to them.
//!
//! * A module declares its codes once with [`crate::notices!`]: a closed enum in which every
//!   variant carries its [`NoticeSpec`]. The spec has no default and the macro writes an exhaustive
//!   `match`, so a code without a condition, a norm or an action does not compile.
//! * A [`Notice`] is made only from a catalogue code ([`Notice::new`]): its kind, and therefore its
//!   severity, comes from the catalogue, not from the place that emits it. It is `#[must_use]`.
//! * The module registers its catalogue (`m.notices::<MyNotice>()`); `App::build` checks every
//!   declaration (D17, [`crate::platform::declare`]): the code is in the module's namespace, the
//!   texts are in Ukrainian, and the action and the confirmation name an existing field, document,
//!   report, method or option. `notices.list` lists the catalogue.
//! * A notice reaches the accountant in the shape of the surface that shows it: a warning or error
//!   of a document or card ([`FieldError`] with the code), a closing diagnostic ([`Diagnostic`]) or
//!   a remark in a package of a tax form (`regforms::Filled::notice`). The shapes stay the same;
//!   the code and the kind come from the catalogue.
//!
//! **A notice that needs confirmation** ([`NoticeKind::Confirm`]) blocks the action until the
//! accountant confirms it. The catalogue adds no confirmation mechanism; it names the one the
//! action already has ([`Confirmation`]): a parameter of the action's method
//! (`regforms.export {confirmed: true}`) or a field of the object that the accountant ticks and
//! that is saved with it (`unitCodesConfirmed` of a sales row). D17 checks that the parameter or
//! field exists.
//!
//! A warning from a module that has not moved to a catalogue yet has no code and keeps its old
//! shape.

use serde::Serialize;

use crate::error::FieldError;
use crate::platform::closing::{Diagnostic, Link, Severity};

/// What a notice does to the action of the accountant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "NoticeKind")]
pub enum NoticeKind {
    /// Information: nothing to do; the action goes through.
    Info,
    /// A warning: the action passes, the notice names what to fix.
    Warning,
    /// A rule error: the action is rejected until the data is fixed.
    Error,
    /// A warning that blocks the action until the accountant confirms it ([`Confirmation`]): the
    /// data may be right (an old car with a VIN code of 13 characters; a return filed although the
    /// books say otherwise), but the program does not decide that on its own.
    Confirm {
        /// How the accountant confirms.
        confirmation: Confirmation,
    },
}

/// The kind of a notice without its data: the codes of [`NoticeKind`] (`INFO`, `WARNING`,
/// `ERROR`, `CONFIRM`), one declaration for the tag of its serialization and the filter of
/// `notices.list {kind}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum NoticeKindCode {
    #[value(code = "INFO")]
    Info,
    #[value(code = "WARNING")]
    Warning,
    #[value(code = "ERROR")]
    Error,
    #[value(code = "CONFIRM")]
    Confirm,
}

impl NoticeKind {
    /// The kind without its data.
    pub const fn kind_code(self) -> NoticeKindCode {
        match self {
            NoticeKind::Info => NoticeKindCode::Info,
            NoticeKind::Warning => NoticeKindCode::Warning,
            NoticeKind::Error => NoticeKindCode::Error,
            NoticeKind::Confirm { .. } => NoticeKindCode::Confirm,
        }
    }

    /// The API code (`INFO`, `WARNING`, `ERROR`, `CONFIRM`).
    pub const fn code(self) -> &'static str {
        self.kind_code().code()
    }

    /// The severity of the notice where it is shown: a notice to confirm is a warning (the data
    /// may be right) that refuses the action ([`NoticeKind::refuses`]).
    pub const fn severity(self) -> Severity {
        match self {
            NoticeKind::Info => Severity::Info,
            NoticeKind::Warning | NoticeKind::Confirm { .. } => Severity::Warning,
            NoticeKind::Error => Severity::Error,
        }
    }

    /// Whether the notice refuses the action (an error, or a notice not confirmed yet).
    pub const fn refuses(self) -> bool {
        matches!(self, NoticeKind::Error | NoticeKind::Confirm { .. })
    }

    /// The confirmation of a [`NoticeKind::Confirm`].
    pub const fn confirmation(self) -> Option<Confirmation> {
        match self {
            NoticeKind::Confirm { confirmation } => Some(confirmation),
            NoticeKind::Info | NoticeKind::Warning | NoticeKind::Error => None,
        }
    }
}

/// How the accountant confirms a [`NoticeKind::Confirm`]: names the mechanism the action already
/// has, not a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "via", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "NoticeConfirmation")]
pub enum Confirmation {
    /// A parameter of the action's method, for this call only: `regforms.export` with
    /// `confirmed: true`. D17: the method is registered and its input has the parameter.
    Param {
        method: &'static str,
        param: &'static str,
    },
    /// A field of the document or card that the accountant ticks; it is saved with the object
    /// (`trade.sales_invoice`, `goods.unitCodesConfirmed`). `field` is a header field or
    /// `<table>.<field>`. D17: the type is registered and has the field.
    Field {
        object: &'static str,
        field: &'static str,
    },
}

/// The norm a notice comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "NoticeNorm")]
pub enum NoticeNorm {
    /// A legal norm: the act and the article. `verified: false` means not yet checked against the
    /// primary source (**(unverified)**); the accountant sees «норму ще звіряємо» (no service marks
    /// in the texts).
    Law {
        act: &'static str,
        article: &'static str,
        verified: bool,
    },
    /// The program's interpretation where the law leaves the question open; it has no separate act
    /// or article. The code does not state what it rests on: the explanations of another edition
    /// name it (`Explanations::reading_basis`).
    Reading,
    /// A program notice rather than a legal one: a state of the database or of the program (a
    /// document to repost, a card saved before a check). `reason` says why the accountant needs it.
    Program { reason: &'static str },
}

impl NoticeNorm {
    /// A legal norm not yet checked against the primary source.
    pub const fn law(act: &'static str, article: &'static str) -> Self {
        NoticeNorm::Law {
            act,
            article,
            verified: false,
        }
    }

    /// A legal norm checked against the primary source.
    pub const fn verified(act: &'static str, article: &'static str) -> Self {
        NoticeNorm::Law {
            act,
            article,
            verified: true,
        }
    }

    /// The norm as the accountant reads it: «ПКУ пп. «е» п. 201.1», with «(норму ще звіряємо)» if
    /// not verified; empty for a reading (the code does not state what it rests on).
    pub fn citation(self) -> String {
        match self {
            NoticeNorm::Law {
                act,
                article,
                verified,
            } => {
                let mark = if verified {
                    ""
                } else {
                    " (норму ще звіряємо)"
                };
                format!("{act} {article}{mark}")
            }
            NoticeNorm::Reading | NoticeNorm::Program { .. } => String::new(),
        }
    }
}

/// Where the action that fixes a notice is in the interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "target", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "NoticeFixTarget")]
pub enum FixTarget {
    /// A field of a document or card (`organization`, `koatuu`; a column: `goods.unitCodes`).
    Field {
        object: &'static str,
        field: &'static str,
    },
    /// A new document of the type.
    Document { object: &'static str },
    /// A new document of a type with the capability (`meta.documentTypes[].capabilities`,
    /// `engine::caps::Cap`), that is, a document of another module. The module that owns the type
    /// contributes it by declaring the capability, so a catalogue never names another module's type
    /// (which would couple the modules).
    DocumentWith { capability: &'static str },
    /// A field of the documents with the capability, either their own or added by an extension on
    /// the capability (`ByCap<…>`).
    FieldWith {
        capability: &'static str,
        field: &'static str,
    },
    /// A card of the catalog.
    Catalog { object: &'static str },
    /// A report.
    Report { code: &'static str },
    /// An interface action: an RPC method (`closing.run`, `doc.repost`).
    Method { method: &'static str },
    /// An accounting policy option: `<section>.<name>`, or just the name for a core option.
    Policy { option: &'static str },
}

/// What fixes a notice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "NoticeFix")]
pub enum Fix {
    /// «Інформаційне»: nothing to fix (only a [`NoticeKind::Info`]).
    Informational,
    /// An action the accountant can take: where ([`FixTarget`]) and how, in Ukrainian («Заповніть
    /// код за КОАТУУ в картці організації»).
    Action {
        #[serde(flatten)]
        target: FixTarget,
        how: &'static str,
    },
}

impl Fix {
    /// Fill in or change a field of a document or card (`goods.unitCodes` is a column).
    pub const fn field(object: &'static str, field: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Field { object, field },
            how,
        }
    }

    /// Make a document of the type.
    pub const fn document(object: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Document { object },
            how,
        }
    }

    /// Make a document of a type with the capability: a type of another module
    /// (`Cap::MoneyPayment(HolderKind::Bank).code()`), which its owner contributes by declaring
    /// the capability.
    pub const fn document_with(capability: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::DocumentWith { capability },
            how,
        }
    }

    /// Fill or change a field of the documents with the capability (a type of another module).
    pub const fn field_with(
        capability: &'static str,
        field: &'static str,
        how: &'static str,
    ) -> Self {
        Fix::Action {
            target: FixTarget::FieldWith { capability, field },
            how,
        }
    }

    /// Fill a card of the catalog.
    pub const fn catalog(object: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Catalog { object },
            how,
        }
    }

    /// Open a report.
    pub const fn report(code: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Report { code },
            how,
        }
    }

    /// Run an action of the interface.
    pub const fn method(method: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Method { method },
            how,
        }
    }

    /// Change an option of the accounting policy.
    pub const fn policy(option: &'static str, how: &'static str) -> Self {
        Fix::Action {
            target: FixTarget::Policy { option },
            how,
        }
    }

    /// The action as the API returns it with a message of a document or card (`FieldError::fix`):
    /// `{kind: ACTION, target, <object…>, how}`; `None` if informational. It is built field by
    /// field, so it cannot fail; the test `the_json_of_a_fix_is_its_serde_form` keeps it equal to
    /// the serde form that the API schema describes.
    pub fn to_json(self) -> Option<serde_json::Value> {
        let Fix::Action { target, how } = self else {
            return None;
        };
        let (name, fields): (&str, Vec<(&str, &'static str)>) = match target {
            FixTarget::Field { object, field } => {
                ("FIELD", vec![("object", object), ("field", field)])
            }
            FixTarget::Document { object } => ("DOCUMENT", vec![("object", object)]),
            FixTarget::DocumentWith { capability } => {
                ("DOCUMENT_WITH", vec![("capability", capability)])
            }
            FixTarget::FieldWith { capability, field } => (
                "FIELD_WITH",
                vec![("capability", capability), ("field", field)],
            ),
            FixTarget::Catalog { object } => ("CATALOG", vec![("object", object)]),
            FixTarget::Report { code } => ("REPORT", vec![("code", code)]),
            FixTarget::Method { method } => ("METHOD", vec![("method", method)]),
            FixTarget::Policy { option } => ("POLICY", vec![("option", option)]),
        };
        let mut json = serde_json::Map::new();
        json.insert("kind".into(), "ACTION".into());
        json.insert("target".into(), name.into());
        for (key, value) in fields {
            json.insert(key.into(), value.into());
        }
        json.insert("how".into(), how.into());
        Some(serde_json::Value::Object(json))
    }

    /// The action text; `None` if informational.
    pub const fn how(self) -> Option<&'static str> {
        match self {
            Fix::Informational => None,
            Fix::Action { how, .. } => Some(how),
        }
    }
}

/// The declaration of a catalogue code. Every field is required (there is no default), so a code
/// without a condition, a norm or an action does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "NoticeSpec")]
pub struct NoticeSpec {
    /// The name of the notice in Ukrainian («Код за КАТОТТГ — місто без району»).
    pub label: &'static str,
    /// What it does to the action.
    #[serde(flatten)]
    pub kind: NoticeKind,
    /// When it fires, in Ukrainian: the condition, not the message («Юридична особа без коду за
    /// КОАТУУ в картці»).
    pub condition: &'static str,
    /// The norm it comes from.
    pub norm: NoticeNorm,
    /// What fixes it.
    pub fix: Fix,
}

/// A module's notice catalogue: a closed enum written with [`crate::notices!`]. The trait requires
/// [`Sealed`], which the macro implements. The seal is hidden but public (a macro in another crate
/// names it), so a hand-written `impl` compiles, and a review rejects it.
pub trait NoticeCatalog: Copy + Eq + std::fmt::Debug + Send + Sync + 'static + Sealed {
    /// Every code of the catalogue, in declaration order.
    const ALL: &'static [Self];
    /// The code: `<space>.<name>` (`engine.org_koatuu_missing`).
    fn code(self) -> &'static str;
    /// The declaration of the code.
    fn spec(self) -> NoticeSpec;
}

/// Seals [`NoticeCatalog`]: only [`crate::notices!`] implements it, so every catalogue is a macro
/// invocation that the catalogue test can find in the sources. The compiler does not enforce the
/// seal (a `macro_rules!` of another crate can name only what anyone can name), so the catalogue
/// test rejects a hand-written `impl`.
#[doc(hidden)]
pub trait Sealed {}

/// A notice for the accountant: a code of a catalogue, its message and where it points.
#[must_use = "a notice reaches the accountant only when it is added to a response"]
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    code: &'static str,
    spec: NoticeSpec,
    message: String,
    cause: Option<String>,
    field: Option<String>,
    link: Option<Link>,
}

impl Notice {
    /// A notice of the code `code` with the message for the accountant (Ukrainian, with the
    /// amounts and the names of the case).
    pub fn new<C: NoticeCatalog>(code: C, message: impl Into<String>) -> Self {
        Notice {
            code: code.code(),
            spec: code.spec(),
            message: message.into(),
            cause: None,
            field: None,
            link: None,
        }
    }

    /// A notice with the code `code` on the field and with the message of `at`: the typed field
    /// helpers (`F.koatuu.error(…)`, `T.goods.row_error(i, R.qty, …)`) supply the path and the row
    /// label.
    pub fn on<C: NoticeCatalog>(code: C, at: FieldError) -> Self {
        let field = (!at.field.is_empty()).then_some(at.field);
        Notice {
            field,
            ..Notice::new(code, at.message)
        }
    }

    /// The cause, when the message does not say it.
    pub fn cause(mut self, cause: impl Into<String>) -> Self {
        self.cause = Some(cause.into());
        self
    }

    /// Sets the path of the object field the notice is about (`koatuu`, `goods[0].unitCodes`).
    pub fn at(mut self, field: impl Into<String>) -> Self {
        self.field = Some(field.into());
        self
    }

    /// The object it is about.
    pub fn link(mut self, link: Link) -> Self {
        self.link = Some(link);
        self
    }

    pub fn code(&self) -> &'static str {
        self.code
    }

    pub fn spec(&self) -> &NoticeSpec {
        &self.spec
    }

    pub fn kind(&self) -> NoticeKind {
        self.spec.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn field(&self) -> Option<&str> {
        self.field.as_deref()
    }

    /// The object it is about ([`Self::link`]): a remark of a package leads to it.
    pub fn linked(&self) -> Option<&Link> {
        self.link.as_ref()
    }

    /// Whether the notice refuses the action ([`NoticeKind::refuses`]).
    pub fn refuses(&self) -> bool {
        self.spec.kind.refuses()
    }

    /// Converts the notice into a document or card message (a warning, or a 1001 error) with its
    /// field, message and code. A notice that needs confirmation also names the confirmation in its
    /// params (`{"confirm": {"via": "FIELD", "object": …, "field": …}}`), so a client can offer it.
    pub fn into_field_error(self) -> FieldError {
        // saturate: a notice without a field is about the whole object, `""` in `FieldError::field`
        let field = self.field.unwrap_or_default();
        let e = FieldError {
            cause: self.cause,
            fix: self.spec.fix.to_json(),
            ..FieldError::new(field, self.message).with_code(self.code)
        };
        match self.spec.kind.confirmation() {
            // A confirmation is an enum of static strings: its JSON is always made.
            Some(c) => FieldError {
                params: Some(serde_json::json!({ "confirm": c })),
                ..e
            },
            None => e,
        }
    }

    /// The notice as a diagnostic of the closing or of a preview of a step: its severity by the
    /// kind, the cause, the action of the catalogue as `fix`, the link.
    pub fn into_diagnostic(self) -> Diagnostic {
        let mut d = Diagnostic::new(self.spec.kind.severity(), self.code, self.message);
        d.cause = self.cause;
        d.fix = self.spec.fix.how().map(str::to_string);
        d.link = self.link;
        d
    }
}

impl From<Notice> for FieldError {
    fn from(n: Notice) -> Self {
        n.into_field_error()
    }
}

impl From<Notice> for Diagnostic {
    fn from(n: Notice) -> Self {
        n.into_diagnostic()
    }
}

/// Catalogue notices in a response field (a method's `warnings`, `notes` or `problems`; the notices
/// above a report), as messages shaped like document warnings, `{field, message, code, cause, fix}`
/// (`FieldWarning`). They are built only from [`Notice`]s, so text without a catalogue code cannot
/// go into a response.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
#[serde(transparent)]
pub struct Notices(Vec<FieldError>);

/// Reads notices back (a stored receipt, a response in a test). Each one must have a code from a
/// catalogue registered in this process ([`is_catalogued`]), so neither text without a code nor an
/// undeclared code (a typo, a code that a newer catalogue dropped) gets in through JSON.
impl<'de> serde::Deserialize<'de> for Notices {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let list = Vec::<FieldError>::deserialize(d)?;
        for e in &list {
            match e.code.as_deref() {
                None | Some("") => {
                    return Err(serde::de::Error::custom(format!(
                        "повідомлення без коду каталогу: {}",
                        e.message
                    )));
                }
                Some(code) if !is_catalogued(code) => {
                    return Err(serde::de::Error::custom(format!(
                        "повідомлення з кодом поза каталогом попереджень: {code} ({})",
                        e.message
                    )));
                }
                Some(_) => {}
            }
        }
        Ok(Notices(list))
    }
}

/// The codes of every catalogue registered in this process ([`NoticeRegistry::add`], and so by
/// every `App::build`), against which a notice read back from JSON is checked ([`Notices`]). A
/// process reads notices back only through an application it built (the receipt of a `requestId` is
/// answered by the method of that application), so the codes of its modules are here. The codes are
/// the `&'static str` of the catalogues, so the set only grows and is never stale.
static CATALOGUED: std::sync::RwLock<std::collections::BTreeSet<&'static str>> =
    std::sync::RwLock::new(std::collections::BTreeSet::new());

/// Whether a catalogue registered in this process declares `code`.
pub(crate) fn is_catalogued(code: &str) -> bool {
    CATALOGUED
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(code)
}

impl Notices {
    /// No notice.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The number of notices.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Adds a notice.
    pub fn put(&mut self, n: Notice) {
        self.0.push(n.into_field_error());
    }

    /// The messages as the API returns them.
    pub fn iter(&self) -> std::slice::Iter<'_, FieldError> {
        self.0.iter()
    }

    /// The texts of the notices, in order.
    pub fn messages(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|e| e.message.as_str())
    }

    /// Whether a notice of the code is among them.
    pub fn has(&self, code: &str) -> bool {
        self.0.iter().any(|e| e.code.as_deref() == Some(code))
    }

    /// Adds the notices of `other` after these.
    pub fn append(&mut self, other: Notices) {
        self.0.extend(other.0);
    }

    /// Keeps only the notices that `keep` accepts (a step that rebuilds a core notice with its own
    /// numbers first drops the old one).
    pub fn retain(&mut self, keep: impl FnMut(&FieldError) -> bool) {
        self.0.retain(keep);
    }

    /// Whether a notice has the text `text`.
    pub fn contains(&self, text: &str) -> bool {
        self.0.iter().any(|e| e.message == text)
    }

    /// Wraps messages that the core already built from [`Notice`]s (warnings of a card check, a
    /// posting or a choice link), unchanged. Only the core calls this, so text without a code
    /// cannot enter a response this way either.
    pub(crate) fn made(list: Vec<FieldError>) -> Notices {
        debug_assert!(
            list.iter()
                .all(|e| e.code.as_deref().is_some_and(|c| !c.is_empty())),
            "a notice without a code of a catalogue: {list:?}"
        );
        Notices(list)
    }

    /// The messages, to move their paths (the setup puts the warnings of a card under its key
    /// of the draft).
    pub(crate) fn iter_mut(&mut self) -> std::slice::IterMut<'_, FieldError> {
        self.0.iter_mut()
    }
}

impl From<Notice> for Notices {
    fn from(n: Notice) -> Self {
        let mut out = Notices::default();
        out.put(n);
        out
    }
}

impl FromIterator<Notice> for Notices {
    fn from_iter<I: IntoIterator<Item = Notice>>(ns: I) -> Self {
        let mut out = Notices::default();
        out.extend(ns);
        out
    }
}

impl Extend<Notice> for Notices {
    fn extend<I: IntoIterator<Item = Notice>>(&mut self, ns: I) {
        for n in ns {
            self.put(n);
        }
    }
}

impl<'a> IntoIterator for &'a Notices {
    type Item = &'a FieldError;
    type IntoIter = std::slice::Iter<'a, FieldError>;
    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}

impl std::ops::Index<usize> for Notices {
    type Output = FieldError;
    fn index(&self, i: usize) -> &Self::Output {
        &self.0[i]
    }
}

impl schemars::JsonSchema for Notices {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        <Vec<crate::usecase::refs::FieldWarning> as schemars::JsonSchema>::schema_name()
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(g: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <Vec<crate::usecase::refs::FieldWarning> as schemars::JsonSchema>::json_schema(g)
    }
}

/// A code of a registered catalogue with its owner: an entry of `notices.list`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "NoticeInfo")]
pub struct NoticeInfo {
    /// `<space>.<name>`.
    pub code: &'static str,
    /// The module that registered the catalogue.
    pub owner: String,
    /// The severity it is shown with.
    pub severity: Severity,
    /// The norm as the accountant reads it; empty for a notice of the program and for a reading,
    /// whose basis is not in the code.
    pub citation: String,
    #[serde(flatten)]
    pub spec: NoticeSpec,
}

/// The registered catalogues, in registration order (a slot of the builder, then of the app).
#[derive(Debug, Default)]
pub(crate) struct NoticeRegistry {
    pub(crate) entries: Vec<NoticeInfo>,
}

impl NoticeRegistry {
    /// Adds the codes of the catalogue `C` of `owner`.
    pub(crate) fn add<C: NoticeCatalog>(&mut self, owner: &str) {
        CATALOGUED
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(C::ALL.iter().map(|c| c.code()));
        for c in C::ALL {
            let spec = c.spec();
            self.entries.push(NoticeInfo {
                code: c.code(),
                owner: owner.to_string(),
                severity: spec.kind.severity(),
                citation: spec.norm.citation(),
                spec,
            });
        }
    }
}

/// Declares a notice catalogue: a closed enum in which every variant carries its code and its
/// [`NoticeSpec`].
///
/// ```
/// use engine::notice::{Fix, NoticeKind, NoticeNorm, NoticeSpec};
///
/// engine::notices! {
///     /// The notices of the module `demo`.
///     pub enum DemoNotice {
///         /// The card has no code.
///         CodeMissing = "demo.code_missing" => NoticeSpec {
///             label: "Не заповнено код",
///             kind: NoticeKind::Warning,
///             condition: "Картка без коду",
///             norm: NoticeNorm::Program { reason: "Код потрібен у звітах" },
///             fix: Fix::field("demo_item", "code", "Заповніть код у картці"),
///         },
///     }
/// }
///
/// use engine::notice::NoticeCatalog;
/// assert_eq!(DemoNotice::CodeMissing.code(), "demo.code_missing");
/// assert_eq!(DemoNotice::ALL.len(), 1);
/// ```
///
/// What must not compile is covered by trybuild tests with the expected error of each, against the
/// engine as the product links it: a code without its spec, a spec without its condition (there is
/// no default), a catalogue written by hand without the seal
/// (`engine/crates/engine-seal/tests/seal_ui/notices_*.rs`).
#[macro_export]
macro_rules! notices {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $(
                $(#[$vmeta:meta])*
                $variant:ident = $code:literal => $spec:expr
            ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis enum $name {
            $(
                $(#[$vmeta])*
                $variant,
            )+
        }

        impl $crate::notice::Sealed for $name {}

        impl $crate::notice::NoticeCatalog for $name {
            const ALL: &'static [Self] = &[$($name::$variant),+];

            fn code(self) -> &'static str {
                match self {
                    $($name::$variant => $code,)+
                }
            }

            fn spec(self) -> $crate::notice::NoticeSpec {
                match self {
                    $($name::$variant => $spec,)+
                }
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_read_back_only_with_codes_of_a_catalogue() {
        NoticeRegistry::default().add::<TestNotice>("engine");
        let coded =
            serde_json::json!([{"field": "", "message": "Текст", "code": "engine.test_plain"}]);
        let notices: Notices = serde_json::from_value(coded).unwrap();
        assert!(notices.has("engine.test_plain"));
        let bare = serde_json::json!([{"field": "", "message": "Текст без коду"}]);
        assert!(serde_json::from_value::<Notices>(bare).is_err());
        let empty = serde_json::json!([{"field": "", "message": "Текст", "code": ""}]);
        assert!(serde_json::from_value::<Notices>(empty).is_err());
        // A code no catalogue declares: a typo, a code a newer catalogue dropped.
        let stray =
            serde_json::json!([{"field": "", "message": "Текст", "code": "engine.test_stray"}]);
        let err = serde_json::from_value::<Notices>(stray).unwrap_err();
        assert!(
            err.to_string()
                .contains("поза каталогом попереджень: engine.test_stray"),
            "{err}"
        );
    }

    #[test]
    fn the_json_of_a_fix_is_its_serde_form() {
        let fixes = [
            Fix::field("organization", "koatuu", "Заповніть"),
            Fix::document("trade.sales_invoice", "Створіть"),
            Fix::document_with("MONEY_PAYMENT_BANK", "Сплатіть"),
            Fix::field_with("MONEY_PAYMENT_BANK", "cashFlowItem", "Вкажіть"),
            Fix::catalog("counterparty", "Заповніть картку"),
            Fix::report("account_card", "Відкрийте"),
            Fix::method("closing.run", "Перезакрийте"),
            Fix::policy("allowNegativeStock", "Змініть"),
        ];
        for fix in fixes {
            assert_eq!(
                fix.to_json(),
                Some(serde_json::to_value(fix).unwrap()),
                "{fix:?}"
            );
        }
        // Every target has its sample: a new target does not compile here until it gets one.
        let targets: std::collections::BTreeSet<u8> = fixes
            .iter()
            .filter_map(|f| match f {
                Fix::Action { target, .. } => Some(match target {
                    FixTarget::Field { .. } => 0,
                    FixTarget::Document { .. } => 1,
                    FixTarget::Catalog { .. } => 2,
                    FixTarget::Report { .. } => 3,
                    FixTarget::Method { .. } => 4,
                    FixTarget::Policy { .. } => 5,
                    FixTarget::DocumentWith { .. } => 6,
                    FixTarget::FieldWith { .. } => 7,
                }),
                Fix::Informational => None,
            })
            .collect();
        assert_eq!(targets.len(), 8, "a target without a sample");
        assert_eq!(Fix::Informational.to_json(), None);
    }

    crate::notices! {
        /// A notice catalogue for the tests.
        enum TestNotice {
            Plain = "engine.test_plain" => NoticeSpec {
                label: "Перевірочне попередження",
                kind: NoticeKind::Warning,
                condition: "Завжди в тесті",
                norm: NoticeNorm::law("Закон № 996-XIV", "ст. 9"),
                fix: Fix::field("organization", "koatuu", "Заповніть поле"),
            },
            Confirmed = "engine.test_confirm" => NoticeSpec {
                label: "Перевірочне підтвердження",
                kind: NoticeKind::Confirm {
                    confirmation: Confirmation::Param { method: "regforms.export", param: "confirmed" },
                },
                condition: "Завжди в тесті",
                norm: NoticeNorm::Reading,
                fix: Fix::report("vat.declaration_lines", "Звірте рядки декларації"),
            },
        }
    }

    #[test]
    fn the_catalogue_lists_every_code_once() {
        assert_eq!(TestNotice::ALL, &[TestNotice::Plain, TestNotice::Confirmed]);
        assert_eq!(TestNotice::Plain.code(), "engine.test_plain");
        assert_eq!(TestNotice::Confirmed.spec().kind.code(), "CONFIRM");
    }

    #[test]
    fn a_warning_is_a_field_message_with_its_code() {
        let e: FieldError = Notice::new(TestNotice::Plain, "Немає коду")
            .at("koatuu")
            .into();
        assert_eq!(e.field, "koatuu");
        assert_eq!(e.message, "Немає коду");
        assert_eq!(e.code.as_deref(), Some("engine.test_plain"));
        assert_eq!(e.params, None);
        // The message carries the action from the catalogue.
        let fix = e.fix.expect("the action of the catalogue");
        assert_eq!(fix["target"], "FIELD");
        assert_eq!(fix["object"], "organization");
        assert_eq!(fix["how"], "Заповніть поле");
    }

    #[test]
    fn a_notice_on_a_typed_field_keeps_its_path_and_label() {
        let at = FieldError::new("goods[0].unitCodes", "Товари, рядок 1: код");
        let n = Notice::on(TestNotice::Plain, at);
        assert_eq!(n.field(), Some("goods[0].unitCodes"));
        assert_eq!(n.message(), "Товари, рядок 1: код");
        let whole = Notice::on(TestNotice::Plain, FieldError::new("", "Увесь документ"));
        assert_eq!(whole.field(), None);
    }

    #[test]
    fn a_notice_to_confirm_names_its_confirmation_and_refuses() {
        let n = Notice::new(TestNotice::Confirmed, "Розбіжність");
        assert!(n.refuses());
        assert_eq!(n.kind().severity(), Severity::Warning);
        let e = n.into_field_error();
        assert_eq!(
            e.params,
            Some(
                serde_json::json!({"confirm": {"via": "PARAM", "method": "regforms.export", "param": "confirmed"}})
            )
        );
    }

    #[test]
    fn a_diagnostic_takes_the_severity_and_the_action_of_the_catalogue() {
        let d: Diagnostic = Notice::new(TestNotice::Plain, "Немає коду")
            .cause("Картку заповнено до перевірки")
            .into();
        assert_eq!(d.severity, Severity::Warning);
        assert_eq!(d.code, "engine.test_plain");
        assert_eq!(d.cause.as_deref(), Some("Картку заповнено до перевірки"));
        assert_eq!(d.fix.as_deref(), Some("Заповніть поле"));
    }

    #[test]
    fn the_entry_of_notices_list_is_flat() {
        let mut r = NoticeRegistry::default();
        r.add::<TestNotice>("engine");
        let v = serde_json::to_value(&r.entries).unwrap();
        assert_eq!(v[0]["code"], "engine.test_plain");
        assert_eq!(v[0]["kind"], "WARNING");
        assert_eq!(v[0]["severity"], "WARNING");
        assert_eq!(
            v[0]["citation"],
            "Закон № 996-XIV ст. 9 (норму ще звіряємо)"
        );
        assert_eq!(v[0]["fix"]["kind"], "ACTION");
        assert_eq!(v[0]["fix"]["target"], "FIELD");
        assert_eq!(v[0]["fix"]["object"], "organization");
        assert!(v[0].get("fires").is_none());
        assert_eq!(v[1]["kind"], "CONFIRM");
        assert_eq!(v[1]["confirmation"]["via"], "PARAM");
        assert_eq!(v[1]["norm"]["kind"], "READING");
        // What a reading rests on is not the code's: no citation in the code.
        assert_eq!(v[1]["citation"], "");
    }
}
