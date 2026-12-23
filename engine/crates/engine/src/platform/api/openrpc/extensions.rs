//! The registry of the `x-*` extensions of `rpc.discover`. Every extension is declared once, here:
//! its key, the document levels it appears at, the shape of its value (a code of a closed set, with
//! its explanation where there is one), a Ukrainian explanation and the code that reads it.
//!
//! * The generator writes an extension only through [`Ext`] ([`PutExt::put`], [`Ext::key`]): a key
//!   that is not a variant does not compile.
//! * The mechanism (levels, shapes, the walk of a document) is the kit's (`rpc_kit::extensions`),
//!   shared by every document the kit builds; the description of the assistant service has its own
//!   registry on it, in the service. The keys the kit writes itself (`x-livr`, `x-semantic`) are
//!   declared by the kit ([`Kit`]); the rows here repeat them only with their readers.
//! * [`problems`] walks a whole document and reports an unregistered key, a key on the wrong level,
//!   a value of another shape or a code outside its set
//!   (`server/tests/api_docs.rs::the_extensions_are_registered`, with no list of exceptions). It
//!   guards the few keys that other crates write as text (`kernel`: `x-scale`, `x-maxUnits`;
//!   `regforms`: `x-form`, `x-methods`).
//! * The column «Хто читає» is checked both ways against the code of each reader
//!   ([`Consumer::code`], [`reader_problems`]). The assistant service is a separate workspace that
//!   the program does not know about (`cargo xtask check-deps`, check `edition`), so it checks its
//!   own reading on its side, against the extension table.
//! * [`markdown`] is the extension table for the documentation (the golden test `api_v2_extensions`
//!   keeps it up to date).

use serde_json::{Map, Value};

pub use rpc_kit::extensions::{Codes, ExtensionKey, Kit, Level, Shape, key};

use crate::platform::api::openrpc::bodies::Moment;
use crate::usecase::{Effect, Hold, Irreversibility, MethodKind, RECEIPT_KINDS, Speed, TrialClass};

/// The code that reads an extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Consumer {
    /// The levels of acquaintance of the engine (`api.overview`, `api.module`, `api.method`,
    /// `api.schema`, `api.prompt`).
    Levels,
    /// The client (Flutter): forms, the screen «Опис API».
    Client,
    /// Another edition's channel for agents (a `channel-*` crate outside the program): the user's
    /// consent, the dry run. The open program does not contain its code (check `edition`), so, like
    /// the assistant, the edition compares what its channel reads with this column itself, both
    /// ways.
    Channel,
    /// The program's built-in AI assistant (a separate service). The program does not know its code
    /// (check `edition`), so the service compares what it reads with the extension table itself,
    /// both ways.
    Assistant,
    /// The driver of the browser sessions of the client (`drive.js`), a tool outside the program:
    /// it compares what it reads with this column itself, both ways, as the channel does.
    Driver,
    /// The server: the dispatcher, the compression of answers.
    Server,
    /// The pages `docs/api/*.md` (`ledgerd api-docs`).
    ApiDocs,
    /// An agent or a script that reads the document itself.
    Agent,
}

/// Where the code of a reader lives and how it names a key.
#[derive(Debug, Clone, Copy)]
pub struct Code {
    /// Files and folders relative to the program root. A file belongs to the reader whose path is
    /// its longest prefix (`server/src/api_docs.rs` belongs to `docs/api`, the rest of `server/src`
    /// to the server).
    pub paths: &'static [&'static str],
    /// The code may name a key by its variant (`Ext::Effect`), not only by its text.
    pub typed: bool,
    /// The code also speaks HTTP, whose tokens may start with `x-` (the content coding `x-gzip`,
    /// RFC 9110 §8.4.1.3), so there an `x-…` text that is not a key of the document is not treated
    /// as a read key. Elsewhere every `x-…` the code names is a key of the registry
    /// (`the_readers_of_the_extensions_read_them`).
    pub http: bool,
}

