//! The configuration of `ledgerd` from the command line, the environment and `settings.json`. The
//! program also runs in Docker, so everything can be set through the environment too.
//!
//! **One priority order for every setting** ([`resolve`]): a command-line flag > an environment
//! variable > `settings.json` of the data directory > the default. An empty variable counts as not
//! set. A value that cannot be read is a startup error that names the variable and what is
//! expected, never a silent default.
//!
//! **Secrets** ([`Var::secret`]): each one may come from a file, with its path in `<NAME>_FILE`
//! (Docker Swarm mounts its secrets as files under `/run/secrets/`); the trailing line break of the
//! file is dropped. Setting both is an error. A secret is never written to a database or the
//! catalog in clear text; [`Secret`] never prints its value.
//!
//! **What the interface may not change.** A `settings.json` setting given by the environment
//! ([`NetworkEnv`]) is shown read-only with the variable that sets it
//! (`server.network.get.fixedByEnvironment`), and `server.network.set` rejects changing it
//! (disabled with the reason, not silently).
//!
//! **Startup** ([`check_environment`]): an `OBLIK_*` the program does not know gets a warning in
//! the log with the closest known name (a typo must not pass silently); a variable of the other
//! command (`OBLIK_NETWORK` under `serve`) or a reserved one also gets a warning; a secret that
//! cannot be read, or a request for a reserved feature (PostgreSQL, files outside the database), is
//! an error.
//!
//! **The table** of the variables in the server installation guide is generated from [`VARS`]
//! ([`render_table`]), and the test `every_variable_the_code_reads_is_registered` keeps [`VARS`]
//! complete against the sources.

use std::path::Path;

use crate::paths::NetworkSettings;
use crate::serve::Limits;

/// A lookup of a variable of the environment (the process, or a map in the tests).
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Variable names. These are the ones read here; the others have their constants next to the code
/// that reads them, and all of them are in [`VARS`].
pub mod names {
    pub const DATA_DIR: &str = crate::paths::DATA_DIR_ENV;
    pub const ADDR: &str = "OBLIK_ADDR";
    pub const PORT: &str = crate::paths::PORT_ENV;
    pub const LISTEN: &str = "OBLIK_LISTEN";
    pub const NETWORK: &str = "OBLIK_NETWORK";
    pub const ALLOW_HOSTS: &str = "OBLIK_ALLOW_HOSTS";
    pub const NO_BROWSER: &str = crate::paths::NO_BROWSER_ENV;
    pub const ALLOW_ORIGINS: &str = "OBLIK_ALLOW_ORIGINS";
    pub const TRUSTED_PROXIES: &str = "OBLIK_TRUSTED_PROXIES";
    pub const CONNECTIONS: &str = "OBLIK_CONNECTIONS";
    pub const CLIENT_CONNECTIONS: &str = "OBLIK_CLIENT_CONNECTIONS";
    pub const SESSION_IDLE_HOURS: &str = "OBLIK_SESSION_IDLE_HOURS";
    pub const LOGIN_BY_NAME: &str = "OBLIK_LOGIN_BY_NAME";
    pub const OFFSITE_STATUS: &str = "OBLIK_OFFSITE_STATUS";
    pub const MIGRATIONS: &str = "OBLIK_MIGRATIONS";
    pub const RECLOSE_AFTER_UPDATE: &str = "OBLIK_RECLOSE_AFTER_UPDATE";
    pub const LOG_FORMAT: &str = "OBLIK_LOG_FORMAT";
    pub const HOLD_SLOWER: &str = "OBLIK_HOLD_SLOWER";
    pub const LOG_FILES: &str = "OBLIK_LOG_FILES";
    pub const SIGNING_KEYS: &str = crate::secrets::SIGNING_KEYS_ENV;
    pub const DELEGATION_SECRET: &str = crate::auth_delegated::DELEGATION_SECRET_ENV;
    pub const SERVER_ADMIN_PASSWORD: &str = "OBLIK_SERVER_ADMIN_PASSWORD";
    pub const PG_URL: &str = "OBLIK_PG_URL";
    pub const PG_ROLE: &str = "OBLIK_PG_ROLE";
    pub const BLOB_STORE: &str = "OBLIK_BLOB_STORE";
    pub const CHANNEL_JOBS: &str = "OBLIK_CHANNEL_JOBS";
    pub const AGENT_DRY_RUNS: &str = "OBLIK_AGENT_DRY_RUNS";
    pub const AGENT_DRY_RUN_KB: &str = "OBLIK_AGENT_DRY_RUN_KB";
    pub const AGENT_DRY_RUN_SECONDS: &str = "OBLIK_AGENT_DRY_RUN_SECONDS";
    /// The suffix of a variable that names the file holding a secret.
    pub const FILE_SUFFIX: &str = "_FILE";
}

/// Where a variable acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// `ledgerd app` (the desktop).
    App,
    /// `ledgerd serve` (and `ledgerd health` for `OBLIK_ADDR`).
    Serve,
    /// `ledgerd app` and `ledgerd serve`.
    Both,
    /// Every command that works with a data directory.
    Every,
    /// A command an edition adds (`crate::cli::ExtraCommand`), by its name: its variables come
    /// with it ([`crate::cli::ExtraCommand::vars`]).
    Command(&'static str),
    /// The build of `ledgerd` (`build.rs`), not its run.
    Build,
}

impl Scope {
    fn text(self) -> String {
        match self {
            Scope::App => "`app`".into(),
            Scope::Serve => "`serve`".into(),
            Scope::Both => "`app`, `serve`".into(),
            Scope::Every => "усі команди".into(),
            Scope::Command(name) => format!("`{name}`"),
            Scope::Build => "збірка".into(),
        }
    }

    /// Whether the variable acts in the command `started`.
    fn acts_in(self, started: Started) -> bool {
        match (self, started) {
            (Scope::Both | Scope::Every, _) => true,
            (Scope::App, Started::App) | (Scope::Serve, Started::Serve) => true,
            (Scope::App, Started::Serve)
            | (Scope::Serve, Started::App)
            | (Scope::Command(_) | Scope::Build, Started::App | Started::Serve) => false,
        }
    }
}

/// What a variable is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// A setting of the program.
    Active,
    /// Development, tests, diagnostics.
    Development,
    /// Named in the plans, not read yet (PostgreSQL, the store of large files).
    Reserved,
}

/// One variable of the environment `ledgerd` reads.
#[derive(Debug, Clone, Copy)]
pub struct Var {
    pub name: &'static str,
    /// The command-line flag that takes priority over it.
    pub flag: Option<&'static str>,
    pub scope: Scope,
    /// A secret: it may come from the file `<NAME>_FILE`.
    pub secret: bool,
    pub status: Status,
    /// What it sets (Ukrainian, Markdown: the cell of the table).
    pub what: &'static str,
}

/// A setting of the program (a variable of a command of an edition too,
/// [`crate::cli::ExtraCommand::vars`]).
pub const fn active(
    name: &'static str,
    flag: Option<&'static str>,
    scope: Scope,
    what: &'static str,
) -> Var {
    Var {
        name,
        flag,
        scope,
        secret: false,
        status: Status::Active,
        what,
    }
}

/// A secret setting: it may come from the file `<NAME>_FILE`.
pub const fn secret(
    name: &'static str,
    flag: Option<&'static str>,
    scope: Scope,
    what: &'static str,
) -> Var {
    Var {
        name,
        flag,
        scope,
        secret: true,
        status: Status::Active,
        what,
    }
}

const fn development(name: &'static str, scope: Scope, what: &'static str) -> Var {
    Var {
        name,
        flag: None,
        scope,
        secret: false,
        status: Status::Development,
        what,
    }
}

const fn reserved(name: &'static str, secret: bool, what: &'static str) -> Var {
    Var {
        name,
        flag: None,
        scope: Scope::Serve,
        secret,
        status: Status::Reserved,
        what,
    }
}

