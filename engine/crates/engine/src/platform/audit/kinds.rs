//! Operation groups (`pri_core_audit_operations.kind`) and the labels of actions and entities.
//!
//! A method's group comes from its prefix; a use case overrides it with `AUDIT_KIND`.

/// The groups of operations (`pri_core_audit_operations.kind`), in the order of the filter; the
/// label is the name of the group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum AuditKind {
    #[value(code = "DOCUMENT", label = "Документи")]
    Document,
    #[value(code = "CATALOG", label = "Довідники")]
    Catalog,
    #[value(code = "CLOSING", label = "Закриття періоду")]
    Closing,
    #[value(code = "PERIOD", label = "Дата заборони змін")]
    Period,
    #[value(code = "SETTINGS", label = "Налаштування обліку")]
    Settings,
    #[value(code = "REPORTING", label = "Звітність")]
    Reporting,
    #[value(code = "IMPORT", label = "Імпорт")]
    Import,
    #[value(code = "USERS", label = "Користувачі й вхід")]
    Users,
    #[value(code = "BASE", label = "База")]
    Base,
    #[value(code = "REPORT_VARIANTS", label = "Варіанти звітів")]
    ReportVariants,
    #[value(code = "FILES", label = "Файли")]
    Files,
    /// A file with personal data handed out (`audit::export`).
    #[value(code = "PERSONAL_EXPORT", label = "Вивантаження персональних даних")]
    PersonalExport,
    #[value(code = "OTHER", label = "Інше")]
    Other,
}

/// The core's object kinds whose changes the journal of changes records
/// (`pri_core_audit_entries.entity`) and the change feed announces (`Change.entity`); the label is
/// the name of the kind. A module declares its own kinds in its manifest
/// ([`crate::Manifest::audit_entities`]). Together they are the registry of the app
/// ([`crate::App::audit_entities`]): the writer of the journal and of the feed accepts only an
/// [`EntityKind`] from it, and the filters of `audit.operation.list {entity}` and
/// `audit.entry.list {entity}` and the list `audit.kind.list` read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, crate::CodeEnum)]
pub enum AuditEntity {
    #[value(code = "DOCUMENT", label = "Документ")]
    Document,
    #[value(code = "CATALOG", label = "Елемент довідника")]
    Catalog,
    #[value(code = "ORGANIZATION", label = "Організація")]
    Organization,
    #[value(code = "NORM", label = "Норма законодавства")]
    Norm,
    /// The feed of legislation norms: a version written or withdrawn, or a series loaded.
    #[value(code = "NORMS", label = "Норми законодавства (оновлення)")]
    Norms,
    #[value(code = "SETTING", label = "Налаштування програми")]
    Setting,
    /// The feed of program settings: a setting changed.
    #[value(code = "SETTINGS", label = "Налаштування програми (оновлення)")]
    Settings,
    #[value(code = "RATES", label = "Курс валюти")]
    Rates,
    #[value(code = "PERIOD", label = "Період")]
    Period,
    #[value(code = "CLOSING", label = "Закриття періоду")]
    Closing,
    #[value(code = "USER", label = "Користувач")]
    User,
    #[value(code = "ROLE", label = "Роль")]
    Role,
    /// The roles and the rights of the users as a whole (`access.*`).
    #[value(code = "ACCESS", label = "Права доступу")]
    Access,
    #[value(code = "BASE", label = "База")]
    Base,
    /// The database's data as a whole (the demo data written).
    #[value(code = "SYSTEM", label = "Дані бази")]
    System,
    #[value(code = "REPORT_VARIANT", label = "Варіант звіту")]
    ReportVariant,
    #[value(code = "ACCOUNT", label = "Рахунок плану рахунків")]
    Account,
    #[value(code = "POLICY", label = "Облікова політика")]
    Policy,
    #[value(code = "DIIA_CITY_STATUS", label = "Статус резидента Дія Сіті")]
    DiiaCityStatus,
    #[value(code = "ENGINE", label = "Дані програми")]
    Engine,
    #[value(code = "REPORT", label = "Звіт")]
    Report,
    /// The database's reference data sets (`platform::reference`).
    #[value(code = "REFERENCE", label = "Довідкові дані")]
    Reference,
    /// An object's files: they write their own records on the object (`ATTACH_FILE`, …).
    #[value(code = "ATTACHMENT", label = "Файли об'єкта")]
    Attachment,
    /// A user's interface settings: not a data change.
    #[value(code = "UI_PREFS", label = "Налаштування інтерфейсу")]
    UiPrefs,
}