impl Consumer {
    /// Every reader.
    pub const ALL: &'static [Consumer] = &[
        Consumer::Levels,
        Consumer::Client,
        Consumer::Channel,
        Consumer::Assistant,
        Consumer::Driver,
        Consumer::Server,
        Consumer::ApiDocs,
        Consumer::Agent,
    ];

    /// The reader's code. The column «Хто читає» is checked against it both ways: a listed reader
    /// reads the key, and a read key lists its reader
    /// (`server/tests/api_docs.rs::the_readers_of_the_extensions_read_them`). `None` for a reader
    /// outside the program's code (an agent or a script reading the document itself; the assistant
    /// service, another edition's channel and the browser driver, which check themselves).
    pub const fn code(self) -> Option<Code> {
        match self {
            Consumer::Levels => Some(Code {
                paths: &[
                    "engine/crates/engine/src/platform/api/openrpc/discovery.rs",
                    "engine/crates/engine/src/platform/api/openrpc/prompt.rs",
                ],
                typed: true,
                http: false,
            }),
            Consumer::Client => Some(Code {
                paths: &["engine/app/lib"],
                typed: false,
                http: false,
            }),
            Consumer::Server => Some(Code {
                paths: &["engine/crates/server/src"],
                typed: true,
                http: true,
            }),
            Consumer::ApiDocs => Some(Code {
                paths: &["engine/crates/server/src/api_docs.rs"],
                typed: true,
                http: false,
            }),
            // The code of another edition, a tool outside the program or nobody: a channel of
            // agents, the assistant and the driver check themselves (`Consumer::Channel`,
            // `Consumer::Assistant`, `Consumer::Driver`).
            Consumer::Channel | Consumer::Assistant | Consumer::Driver | Consumer::Agent => None,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Consumer::Levels => "рівні `api.*`",
            Consumer::Client => "клієнт",
            Consumer::Channel => "канал агентів",
            Consumer::Assistant => "помічник",
            Consumer::Driver => "драйвер e2e",
            Consumer::Server => "сервер",
            Consumer::ApiDocs => "`docs/api`",
            Consumer::Agent => "агент",
        }
    }
}

/// The declaration of one extension of the program: its key, levels, shape and text (one
/// [`ExtensionKey`] of the kit's mechanism) and its readers.
#[derive(Debug, Clone, Copy)]
pub struct Def {
    /// The key in the document.
    pub key: &'static str,
    /// The levels it appears at.
    pub levels: &'static [Level],
    /// The shape of its value.
    pub shape: Shape,
    /// What it means, in Ukrainian.
    pub text: &'static str,
    /// The code that reads it.
    pub consumers: &'static [Consumer],
}

impl Def {
    const fn of(k: ExtensionKey, consumers: &'static [Consumer]) -> Def {
        Def {
            key: k.key,
            levels: k.levels,
            shape: k.shape,
            text: k.text,
            consumers,
        }
    }

    /// The declaration without its readers (for the walk of the kit).
    pub const fn decl(self) -> ExtensionKey {
        key(self.key, self.levels, self.shape, self.text)
    }
}

use Level as L;

const SCHEMA: &[Level] = &[L::Schema, L::Field];
const FIELD: &[Level] = &[L::Field];
const COMPONENT: &[Level] = &[L::Schema];
const METHOD: &[Level] = &[L::Method];
const DOCUMENT: &[Level] = &[L::Document];