/// Every variable `ledgerd` reads, in the order of the variables table.
pub const VARS: &[Var] = &[
    active(
        names::DATA_DIR,
        Some("--data-dir"),
        Scope::Every,
        "тека даних: бази, каталог `catalog.db`, копії, кошик, журнал. Без нього — `--db` у `serve`; у `app` — тека даних користувача (`~/.local/share/virno`, `%LOCALAPPDATA%\\virno`). У `app` і службових командах файл портативного режиму `virno.portable.json` поруч із програмою важить більше за змінну",
    ),
    active(
        names::ADDR,
        Some("--addr"),
        Scope::Serve,
        "адреса з портом сервера, `0.0.0.0:8080`; типово `127.0.0.1:8080`. Її ж питає `ledgerd health`",
    ),
    active(
        names::PORT,
        Some("--port"),
        Scope::App,
        "порт десктопа на `127.0.0.1`; типово — збережений у `settings.json` (`port`) або 17380; зайнятий — наступні дев'ять; `0` — будь-який вільний",
    ),
    active(
        names::LISTEN,
        Some("--listen"),
        Scope::App,
        "адреса прослуховування десктопа замість `127.0.0.1` (`0.0.0.0` — доступ з мережі без зміни `settings.json`)",
    ),
    active(
        names::NETWORK,
        None,
        Scope::App,
        "мережевий доступ десктопа: `on` або `off` (`settings.json` → `network.enabled`, «Адміністрування → Мережевий доступ»); задане змінною інтерфейс не змінює",
    ),
    active(
        names::ALLOW_HOSTS,
        None,
        Scope::App,
        "додаткові імена комп'ютера, дозволені в заголовку `Host` з мережі, через кому: `buh-pc, buh-pc.local` (`settings.json` → `network.hostnames`); задане змінною інтерфейс не змінює",
    ),
    active(
        names::NO_BROWSER,
        Some("--no-browser"),
        Scope::App,
        "`1` — не відкривати браузер під час запуску, `0` — відкривати (`settings.json` → `openBrowser`, типово відкривати)",
    ),
    active(
        names::ALLOW_ORIGINS,
        Some("--allow-origin"),
        Scope::Both,
        "додаткові джерела веб-клієнта через кому, `https://books.example.com`; сторінки цього комп'ютера дозволено завжди, `*` — будь-яке джерело (`serve --db` з `--auth optional` `*` не приймає: запит без входу виконується від «Система»)",
    ),
    active(
        names::TRUSTED_PROXIES,
        Some("--trusted-proxy"),
        Scope::Serve,
        "адреси чи мережі зворотних проксі через кому (`10.0.0.5`, `10.0.0.0/8`, `::1`), чиєму `X-Forwarded-For` сервер довіряє",
    ),
    active(
        names::CONNECTIONS,
        None,
        Scope::Both,
        "скільки з'єднань відкрито водночас, ціле від 1 до 65536 (типово 512); решта чекає в черзі системи. Більше 512 — разом з межею відкритих файлів процесу (`LimitNOFILE` служби, `ulimit -n`): вона має бути щонайменше вдвічі більша, бо файли потрібні й базам",
    ),
    active(
        names::CLIENT_CONNECTIONS,
        None,
        Scope::Both,
        "скільки з'єднань водночас тримає один клієнт (адреса IPv4 чи мережа /64 IPv6), ціле від 1 до 65536; типово половина `OBLIK_CONNECTIONS`. Наступне дістає 429 з 1009 `BUSY`. За проксі з `OBLIK_TRUSTED_PROXIES` клієнт — адреса з `X-Forwarded-For`; без нього всі за проксі — один клієнт. Не менше за `OBLIK_CONNECTIONS` — межі на клієнта немає",
    ),
    active(
        names::SESSION_IDLE_HOURS,
        None,
        Scope::Both,
        "через скільки годин бездіяльності сеанс завершується, від 1 до 168 (`settings.json` → `network.idleHours`, типово 12); задане змінною інтерфейс не змінює",
    ),
    active(
        names::LOGIN_BY_NAME,
        None,
        Scope::Serve,
        "`on` або `off` (типово): сервер з текою даних не показує назв баз та імен людей до входу, а екран входу просить їх ввести; після входу людина бачить лише свою базу. Для сервера, відкритого в інтернет",
    ),
    active(
        names::OFFSITE_STATUS,
        None,
        Scope::Serve,
        "файл зі станом резервних копій поза цим сервером, який пише скрипт копіювання (`deploy/backup/virno-backup.sh`); програма показує цей стан у «Керування базами» і в «Резервні копії» бази. Без змінної про такі копії не йдеться",
    ),
    active(
        names::MIGRATIONS,
        Some("--migrations"),
        Scope::Serve,
        "оновлення баз старішої версії (лише з текою даних): `on-open` (типово) або `external` — лише `ledgerd migrate`",
    ),
    active(
        names::RECLOSE_AFTER_UPDATE,
        Some("--reclose-after-update"),
        Scope::Both,
        "`on` або `off`: після оновлення програми сервер сам у фоні перезакриває закриті місяці баз, у яких змінилися лише вбудовані норми (місяці, змінені бухгалтером, лишає з причиною; `ledgerd bases reclose-after-update` — те саме з консолі). Типово `on` в `app`, `off` у `serve`",
    ),
    active(
        names::LOG_FORMAT,
        Some("--log-format"),
        Scope::Serve,
        "`text` (типово: консоль і файли `logs/`) або `json` (рядок JSON на подію в stdout — для контейнера; файли — `OBLIK_LOG_FILES`)",
    ),
    active(
        names::LOG_FILES,
        None,
        Scope::Serve,
        "`on` або `off` (типово): з `json` і текою даних ті самі рядки ще й у `logs/ledgerd-РРРР-ММ-ДД.jsonl`, 14 днів — для аналітики стенда, якій тоді досить тому даних",
    ),
    active(
        names::HOLD_SLOWER,
        None,
        Scope::Both,
        "у скільки разів ця машина повільніша за x86, на якому задано бюджети тримання записувача бази (типово 1; Raspberry Pi стенда — `2.2`): довгі операції ділять роботу на кроки за цим бюджетом, а виклик чи крок понад нього — попередження в журналі сервера й лічильник `/health` → `holds`",
    ),
    active(
        names::CHANNEL_JOBS,
        None,
        Scope::Both,
        "скільки запитів каналів агентів складу програми виконуються водночас, ціле від 1 до 256 (типово 64); решта чекає своєї черги, а після межі очікування дістає 503 `BUSY`. Більше — коли з програмою одночасно говорить багато агентів; нечислове чи поза межами значення зупиняє запуск",
    ),
    active(
        names::AGENT_DRY_RUNS,
        None,
        Scope::Both,
        "скільки пробних запусків (`dryRun`) запису й проведення документа дозволено токену агента лише для читання за хвилину, ціле від 1 до 600 (типово 20). Межа — на сеанс людини (делегований токен) чи на токен агента; понад неї — 1009 `BUSY` з `retryAfterMs`, нічого не виконано. Пробний запуск стоїть у черзі запису бази, тож межа не дає помічникові гальмувати бухгалтерів; нечислове чи поза межами значення зупиняє запуск",
    ),
    active(
        names::AGENT_DRY_RUN_KB,
        None,
        Scope::Both,
        "найбільший розмір параметрів одного пробного запуску (`dryRun`) з токеном агента лише для читання, КБ, ціле від 1 до 32768 (типово 512). Більший — 1001 на полі `dryRun` до розбору документа й до черги запису: великий документ перевіряє людина. Нечислове чи поза межами значення зупиняє запуск",
    ),
    active(
        names::AGENT_DRY_RUN_SECONDS,
        None,
        Scope::Both,
        "скільки секунд за хвилину пробні запуски з токеном агента лише для читання можуть тримати чергу запису бази — на сеанс людини чи токен, ціле від 1 до 60 (типово 5). Вичерпано — 1009 `BUSY` з `retryAfterMs`. Нечислове чи поза межами значення зупиняє запуск",
    ),
    secret(
        names::SIGNING_KEYS,
        None,
        Scope::Both,
        "ключі підпису сервера, JSON `[{\"kid\": …, \"key\": <32 байти base64>}]`, перший підписує; однакові на всіх процесах. Без неї — `secrets.json` теки даних (перший запуск створює ключ)",
    ),
    secret(
        names::DELEGATION_SECRET,
        None,
        Scope::Both,
        "секрет прив'язки делегованих токенів агента, 32 байти base64. Лише там, де одну базу обслуговує кілька процесів, і лише з секрету оркестратора — ніколи поруч із базами й у копіях. Без неї секрет живе лише в пам'яті процесу: перезапуск робить видані делеговані токени застарілими",
    ),
    secret(
        names::SERVER_ADMIN_PASSWORD,
        None,
        Scope::Both,
        "пароль адміністратора програми для серверних дій (нова база й її перший користувач, видалити чи скинути базу, у яку не ввійти, мережевий доступ, токени повідомлень про проблему, журнал серверних дій). Поки задано, діє він, а не пароль зі службової бази, туди не пишеться й з програми не змінюється; без нього на сервері (`serve --data-dir`) пароль задає лише `ledgerd server set-admin-password`",
    ),
    secret(
        crate::bug_report::github::ISSUES_TOKEN_ENV,
        None,
        Scope::Both,
        "токен GitHub для issue повідомлень про проблему — лише на сервері команди, разом з `OBLIK_BUG_REPO` і `OBLIK_BUG_FILES_REPO`; у збірку не вшивається",
    ),
    secret(
        crate::bug_report::github::FILES_TOKEN_ENV,
        None,
        Scope::Both,
        "токен GitHub для файлів повідомлень про проблему — лише на сервері команди; у збірку не вшивається",
    ),
    active(
        crate::bug_report::relay::RELAY_URL_ENV,
        None,
        Scope::Both,
        "адреса сервера повідомлень про проблему, куди програма надсилає повідомлення (`https://<сайт>/api/bug`); типово — та, яку назвала збірка (скрипт релізу `build.sh`), відкрита збірка без неї повідомлень не має",
    ),
    development(
        crate::bug_report::github::API_URL_ENV,
        Scope::Both,
        "адреса API GitHub повідомлень про проблему (тести — підставний сервер), типово `https://api.github.com`",
    ),
    development(
        crate::bug_report::github::REPO_ENV,
        Scope::Both,
        "репозиторій issue повідомлень про проблему, `власник/назва`: із ним і `OBLIK_BUG_FILES_REPO` сервер команди надсилає повідомлення на GitHub сам, а не на сервер повідомлень",
    ),
    development(
        crate::bug_report::github::FILES_REPO_ENV,
        Scope::Both,
        "репозиторій файлів повідомлень про проблему, `власник/назва`",
    ),
    development(
        crate::bug_report::github::FILES_BRANCH_ENV,
        Scope::Both,
        "гілка файлів повідомлень про проблему, типово `main`",
    ),
    active(
        crate::reference_data::DIR_ENV,
        None,
        Scope::Every,
        "тека пакетів довідкових даних (`*.oblikdata`) перед `data/packs` поруч із `ledgerd`; в образі стенда — `/packs`",
    ),
    active(
        crate::reference_data::UNSIGNED_ENV,
        None,
        Scope::Every,
        "`1` — приймати пакети довідкових даних без чинного підпису (позначаються «непідписаний пакет»); типово вимкнено",
    ),
    development(
        crate::demo_image::DIR_ENV,
        Scope::Both,
        "тека готових образів демо-баз замість `data/demo` поруч із `ledgerd`",
    ),
    development(
        "OBLIK_INTEGRITY_PROFILE",
        Scope::Both,
        "діагностика: час правил перевірки цілісності в stderr, значення — поріг у мілісекундах",
    ),
    development(
        "OBLIK_VERDICT_VERIFY",
        Scope::Both,
        "діагностика: `1` — кожен збережений вердикт (закритого місяця, документа), узятий без перерахунку, звіряти з повним обчисленням і падати на розбіжності (`engine::platform::verdict`)",
    ),
    development(
        "OBLIK_PERF",
        Scope::Both,
        "діагностика: заміри запитів до SQLite (`1`)",
    ),
    development(
        "OBLIK_PERF_SQL_BY_SPAN",
        Scope::Both,
        "діагностика: профіль запитів SQLite окремо за найближчим відрізком з цим префіксом назви (`closing:step` — за кроками закриття)",
    ),
    reserved(
        names::PG_URL,
        true,
        "рядок підключення до сервера PostgreSQL; каталог — БД `oblik_catalog` на ньому. Поки PostgreSQL немає, заданий — сервер не стартує",
    ),
    reserved(
        names::PG_ROLE,
        false,
        "роль PostgreSQL з правом створювати бази",
    ),
    reserved(
        names::BLOB_STORE,
        false,
        "сховище великих файлів: `base` (типово, файли в базі), `fs`, `s3`. Поки є лише `base`: інше значення — сервер не стартує",
    ),
    reserved("OBLIK_BLOB_DIR", false, "тека сховища `fs`"),
    reserved("OBLIK_S3_ENDPOINT", false, "адреса сховища `s3`"),
    reserved("OBLIK_S3_BUCKET", false, "бакет сховища `s3`"),
    reserved("OBLIK_S3_REGION", false, "регіон сховища `s3`"),
    reserved("OBLIK_S3_ACCESS_KEY", true, "ключ доступу сховища `s3`"),
    reserved("OBLIK_S3_SECRET_KEY", true, "секретний ключ сховища `s3`"),
    Var {
        name: "OBLIK_WEB_DIR",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "збірка веб-клієнта, яку `build.rs` вбудовує в `ledgerd` (ставить релізна збірка); під час роботи — прапорець `ledgerd app --web-dir`",
    },
    Var {
        name: "OBLIK_WEB_EMBED_RAW",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "`1` — релізна збірка вбудовує веб-клієнт як є; без неї файли, що мають стиснену копію `.gz`, вбудовуються лише копіями `.gz` і `.br` (`build.rs`)",
    },
    Var {
        name: "OBLIK_WEB_COMPRESS",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "стиснені копії веб-клієнта, які вбудовує релізна збірка, — `gz`, `br,gz` (без неї — усі, що є); ставить релізна збірка за ціллю: архіви — `gz`, образ сервера — `br,gz`",
    },
    Var {
        name: "OBLIK_WEB_EMBED_DIR",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "тека, яку вбудовує `web.rs`, — її пише `build.rs` (у релізній збірці — веб-клієнт зі стисненими копіями замість файлів)",
    },
    Var {
        name: "OBLIK_BUILD",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "позначка збірки, яку пише `build.rs`: задана в оточенні релізної збірки або `git describe`",
    },
    Var {
        name: "OBLIK_BUILD_DATE",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "дата збірки, яку пише `build.rs`",
    },
    Var {
        name: "OBLIK_RELEASES_URL",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "сторінка нових версій, яку називає збірка (`releasesUrl` відомостей про систему, «Про програму»); відкрита збірка не називає жодної (її задає оточення офіційної збірки)",
    },
    Var {
        name: "OBLIK_BUG_EMAIL",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "адреса, на яку людина надсилає повідомлення про проблему, збережене у файл без мережі (`bugReportEmail` відомостей про систему); відкрита збірка не називає жодної",
    },
    Var {
        name: "OBLIK_ISSUES_URL",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Development,
        what: "сторінка issues, яку відкриває «Повідомити про проблему» збірки без власних звітів (`issuesUrl` відомостей про систему); типово — сторінка підтримки virno",
    },
    Var {
        name: "OBLIK_UPDATE_URL",
        flag: None,
        scope: Scope::App,
        secret: false,
        status: Status::Active,
        what: "звідки `ledgerd app` дізнається номер останнього випуску (GitHub Releases API, `…/releases/latest`): вшиває збірка для завантаження (скрипт релізу `build.sh`, Community), без неї нових версій не перевіряють; під час запуску перекриває збірку, `off` — вимкнути (`crate::update_check`)",
    },
    Var {
        name: "OBLIK_CONSENT",
        flag: None,
        scope: Scope::App,
        secret: false,
        status: Status::Active,
        what: "`1` — перед першим екраном людина за цим комп'ютером дає згоду першого запуску (програма до 1.0, перевірка нових версій): вшиває збірка для завантаження (скрипт релізу `build.sh`, Community); під час запуску перекриває збірку, `0` — не питати (`crate::consent`)",
    },
    Var {
        name: "OBLIK_MODULES_OFF",
        flag: None,
        scope: Scope::Build,
        secret: false,
        status: Status::Active,
        what: "модулі, яких немає у збірці відкритої програми, — коди через кому (`fuel,retail`); разом з ними знімаються модулі, що їх вимагають; ядро зняти не можна, а невідомий код зупиняє запуск («Склад програми: …»). Читається під час збирання бінарника складу (`edition-community`, `src/main.rs`)",
    },
];

