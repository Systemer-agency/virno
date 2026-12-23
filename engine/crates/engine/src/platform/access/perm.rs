//! The codes of the permission catalog: the actions of each kind of object, a permission named in
//! code ([`Perm`]), a permission computed at run time ([`PermCode`]) and the cross-cutting
//! permissions of the core and the modules ([`Special`]).
//!
//! The grammar of a code: `<kind>:<object>:<ACTION>` (`document:cash.bank_payment:POST`),
//! `report:<code>:RUN`, `special:<code>`, `*` (every permission of the catalog, the role
//! «Адміністратор»). The kind is before the first `:`, the action is after the last one, and the
//! object is everything between them, dots included (`processor:hr.staffing:VIEW`).

use crate::typed::{Kind, RefTarget};

use super::kind::ObjectKind;

/// An action on a document type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DocAction {
    Read,
    Create,
    Edit,
    Post,
    Unpost,
    MarkDeletion,
    Print,
}

impl DocAction {
    /// Every action, in catalog order.
    pub const ALL: [DocAction; 7] = [
        DocAction::Read,
        DocAction::Create,
        DocAction::Edit,
        DocAction::Post,
        DocAction::Unpost,
        DocAction::MarkDeletion,
        DocAction::Print,
    ];

    /// The code (`READ`, `MARK_DELETION`).
    pub const fn code(self) -> &'static str {
        match self {
            DocAction::Read => "READ",
            DocAction::Create => "CREATE",
            DocAction::Edit => "EDIT",
            DocAction::Post => "POST",
            DocAction::Unpost => "UNPOST",
            DocAction::MarkDeletion => "MARK_DELETION",
            DocAction::Print => "PRINT",
        }
    }

    /// The label the text of a refusal, the editor of roles and `api.*` speak with.
    pub const fn label(self) -> &'static str {
        match self {
            DocAction::Read => "Перегляд",
            DocAction::Create => "Створення",
            DocAction::Edit => "Зміна",
            DocAction::Post => "Проведення",
            DocAction::Unpost => "Скасування проведення",
            DocAction::MarkDeletion => "Позначка на вилучення",
            DocAction::Print => "Друк",
        }
    }

    /// The level of the section brick the action goes to: reading and printing go to «перегляд»,
    /// the rest to «робота».
    pub const fn level(self) -> Level {
        match self {
            DocAction::Read | DocAction::Print => Level::View,
            DocAction::Create
            | DocAction::Edit
            | DocAction::Post
            | DocAction::Unpost
            | DocAction::MarkDeletion => Level::Work,
        }
    }
}

/// An action on a catalog type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CatAction {
    Choose,
    Read,
    Create,
    Edit,
    MarkDeletion,
    Print,
}

impl CatAction {
    /// Every action, in catalog order.
    pub const ALL: [CatAction; 6] = [
        CatAction::Choose,
        CatAction::Read,
        CatAction::Create,
        CatAction::Edit,
        CatAction::MarkDeletion,
        CatAction::Print,
    ];

    /// The code (`CHOOSE`).
    pub const fn code(self) -> &'static str {
        match self {
            CatAction::Choose => "CHOOSE",
            CatAction::Read => "READ",
            CatAction::Create => "CREATE",
            CatAction::Edit => "EDIT",
            CatAction::MarkDeletion => "MARK_DELETION",
            CatAction::Print => "PRINT",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            CatAction::Choose => "Вибір",
            CatAction::Read => "Перегляд",
            CatAction::Create => "Створення",
            CatAction::Edit => "Зміна",
            CatAction::MarkDeletion => "Позначка на вилучення",
            CatAction::Print => "Друк",
        }
    }

    /// The level of a section brick: choosing, reading and printing go to «перегляд» (printing a
    /// card goes with reading it), the rest to «робота».
    pub const fn level(self) -> Level {
        match self {
            CatAction::Choose | CatAction::Read | CatAction::Print => Level::View,
            CatAction::Create | CatAction::Edit | CatAction::MarkDeletion => Level::Work,
        }
    }
}

/// An action on a processor of the menu: open its screen and call its reading methods, run its
/// writing methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProcAction {
    View,
    Run,
}

impl ProcAction {
    /// The code (`VIEW`, `RUN`).
    pub const fn code(self) -> &'static str {
        match self {
            ProcAction::View => "VIEW",
            ProcAction::Run => "RUN",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            ProcAction::View => "Перегляд",
            ProcAction::Run => "Запуск",
        }
    }

    /// The level of a section brick.
    pub const fn level(self) -> Level {
        match self {
            ProcAction::View => Level::View,
            ProcAction::Run => Level::Work,
        }
    }
}

/// The two bricks of a section: «S: перегляд» and «S: робота» (the second has the first).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    View,
    Work,
}