macro_rules! extensions {
    ($($(#[$doc:meta])* $variant:ident => $decl:expr, [$($c:ident),*];)*) => {
        /// An extension of `rpc.discover`: every key the document may carry.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Ext { $($(#[$doc])* $variant,)* }

        impl Ext {
            /// Every extension, in the order of the registry.
            pub const ALL: &'static [Ext] = &[$(Ext::$variant,)*];

            /// The name of the variant, as code that names the key by its type writes it.
            pub const fn variant(self) -> &'static str {
                match self { $(Ext::$variant => stringify!($variant),)* }
            }

            /// The declaration.
            pub const fn def(self) -> Def {
                match self {
                    $(Ext::$variant => Def::of($decl, &[$(Consumer::$c),*]),)*
                }
            }
        }
    };
}

fn kinds() -> Vec<(&'static str, &'static str)> {
    MethodKind::ALL
        .iter()
        .map(|k| (k.code(), k.explain()))
        .collect()
}

fn speeds() -> Vec<(&'static str, &'static str)> {
    Speed::ALL.iter().map(|k| (k.code(), k.explain())).collect()
}

fn effects() -> Vec<(&'static str, &'static str)> {
    Effect::ALL
        .iter()
        .map(|k| (k.code(), k.explain()))
        .collect()
}

fn receipts() -> Vec<(&'static str, &'static str)> {
    RECEIPT_KINDS.to_vec()
}

fn irreversibility() -> Vec<(&'static str, &'static str)> {
    Irreversibility::ALL
        .iter()
        .map(|k| (k.code(), k.explain()))
        .collect()
}

fn holds() -> Vec<(&'static str, &'static str)> {
    Hold::ALL.iter().map(|h| (h.code(), h.explain())).collect()
}

fn trial_classes() -> Vec<(&'static str, &'static str)> {
    TrialClass::ALL
        .iter()
        .map(|c| (c.code(), c.explain()))
        .collect()
}

fn dry_runs() -> Vec<(&'static str, &'static str)> {
    vec![
        ("NEVER", "Пробного виконання немає"),
        ("PERSON", "Людина (і токен агента з записом)"),
        ("READ", "Також токен агента лише для читання"),
    ]
}

fn tag_kinds() -> Vec<(&'static str, &'static str)> {
    vec![
        ("MODULE", "Модуль"),
        ("NAMESPACE", "Простір методів (префікс назви)"),
        ("AREA", "Ділянка модуля зі своїм префіксом"),
    ]
}

fn audiences() -> Vec<(&'static str, &'static str)> {
    vec![
        ("PUBLIC", "Для агентів і скриптів"),
        ("CLIENT", "Лише для інтерфейсу програми"),
    ]
}

fn stabilities() -> Vec<(&'static str, &'static str)> {
    vec![
        ("STABLE", "Стабільний"),
        ("BETA", "Бета: може змінитися"),
        ("EXPERIMENTAL", "Експериментальний"),
    ]
}

fn agents() -> Vec<(&'static str, &'static str)> {
    vec![("NEVER", "Лише людина, навіть якщо токен агента дає запис")]
}

fn moments() -> Vec<(&'static str, &'static str)> {
    Moment::ALL.iter().map(|m| (m.code(), m.text())).collect()
}

extensions! {
    // the document
    /// The hash of the build's API description.
    ApiHash => key("x-apiHash", DOCUMENT, Shape::Text, "Хеш опису API збірки: ifNoneMatch рівнів api.*"), [Agent];
    /// Accounting concepts for an agent.
    Concepts => key("x-concepts", DOCUMENT, Shape::List, "Поняття обліку для агента (api.overview)"), [Levels];
    /// Conventions and explanations of the codes of a method.
    Conventions => key("x-conventions", DOCUMENT, Shape::List, "Домовленості й пояснення кодів моделі методу"), [Levels];
    /// The error catalogue.
    Errors => key("x-errors", DOCUMENT, Shape::Object, "Помилки за ключем: код, вид, що робити далі (next), схема data, global — може дати будь-який метод"), [Levels, ApiDocs];
    /// The recipes (not in the published document).
    Guides => key("x-guides", DOCUMENT, Shape::List, "Рецепти типових завдань (api.guide; в опублікованому документі немає)"), [Levels, ApiDocs];
    /// The validation rules of the params.
    Livr => Kit::Livr.def(), [Levels, Client, ApiDocs];
    /// The data model.
    Model => key("x-model", DOCUMENT, Shape::Object, "Модель даних: типи документів, довідники, звіти, розділи"), [Levels, ApiDocs];
    /// The modules.
    Modules => key("x-modules", DOCUMENT, Shape::List, "Модулі збірки"), [Levels, ApiDocs];
    /// The method namespaces.
    Namespaces => key("x-namespaces", DOCUMENT, Shape::List, "Простори методів (префікси назв)"), [Levels, ApiDocs];
    /// The note about the compact document.
    SharedSchemas => key("x-sharedSchemas", DOCUMENT, Shape::Text, "Схеми, що повторюються, записано один раз у components.schemas"), [Agent];
    /// A note on what the published document leaves out.
    Unpublished => key("x-unpublished", DOCUMENT, Shape::Text, "Чого немає в опублікованому документі і де це взяти"), [Agent];

    // a tag
    /// The kind of a tag.
    TagKind => key("x-tagKind", &[L::Tag], Shape::Code(tag_kinds), "Вид тегу"), [Agent];
    /// The module that owns.
    Module => key("x-module", &[L::Tag, L::Method, L::Schema], Shape::Text, "Модуль-власник (тег ділянки, метод, тип моделі)"), [Levels, Client, ApiDocs];

    // a method: its model
    /// The prefix of the method name.
    Namespace => key("x-namespace", METHOD, Shape::Text, "Простір методу — префікс назви (ділянку модуля каже тег AREA)"), [Levels, Client];
    /// The method kind.
    Kind => key("x-kind", METHOD, Shape::Code(kinds), "Вид методу: що бекенд робить з викликом"), [Levels, Client, ApiDocs];
    /// What the method changes.
    Effect => key("x-effect", METHOD, Shape::Code(effects), "Що змінює метод"), [Levels, Client, Channel, Assistant, Driver, ApiDocs];
    /// The speed of a query.
    Speed => key("x-speed", METHOD, Shape::Code(speeds), "Швидкість запиту (лише для QUERY)"), [Client, ApiDocs];
    /// When a query that depends on its params is fast.
    SpeedRule => key("x-speedRule", METHOD, Shape::Text, "Для DEPENDS_ON_PARAMS: за яких параметрів запит швидкий"), [Client, ApiDocs];
    /// The question to ask the user before the call.
    ConfirmText => key("x-confirmText", METHOD, Shape::Text, "Питання людині перед викликом: агент викликає лише після її згоди"), [Levels, Client, Channel, ApiDocs];
    /// Why the call cannot be undone.
    Irreversible => key("x-irreversible", METHOD, Shape::Code(irreversibility), "Дію звичайним шляхом не відкотити: причина (базу — лише з резервної копії, незбережене — ніяк); питання людині — x-confirmText"), [Levels, Client, ApiDocs];
    /// The method has no screen: an agent or an integration calls it.
    ApiOnly => key("x-apiOnly", METHOD, Shape::Text, "Методу немає на екрані програми — лише для агентів та інтеграцій: чому"), [Agent];
    /// Who may run the method with `dryRun: true`.
    DryRun => key("x-dryRun", METHOD, Shape::Code(dry_runs), "Хто може виконати метод з dryRun: true — зміну буде виконано й відкочено, відповідь — схема DryRunAnswer"), [Levels, Channel, ApiDocs];
    /// A trial (`crate::usecase::Trial`), which runs on the database writer and yields to a waiting
    /// writer; the value is its class.
    HoldsWriter => key("x-holdsWriter", METHOD, Shape::Code(trial_classes), "Пробний метод: виконується на записувачі бази й нічого не зберігає, поступаючись записам, що чекають, а `COMPUTATION` — ще й `INTERACTIVE` (рівний рангом чекає за ним); клас — що буде, коли поступився"), [ApiDocs, Agent];
    /// While it runs, the call blocks other writes to the database.
    BlocksOthers => key("x-blocksOthers", METHOD, Shape::True, "Поки виклик триває, інші записи в цю базу чекають"), [ApiDocs];
    /// The class of the writer hold ([`Hold`]), given only if it is not `CLICK`.
    Hold => key("x-hold", METHOD, Shape::Code(holds), "Скільки виклик (у довгої операції — один її крок) може тримати записувача бази; без ключа — CLICK"), [ApiDocs, Agent];
    /// A command's receipt or a query's file.
    Receipt => key("x-receipt", METHOD, Shape::Code(receipts), "Що дає виклик, крім відповіді: квитанція команди або файл запиту"), [ApiDocs];

    // A method: who and how.
    /// How the call is recorded in the change journal.
    Audit => key("x-audit", METHOD, Shape::Object, "Як виклик записано в журнал змін"), [Client, ApiDocs];
    /// The right a call needs.
    Access => key("x-access", METHOD, Shape::Text, "Право, потрібне для виклику"), [Levels, Client];
    /// A method only a person calls.
    Agent => key("x-agent", METHOD, Shape::Code(agents), "Чи може метод викликати токен агента"), [Levels];
    /// The server modes the method exists in.
    ServerModes => key("x-serverModes", METHOD, Shape::Texts, "Режими сервера, у яких метод є"), [Client, ApiDocs];
    /// For whom the method is.
    Audience => key("x-audience", METHOD, Shape::Code(audiences), "Для кого метод"), [Levels, Client];
    /// The stability of the method.
    Stability => key("x-stability", METHOD, Shape::Code(stabilities), "Стабільність методу"), [Client];
    /// The version that brought the method.
    Since => key("x-since", METHOD, Shape::Text, "Версія, з якої метод є"), [Client];
    /// The methods around it.
    Workflow => key("x-workflow", METHOD, Shape::Object, "Пов'язані методи: перед цим, далі, зворотна дія, перегляд без запису, рецепти"), [Client, Channel];
    /// How the list pages.
    Paging => key("x-paging", METHOD, Shape::Object, "Як список ділиться на сторінки"), [Client, Assistant];
    /// The document types whose form calls the method.
    DocumentCommand => key("x-documentCommand", METHOD, Shape::Texts, "Типи документів, чия форма викликає метод (зворотний покажчик x-commands, з того самого джерела)"), [Client, ApiDocs];
    /// The calculation rules of the numbers.
    CalcRules => key("x-calcRules", &[L::Method, L::Schema], Shape::List, "Правила розрахунку чисел, які метод чи документ рахує"), [Agent];
    /// The rejections the method returns.
    Refusals => key("x-refusals", METHOD, Shape::Texts, "Відмови (data.kind помилки), які метод дає, крім загальних"), [Client];
    /// Error examples.
    ErrorExamples => key("x-errorExamples", METHOD, Shape::Examples, "Приклади помилок з YAML-випадків"), [Levels, Client, ApiDocs];
    /// The file with all the examples.
    ExamplesFile => key("x-examplesFile", METHOD, Shape::Text, "Файл з усіма прикладами, коли в документі лише частина"), [Levels, Client, ApiDocs];
    /// The params with conditions as one schema.
    ParamsSchema => key("x-paramsSchema", METHOD, Shape::Object, "Параметри з умовами однією JSON Schema"), [Agent];
    /// The method takes any params.
    ParamsFree => key("x-paramsFree", METHOD, Shape::True, "Метод приймає довільні параметри"), [Client];

    // a result, an example
    /// The result tables.
    Tables => key("x-tables", &[L::Result], Shape::List, "Таблиці результату"), [Client, ApiDocs];
    /// The result has no schema.
    Untyped => key("x-untyped", &[L::Result], Shape::True, "Результат без схеми (храповик: лише зменшується)"), [ApiDocs];
    /// What an example leaves out.
    Truncated => key("x-truncated", &[L::Example], Shape::Object, "Що скорочено в прикладі: шлях → скільки рядків пропущено"), [Client];

    // A schema, a field: references and values.
    /// What the value references.
    Ref => key("x-ref", SCHEMA, Shape::Object, "На що посилається значення: kind і type (довідник, документ, рахунок…)"), [Client];
    /// The body by its type.
    BodyRef => key("x-bodyRef", SCHEMA, Shape::Text, "Схема тіла за типом: doc:{type}, catalog:{type}, report:{code}"), [Levels, Client];
    /// The labels of enum values.
    EnumLabels => key("x-enumLabels", SCHEMA, Shape::Object, "Назви значень переліку українською"), [Client];
    /// The groups of enum values.
    GroupLabels => key("x-groupLabels", COMPONENT, Shape::Object, "Назви груп значень переліку"), [Agent];
    /// The values come from a method.
    ValuesFrom => key("x-valuesFrom", SCHEMA, Shape::Object, "Звідки значення: method — метод, що їх перелічує; dependsOn — поле, від якого вони залежать (виміри — вибраного в ньому регістра)"), [Client];
    /// The field chooses from a list.
    Choice => key("x-choice", FIELD, Shape::True, "Значення вибирають зі списку (поле-вибір форми)"), [Client];
    /// The program computes the field.
    Computed => key("x-computed", FIELD, Shape::True, "Поле рахує програма"), [Client];
    /// The form does not show the field.
    Hidden => key("x-hidden", FIELD, Shape::True, "Форма поле не показує"), [Client];
    /// Multiline text.
    Multiline => key("x-multiline", FIELD, Shape::True, "Текст у кілька рядків"), [Client];
    /// What the text is.
    Semantic => Kit::Semantic.def(), [Client];
    /// A field that is a party of the document.
    Party => key("x-party", FIELD, Shape::Object, "Поле-сторона документа (роль і хто це)"), [Client];
    /// A secret.
    Secret => key("x-secret", FIELD, Shape::True, "Секрет: відповідь не стискається, значення не потрапляє в помилки"), [Driver];
    /// An object with arbitrary keys.
    FreeForm => key("x-freeForm", FIELD, Shape::True, "Об'єкт довільних ключів"), [Client];

    // A schema, a field: requirements and conditions.
    /// Required at the moment of the body.
    Required => key("x-required", FIELD, Shape::Code(moments), "Поле обов'язкове в мить тіла: для проведення документа чи для елемента довідника; api.schema з цим purpose робить його required. Безумовно обов'язкові — JSON Schema required"), [Client];
    /// Required when.
    RequiredWhen => key("x-requiredWhen", FIELD, Shape::Condition, "Умова, за якої поле обов'язкове (в мить тіла, як x-required)"), [Client];
    /// Read only when.
    ReadOnlyWhen => key("x-readOnlyWhen", FIELD, Shape::Condition, "Умова, за якої поле лише для читання"), [Client];
    /// Visible when.
    VisibleWhen => key("x-visibleWhen", FIELD, Shape::Condition, "Умова, за якої поле видно"), [Client];
    /// The least value of a decimal.
    Minimum => key("x-minimum", SCHEMA, Shape::Number, "Найменше значення десяткового рядка"), [Client];
    /// The greatest value of a decimal.
    Maximum => key("x-maximum", SCHEMA, Shape::Number, "Найбільше значення десяткового рядка"), [Client];
    /// The greatest value is a setting.
    MaximumSetting => key("x-maximumSetting", SCHEMA, Shape::Text, "Найбільше значення — налаштування програми (код)"), [Agent];
    /// The digits after the point shown.
    Scale => key("x-scale", COMPONENT, Shape::Number, "Скільки знаків після крапки показувати"), [Client];
    /// The greatest whole part.
    MaxUnits => key("x-maxUnits", COMPONENT, Shape::Number, "Найбільша ціла частина числа"), [Client];

    // A schema, a field: registers.
    /// A register.
    Register => key("x-register", COMPONENT, Shape::Object, "Регістр: код, вид, назва"), [Agent];
    /// A register dimension.
    Dimension => key("x-dimension", FIELD, Shape::True, "Вимір регістра"), [Agent];
    /// A register resource.
    Resource => key("x-resource", FIELD, Shape::True, "Ресурс регістра"), [Agent];
    /// A resource in basis points.
    BasisPoints => key("x-basisPoints", FIELD, Shape::True, "Ресурс у базисних пунктах (сотих відсотка)"), [Agent];
    /// The currency of an amount.
    CurrencyOf => key("x-currencyOf", FIELD, Shape::Text, "Поле, що каже валюту суми"), [Agent];

    // A schema: the types of the model.
    /// A hierarchical catalog.
    Hierarchical => key("x-hierarchical", COMPONENT, Shape::Bool, "Довідник має групи"), [Client];
    /// A catalog whose items belong to an organization.
    OrgScoped => key("x-orgScoped", COMPONENT, Shape::Bool, "Елементи довідника належать організації"), [Client];
    /// A document that is posted.
    Postable => key("x-postable", COMPONENT, Shape::Bool, "Документ проводиться"), [Client];
    /// The documents it is entered on the basis of.
    BasedOn => key("x-basedOn", COMPONENT, Shape::Texts, "Типи документів, на підставі яких його вводять"), [Client];
    /// The form's commands.
    Commands => key("x-commands", COMPONENT, Shape::List, "Команди форми документа (метод і назва)"), [Levels, Client];
    /// The printed forms.
    PrintForms => key("x-printForms", COMPONENT, Shape::List, "Друковані форми документа"), [Client];
    /// A regulated form.
    Form => key("x-form", COMPONENT, Shape::Object, "Регламентна форма: код, норма, періоди"), [Levels, Client];
    /// The methods of a regulated form.
    Methods => key("x-methods", COMPONENT, Shape::Texts, "Методи регламентної форми чи правила розрахунку"), [Levels];
    /// A calculation rule, provided by another edition's explanations module. That edition's client
    /// reads it (the rule page of «Опис API»); this build's client does not.
    CalcRule => key("x-calcRule", COMPONENT, Shape::Object, "Правило розрахунку пояснення: норми, операнди, причини"), [Agent];
}

/// Keys the document no longer has, each with what now carries its information. The living
/// documentation and the code of the readers and the generator must not name them
/// (`server/tests/api_docs.rs::the_retired_extensions_are_named_nowhere`); records (`history`,
/// `qa`, `reports`, `adr`, `engine-requests`, a dated file) keep them
/// (`rpc_kit::extensions::living_docs`). A name here is never a key of [`Ext`].
pub const RETIRED: &[(&str, &str)] = &[
    ("x-area", "тег AREA і x-namespace"),
    ("x-errorData", "x-errors (data)"),
    ("x-errorHints", "x-errors (next)"),
    ("x-globalErrors", "x-errors (global)"),
    (
        "x-confirm",
        "x-confirmText, незворотні — ще й x-irreversible",
    ),
    ("x-readOnly", "x-effect"),
    ("x-permission", "x-access"),
    ("x-class", "x-kind"),
    ("x-dryRunAccess", "x-dryRun"),
    ("x-returnsDraft", "речення в описі методу"),
    ("x-requiredOnPost", "x-required: POST на полі"),
    ("x-requiredForItem", "x-required: ITEM на полі"),
    ("x-enumSource", "x-valuesFrom {method, dependsOn?}"),
];

impl Ext {
    /// The key in the document.
    pub const fn key(self) -> &'static str {
        self.def().key
    }

    /// The extension of `key`.
    pub fn of_key(key: &str) -> Option<Ext> {
        Ext::ALL.iter().copied().find(|e| e.key() == key)
    }

    /// The explanations of its codes (`x-conventions`), when it has a closed set.
    pub fn codes(self) -> Option<Vec<(&'static str, &'static str)>> {
        match self.def().shape {
            Shape::Code(codes) => Some(codes()),
            Shape::True
            | Shape::Bool
            | Shape::Text
            | Shape::Number
            | Shape::Texts
            | Shape::List
            | Shape::Examples
            | Shape::Object
            | Shape::Condition
            | Shape::Rule => None,
        }
    }
}