/// The variable `name` of [`VARS`].
pub fn var(name: &str) -> Option<&'static Var> {
    VARS.iter().find(|v| v.name == name)
}

fn is_secret(name: &str) -> bool {
    var(name).is_some_and(|v| v.secret)
}

/// A variable of the process: `None` when it is not set; a value that is not UTF-8 is reported
/// and taken as not set.
pub fn process_env(name: &str) -> Option<String> {
    match std::env::var(name) {
        Ok(v) => Some(v),
        Err(std::env::VarError::NotPresent) => None,
        Err(std::env::VarError::NotUnicode(_)) => {
            tracing::warn!("змінна оточення {name} — не текст UTF-8: її не прочитано");
            None
        }
    }
}

/// Returns the value of `name` in `env`. An empty value counts as not set. A secret may also come
/// from the file named by `<NAME>_FILE` (its trailing line break dropped). `Err` if both are set,
/// or if the file cannot be read or is empty.
pub fn value(env: Env<'_>, name: &str) -> Result<Option<String>, String> {
    value_with(env, name, is_secret(name))
}

/// [`value`] for a variable that a command of an edition brings
/// ([`crate::cli::ExtraCommand::vars`]): its own row, not [`VARS`], says whether it is a secret.
pub fn value_of(env: Env<'_>, v: &Var) -> Result<Option<String>, String> {
    value_with(env, v.name, v.secret)
}

fn value_with(env: Env<'_>, name: &str, secret: bool) -> Result<Option<String>, String> {
    let direct = env(name).filter(|v| !v.trim().is_empty());
    if !secret {
        return Ok(direct);
    }
    let file_var = format!("{name}{}", names::FILE_SUFFIX);
    let Some(path) = env(&file_var).filter(|v| !v.trim().is_empty()) else {
        return Ok(direct);
    };
    if direct.is_some() {
        return Err(format!(
            "{name} і {file_var} задано водночас: залиште одну зі змінних"
        ));
    }
    let path = path.trim();
    let text = std::fs::read_to_string(Path::new(path))
        .map_err(|e| format!("{file_var}={path}: файл не прочитано ({e})"))?;
    let text = text.trim_end_matches(['\n', '\r']);
    if text.trim().is_empty() {
        return Err(format!("{file_var}={path}: файл порожній"));
    }
    Ok(Some(text.to_string()))
}

/// [`value`] from the process environment, for a reader that cannot stop the program (the signing
/// keys, the tokens of the bug reports): an error is logged and the variable counts as not set.
/// Startup has already rejected such a value ([`check_environment`]), so this happens only in a
/// command that does not check (`ledgerd bug-report`) or if the file disappeared after startup.
pub fn process_value(name: &str) -> Option<String> {
    match value(&process_env, name) {
        Ok(v) => v,
        Err(e) => {
            tracing::error!("{e}");
            None
        }
    }
}

/// A secret value: never displayed, `Debug` prints `***`.
#[derive(Clone, PartialEq, Eq)]
#[repr(transparent)]
pub struct Secret(String);

impl Secret {
    /// `None` for an empty value.
    pub fn new(value: impl Into<String>) -> Option<Secret> {
        let v: String = value.into();
        (!v.trim().is_empty()).then_some(Secret(v))
    }