/// A list of object kinds of the journal of changes and the change feed: the core's [`AuditEntity`]
/// and those a module declares, each a `CodeEnum` with labels, named in the module's manifest
/// ([`crate::Manifest::audit_entities`]). Implement it with
/// [`audit_entities!`](crate::audit_entities): a string is not an object kind, so a kind outside a
/// declared list does not compile, and the call that writes a kind from a list the manifest does
/// not name is rejected (`App::audit_entity`).
pub trait AuditEntities: crate::codes::CodeEnum {
    /// All the values, in list order.
    const VALUES: &'static [Self];
    /// The name of the object kind.
    fn entity_label(self) -> &'static str;
    /// Whether a change of an object of this kind without its own record becomes a generic journal
    /// record ([`crate::WriteCtx::notify`]); `false` means the change feed only.
    fn journaled(self) -> bool {
        true
    }
    /// One object, one record: the journal object kind whose change a feed change of this kind
    /// echoes with the same id (`settings` → `setting`, the lock date `period` → `organization`);
    /// `None` if the kind is a separate object. The generic record of such a change is the record
    /// of that object: there is none if the operation recorded it, otherwise it is written under
    /// that kind ([`EntityKind::repeats`]).
    fn echo_of(self) -> Option<AuditEntity> {
        None
    }
    /// One object, one record: the whole that a feed change of this kind announces, given as the
    /// kinds of its parts and their bound (`access` is the rights of the database's users: any
    /// user, any role; `closing` of an organization is its months). A record of a part within the
    /// bound in the operation records the change, so the change gets no separate generic record.
    fn whole(self) -> Option<Whole> {
        None
    }
    /// One object, counted once: the object kind that a record of this kind with id X is about, the
    /// same object as the record of that kind with id X (an organization's settings `organization`
    /// X are about its card `catalog` X); `None` for a separate object kind. Unlike
    /// [`AuditEntities::echo_of`], both records are explicit and both stay: the operation counts
    /// them as one object ([`EntityKind::identity`]), and the history of the object shows both.
    fn object_of(self) -> Option<AuditEntity> {
        None
    }
}

/// A whole made of parts in the journal ([`AuditEntities::whole`]): the kinds of its parts and the
/// bound on which part records it covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Whole {
    pub parts: &'static [AuditEntity],
    pub bound: PartsBound,
}

/// Which records of the parts a whole covers ([`Whole`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PartsBound {
    /// The whole is the entire database (`access`, id «roles»): every record of a part, whatever
    /// its id.
    Base,
    /// The whole of an object (`closing` of an organization, id = the organization): the records
    /// of the parts with the id `{id of the whole}:…` (`period` `{org}:2026-01`, `{org}:2026`).
    Object,
}

impl Whole {
    /// Whether the record `(part, part_id)` is a part of this whole with the id `id`.
    pub fn covers(self, id: &str, part: EntityKind, part_id: &str) -> bool {
        self.parts.iter().any(|p| EntityKind::from(*p) == part)
            && match self.bound {
                PartsBound::Base => true,
                PartsBound::Object => part_id
                    .strip_prefix(id)
                    .is_some_and(|rest| rest.starts_with(':')),
            }
    }
}

/// Implements [`AuditEntities`] for a `CodeEnum` with labels: a module's object kinds in the
/// journal of changes and the change feed, all of them journaled.
///
/// ```ignore
/// #[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
/// pub enum StatementsEntity {
///     #[value(code = "STATEMENTS", label = "Фінансова звітність")]
///     Statements,
/// }
/// engine::audit_entities!(StatementsEntity);
/// // the manifest: Manifest::new(..).audit_entities::<StatementsEntity>()
/// // the writer:   ctx.notify(StatementsEntity::Statements, org, "CHANGED")
/// ```
#[macro_export]
macro_rules! audit_entities {
    ($ty:ty) => {
        impl $crate::audit::AuditEntities for $ty {
            const VALUES: &'static [Self] = <$ty>::ALL;
            fn entity_label(self) -> &'static str {
                <$ty>::label(self)
            }
        }
    };
}