/// Writes an extension: the generator names a key only through [`Ext`].
pub trait PutExt {
    /// Sets `ext` to `value`.
    fn put(&mut self, ext: Ext, value: impl Into<Value>);
}

impl PutExt for Map<String, Value> {
    fn put(&mut self, ext: Ext, value: impl Into<Value>) {
        self.insert(ext.key().to_string(), value.into());
    }
}

/// Everything in `doc` that breaks the registry: an unregistered key, a key on the wrong level, a
/// value of another shape (the kit's walk, `rpc_kit::extensions::problems`). The values of the
/// extensions and the data of the examples are not walked: they are payload, not the document.
pub fn problems(doc: &Value) -> Vec<String> {
    rpc_kit::extensions::problems(
        doc,
        &|k| Ext::of_key(k).map(|e| e.def().decl()),
        "openrpc/extensions.rs",
    )
}

/// The errors in the column «Хто читає», given the keys that the code of each reader reads
/// (`reads`: every reader with [`Consumer::code`]; the test scans the code): a listed reader that
/// does not read the key, and a reader that reads a key but is not listed.
pub fn reader_problems(reads: &[(Consumer, Vec<Ext>)]) -> Vec<String> {
    let mut out = Vec::new();
    for (reader, keys) in reads {
        for e in Ext::ALL {
            let named = e.def().consumers.contains(reader);
            match (named, keys.contains(e)) {
                (true, false) => out.push(format!(
                    "{}: «Хто читає» каже «{}», а цей код ключа не читає — приберіть читача або прочитайте",
                    e.key(),
                    reader.label()
                )),
                (false, true) => out.push(format!(
                    "{}: його читає «{}», а «Хто читає» цього не каже",
                    e.key(),
                    reader.label()
                )),
                (true, true) | (false, false) => {}
            }
        }
    }
    out
}