    /// The value, for the single place that uses it (a password comparison).
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// The password of the server administrator from the environment (`OBLIK_SERVER_ADMIN_PASSWORD` or
/// its `_FILE`). It is in effect while set and is never written to the catalog.
pub fn server_admin_password(env: Env<'_>) -> Result<Option<Secret>, String> {
    Ok(value(env, names::SERVER_ADMIN_PASSWORD)?.and_then(Secret::new))
}

/// Where the value of a setting came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A command-line flag.
    Flag,
    /// An environment variable.
    Env(&'static str),
    /// `settings.json` of the data directory.
    File,
    /// The default of the program.
    Default,
}

/// A value with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved<T> {
    pub value: T,
    pub source: Source,
}

/// Resolves one setting by the program's priority order: `flag` > the variable `name` of `env`
/// (read by `parse`; a value it does not accept is the error «`NAME=value`: очікується `expect`») >
/// `file` (`settings.json`) > `default`.
pub fn resolve<T>(
    flag: Option<T>,
    env: Env<'_>,
    name: &'static str,
    parse: impl Fn(&str) -> Option<T>,
    expect: &str,
    file: Option<T>,
    default: T,
) -> Result<Resolved<T>, String> {
    if let Some(value) = flag {
        return Ok(Resolved {
            value,
            source: Source::Flag,
        });
    }
    if let Some(text) = value(env, name)? {
        return match parse(text.trim()) {
            Some(value) => Ok(Resolved {
                value,
                source: Source::Env(name),
            }),
            None => Err(bad_value(name, &text, expect)),
        };
    }
    Ok(match file {
        Some(value) => Resolved {
            value,
            source: Source::File,
        },
        None => Resolved {
            value: default,
            source: Source::Default,
        },
    })
}

/// «`NAME=value`: очікується …» (a secret is not repeated).
pub fn bad_value(name: &str, text: &str, expect: &str) -> String {
    if is_secret(name) {
        format!("{name}: очікується {expect}")
    } else {
        format!("{name}={}: очікується {expect}", text.trim())
    }
}

/// `on` / `off` (also `1` / `0`, `true` / `false`, `yes` / `no`).
pub fn parse_switch(text: &str) -> Option<bool> {
    match text.trim().to_ascii_lowercase().as_str() {
        "on" | "1" | "true" | "yes" => Some(true),
        "off" | "0" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// The values [`parse_switch`] accepts, for messages.
pub const SWITCH: &str = "on або off";

/// A list separated by commas (spaces around the items dropped, empty items skipped).
pub fn parse_list(text: &str) -> Vec<String> {
    text.split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Parses the computer names allowed in `Host`: a list separated by commas or spaces, converted to
/// lower case, each name made of letters, digits, `-` and `.`, up to 63 characters (the «Мережевий
/// доступ» field accepts the same).
pub fn parse_hostnames(text: &str) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for name in text.split([',', ' ', ';']).filter(|n| !n.trim().is_empty()) {
        let name = name.trim().to_lowercase();
        let ok = name.chars().count() <= 63
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '-' || c == '.');
        if !ok {
            return None;
        }
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Some(names)
}

/// A port, 0–65535.
pub fn parse_port(text: &str) -> Option<u16> {
    // saturate: `None` is the error of the variable with what is expected (`resolve`)
    text.trim().parse::<u16>().ok()
}

/// An address with a port, `0.0.0.0:8080`.
pub fn parse_addr(text: &str) -> Option<std::net::SocketAddr> {
    // saturate: `None` is the error of the variable with what is expected (`resolve`)
    text.trim().parse().ok()
}

/// The idle limit of a session in hours: 1–168.
pub fn parse_idle_hours(text: &str) -> Option<u32> {
    match text.trim().parse::<u32>() {
        Ok(h) if (1..=168).contains(&h) => Some(h),
        // saturate: a value of the hours outside 1–168, or not a number, is no setting (the default applies)
        Ok(_) | Err(_) => None,
    }
}

/// A number of connections: an integer from 1 to [`Limits::MAX_CONNECTIONS`].
fn parse_connections(text: &str) -> Option<usize> {
    match text.parse::<usize>() {
        Ok(n) if (1..=Limits::MAX_CONNECTIONS).contains(&n) => Some(n),
        // saturate: `None` is the error of the start with what is expected (`resolve_opt`)
        Ok(_) | Err(_) => None,
    }
}

/// What the server lets its clients hold: [`Limits::SERVER`] with the connections of
/// `OBLIK_CONNECTIONS` and `OBLIK_CLIENT_CONNECTIONS`. The share of one client follows the number
/// of all connections unless it is set itself.
pub fn connection_limits(env: Env<'_>) -> Result<Limits, String> {
    let read = |name| resolve_opt(env, name, parse_connections, "ціле число від 1 до 65536");
    let connections = read(names::CONNECTIONS)?;
    let per_client = read(names::CLIENT_CONNECTIONS)?;

    // saturate: an unset variable leaves the program's default, per the priority order
    let connections = connections.unwrap_or(Limits::SERVER.connections);
    Ok(Limits {
        connections,
        // saturate: as above
        per_client: per_client.unwrap_or(Limits::share_of(connections)),
        ..Limits::SERVER
    })
}

/// The turns of the channels (`OBLIK_CHANNEL_JOBS`): an integer from 1 to
/// [`crate::channels::MAX_CHANNEL_JOBS`].
pub fn parse_channel_jobs(text: &str) -> Option<usize> {
    match text.trim().parse::<usize>() {
        Ok(n) if (1..=crate::channels::MAX_CHANNEL_JOBS).contains(&n) => Some(n),
        // saturate: `None` is the error of the start with what is expected (`check_set`,
        // `channel_jobs`), never a silent default
        Ok(_) | Err(_) => None,
    }
}

/// The value [`parse_channel_jobs`] accepts, for messages.
pub const CHANNEL_JOBS_EXPECTED: &str =
    "ціле число від 1 до 256 — скільки запитів каналів агентів виконуються водночас";

/// How many channel requests run at once: `OBLIK_CHANNEL_JOBS` of `env`, else
/// [`crate::channels::CHANNEL_JOBS`]. It is not a secret, so it is never read from a file (`_FILE`
/// is for secrets only). `Err` for a value it cannot accept, naming the variable and what is
/// expected: never a silent default.
pub fn channel_jobs(env: Env<'_>) -> Result<usize, String> {
    Ok(resolve_opt(
        env,
        names::CHANNEL_JOBS,
        parse_channel_jobs,
        CHANNEL_JOBS_EXPECTED,
    )?
    // saturate: an unset variable leaves the program's default, per the priority order
    .unwrap_or(crate::channels::CHANNEL_JOBS))
}

/// The dry runs of a token of reading in a minute (`OBLIK_AGENT_DRY_RUNS`): an integer from 1 to
/// [`crate::dry_runs::MAX_PER_MINUTE`].
pub fn parse_agent_dry_runs(text: &str) -> Option<usize> {
    match text.trim().parse::<usize>() {
        Ok(n) if (1..=crate::dry_runs::MAX_PER_MINUTE).contains(&n) => Some(n),
        // saturate: `None` is the error of the start with what is expected (`check_set`,
        // `agent_dry_runs`), never a silent default
        Ok(_) | Err(_) => None,
    }
}

/// The value [`parse_agent_dry_runs`] accepts, for messages.
pub const AGENT_DRY_RUNS_EXPECTED: &str = "ціле число від 1 до 600 — скільки пробних запусків запису й проведення документа дозволено токену агента лише для читання за хвилину";

/// How many dry runs a read token may make per minute: `OBLIK_AGENT_DRY_RUNS` of `env`, else
/// [`crate::dry_runs::PER_MINUTE`]. It is not a secret, so it is never read from a file. `Err` for
/// a value it cannot accept, naming the variable and what is expected: never a silent default.
pub fn agent_dry_runs(env: Env<'_>) -> Result<usize, String> {
    Ok(resolve_opt(
        env,
        names::AGENT_DRY_RUNS,
        parse_agent_dry_runs,
        AGENT_DRY_RUNS_EXPECTED,
    )?
    // saturate: an unset variable leaves the program's default, per the priority order
    .unwrap_or(crate::dry_runs::PER_MINUTE))
}

/// The size of a dry run of a token of reading in KB (`OBLIK_AGENT_DRY_RUN_KB`): an integer from
/// 1 to [`crate::dry_runs::DRY_RUN_KB_MAX`].
pub fn parse_agent_dry_run_kb(text: &str) -> Option<usize> {
    match text.trim().parse::<usize>() {
        Ok(n) if (1..=crate::dry_runs::DRY_RUN_KB_MAX).contains(&n) => Some(n),
        // saturate: `None` is the error of the start with what is expected, never a silent default
        Ok(_) | Err(_) => None,
    }
}

/// The value [`parse_agent_dry_run_kb`] accepts, for messages.
pub const AGENT_DRY_RUN_KB_EXPECTED: &str = "ціле число від 1 до 32768 — найбільший розмір пробного запуску з токеном агента лише для читання, КБ";

/// The maximum size in KB of the params of one dry run by a read token: `OBLIK_AGENT_DRY_RUN_KB` of
/// `env`, else [`crate::dry_runs::DRY_RUN_KB`]. `Err` for a value it cannot accept.
pub fn agent_dry_run_kb(env: Env<'_>) -> Result<usize, String> {
    Ok(resolve_opt(
        env,
        names::AGENT_DRY_RUN_KB,
        parse_agent_dry_run_kb,
        AGENT_DRY_RUN_KB_EXPECTED,
    )?
    // saturate: an unset variable leaves the program's default
    .unwrap_or(crate::dry_runs::DRY_RUN_KB))
}

/// How many seconds of the write queue the dry runs of one read token key may hold per minute
/// (`OBLIK_AGENT_DRY_RUN_SECONDS`): an integer from 1 to [`crate::dry_runs::MAX_BUDGET_SECONDS`].
pub fn parse_agent_dry_run_seconds(text: &str) -> Option<u64> {
    match text.trim().parse::<u64>() {
        Ok(n) if (1..=crate::dry_runs::MAX_BUDGET_SECONDS).contains(&n) => Some(n),
        // saturate: `None` is the error of the start with what is expected, never a silent default
        Ok(_) | Err(_) => None,
    }
}

/// The value [`parse_agent_dry_run_seconds`] accepts, for messages.
pub const AGENT_DRY_RUN_SECONDS_EXPECTED: &str = "ціле число від 1 до 60 — скільки секунд за хвилину пробні запуски з токеном агента лише для читання можуть тримати чергу запису";

/// The write queue budget for the dry runs of one read token key: `OBLIK_AGENT_DRY_RUN_SECONDS` of
/// `env`, else [`crate::dry_runs::BUDGET_SECONDS`].
pub fn agent_dry_run_seconds(env: Env<'_>) -> Result<u64, String> {
    Ok(resolve_opt(
        env,
        names::AGENT_DRY_RUN_SECONDS,
        parse_agent_dry_run_seconds,
        AGENT_DRY_RUN_SECONDS_EXPECTED,
    )?
    // saturate: an unset variable leaves the program's default
    .unwrap_or(crate::dry_runs::BUDGET_SECONDS))
}

/// The limit set by a startup setting (its `_FILE` is not read; the warning names what is in
/// effect): `None` if the variable sets no limit; `Some(Err)` if its value cannot be accepted (the
/// error of `check_set`).
fn bound_of(name: &str, env: Env<'_>) -> Option<Result<String, String>> {
    if name == names::CHANNEL_JOBS {
        Some(channel_jobs(env).map(|n| n.to_string()))
    } else if name == names::AGENT_DRY_RUNS {
        Some(agent_dry_runs(env).map(|n| n.to_string()))
    } else if name == names::AGENT_DRY_RUN_KB {
        Some(agent_dry_run_kb(env).map(|n| n.to_string()))
    } else if name == names::AGENT_DRY_RUN_SECONDS {
        Some(agent_dry_run_seconds(env).map(|n| n.to_string()))
    } else {
        None
    }
}

/// The `settings.json` → `network` settings given by the environment (`ledgerd app`; the idle limit
/// in `serve` too). `None` means the file (or the default) decides.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkEnv {
    /// `OBLIK_NETWORK`.
    pub enabled: Option<bool>,
    /// `OBLIK_ALLOW_HOSTS`.
    pub hostnames: Option<Vec<String>>,
    /// `OBLIK_SESSION_IDLE_HOURS`.
    pub idle_hours: Option<u32>,
}

/// A «Мережевий доступ» setting given by the environment: the `server.network.set` field and the
/// variable.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FixedSetting {
    /// The field: `enabled`, `hostnames`, `idleHours`.
    pub field: String,
    /// The environment variable that sets it.
    pub variable: String,
}