impl AuditEntities for AuditEntity {
    const VALUES: &'static [Self] = AuditEntity::ALL;

    fn entity_label(self) -> &'static str {
        self.label()
    }

    fn journaled(self) -> bool {
        match self {
            AuditEntity::Attachment | AuditEntity::UiPrefs => false,
            AuditEntity::Document
            | AuditEntity::Catalog
            | AuditEntity::Organization
            | AuditEntity::Norm
            | AuditEntity::Norms
            | AuditEntity::Setting
            | AuditEntity::Settings
            | AuditEntity::Rates
            | AuditEntity::Period
            | AuditEntity::Closing
            | AuditEntity::User
            | AuditEntity::Role
            | AuditEntity::Access
            | AuditEntity::Base
            | AuditEntity::System
            | AuditEntity::ReportVariant
            | AuditEntity::Account
            | AuditEntity::Policy
            | AuditEntity::DiiaCityStatus
            | AuditEntity::Engine
            | AuditEntity::Report
            | AuditEntity::Reference => true,
        }
    }

    fn echo_of(self) -> Option<AuditEntity> {
        match self {
            // The feed of a setting or a norm: the setting or norm of the same code.
            AuditEntity::Settings => Some(AuditEntity::Setting),
            AuditEntity::Norms => Some(AuditEntity::Norm),
            // The lock date, the policy, the status of Diia City of an organization (the id is the
            // organization): the organization (`SET_LOCK`, `SET_POLICY`, …)
            AuditEntity::Period | AuditEntity::Policy | AuditEntity::DiiaCityStatus => {
                Some(AuditEntity::Organization)
            }
            AuditEntity::Document
            | AuditEntity::Catalog
            | AuditEntity::Organization
            | AuditEntity::Norm
            | AuditEntity::Setting
            | AuditEntity::Rates
            | AuditEntity::Closing
            | AuditEntity::User
            | AuditEntity::Role
            | AuditEntity::Access
            | AuditEntity::Base
            | AuditEntity::System
            | AuditEntity::ReportVariant
            | AuditEntity::Account
            | AuditEntity::Engine
            | AuditEntity::Report
            | AuditEntity::Reference
            | AuditEntity::Attachment
            | AuditEntity::UiPrefs => None,
        }
    }

    fn whole(self) -> Option<Whole> {
        match self {
            // The database's rights as a whole: any user or role changed.
            AuditEntity::Access => Some(Whole {
                parts: &[AuditEntity::User, AuditEntity::Role],
                bound: PartsBound::Base,
            }),
            // The closing of an organization: a month (a year) of that organization closed,
            // reopened, checked (`period` `{org}:2026-01`).
            AuditEntity::Closing => Some(Whole {
                parts: &[AuditEntity::Period],
                bound: PartsBound::Object,
            }),
            AuditEntity::Document
            | AuditEntity::Catalog
            | AuditEntity::Organization
            | AuditEntity::Norm
            | AuditEntity::Norms
            | AuditEntity::Setting
            | AuditEntity::Settings
            | AuditEntity::Rates
            | AuditEntity::Period
            | AuditEntity::User
            | AuditEntity::Role
            | AuditEntity::Base
            | AuditEntity::System
            | AuditEntity::ReportVariant
            | AuditEntity::Account
            | AuditEntity::Policy
            | AuditEntity::DiiaCityStatus
            | AuditEntity::Engine
            | AuditEntity::Report
            | AuditEntity::Reference
            | AuditEntity::Attachment
            | AuditEntity::UiPrefs => None,
        }
    }

    fn object_of(self) -> Option<AuditEntity> {
        match self {
            // The lock date, the policy, the numbering, the status of an organization X: the
            // organization, the item X of the catalog `organization`.
            AuditEntity::Organization => Some(AuditEntity::Catalog),
            AuditEntity::Document
            | AuditEntity::Catalog
            | AuditEntity::Norm
            | AuditEntity::Norms
            | AuditEntity::Setting
            | AuditEntity::Settings
            | AuditEntity::Rates
            | AuditEntity::Period
            | AuditEntity::Closing
            | AuditEntity::User
            | AuditEntity::Role
            | AuditEntity::Access
            | AuditEntity::Base
            | AuditEntity::System
            | AuditEntity::ReportVariant
            | AuditEntity::Account
            | AuditEntity::Policy
            | AuditEntity::DiiaCityStatus
            | AuditEntity::Engine
            | AuditEntity::Report
            | AuditEntity::Reference
            | AuditEntity::Attachment
            | AuditEntity::UiPrefs => None,
        }
    }
}