/// The extension table for the documentation.
pub fn markdown() -> String {
    let mut t = String::from(
        "| Розширення | Рівень | Значення | Що каже | Хто читає |\n|---|---|---|---|---|\n",
    );
    for e in Ext::ALL {
        let d = e.def();
        let readers = d
            .consumers
            .iter()
            .map(|c| c.label())
            .collect::<Vec<_>>()
            .join(", ");
        t.push_str(&format!(
            "| `{}` | {} | {} | {} | {} |\n",
            d.key,
            rpc_kit::extensions::levels_label(d.levels),
            d.shape.label(),
            d.text,
            readers
        ));
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn every_key_is_declared_once() {
        let keys: Vec<ExtensionKey> = Ext::ALL.iter().map(|e| e.def().decl()).collect();
        let p = rpc_kit::extensions::declaration_problems(&keys);
        assert!(p.is_empty(), "{p:#?}");
        for e in Ext::ALL {
            assert!(!e.def().consumers.is_empty(), "{}", e.key());
        }
        for (old, _) in RETIRED {
            assert!(
                Ext::of_key(old).is_none(),
                "{old} is retired and registered"
            );
        }
    }

    #[test]
    fn a_reader_named_that_does_not_read_or_a_reader_not_named_is_a_problem() {
        // The client reads `x-effect` (named) and `x-secret` (not named); it does not read the rest
        // it is named for.
        let p = reader_problems(&[(Consumer::Client, vec![Ext::Effect, Ext::Secret])]);
        assert!(
            p.iter()
                .any(|x| x == "x-secret: його читає «клієнт», а «Хто читає» цього не каже"),
            "{p:#?}"
        );
        assert!(
            p.iter()
                .any(|x| x.starts_with("x-kind: «Хто читає» каже «клієнт»")),
            "{p:#?}"
        );
        assert!(!p.iter().any(|x| x.starts_with("x-effect")), "{p:#?}");
        // The agent has no code: nothing to compare.
        assert!(Consumer::Agent.code().is_none());
    }

    #[test]
    fn a_key_off_the_registry_or_its_level_is_a_problem() {
        let doc = json!({
            "x-apiHash": "sha256:1",
            "x-whatever": 1,
            "methods": [{"name": "a.b", "x-kind": "QUERY", "x-effect": "SOMETHING",
                         "x-postable": true,
                         "examples": [{"params": [{"name": "p", "value": {"x-data": 1}}],
                                       "result": {"value": {"x-kind": "data"}, "x-truncated": {}}}],
                         "params": [{"name": "p", "schema": {"type": "object",
                             "properties": {"x-apiHash": {"type": "string", "x-computed": true}}}}]}],
            "components": {"tags": {"m": {"x-tagKind": "MODULE"}},
                           "schemas": {"S": {"x-computed": true, "anyOf": [{"x-hidden": true}]}}}
        });
        let p = problems(&doc);
        assert_eq!(p.len(), 5, "{p:#?}");
        assert!(
            p.iter().any(|x| x.contains("x-whatever не зареєстровано")),
            "{p:#?}"
        );
        assert!(
            p.iter().any(|x| x.contains("x-effect = \"SOMETHING\"")),
            "{p:#?}"
        );
        assert!(
            p.iter().any(|x| x.contains("/methods/a.b/x-postable")),
            "{p:#?}"
        );
        assert!(
            p.iter()
                .any(|x| x.contains("/components/schemas/S/x-computed")),
            "{p:#?}"
        );
        assert!(
            p.iter().any(|x| x.contains("/S/anyOf/0/x-hidden")),
            "{p:#?}"
        );
    }
}