impl NetworkEnv {
    /// Reads the variables of `env`; a value that cannot be read is an error that names its
    /// variable.
    pub fn read(env: Env<'_>) -> Result<NetworkEnv, String> {
        let enabled = resolve_opt(env, names::NETWORK, parse_switch, SWITCH)?;
        let hostnames = resolve_opt(
            env,
            names::ALLOW_HOSTS,
            parse_hostnames,
            "імена комп'ютера через кому (латинські літери, цифри, «-», «.»)",
        )?;
        let idle_hours = resolve_opt(
            env,
            names::SESSION_IDLE_HOURS,
            parse_idle_hours,
            "ціле число годин від 1 до 168",
        )?;
        Ok(NetworkEnv {
            enabled,
            hostnames,
            idle_hours,
        })
    }

    /// The settings that act: the environment over `file` (`settings.json`, its defaults
    /// included).
    pub fn apply(&self, file: &NetworkSettings) -> NetworkSettings {
        // saturate: an unset variable leaves the setting to the file, per the priority order
        NetworkSettings {
            // saturate: the priority of the settings, as above
            enabled: self.enabled.unwrap_or(file.enabled),
            bind: file.bind.clone(),
            hostnames: self
                .hostnames
                .clone()
                .unwrap_or_else(|| file.hostnames.clone()),
            // saturate: the priority of the settings, as above
            idle_hours: self.idle_hours.unwrap_or(file.idle_hours),
        }
    }

    /// The `server.network.set` fields given by the environment, with their variables.
    pub fn fixed(&self) -> Vec<FixedSetting> {
        let fixed = |field: &str, variable: &str| FixedSetting {
            field: field.to_string(),
            variable: variable.to_string(),
        };
        let mut out = Vec::new();
        if self.enabled.is_some() {
            out.push(fixed("enabled", names::NETWORK));
        }
        if self.hostnames.is_some() {
            out.push(fixed("hostnames", names::ALLOW_HOSTS));
        }
        if self.idle_hours.is_some() {
            out.push(fixed("idleHours", names::SESSION_IDLE_HOURS));
        }
        out
    }
}

/// The variable `name` of `env` read by `parse`, `None` when it is not set.
fn resolve_opt<T>(
    env: Env<'_>,
    name: &'static str,
    parse: impl Fn(&str) -> Option<T>,
    expect: &str,
) -> Result<Option<T>, String> {
    match value(env, name)? {
        None => Ok(None),
        Some(text) => parse(text.trim())
            .map(Some)
            .ok_or_else(|| bad_value(name, &text, expect)),
    }
}

/// The command that starts the server, for [`check_environment`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Started {
    /// `ledgerd app`.
    App,
    /// `ledgerd serve`.
    Serve,
}

/// What startup reports about the environment: errors stop it, warnings go to the log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvReport {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

/// Checks the `OBLIK_*` variables among `set` (the names in the environment) for the command
/// `started`: unknown names, `_FILE` of a variable that is not a secret, variables of the other
/// command, secrets that cannot be read, and reserved variables.
pub fn check_environment(set: &[String], env: Env<'_>, started: Started) -> EnvReport {
    check_environment_with(set, env, started, &[])
}

/// [`check_environment`] for a composition whose commands bring the variables `extra`
/// ([`crate::Composition::vars`]): it knows them like those in [`VARS`].
pub fn check_environment_with(
    set: &[String],
    env: Env<'_>,
    started: Started,
    extra: &[Var],
) -> EnvReport {
    let var = |name: &str| var(name).or_else(|| extra.iter().find(|v| v.name == name));
    let mut report = EnvReport::default();
    let mut names: Vec<&String> = set.iter().filter(|n| n.starts_with("OBLIK_")).collect();
    names.sort();
    names.dedup();
    for name in names {
        let name = name.as_str();
        if let Some(v) = var(name) {
            if env(name).is_some_and(|x| !x.trim().is_empty()) {
                check_set(v, env, started, &mut report);
            }
            continue;
        }
        if let Some(base) = name.strip_suffix(names::FILE_SUFFIX)
            && let Some(v) = var(base)
        {
            if !v.secret {
                // What acts instead, where the variable sets a bound: the file does not change it
                // silently.
                let acts = match bound_of(v.name, env) {
                    Some(Ok(n)) => format!(": {name} не читається; діє межа {n}"),
                    // saturate: a bad value of the variable itself is the error of `check_set`
                    Some(Err(_)) | None => String::new(),
                };
                report.warnings.push(format!(
                    "{name}: файлом задаються лише секрети; задайте {base} значенням{acts}"
                ));
            } else if env(base).is_none_or(|x| x.trim().is_empty())
                && env(name).is_some_and(|x| !x.trim().is_empty())
            {
                check_set(v, env, started, &mut report);
            }
            continue;
        }
        let hint = match closest(name, extra) {
            Some(c) => format!(" Можливо, {c}?"),
            None => String::new(),
        };
        report.warnings.push(format!(
            "невідома змінна оточення {name}: ledgerd її не читає.{hint} Перелік змінних — у посібнику з установлення сервера"
        ));
    }
    if let Some(problem) = delegation_secret_problem(set, env, started) {
        report.errors.push(problem);
    }
    report
}

/// What is wrong with `OBLIK_DELEGATION_SECRET` (or its file) when it is set for `ledgerd app` or
/// `serve`, even to an empty value, unlike the other variables: an invalid binding secret of
/// several processes would otherwise show only as `TOKEN_STALE` everywhere. Startup stops; the
/// message never holds the value (`crate::auth_delegated::BindingSecret::parse`).
fn delegation_secret_problem(set: &[String], env: Env<'_>, started: Started) -> Option<String> {
    let name = names::DELEGATION_SECRET;
    if !var(name).is_some_and(|v| v.scope.acts_in(started)) {
        return None;
    }
    let file = format!("{name}{}", names::FILE_SUFFIX);
    let direct = set.iter().any(|n| n == name);
    let by_file = set.contains(&file);
    if !direct && !by_file {
        return None;
    }
    let text = match (direct, env(name)) {
        (true, Some(text)) => text,
        (true, None) => String::new(),
        (false, _) => match value(env, name) {
            Ok(Some(text)) => text,
            Ok(None) => return None,
            // saturate: an unreadable or an empty file is the error of `check_set` already
            Err(_) => return None,
        },
    };
    crate::auth_delegated::BindingSecret::parse(&text).err()
}