/// An object kind from the registry of the app ([`crate::App::audit_entities`]): the entity of a
/// journal record ([`super::AuditEntry::entity`]) and of a feed change
/// ([`crate::WriteCtx::notify`]). It is made only from a value of a declared list
/// ([`AuditEntities`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityKind {
    code: &'static str,
    label: &'static str,
    journaled: bool,
    echo_of: Option<AuditEntity>,
    whole: Option<Whole>,
    object_of: Option<AuditEntity>,
}

impl EntityKind {
    /// The code the journal and the feed store.
    pub const fn code(self) -> &'static str {
        self.code
    }

    /// The name of the object kind.
    pub const fn label(self) -> &'static str {
        self.label
    }

    /// Whether a change of this kind without its own record becomes a generic journal record
    /// ([`AuditEntities::journaled`]).
    pub const fn journaled(self) -> bool {
        self.journaled
    }

    /// The kind of the object a change of this kind is recorded as ([`AuditEntities::echo_of`]):
    /// itself, or the kind of the object it echoes.
    pub fn object(self) -> EntityKind {
        match self.echo_of {
            Some(object) => EntityKind::from(object),
            None => self,
        }
    }

    /// Whether a change of this kind announces a whole of parts ([`AuditEntities::whole`]).
    pub fn is_whole(self) -> bool {
        self.whole.is_some()
    }

    /// The kind under which a record of this kind is counted as an object
    /// ([`AuditEntities::object_of`]): itself or the kind of the object it is about (`organization`
    /// X → `catalog` X). Two records `(kind, id)` belong to one object when their identities and
    /// ids are equal.
    pub fn identity(self) -> EntityKind {
        match self.object_of {
            Some(object) => EntityKind::from(object),
            None => self,
        }
    }

    /// One object, one record: whether a record of this kind with id `id` repeats the record
    /// `(other, other_id)` in its operation, that is, it is the same object under another kind
    /// ([`AuditEntities::echo_of`]) or a whole of which `(other, other_id)` is a part within its
    /// bound ([`AuditEntities::whole`]). The generic record of a feed change is not written when it
    /// would repeat a record of the operation; the case runner checks that no operation keeps such
    /// a pair.
    pub fn repeats(self, id: &str, other: EntityKind, other_id: &str) -> bool {
        if other == self {
            return false;
        }
        (self.object() == other && id == other_id)
            || self.whole.is_some_and(|w| w.covers(id, other, other_id))
    }

    /// All the kinds of the list `E`.
    pub fn all_of<E: AuditEntities>() -> impl Iterator<Item = EntityKind> {
        E::VALUES.iter().map(|e| EntityKind::from(*e))
    }
}

impl<E: AuditEntities> From<E> for EntityKind {
    fn from(e: E) -> Self {
        EntityKind {
            code: e.code(),
            label: e.entity_label(),
            journaled: e.journaled(),
            echo_of: e.echo_of(),
            whole: e.whole(),
            object_of: e.object_of(),
        }
    }
}