impl Level {
    /// The suffix of a section brick's code (`cash_view`, `cash_work`).
    pub const fn suffix(self) -> &'static str {
        match self {
            Level::View => "view",
            Level::Work => "work",
        }
    }

    /// The part of a section brick's label that follows the label of its section.
    pub const fn label(self) -> &'static str {
        match self {
            Level::View => "перегляд",
            Level::Work => "робота",
        }
    }

    /// Whether an action of level `action` goes to a brick of this level: «робота» has everything
    /// «перегляд» has.
    pub const fn covers(self, action: Level) -> bool {
        matches!(
            (self, action),
            (Level::Work, _) | (Level::View, Level::View)
        )
    }
}

/// A document type, catalog type or report named in code: by its marker type (its owner is the
/// crate of the marker) or by the code of a report, which `build` checks against the registry. Only
/// the constructors of [`Perm`], [`crate::platform::access::Part`] and the core build one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectCode {
    pub(crate) kind: ObjectCodeKind,
    pub(crate) code: &'static str,
    /// The module path of the marker (`Kind::OWNER`): its first segment is the object's crate
    /// (D06). Empty for a report, which is owned by the module that registered it.
    pub(crate) owner: &'static str,
}

/// What an [`ObjectCode`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ObjectCodeKind {
    Document,
    Catalog,
    Report,
}

impl ObjectCode {
    /// The document type or the catalog type of the marker `K`.
    pub(crate) const fn of<K: Kind>() -> ObjectCode {
        let kind = match K::TARGET {
            RefTarget::Document => ObjectCodeKind::Document,
            RefTarget::Catalog => ObjectCodeKind::Catalog,
        };
        ObjectCode {
            kind,
            code: K::CODE,
            owner: K::OWNER,
        }
    }

    /// The report `code`.
    pub(crate) const fn report(code: &'static str) -> ObjectCode {
        ObjectCode {
            kind: ObjectCodeKind::Report,
            code,
            owner: "",
        }
    }

    /// The code of the object.
    pub fn code(&self) -> &'static str {
        self.code
    }
}

/// One permission named in code: built from a marker type or a constant, never
/// from a string (`Perm::document::<kinds::BankPayment>(DocAction::Post)`).
#[derive(Debug, Clone, Copy)]
pub struct Perm(pub(crate) PermRepr);