/// What the variable `name` accepts when it limits the dry runs of agent tokens and `text` is not a
/// valid value for it; `None` if it is no such limit or the value is taken.
fn dry_run_bound_refused(name: &str, text: &str) -> Option<&'static str> {
    if name == names::AGENT_DRY_RUNS && parse_agent_dry_runs(text).is_none() {
        Some(AGENT_DRY_RUNS_EXPECTED)
    } else if name == names::AGENT_DRY_RUN_KB && parse_agent_dry_run_kb(text).is_none() {
        Some(AGENT_DRY_RUN_KB_EXPECTED)
    } else if name == names::AGENT_DRY_RUN_SECONDS && parse_agent_dry_run_seconds(text).is_none() {
        Some(AGENT_DRY_RUN_SECONDS_EXPECTED)
    } else {
        None
    }
}

/// The checks of a known variable that is set (directly or by its file).
fn check_set(v: &Var, env: Env<'_>, started: Started, report: &mut EnvReport) {
    let text = match value(env, v.name) {
        Ok(text) => text,
        Err(e) => {
            report.errors.push(e);
            return;
        }
    };
    match v.status {
        Status::Reserved => {
            if v.name == names::PG_URL {
                report.errors.push(format!(
                    "{}: PostgreSQL ця версія ще не підтримує; дані зберігаються у файлах SQLite в теці даних — приберіть змінну",
                    names::PG_URL
                ));
            } else if v.name == names::BLOB_STORE
                && let Some(store) = text
            {
                let store = store.trim().to_ascii_lowercase();
                match store.as_str() {
                    "base" => {}
                    "fs" | "s3" => report.errors.push(format!(
                        "{}={store}: ця версія зберігає файли лише в базі (base); сховище {store} ще не підтримується",
                        names::BLOB_STORE
                    )),
                    other => report.errors.push(format!(
                        "{}={other}: очікується base, fs або s3",
                        names::BLOB_STORE
                    )),
                }
            } else {
                report.warnings.push(format!(
                    "{}: змінну зарезервовано для наступних версій, зараз вона не діє",
                    v.name
                ));
            }
        }
        Status::Active | Status::Development => {
            // The channel turns: a value that cannot be accepted stops startup.
            if v.name == names::CHANNEL_JOBS
                && let Some(text) = &text
                && parse_channel_jobs(text).is_none()
            {
                report
                    .errors
                    .push(bad_value(v.name, text, CHANNEL_JOBS_EXPECTED));
            }
            // The limits of a read token's dry runs are checked the same way.
            if let Some(text) = &text
                && let Some(expected) = dry_run_bound_refused(v.name, text)
            {
                report.errors.push(bad_value(v.name, text, expected));
            }
            // A build variable sits in a developer's shell: nothing to report.
            if v.scope != Scope::Build && !v.scope.acts_in(started) {
                report.warnings.push(format!(
                    "{}: діє лише в {}, у цій команді її не враховано",
                    v.name,
                    v.scope.text()
                ));
            }
        }
    }
}

/// The known name closest to `name` (a typo: at most a third of the letters after `OBLIK_`
/// differ).
fn closest(name: &str, extra: &[Var]) -> Option<&'static str> {
    let mut best: Option<(&'static str, usize)> = None;
    for candidate in VARS.iter().chain(extra).map(|v| v.name) {
        let d = distance(name, candidate);
        if best.is_none_or(|(_, b)| d < b) {
            best = Some((candidate, d));
        }
    }
    let limit = name.trim_start_matches("OBLIK_").chars().count() / 3;
    best.filter(|(_, d)| *d <= limit).map(|(n, _)| n)
}

/// The edit distance (Levenshtein) of two names.
fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            let next = (prev + cost).min(row[j] + 1).min(row[j + 1] + 1);
            prev = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

/// [`check_environment_with`] over the environment of this process and the variables of the
/// composition's commands (`extra`): warnings go to the log, and errors are returned together
/// (startup stops).
pub fn check_process_environment(started: Started, extra: &[Var]) -> Result<(), String> {
    let set: Vec<String> = std::env::vars_os()
        // saturate: a name that is not UTF-8 is not one of ours
        .filter_map(|(k, _)| k.into_string().ok())
        .collect();
    let report = check_environment_with(&set, &process_env, started, extra);
    for w in &report.warnings {
        tracing::warn!("{w}");
    }
    if report.errors.is_empty() {
        Ok(())
    } else {
        Err(report.errors.join("; "))
    }
}

/// The begin marker of the generated table in the server installation guide.
pub const TABLE_BEGIN: &str = "<!-- env:begin";
/// The end marker of the generated table.
pub const TABLE_END: &str = "<!-- env:end -->";