/// `(entity, action, label)`; `None` matches any entity.
pub const ACTIONS: &[(Option<AuditEntity>, &str, &str)] = &[
    (Some(AuditEntity::Document), "CREATE", "Створено"),
    (Some(AuditEntity::Document), "SAVE", "Змінено"),
    (Some(AuditEntity::Document), "POST", "Проведено"),
    (Some(AuditEntity::Document), "REPOST", "Перепроведено"),
    (
        Some(AuditEntity::Document),
        "UNPOST",
        "Скасовано проведення",
    ),
    (
        Some(AuditEntity::Document),
        "MARK_DELETED",
        "Позначено на вилучення",
    ),
    (
        Some(AuditEntity::Document),
        "UNMARK_DELETED",
        "Знято позначку на вилучення",
    ),
    (
        Some(AuditEntity::Document),
        "RESTORE_VERSION",
        "Відновлено з попередньої версії",
    ),
    (
        Some(AuditEntity::Document),
        "SYSTEM_UPDATE",
        "Оновлено службовий документ",
    ),
    (
        Some(AuditEntity::Document),
        "ATTACH_FILE",
        "Прикріплено файл",
    ),
    (
        Some(AuditEntity::Document),
        "DETACH_FILE",
        "Позначено на вилучення файл",
    ),
    (
        Some(AuditEntity::Document),
        "RESTORE_FILE",
        "Знято позначку на вилучення з файлу",
    ),
    (Some(AuditEntity::Catalog), "CREATE", "Створено"),
    (Some(AuditEntity::Catalog), "SAVE", "Змінено"),
    (
        Some(AuditEntity::Catalog),
        "ATTACH_FILE",
        "Прикріплено файл",
    ),
    (
        Some(AuditEntity::Catalog),
        "DETACH_FILE",
        "Позначено на вилучення файл",
    ),
    (
        Some(AuditEntity::Catalog),
        "RESTORE_FILE",
        "Знято позначку на вилучення з файлу",
    ),
    (
        Some(AuditEntity::Catalog),
        "MARK_DELETED",
        "Позначено на вилучення",
    ),
    (
        Some(AuditEntity::Catalog),
        "UNMARK_DELETED",
        "Знято позначку на вилучення",
    ),
    (
        Some(AuditEntity::Catalog),
        "RESTORE_VERSION",
        "Відновлено з попередньої версії",
    ),
    (
        Some(AuditEntity::Organization),
        "SET_LOCK",
        "Змінено дату заборони змін",
    ),
    (
        Some(AuditEntity::Organization),
        "SET_POLICY",
        "Змінено облікову політику",
    ),
    (
        Some(AuditEntity::Organization),
        "SETUP",
        "Налаштовано організацію",
    ),
    // The «Початковий номер» of a document type's numbering in a year.
    (
        Some(AuditEntity::Organization),
        "SET_NUMBERING_START",
        "Змінено початковий номер нумерації",
    ),
    (
        Some(AuditEntity::Organization),
        "SET_DIIA_CITY_STATUS",
        "Змінено статус резидента Дія Сіті",
    ),
    // An edition of an organization's analytics rules from a date.
    (
        Some(AuditEntity::Organization),
        "SET_ANALYTICS_RULES",
        "Змінено правила аналітики організації",
    ),
    (
        Some(AuditEntity::Norm),
        "SET",
        "Записано версію норми законодавства",
    ),
    (
        Some(AuditEntity::Norm),
        "WITHDRAW",
        "Вилучено версію норми законодавства",
    ),
    (
        Some(AuditEntity::Norm),
        "IMPORT_SERIES",
        "Завантажено помісячний ряд норми",
    ),
    (
        Some(AuditEntity::Reference),
        "REFERENCE_DATA_APPLY",
        "Оновлено довідкові дані",
    ),
    (
        Some(AuditEntity::Setting),
        "SET",
        "Змінено налаштування програми",
    ),
    (
        Some(AuditEntity::Setting),
        "RESET",
        "Налаштуванню повернуто типове значення",
    ),
    (Some(AuditEntity::Rates), "SET", "Встановлено курс"),
    (Some(AuditEntity::Period), "CLOSE_MONTH", "Закрито місяць"),
    (Some(AuditEntity::Period), "REOPEN_MONTH", "Відкрито місяць"),
    // The trial re-closing of a stale month gave its closing to the row
    (
        Some(AuditEntity::Period),
        "TRIAL_KEPT",
        "Перевірено закритий місяць: зміни не впливають на закриття",
    ),
    (
        Some(AuditEntity::Period),
        "UNLOCK_FILED_YEAR",
        "Дату заборони змін перенесено в рік з поданою фінзвітністю",
    ),
    (Some(AuditEntity::Period), "CLOSE_YEAR", "Закрито рік"),
    (
        Some(AuditEntity::User),
        "USER_CREATE",
        "Створено користувача",
    ),
    (
        Some(AuditEntity::User),
        "USER_UPDATE",
        "Змінено користувача",
    ),
    (
        Some(AuditEntity::User),
        "USER_DISABLE",
        "Вимкнено користувача",
    ),
    (
        Some(AuditEntity::User),
        "USER_ENABLE",
        "Увімкнено користувача",
    ),
    (Some(AuditEntity::User), "PASSWORD_SET", "Задано пароль"),
    (Some(AuditEntity::User), "PASSWORD_CLEAR", "Прибрано пароль"),
    (Some(AuditEntity::User), "LOGIN", "Увійшов"),
    (Some(AuditEntity::User), "LOGOUT", "Вийшов"),
    (Some(AuditEntity::User), "SESSION_END", "Сеанс завершено"),
    (
        Some(AuditEntity::User),
        "AGENT_TOKEN_CREATE",
        "Видано токен агента",
    ),
    (
        Some(AuditEntity::User),
        "AGENT_TOKEN_REVOKE",
        "Відкликано токен агента",
    ),
    (
        Some(AuditEntity::User),
        "AGENT_DELEGATION",
        "Агентові делеговано право запису",
    ),
    (
        Some(AuditEntity::User),
        "ROLES_SET",
        "Змінено ролі користувача",
    ),
    (Some(AuditEntity::Role), "ROLE_CREATE", "Створено роль"),
    (Some(AuditEntity::Role), "ROLE_SAVE", "Змінено роль"),
    (Some(AuditEntity::Role), "ROLE_COPY", "Створено копію ролі"),
    (
        Some(AuditEntity::Role),
        "ROLE_MARK_DELETED",
        "Позначено на вилучення роль",
    ),
    (
        Some(AuditEntity::Role),
        "ROLE_UNMARK_DELETED",
        "Знято позначку на вилучення з ролі",
    ),
    (
        Some(AuditEntity::Role),
        "ROLE_SEED",
        "Оновлено системну роль",
    ),
    (
        Some(AuditEntity::Role),
        "ROLE_SEED_ADD",
        "Додано системну роль",
    ),
    (
        Some(AuditEntity::Role),
        "ROLE_SEED_DROP",
        "Роль більше не системна",
    ),
    (Some(AuditEntity::Base), "CREATE", "Створено базу"),
    (Some(AuditEntity::Base), "RESET", "Базу скинуто"),
    (
        Some(AuditEntity::Base),
        "RESTORE",
        "Базу відновлено з резервної копії",
    ),
    (Some(AuditEntity::Base), "RENAME", "Базу перейменовано"),
    (Some(AuditEntity::Base), "COPY_FROM", "Базу скопійовано"),
    (Some(AuditEntity::Base), "MIGRATE", "Оновлено дані бази"),
    (
        Some(AuditEntity::Base),
        "SEED_DEMO",
        "Заповнено демо-даними",
    ),
    (
        Some(AuditEntity::Base),
        "NETWORK",
        "Змінено мережевий доступ",
    ),
    (
        Some(AuditEntity::Base),
        "BUG_TOKENS",
        "Змінено токени повідомлень про проблему",
    ),
    (Some(AuditEntity::Engine), "MIGRATE", "Оновлено дані бази"),
    (
        Some(AuditEntity::Account),
        "CHART_SYNC",
        "Ознаки рахунку оновлено до плану рахунків програми",
    ),
    (
        Some(AuditEntity::Account),
        "CHART_ADD",
        "Рахунок додано з плану рахунків програми",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "SAVE",
        "Змінено варіант звіту",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "MARK_DELETED",
        "Позначено на вилучення варіант звіту",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "UNMARK_DELETED",
        "Знято позначку на вилучення з варіанта звіту",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "SET_DEFAULT",
        "Вибрано типовий варіант звіту",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "UNSET_DEFAULT",
        "Скасовано типовий варіант звіту",
    ),
    (
        Some(AuditEntity::ReportVariant),
        "IMPORT",
        "Перенесено варіант звіту з браузера",
    ),
    // A document, a report or a catalog item exported to a file (`audit::export`).
    (Some(AuditEntity::Document), "EXPORT", "Вивантажено у файл"),
    (Some(AuditEntity::Report), "EXPORT", "Вивантажено у файл"),
    (Some(AuditEntity::Catalog), "EXPORT", "Вивантажено у файл"),
    (None, "SAVED", "Змінено"),
    (None, "CHANGED", "Змінено"),
    (None, "POSTED", "Проведено"),
    (None, "UNPOSTED", "Скасовано проведення"),
    (None, "DELETED", "Позначено на вилучення"),
    (None, "UNDELETED", "Знято позначку на вилучення"),
];