/// What a [`Perm`] is.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PermRepr {
    Document(ObjectCode, DocAction),
    Catalog(ObjectCode, CatAction),
    Report(ObjectCode),
    Processor(&'static str, ProcAction),
    Object(&'static ObjectKind, &'static str, &'static str),
    Special(&'static Special),
}

impl Perm {
    /// The action `a` on the document type of the marker `K` (a catalog marker does not compile).
    pub const fn document<K: Kind>(a: DocAction) -> Perm {
        const {
            assert!(
                matches!(K::TARGET, RefTarget::Document),
                "a document marker"
            )
        };
        Perm(PermRepr::Document(ObjectCode::of::<K>(), a))
    }

    /// The action `a` on the catalog type of the marker `K` (a document marker does not compile).
    pub const fn catalog<K: Kind>(a: CatAction) -> Perm {
        const { assert!(matches!(K::TARGET, RefTarget::Catalog), "a catalog marker") };
        Perm(PermRepr::Catalog(ObjectCode::of::<K>(), a))
    }

    /// Running the report `code`: the module's own or the core's (D05, D06).
    pub const fn report(code: &'static str) -> Perm {
        Perm(PermRepr::Report(ObjectCode::report(code)))
    }

    /// The action `a` on the processor of the menu `code` (`ProcessorMeta::code`).
    pub const fn processor(code: &'static str, a: ProcAction) -> Perm {
        Perm(PermRepr::Processor(code, a))
    }

    /// The action `action` (a [`crate::platform::access::KindAction`] of `kind`) on the object `code` of a
    /// kind a crate of the platform adds (`regform:J0200126:EXPORT`).
    pub const fn object(
        kind: &'static ObjectKind,
        code: &'static str,
        action: &'static str,
    ) -> Perm {
        Perm(PermRepr::Object(kind, code, action))
    }

    /// The special permission `s`.
    pub const fn special(s: &'static Special) -> Perm {
        Perm(PermRepr::Special(s))
    }

    /// The code of the permission (`document:cash.bank_payment:POST`).
    pub fn code(&self) -> PermCode {
        PermCode::from(*self)
    }
}

/// A permission computed at run time: a type from a parameter, or a role row from the database. The
/// string constructors are for the core and the platform crates (the read filters); a module names
/// a permission with a marker ([`Perm`]).
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[repr(transparent)]
pub struct PermCode(String);

impl From<Perm> for PermCode {
    fn from(p: Perm) -> PermCode {
        match p.0 {
            PermRepr::Document(o, a) => PermCode::document(o.code, a),
            PermRepr::Catalog(o, a) => PermCode::catalog(o.code, a),
            PermRepr::Report(o) => PermCode::report(o.code),
            PermRepr::Processor(code, a) => PermCode::processor(code, a),
            PermRepr::Object(k, code, action) => PermCode::object(k, code, action),
            PermRepr::Special(s) => PermCode::special(s.code),
        }
    }
}

impl PermCode {
    /// `document:<code>:<ACTION>`.
    #[doc(hidden)]
    pub fn document(code: &str, a: DocAction) -> PermCode {
        PermCode(format!("document:{code}:{}", a.code()))
    }

    /// `catalog:<code>:<ACTION>`.
    #[doc(hidden)]
    pub fn catalog(code: &str, a: CatAction) -> PermCode {
        PermCode(format!("catalog:{code}:{}", a.code()))
    }

    /// `report:<code>:RUN`.
    #[doc(hidden)]
    pub fn report(code: &str) -> PermCode {
        PermCode(format!("report:{code}:RUN"))
    }

    /// `processor:<code>:<ACTION>`.
    #[doc(hidden)]
    pub fn processor(code: &str, a: ProcAction) -> PermCode {
        PermCode(format!("processor:{code}:{}", a.code()))
    }

    /// `<kind>:<code>:<ACTION>` of a kind of the platform.
    #[doc(hidden)]
    pub fn object(k: &'static ObjectKind, code: &str, action: &str) -> PermCode {
        PermCode(format!("{}:{code}:{action}", k.code()))
    }

    /// `special:<code>`.
    pub(crate) fn special(code: &str) -> PermCode {
        PermCode(format!("special:{code}"))
    }

    /// The code as a string.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The kind (before the first `:`), the object (between, dots included) and the action (after
    /// the last `:`; `None` for a special permission). Returns `None` if the text is not a code of
    /// the grammar (`*` is not one permission of the catalog but all of them).
    pub fn parts(&self) -> Option<(&str, &str, Option<&str>)> {
        split(&self.0)
    }

    /// A role row from the database: a code of the grammar. A code that the catalog of the built
    /// application lacks still parses; it gives nothing.
    pub(crate) fn parse(s: &str) -> crate::error::Result<PermCode> {
        match split(s) {
            Some(_) => Ok(PermCode(s.to_string())),
            None => Err(crate::error::Error::internal(format!(
                "код права «{s}» не відповідає граматиці «<вид>:<об'єкт>:<ДІЯ>»"
            ))),
        }
    }
}

impl std::fmt::Display for PermCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// `(kind, object, action)` of a code of the grammar.
fn split(s: &str) -> Option<(&str, &str, Option<&str>)> {
    let (kind, rest) = s.split_once(':')?;
    if kind.is_empty() || rest.is_empty() {
        return None;
    }
    if kind == "special" {
        return (!rest.contains(':')).then_some((kind, rest, None));
    }
    let (object, action) = rest.rsplit_once(':')?;
    (!object.is_empty() && !action.is_empty()).then_some((kind, object, Some(action)))
}

/// A cross-cutting permission of the core or of a module: the period lock date, the accounting
/// policy, the users. A module's code is in its namespace (`cash.limit`, D03); the core's codes
/// have none (`period_lock`).
#[derive(Debug, Clone, Copy)]
pub struct Special {
    code: &'static str,
    label: &'static str,
    implies: &'static [Perm],
}

impl Special {
    /// The permission `code` labelled `label`, implying nothing.
    pub const fn new(code: &'static str, label: &'static str) -> Special {
        Special {
            code,
            label,
            implies: &[],
        }
    }

    /// What the permission implies: the module's own permissions or the core's (D05, D06).
    pub const fn implies(self, perms: &'static [Perm]) -> Special {
        Special {
            implies: perms,
            ..self
        }
    }

    pub const fn code(&self) -> &'static str {
        self.code
    }

    pub const fn label(&self) -> &'static str {
        self.label
    }

    /// What it implies.
    pub const fn implied(&self) -> &'static [Perm] {
        self.implies
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parts_of_a_code_keep_the_dots_of_the_object() {
        let p = PermCode::processor("hr.staffing", ProcAction::View);
        assert_eq!(p.as_str(), "processor:hr.staffing:VIEW");
        assert_eq!(p.parts(), Some(("processor", "hr.staffing", Some("VIEW"))));
        let s = PermCode::special("cash.limit");
        assert_eq!(s.parts(), Some(("special", "cash.limit", None)));
        assert!(PermCode::parse("document:cash.bank_payment:POST").is_ok());
        for bad in [
            "*",
            "document",
            "document:",
            ":x:READ",
            "document:x",
            "special:a:b",
        ] {
            assert!(PermCode::parse(bad).is_err(), "{bad}");
        }
    }
}