/// The variables table for the server installation guide, including its markers.
pub fn render_table() -> String {
    let mut out = String::from(
        "<!-- env:begin — згенеровано з server::config::VARS (engine/crates/server/src/config.rs). Не редагувати вручну: CONFIG_DOC_UPDATE=1, тест config_vars. -->\n\n",
    );
    for (title, status) in [
        ("Налаштування", Status::Active),
        ("Розробка, тести, діагностика", Status::Development),
        ("Зарезервовано", Status::Reserved),
    ] {
        out.push_str(&format!("**{title}**\n\n"));
        out.push_str("| Змінна | Прапорець | Де діє | Секрет (`_FILE`) | Що задає |\n");
        out.push_str("|---|---|---|---|---|\n");
        for v in VARS.iter().filter(|v| v.status == status) {
            out.push_str(&format!(
                "| `{}` | {} | {} | {} | {} |\n",
                v.name,
                match v.flag {
                    Some(f) => format!("`{f}`"),
                    None => "—".to_string(),
                },
                v.scope.text(),
                if v.secret {
                    format!("так, `{}_FILE`", v.name)
                } else {
                    "—".into()
                },
                v.what
            ));
        }
        out.push('\n');
    }
    out.push_str(TABLE_END);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> + use<> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        move |k| map.get(k).cloned()
    }

    fn names_of(pairs: &[(&str, &str)]) -> Vec<String> {
        pairs.iter().map(|(k, _)| k.to_string()).collect()
    }

    /// A bad `OBLIK_DELEGATION_SECRET` (empty, spaces, short, zeros, with spaces around, in another
    /// encoding) stops `app` and `serve` at startup, saying what is wrong without showing the
    /// value; a good one, or none, passes.
    #[test]
    fn a_bad_secret_of_the_binding_stops_the_start() {
        use base64::Engine as _;
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let good: Vec<u8> = (0u8..32)
            .map(|i| i.wrapping_mul(29).wrapping_add(3))
            .collect();
        let name = names::DELEGATION_SECRET;
        for (value, said) in [
            (String::new(), "порожнім"),
            ("   ".to_string(), "пробіл"),
            ("short".to_string(), "не base64"),
            (b64(&[0u8; 32]), "не випадковий"),
            (format!(" {} ", b64(&good)), "пробіл"),
            (hex::encode(&good), "байти"),
        ] {
            for started in [Started::App, Started::Serve] {
                let pairs = [(name, value.as_str())];
                let r = check_environment(&names_of(&pairs), &env_of(&pairs), started);
                assert_eq!(r.errors.len(), 1, "{value:?}: {r:?}");
                assert!(r.errors[0].contains(said), "{value:?}: {}", r.errors[0]);
                if value.trim().len() > 3 {
                    assert!(!r.errors[0].contains(value.trim()), "{}", r.errors[0]);
                }
            }
        }
        let good = b64(&good);
        let pairs = [(name, good.as_str())];
        let r = check_environment(&names_of(&pairs), &env_of(&pairs), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
        let r = check_environment(&[], &env_of(&[]), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
    }

    /// `OBLIK_CHANNEL_JOBS` sets the channel turns; without it there are 64. 0, 257, a word or a
    /// fraction is a startup error of `app` and `serve` that names the variable and what is
    /// expected, never a silent default. It is not a secret: its `_FILE` is not read and startup
    /// warns about it (one notion, one mechanism).
    #[test]
    fn channel_jobs_come_from_the_environment() {
        let name = names::CHANNEL_JOBS;
        assert_eq!(channel_jobs(&env_of(&[])).unwrap(), 64);
        assert_eq!(crate::channels::CHANNEL_JOBS, 64);
        assert_eq!(
            channel_jobs(&env_of(&[(name, "  ")])).unwrap(),
            64,
            "empty: not set"
        );
        for (text, n) in [("1", 1), ("128", 128), (" 256 ", 256)] {
            assert_eq!(channel_jobs(&env_of(&[(name, text)])).unwrap(), n, "{text}");
            let pairs = [(name, text)];
            for started in [Started::App, Started::Serve] {
                let r = check_environment(&names_of(&pairs), &env_of(&pairs), started);
                assert_eq!(r, EnvReport::default(), "{text}");
            }
        }
        // `_FILE` of a setting: not read, a warning of the start
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("jobs");
        std::fs::write(&file, "96\n").unwrap();
        let path = file.display().to_string();
        let file_var = format!("{name}_FILE");
        let by_file = [(file_var.as_str(), path.as_str())];
        assert_eq!(channel_jobs(&env_of(&by_file)).unwrap(), 64);
        let r = check_environment(&names_of(&by_file), &env_of(&by_file), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
        // The warning names the bound that acts: the default, or the variable.
        assert_eq!(
            r.warnings,
            [format!(
                "{file_var}: файлом задаються лише секрети; задайте {name} значенням: {file_var} не читається; діє межа 64"
            )]
        );
        let with_var = [(file_var.as_str(), path.as_str()), (name, "128")];
        let r = check_environment(&names_of(&with_var), &env_of(&with_var), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
        assert_eq!(r.warnings.len(), 1, "{r:?}");
        assert!(r.warnings[0].ends_with("діє межа 128"), "{r:?}");
        for text in ["0", "257", "багато", "1.5", "-1", "64 64"] {
            let pairs = [(name, text)];
            let e = channel_jobs(&env_of(&pairs)).unwrap_err();
            assert_eq!(
                e,
                format!("{name}={}: очікується {CHANNEL_JOBS_EXPECTED}", text.trim())
            );
            for started in [Started::App, Started::Serve] {
                let r = check_environment(&names_of(&pairs), &env_of(&pairs), started);
                assert_eq!(r.errors, std::slice::from_ref(&e), "{text}");
            }
        }
        assert!(
            var(name).is_some_and(|v| !v.secret && v.scope == Scope::Both),
            "a setting of `app` and `serve`, not a secret"
        );
    }

    /// `OBLIK_AGENT_DRY_RUNS` sets how many dry runs a read token may make per minute, as startup
    /// data rather than a constant; without it, 20. 0, 601 or a text is a startup error that says
    /// what is expected; its `_FILE` is not read.
    #[test]
    fn the_dry_runs_of_a_token_of_reading_come_from_the_environment() {
        let name = names::AGENT_DRY_RUNS;
        assert_eq!(agent_dry_runs(&env_of(&[])).unwrap(), 20);
        assert_eq!(crate::dry_runs::PER_MINUTE, 20);
        assert_eq!(agent_dry_runs(&env_of(&[(name, " ")])).unwrap(), 20);
        for (text, n) in [("1", 1), (" 60 ", 60), ("600", 600)] {
            let pairs = [(name, text)];
            assert_eq!(agent_dry_runs(&env_of(&pairs)).unwrap(), n, "{text}");
            for started in [Started::App, Started::Serve] {
                let r = check_environment(&names_of(&pairs), &env_of(&pairs), started);
                assert_eq!(r, EnvReport::default(), "{text}");
            }
        }
        for text in ["0", "601", "багато", "1.5", "-1"] {
            let pairs = [(name, text)];
            let e = agent_dry_runs(&env_of(&pairs)).unwrap_err();
            assert_eq!(
                e,
                format!(
                    "{name}={}: очікується {AGENT_DRY_RUNS_EXPECTED}",
                    text.trim()
                )
            );
            for started in [Started::App, Started::Serve] {
                let r = check_environment(&names_of(&pairs), &env_of(&pairs), started);
                assert_eq!(r.errors, std::slice::from_ref(&e), "{text}");
            }
        }
        let file_var = format!("{name}_FILE");
        let by_file = [(file_var.as_str(), "/nowhere")];
        assert_eq!(agent_dry_runs(&env_of(&by_file)).unwrap(), 20);
        let r = check_environment(&names_of(&by_file), &env_of(&by_file), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
        assert_eq!(r.warnings.len(), 1, "{r:?}");
        assert!(r.warnings[0].ends_with("діє межа 20"), "{r:?}");
        assert!(var(name).is_some_and(|v| !v.secret && v.scope == Scope::Both));
    }

    /// The share of one client is half of the connections, whatever their number, until it is set
    /// itself. A value outside 1–65536 stops the start and names its variable.
    #[test]
    fn the_limits_of_connections_come_from_the_environment() {
        let of = |pairs: &[(&str, &str)]| {
            connection_limits(&env_of(pairs)).map(|l| (l.connections, l.per_client))
        };
        let (all, one) = (names::CONNECTIONS, names::CLIENT_CONNECTIONS);
        assert_eq!(connection_limits(&env_of(&[])), Ok(Limits::SERVER));
        assert_eq!(of(&[]), Ok((512, 256)));
        assert_eq!(of(&[(all, " 2001 ")]), Ok((2001, 1001)));
        assert_eq!(of(&[(all, "1")]), Ok((1, 1)));
        assert_eq!(of(&[(one, "20")]), Ok((512, 20)));
        assert_eq!(of(&[(all, "100"), (one, "100")]), Ok((100, 100)));
        for name in [all, one] {
            for text in ["0", "-1", "65537", "багато", "1.5"] {
                assert_eq!(
                    of(&[(name, text)]),
                    Err(format!(
                        "{name}={text}: очікується ціле число від 1 до 65536"
                    ))
                );
            }
        }
    }

    /// Flag > environment > `settings.json` > default, each source named.
    #[test]
    fn a_setting_takes_the_flag_then_the_environment_then_the_file_then_the_default() {
        let parse = |t: &str| t.parse::<u16>().ok();
        let env = env_of(&[(names::PORT, "17400")]);
        let none = env_of(&[]);
        let r = |flag, env: Env<'_>, file| {
            resolve(flag, env, names::PORT, parse, "порт", file, 17380).unwrap()
        };
        assert_eq!(
            r(Some(1), &env, Some(2)),
            Resolved {
                value: 1,
                source: Source::Flag
            }
        );
        assert_eq!(
            r(None, &env, Some(2)),
            Resolved {
                value: 17400,
                source: Source::Env(names::PORT)
            }
        );
        assert_eq!(
            r(None, &none, Some(2)),
            Resolved {
                value: 2,
                source: Source::File
            }
        );
        assert_eq!(
            r(None, &none, None),
            Resolved {
                value: 17380,
                source: Source::Default
            }
        );
        // An empty variable is not set.
        let empty = env_of(&[(names::PORT, "  ")]);
        assert_eq!(r(None, &empty, Some(2)).source, Source::File);
        // A value that cannot be read stops the start with its name, never a silent default.
        let bad = env_of(&[(names::PORT, "сімнадцять")]);
        let e = resolve(None, &bad, names::PORT, parse, "номер порту", Some(2), 1).unwrap_err();
        assert_eq!(e, "OBLIK_PORT=сімнадцять: очікується номер порту");
    }

    #[test]
    fn a_secret_comes_from_its_variable_or_from_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("admin");
        std::fs::write(&file, "пароль з файлу\n").unwrap();
        let path = file.display().to_string();
        let name = names::SERVER_ADMIN_PASSWORD;
        let file_var = format!("{name}_FILE");

        let from_var = env_of(&[(name, "просто")]);
        assert_eq!(
            server_admin_password(&from_var).unwrap().unwrap().expose(),
            "просто"
        );
        let from_file = env_of(&[(&file_var, &path)]);
        let secret = server_admin_password(&from_file).unwrap().unwrap();
        assert_eq!(secret.expose(), "пароль з файлу", "the line break dropped");
        assert_eq!(format!("{secret:?}"), "***");

        let both = env_of(&[(name, "x"), (&file_var, &path)]);
        assert!(value(&both, name).unwrap_err().contains("водночас"));
        let missing = env_of(&[(&file_var, "/немає/такого/файлу")]);
        assert!(
            value(&missing, name)
                .unwrap_err()
                .contains("файл не прочитано")
        );
        std::fs::write(&file, "\n").unwrap();
        assert!(value(&from_file, name).unwrap_err().contains("порожній"));
        // `_FILE` of a variable that is not a secret is not read
        let not_secret = env_of(&[("OBLIK_ADDR_FILE", &path)]);
        assert_eq!(value(&not_secret, names::ADDR).unwrap(), None);
        assert_eq!(server_admin_password(&env_of(&[])).unwrap(), None);
        // The secret is not repeated in the message of a bad value.
        assert_eq!(
            bad_value(names::SIGNING_KEYS, "ключ", "JSON"),
            "OBLIK_SIGNING_KEYS: очікується JSON"
        );
    }

    #[test]
    fn the_network_of_the_environment_wins_over_the_file_and_is_named() {
        let file = NetworkSettings {
            enabled: false,
            bind: "0.0.0.0".into(),
            hostnames: vec!["old".into()],
            idle_hours: 12,
        };
        let none = NetworkEnv::read(&env_of(&[])).unwrap();
        assert_eq!(none, NetworkEnv::default());
        assert_eq!(none.apply(&file), file);
        assert!(none.fixed().is_empty());

        let env = NetworkEnv::read(&env_of(&[
            (names::NETWORK, "on"),
            (names::ALLOW_HOSTS, "Buh-PC, buh-pc.local buh-pc"),
            (names::SESSION_IDLE_HOURS, "48"),
        ]))
        .unwrap();
        let applied = env.apply(&file);
        assert!(applied.enabled);
        assert_eq!(applied.hostnames, ["buh-pc", "buh-pc.local"]);
        assert_eq!(applied.idle_hours, 48);
        assert_eq!(applied.bind, "0.0.0.0");
        let fixed: Vec<(String, String)> = env
            .fixed()
            .into_iter()
            .map(|f| (f.field, f.variable))
            .collect();
        assert_eq!(
            fixed,
            [
                ("enabled".to_string(), "OBLIK_NETWORK".to_string()),
                ("hostnames".to_string(), "OBLIK_ALLOW_HOSTS".to_string()),
                (
                    "idleHours".to_string(),
                    "OBLIK_SESSION_IDLE_HOURS".to_string()
                ),
            ]
        );
        assert!(
            !NetworkEnv::read(&env_of(&[(names::NETWORK, "off")]))
                .unwrap()
                .apply(&NetworkSettings {
                    enabled: true,
                    ..file.clone()
                })
                .enabled
        );

        for (name, bad, why) in [
            (names::NETWORK, "maybe", "on або off"),
            (names::SESSION_IDLE_HOURS, "0", "від 1 до 168"),
            (names::SESSION_IDLE_HOURS, "169", "від 1 до 168"),
            (names::ALLOW_HOSTS, "buh/pc", "імена"),
        ] {
            let e = NetworkEnv::read(&env_of(&[(name, bad)])).unwrap_err();
            assert!(e.starts_with(&format!("{name}={bad}:")), "{e}");
            assert!(e.contains(why), "{e}");
        }
    }

    #[test]
    fn the_start_warns_of_an_unknown_variable_and_names_the_closest() {
        let pairs = [
            ("OBLIK_ALLOW_ORIGIN", "https://x.example.com"),
            ("OBLIK_ZZZ", "1"),
            ("PATH", "/usr/bin"),
            (names::ADDR, "0.0.0.0:8080"),
        ];
        let r = check_environment(&names_of(&pairs), &env_of(&pairs), Started::Serve);
        assert!(r.errors.is_empty(), "{r:?}");
        assert_eq!(r.warnings.len(), 2, "{r:?}");
        assert!(
            r.warnings[0].contains("OBLIK_ALLOW_ORIGIN:")
                && r.warnings[0].contains("Можливо, OBLIK_ALLOW_ORIGINS?"),
            "{r:?}"
        );
        assert!(
            r.warnings[1].contains("OBLIK_ZZZ") && !r.warnings[1].contains("Можливо"),
            "{r:?}"
        );
    }

    #[test]
    fn the_start_warns_of_a_variable_of_the_other_command_and_of_a_file_of_a_setting() {
        let pairs = [
            (names::NETWORK, "on"),
            (names::MIGRATIONS, "external"),
            ("OBLIK_ADDR_FILE", "/run/secrets/addr"),
        ];
        let serve = check_environment(&names_of(&pairs), &env_of(&pairs), Started::Serve);
        assert!(serve.errors.is_empty());
        assert_eq!(serve.warnings.len(), 2, "{serve:?}");
        assert!(serve.warnings[0].contains("OBLIK_ADDR_FILE: файлом задаються лише секрети"));
        assert!(serve.warnings[1].contains("OBLIK_NETWORK: діє лише в `app`"));
        let app = check_environment(&names_of(&pairs), &env_of(&pairs), Started::App);
        assert!(
            app.warnings
                .iter()
                .any(|w| w.contains("OBLIK_MIGRATIONS: діє лише в `serve`")),
            "{app:?}"
        );
    }

    #[test]
    fn the_start_stops_on_a_secret_it_cannot_read_and_on_a_reserved_feature() {
        let pairs = [
            ("OBLIK_SIGNING_KEYS_FILE", "/немає/ключів"),
            (names::PG_URL, "postgres://oblik@db/oblik"),
            (names::BLOB_STORE, "s3"),
            (names::PG_ROLE, "oblik"),
        ];
        let r = check_environment(&names_of(&pairs), &env_of(&pairs), Started::Serve);
        assert_eq!(r.errors.len(), 3, "{r:?}");
        assert!(r.errors[0].contains("OBLIK_BLOB_STORE=s3"), "{r:?}");
        assert!(r.errors[1].contains("OBLIK_PG_URL: PostgreSQL"), "{r:?}");
        assert!(
            r.errors[2].contains("OBLIK_SIGNING_KEYS_FILE=/немає/ключів"),
            "{r:?}"
        );
        assert!(
            !r.errors.iter().any(|e| e.contains("postgres://")),
            "the secret is not repeated: {r:?}"
        );
        assert_eq!(r.warnings.len(), 1, "{r:?}");
        assert!(r.warnings[0].contains("OBLIK_PG_ROLE: змінну зарезервовано"));
        // The default store is fine.
        let base = [(names::BLOB_STORE, "base")];
        let r = check_environment(&names_of(&base), &env_of(&base), Started::Serve);
        assert_eq!(r, EnvReport::default());
    }

    #[test]
    fn typos_are_matched_and_strangers_are_not() {
        assert_eq!(closest("OBLIK_ADR", &[]), Some("OBLIK_ADDR"));
        assert_eq!(
            closest("OBLIK_SESION_IDLE_HOURS", &[]),
            Some("OBLIK_SESSION_IDLE_HOURS")
        );
        assert_eq!(closest("OBLIK_SOMETHING_ELSE_ENTIRELY", &[]), None);
        assert_eq!(distance("abc", "abc"), 0);
        assert_eq!(distance("kitten", "sitting"), 3);
    }

    /// The names are unique and are those of the program.
    #[test]
    fn the_registry_is_consistent() {
        let mut seen = std::collections::HashSet::new();
        for v in VARS {
            assert!(v.name.starts_with("OBLIK_"), "{}", v.name);
            assert!(seen.insert(v.name), "{} twice", v.name);
            assert!(!v.name.ends_with(names::FILE_SUFFIX), "{}", v.name);
        }
    }

    /// Collects the `OBLIK_*` names in the files under `dir` that have one of `extensions` (`""`
    /// matches any).
    fn names_in(
        dir: &Path,
        extensions: &[&str],
        out: &mut std::collections::BTreeMap<String, PathBuf>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !matches!(
                    name.as_str(),
                    "node_modules" | "target" | "build" | ".dart_tool" | ".git" | "snapshots"
                ) {
                    names_in(&path, extensions, out);
                }
                continue;
            }
            let ext = path
                .extension()
                .map(|e| e.to_string_lossy().into_owned())
                .unwrap_or_default();
            if !extensions.is_empty()
                && !extensions.contains(&ext.as_str())
                && !extensions.contains(&name.as_str())
            {
                continue;
            }
            // The words the check of the editions refuses in ce/ (`SITE_MARKERS`): the variables of
            // an extension of another build, which no tool of this tree sets.
            if path.ends_with("xtask/src/checks/edition.rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // The tests in a Rust file use made-up variable names (the typos above).
            let text = match text.find("\n#[cfg(test)]\nmod tests") {
                Some(at) if ext == "rs" => &text[..at],
                Some(_) | None => text.as_str(),
            };
            for found in tokens(text) {
                out.entry(found).or_insert_with(|| path.clone());
            }
        }
    }

    /// The whole `OBLIK_[A-Z0-9_]+` tokens of `text` (a prefix that ends with `_` is not one).
    fn tokens(text: &str) -> Vec<String> {
        let bytes = text.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(at) = text[i..].find("OBLIK_") {
            let start = i + at;
            let before = start.checked_sub(1).map(|b| bytes[b]);
            let mut end = start + "OBLIK_".len();
            while end < bytes.len()
                && (bytes[end].is_ascii_uppercase()
                    || bytes[end].is_ascii_digit()
                    || bytes[end] == b'_')
            {
                end += 1;
            }
            let word = &text[start..end];
            let glued = before.is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_');
            if !glued && !word.ends_with('_') && word.len() > "OBLIK_".len() {
                out.push(word.to_string());
            }
            i = end;
        }
        out
    }

    /// The program's root: `ce/` in the monorepo, the repository root in the standalone repository.
    fn program() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../..")
            .canonicalize()
            .unwrap()
    }

    /// Every `OBLIK_*` that the production code of the `ledgerd` crates names is in [`VARS`]: a
    /// variable added without its row in the table fails here.
    #[test]
    fn every_variable_the_code_reads_is_registered() {
        let crates = program().join("engine/crates");
        let mut found = std::collections::BTreeMap::new();
        for krate in [
            "server", "engine", "store", "kernel", "channel", "print", "regforms",
        ] {
            let dir = crates.join(krate);
            assert!(dir.is_dir(), "{}", dir.display());
            names_in(&dir.join("src"), &["rs"], &mut found);
            names_in(&dir, &["build.rs"], &mut found);
        }
        let missing: Vec<String> = found
            .iter()
            .filter(|(n, _)| var(n).is_none() && !n.ends_with(names::FILE_SUFFIX))
            .map(|(n, p)| format!("{n} ({})", p.strip_prefix(program()).unwrap_or(p).display()))
            .collect();
        assert!(
            missing.is_empty(),
            "змінних немає в server::config::VARS (додайте рядок — він піде в таблицю змінних): {missing:?}"
        );
    }

    #[test]
    fn tokens_are_whole_names() {
        assert_eq!(
            tokens("OBLIK_ADDR=1 X_OBLIK_NO $OBLIK_PORT `OBLIK_BUG_…` OBLIK_"),
            ["OBLIK_ADDR", "OBLIK_PORT"]
        );
    }
}