/// The Ukrainian label of an action; the code itself when unknown.
pub fn action_label(entity: &str, action: &str) -> String {
    // saturate: a kind of a module (or of an older build) has the labels of any kind
    let entity = AuditEntity::parse(entity);
    ACTIONS
        .iter()
        .find(|(e, a, _)| e.is_some() && *e == entity && *a == action)
        .or_else(|| ACTIONS.iter().find(|(e, a, _)| e.is_none() && *a == action))
        .map_or_else(|| action.to_string(), |(_, _, l)| (*l).to_string())
}

/// The label of a group.
pub fn kind_label(kind: &str) -> &'static str {
    // saturate: a kind not in the table is «Інше»
    AuditKind::parse(kind).map_or(AuditKind::Other.label(), AuditKind::label)
}

/// The platform's own group of a method by its name, or `None` when the name does not tell it:
/// 1. the namespaces of the platform: `doc`, `catalog`, `period`, `policy`, `params`, `rates`,
///    `user`, `auth`, `session`, `system`, `attachment`;
/// 2. the verb, the last segment of the name: `import` → import, `export`/`submit`/`approve` →
///    reporting, `close`/`reopen` → closing.
///
/// [`crate::App::audit_kind_of`] applies these rules, then the prefixes that the accounting core
/// registers (`PlatformHooks::audit_kinds`; the modules declare `Command::AUDIT_KIND`), then
/// [`AuditKind::Other`]; a use case's explicit `AUDIT_KIND` overrides them all.
pub fn kind_of(method: &str) -> Option<AuditKind> {
    // saturate: a method name without a dot is its own namespace
    let ns = method.split('.').next().unwrap_or(method);
    let by_ns = match ns {
        "doc" => Some(AuditKind::Document),
        "catalog" => Some(AuditKind::Catalog),
        "period" => Some(AuditKind::Period),
        "policy" | "norms" | "rates" | "settings" => Some(AuditKind::Settings),
        "user" | "auth" | "session" | "access" => Some(AuditKind::Users),
        "system" | "migrate" => Some(AuditKind::Base),
        "attachment" => Some(AuditKind::Files),
        _ => None,
    };
    // saturate: a method name without a dot has no verb
    let verb = method.rsplit_once('.').map_or("", |(_, v)| v);
    by_ns.or(match verb {
        "import" => Some(AuditKind::Import),
        "export" | "submit" | "approve" => Some(AuditKind::Reporting),
        "close" | "reopen" => Some(AuditKind::Closing),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_fall_into_groups() {
        assert_eq!(kind_of("doc.save"), Some(AuditKind::Document));
        // The platform namespace wins over the verb.
        assert_eq!(kind_of("norms.series.import"), Some(AuditKind::Settings));
        assert_eq!(
            kind_of("cash.bankStatement.import"),
            Some(AuditKind::Import)
        );
        assert_eq!(kind_of("retail.zReport.import"), Some(AuditKind::Import));
        assert_eq!(kind_of("regforms.export"), Some(AuditKind::Reporting));
        assert_eq!(kind_of("vat.erpn.submit"), Some(AuditKind::Reporting));
        assert_eq!(kind_of("statements.approve"), Some(AuditKind::Reporting));
        assert_eq!(kind_of("closing.month.close"), Some(AuditKind::Closing));
        assert_eq!(kind_of("closing.month.reopen"), Some(AuditKind::Closing));
        assert_eq!(kind_of("user.create"), Some(AuditKind::Users));
        assert_eq!(kind_of("access.userRoles.set"), Some(AuditKind::Users));
        // Only the last segment is the verb.
        assert_eq!(kind_of("vat.importX"), None);
        assert_eq!(kind_of("payroll.calculate"), None);
        assert_eq!(action_label("DOCUMENT", "POST"), "Проведено");
        assert_eq!(action_label("hr_thing", "SAVED"), "Змінено");
        assert_eq!(action_label("x", "y"), "y");
        assert!(
            AuditKind::ALL
                .iter()
                .all(|k| !kind_label(k.code()).is_empty())
        );
    }

    /// One object, one record: a feed change repeats the record of the object it echoes (same id)
    /// or of a part of the whole it announces, but never itself or another object.
    #[test]
    fn a_change_of_the_feed_repeats_the_record_of_its_object() {
        let k = |e: AuditEntity| EntityKind::from(e);
        assert!(k(AuditEntity::Settings).repeats("a.b", k(AuditEntity::Setting), "a.b"));
        assert!(!k(AuditEntity::Settings).repeats("a.b", k(AuditEntity::Setting), "a.c"));
        assert!(k(AuditEntity::Norms).repeats("min_wage", k(AuditEntity::Norm), "min_wage"));
        for feed in [
            AuditEntity::Period,
            AuditEntity::Policy,
            AuditEntity::DiiaCityStatus,
        ] {
            assert!(k(feed).repeats("org", k(AuditEntity::Organization), "org"));
            assert_eq!(k(feed).object(), k(AuditEntity::Organization));
        }
        // A whole over the entire database: any record of a part, whatever its id.
        assert!(k(AuditEntity::Access).repeats("roles", k(AuditEntity::User), "u1"));
        assert!(k(AuditEntity::Access).repeats("roles", k(AuditEntity::Role), "r1"));
        // A whole over one object: only the records of that object's parts. The closing of
        // organization B does not cover the month of organization A.
        assert!(k(AuditEntity::Closing).repeats("org", k(AuditEntity::Period), "org:2026-01"));
        assert!(k(AuditEntity::Closing).repeats("org", k(AuditEntity::Period), "org:2026"));
        assert!(!k(AuditEntity::Closing).repeats("orgb", k(AuditEntity::Period), "orga:2026-01"));
        assert!(!k(AuditEntity::Closing).repeats("org", k(AuditEntity::Period), "org2:2026-01"));
        assert!(!k(AuditEntity::Closing).repeats("org", k(AuditEntity::Period), "org"));
        assert!(!k(AuditEntity::Closing).repeats("org", k(AuditEntity::Organization), "org"));
        // The object itself, two objects of one kind, the reverse direction: no repeat.
        assert!(!k(AuditEntity::Setting).repeats("a.b", k(AuditEntity::Setting), "a.b"));
        assert!(!k(AuditEntity::Setting).repeats("a.b", k(AuditEntity::Settings), "a.b"));
        assert!(!k(AuditEntity::Catalog).repeats("org", k(AuditEntity::Organization), "org"));
        assert_eq!(k(AuditEntity::Setting).object(), k(AuditEntity::Setting));
        // A part is no whole, an echoed object is neither an echo nor a whole (one step each).
        for e in AuditEntity::ALL {
            for p in e.whole().map_or(&[][..], |w| w.parts) {
                assert!(p.whole().is_none(), "{e:?} → {p:?}");
            }
            if let Some(o) = e.echo_of() {
                assert!(
                    o.echo_of().is_none() && o.whole().is_none(),
                    "{e:?} → {o:?}"
                );
            }
        }
    }

    /// One object, counted once: a record of an organization's settings is about the organization's
    /// card with the same id. The identity is one step and names a kind that is a separate object.
    #[test]
    fn the_settings_of_an_organization_are_the_object_of_its_card() {
        let k = |e: AuditEntity| EntityKind::from(e);
        assert_eq!(
            k(AuditEntity::Organization).identity(),
            k(AuditEntity::Catalog)
        );
        assert_eq!(k(AuditEntity::Catalog).identity(), k(AuditEntity::Catalog));
        assert_eq!(k(AuditEntity::Period).identity(), k(AuditEntity::Period));
        // Two explicit records of one object: neither repeats the other.
        assert!(!k(AuditEntity::Organization).repeats("org", k(AuditEntity::Catalog), "org"));
        assert!(!k(AuditEntity::Catalog).repeats("org", k(AuditEntity::Organization), "org"));
        for e in AuditEntity::ALL {
            if let Some(o) = e.object_of() {
                assert!(
                    o.object_of().is_none() && o.echo_of().is_none() && o.whole().is_none(),
                    "{e:?} → {o:?}"
                );
                assert!(e.echo_of().is_none() && e.whole().is_none(), "{e:?}");
            }
        }
    }
}
