//! The `ledgerd` command line. It is the only entry point of the library, [`run`], which works over
//! the composition of an edition ([`Composition`]). The open build's binary is `src/main.rs` of the
//! crate `edition-community`, a few lines; the binary of another edition is the same few lines with
//! its own composition. Every command that assembles the application uses that composition.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use serde_json::json;

use crate::app_mode::{AppOptions, Outcome};
use crate::{AppState, Composition, OriginPolicy, call_once, open_db, router};

#[derive(Parser)]
#[command(
    name = "ledgerd",
    about = "virno: програма для бухгалтерського й податкового обліку. Без команди запускає режим app (інтерфейс у браузері)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

/// Options of the app mode.
#[derive(Args, Default)]
struct AppArgs {
    /// Тека даних (бази, резервні копії, журнал). За замовчуванням — портативний режим (файл
    /// virno.portable.json поруч із програмою: тека virno-data поруч або його dataDir), інакше
    /// змінна OBLIK_DATA_DIR або тека даних користувача: Windows %LOCALAPPDATA%\virno, macOS
    /// ~/Library/Application Support/virno, Linux ~/.local/share/virno.
    #[arg(long, value_name = "ШЛЯХ")]
    data_dir: Option<PathBuf>,
    /// Порт на 127.0.0.1 (за замовчуванням — OBLIK_PORT, збережений у settings.json або 17380;
    /// якщо зайнятий, пробуються наступні дев'ять). 0 — будь-який вільний.
    #[arg(long)]
    port: Option<u16>,
    /// Не відкривати браузер (також OBLIK_NO_BROWSER=1).
    #[arg(long)]
    no_browser: bool,
    /// Відкрити цю базу одразу під час запуску (міграції й щоденна копія — до першого запиту).
    #[arg(long, value_name = "ID")]
    base: Option<String>,
    /// Для розробки: додаткове джерело веб-клієнта, якому дозволено звертатися до сервера
    /// (наприклад, http://localhost:5000); можна вказати кілька разів.
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    allow_origins: Vec<String>,
    /// Для розробки: дозволити сторінки цього комп'ютера з будь-якого порту (flutter run).
    #[arg(long)]
    allow_local_origins: bool,
    /// Віддавати веб-клієнт з цієї теки замість вбудованого.
    #[arg(long, value_name = "ШЛЯХ")]
    web_dir: Option<PathBuf>,
    /// Слухати цю адресу замість 127.0.0.1, наприклад 0.0.0.0 — доступ з локальної мережі без
    /// зміни налаштувань (також OBLIK_LISTEN). Трафік не шифрується.
    #[arg(long, value_name = "АДРЕСА")]
    listen: Option<String>,
    /// Зупинитися, коли закриється stdin: так десктопний клієнт, що запустив сервер, зупиняє
    /// його своїм завершенням.
    #[arg(long)]
    exit_with_stdin: bool,
    /// Після оновлення програми самому перезакрити в фоні закриті місяці, у яких змінилися лише
    /// вбудовані норми: on (за замовчуванням) або off (також OBLIK_RECLOSE_AFTER_UPDATE).
    #[arg(long, value_enum, value_name = "on|off")]
    reclose_after_update: Option<SwitchArg>,
}

/// `on` / `off` of a switch flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum SwitchArg {
    On,
    Off,
}

impl SwitchArg {
    fn on(self) -> bool {
        self == SwitchArg::On
    }
}

/// Options of `ledgerd serve`.
#[derive(Args, Debug, Default)]
struct ServeArgs {
    /// Шлях до файлу бази SQLite (створюється, якщо відсутній): одна база; вхід обов'язковий,
    /// якщо не вказано --auth optional.
    #[arg(long, value_name = "ФАЙЛ", conflicts_with = "data_dir")]
    db: Option<PathBuf>,
    /// Тека даних багатьох баз (як у режимі app): реєстр баз, резервні копії, кошик, журнал.
    /// Вхід обов'язковий; один процес на теку, лише локальний диск. Також OBLIK_DATA_DIR.
    #[arg(long, value_name = "ШЛЯХ")]
    data_dir: Option<PathBuf>,
    /// Адреса прослуховування (за замовчуванням 127.0.0.1:8080; з --data-dir також OBLIK_ADDR).
    #[arg(long, value_name = "АДРЕСА:ПОРТ")]
    addr: Option<SocketAddr>,
    /// Додаткове джерело веб-клієнта (наприклад, https://books.example.com), якому дозволено
    /// звертатися до сервера; можна вказати кілька разів (з --data-dir також OBLIK_ALLOW_ORIGINS
    /// через кому). Сторінки з localhost, 127.0.0.1 і [::1] дозволено завжди; «*» дозволяє
    /// будь-яке джерело.
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    allow_origins: Vec<String>,
    /// Чи потрібен вхід користувача (лише з --db; з --data-dir вхід обов'язковий). За
    /// замовчуванням required; optional — розробницький режим лише для адреси цього комп'ютера.
    #[arg(long, value_enum)]
    auth: Option<AuthArg>,
    /// Оновлення баз старішої версії (лише з --data-dir; також OBLIK_MIGRATIONS): on-open — під
    /// час відкриття, з резервною копією перед тим (за замовчуванням); external — лише командою
    /// `ledgerd migrate`, а стара база до того відповідає «Базу оновлюють» (1009).
    #[arg(long, value_enum)]
    migrations: Option<MigrationsArg>,
    /// Адреса чи мережа зворотного проксі, якому сервер вірить у заголовку X-Forwarded-For
    /// (10.0.0.5, 10.0.0.0/8, ::1); можна кілька разів (також OBLIK_TRUSTED_PROXIES через кому).
    /// Без нього адреса клієнта — адреса з'єднання.
    #[arg(long = "trusted-proxy", value_name = "АДРЕСА")]
    trusted_proxies: Vec<String>,
    /// Формат журналу (також OBLIK_LOG_FORMAT): text — консоль і, з --data-dir, файли
    /// logs/ledgerd-РРРР-ММ-ДД.log; json — рядок JSON на подію в stdout, а з --data-dir і
    /// OBLIK_LOG_FILES=on — ще й у файли logs/ledgerd-РРРР-ММ-ДД.jsonl.
    #[arg(long, value_enum)]
    log_format: Option<LogFormatArg>,
    /// Веб-клієнт із цієї теки замість вбудованого (лише з --data-dir; збірка розробника,
    /// сесія драйвера в мережевому профілі).
    #[arg(long, value_name = "ТЕКА", requires = "data_dir")]
    web_dir: Option<PathBuf>,
    /// Після оновлення програми самому перезакрити в фоні закриті місяці баз, у яких змінилися
    /// лише вбудовані норми (лише з --data-dir; також OBLIK_RECLOSE_AFTER_UPDATE): on або off
    /// (за замовчуванням).
    #[arg(long, value_enum, value_name = "on|off", requires = "data_dir")]
    reclose_after_update: Option<SwitchArg>,
    /// Лише для тестів кількох процесів: не перевіряти «один процес на теку даних». Не
    /// підтримувана конфігурація.
    #[arg(long, hide = true)]
    test_only_skip_instance_lock: bool,
}

/// `ledgerd migrate`.
#[derive(Args, Debug, PartialEq)]
#[command(group = clap::ArgGroup::new("which").required(true).args(["base", "all"]))]
struct MigrateArgs {
    /// Тека даних (як у serve --data-dir / app; також OBLIK_DATA_DIR).
    #[arg(long, value_name = "ШЛЯХ")]
    data_dir: Option<PathBuf>,
    /// Оновити одну базу (див. `ledgerd bases list`).
    #[arg(long, value_name = "ID")]
    base: Option<String>,
    /// Оновити всі бази реєстру.
    #[arg(long)]
    all: bool,
}

/// `serve --migrations`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum MigrationsArg {
    OnOpen,
    External,
}

/// `serve --log-format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum LogFormatArg {
    Text,
    Json,
}

/// `serve --auth`: чи потрібен вхід («Безпека», пункт 4:
/// без сеансу — лише екран входу, тож типово `required`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum, Default)]
enum AuthArg {
    /// Розробницький режим, лише явно: запит без токена виконується від «Система» — лише на
    /// адресі цього комп'ютера (127.0.0.1).
    Optional,
    /// Як режим app: кожен запит, крім екрана входу, потребує сеансу (за замовчуванням).
    #[default]
    Required,
}

#[derive(Subcommand)]
enum BasesCommand {
    /// Вивести список баз теки даних.
    List {
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
    },
    /// Створити резервну копію бази (backups/<id>/…_manual.db).
    Backup {
        /// Ідентифікатор бази (див. `ledgerd bases list`).
        id: String,
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
    },
    /// Оновити бази до цієї версії (з резервною копією перед тим) і перезакрити закриті місяці,
    /// у яких після оновлення програми змінилися лише вбудовані норми: по одному місяцю, як
    /// «Закриття місяця». Місяці, змінені бухгалтером, лишаються з причиною. Можна, поки сервер
    /// працює.
    RecloseAfterUpdate {
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
        /// Лише ця база (див. `ledgerd bases list`).
        #[arg(long, value_name = "ID")]
        base: Option<String>,
    },
    /// Похідні дані бази (таблиці drv_*: обороти рахунків і регістрів за місяцями, перевірки
    /// відбитка закритих місяців, контрольні точки собівартості): перевірити, очистити або
    /// перебудувати з книги. Первинних даних і проводок команда не змінює.
    Derived {
        #[command(subcommand)]
        action: DerivedAction,
        /// Ідентифікатор бази (див. `ledgerd bases list`).
        id: String,
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
    },
    /// Додати у теку даних копії баз: файл бази (резервну копію) або теку з ними (файли
    /// *.db і <тека>/oblik.db). Копію буде скопійовано в bases/ під її ідентифікатором і
    /// назвою; копія з ідентифікатором, який уже є в каталозі, отримує новий. Можна, поки
    /// сервер працює.
    Adopt {
        /// Файл бази або тека з копіями.
        #[arg(value_name = "ФАЙЛ_ЧИ_ТЕКА")]
        path: PathBuf,
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
    },
}

/// `ledgerd bases derived <action> <id>` (`engine::storage::tiers`).
#[derive(Subcommand, Debug, Clone, Copy, PartialEq, Eq)]
enum DerivedAction {
    /// Звірити кожну похідну таблицю з перерахунком з книги і показати версії; код виходу 1,
    /// якщо щось відрізняється або не побудоване.
    Check,
    /// Видалити всі похідні дані (один DELETE кожної таблиці drv_*). Лише коли сервер
    /// зупинено: наступне відкриття бази перебудує все, як після оновлення програми.
    Clear,
    /// Перебудувати всі похідні дані з книги однією транзакцією. Можна, поки сервер працює.
    Rebuild,
}

/// `ledgerd bug-report`: a report from the command line (an agent).
#[derive(Args, Debug, PartialEq)]
struct BugReportArgs {
    /// Що сталося: заголовок повідомлення.
    #[arg(long)]
    title: String,
    /// Що робили, що очікували, що сталося.
    #[arg(long, default_value = "")]
    description: String,
    /// Знімок екрана (PNG).
    #[arg(long, value_name = "ФАЙЛ")]
    screenshot: Option<PathBuf>,
    /// Контекст (JSON-об'єкт): маршрут, виклики RPC, документ, кроки.
    #[arg(long, value_name = "ФАЙЛ")]
    context: Option<PathBuf>,
    /// Додаткова мітка звіту (малими латинськими літерами); можна кілька разів.
    #[arg(long = "label", value_name = "МІТКА")]
    labels: Vec<String>,
    /// Тека даних, у чергу якої потрапляє звіт без зв'язку (за замовчуванням — як у режимі
    /// app).
    #[arg(long, value_name = "ШЛЯХ")]
    data_dir: Option<PathBuf>,
}

/// `--volume` of `seed-demo` and `demo-image build`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum VolumeArg {
    Off,
    Smoke,
    Full,
}

impl VolumeArg {
    fn volume(self) -> engine::demo::Volume {
        match self {
            VolumeArg::Off => engine::demo::Volume::Off,
            VolumeArg::Smoke => engine::demo::Volume::Smoke,
            VolumeArg::Full => engine::demo::Volume::Full,
        }
    }
}

#[derive(Subcommand)]
enum DemoImageCommand {
    /// Засіяти демо-бази з обсягом місяць за місяцем і записати стиснені образи з маніфестом
    /// (шаблон, межа, версії генератора, формату даних і програми, кількості, SHA-256).
    /// «Нова база» з обсягом копіює образ і дозаповнює місяці після його межі.
    Build {
        /// Тека образів (у релізі — data/demo поруч із ledgerd).
        #[arg(long, value_name = "ТЕКА")]
        out: PathBuf,
        /// Шаблон; можна кілька разів. За замовчуванням — усі шаблони з обсягом.
        #[arg(long = "template", value_name = "ШАБЛОН")]
        templates: Vec<String>,
        /// Межа: РРРР-ММ або РРРР-ММ-ДД; за замовчуванням — останній завершений місяць.
        #[arg(long, value_name = "РРРР-ММ[-ДД]")]
        through: Option<String>,
        /// Обсяг образу (smoke — для перевірок).
        #[arg(long, value_enum, default_value_t = VolumeArg::Full)]
        volume: VolumeArg,
        /// Скільки шаблонів сіяти одночасно (кожен — один потік).
        #[arg(long, default_value_t = 5)]
        jobs: usize,
    },
    /// Показати маніфест образу і чи підходить він цій збірці.
    Show {
        /// Файл .oblikdemo.
        file: PathBuf,
    },
}

/// `ledgerd server …`.
#[derive(Subcommand)]
enum ServerCommand {
    /// Задати пароль адміністратора програми (створення й видалення баз, мережевий доступ, журнал
    /// серверних дій): новий пароль читається з першого рядка stdin. Так його відновлюють, якщо
    /// забули; поки задано змінну OBLIK_SERVER_ADMIN_PASSWORD, діє вона.
    SetAdminPassword {
        #[arg(long, value_name = "ШЛЯХ")]
        data_dir: Option<PathBuf>,
    },
    /// Замінити ключі підпису сервера в secrets.json (ними підписано делеговані токени агентів і
    /// підтвердження дій агентів у каналах агентів). Звичайна заміна — у дві фази: новий ключ спершу лише
    /// перевіряє, через 7 с, коли всі процеси його перечитали, — підписує, а попередній ще
    /// 11 хв 5 с перевіряє видане до заміни. --drop-old — аварійна, одразу: лишається лише новий
    /// ключ, усі делеговані токени й незавершені підтвердження агентів перестають діяти за ≤ 5 с;
    /// вхід людей і збережені токени агентів діють далі. Ключі зі змінної OBLIK_SIGNING_KEYS чи її
    /// файла команда не змінює. Подія — у журналі серверних дій.
    RotateSigningKeys {
        /// Тека даних (як у режимі app і serve --data-dir; також OBLIK_DATA_DIR).
        #[arg(long, value_name = "ШЛЯХ", conflicts_with = "db")]
        data_dir: Option<PathBuf>,
        /// Файл бази serve --db: ключі — у secrets.json поруч із ним.
        #[arg(long, value_name = "ФАЙЛ")]
        db: Option<PathBuf>,
        /// Аварійна заміна: вилучити всі старі ключі одразу.
        #[arg(long)]
        drop_old: bool,
    },
}

/// `ledgerd user …`.
#[derive(Subcommand)]
enum UserCommand {
    /// Задати пароль людині бази (забутий пароль): новий пароль читається з першого рядка stdin;
    /// журнал бази запише «Задано пароль з консолі». Опції «не перевіряти паролі» немає.
    SetPassword {
        /// Тека даних (як у режимі app; також OBLIK_DATA_DIR).
        #[arg(long, value_name = "ШЛЯХ", conflicts_with = "db")]
        data_dir: Option<PathBuf>,
        /// Ідентифікатор або назва бази теки даних (див. `ledgerd bases list`).
        #[arg(long, value_name = "БАЗА", conflicts_with = "db")]
        base: Option<String>,
        /// Файл бази замість теки даних (ledgerd serve --db).
        #[arg(long, value_name = "ФАЙЛ")]
        db: Option<PathBuf>,
        /// Ім'я людини в базі, як на екрані входу.
        #[arg(long, value_name = "ІМ'Я")]
        user: String,
    },
}

#[derive(Subcommand)]
enum Command {
    /// Режим app (за замовчуванням): вбудований веб-клієнт і API на одному порту, бази в
    /// теці даних користувача, відкриття браузера.
    App(AppArgs),
    /// Службові команди з базами теки даних. Видаляти чи скидати базу можна лише в
    /// інтерфейсі програми (екран входу → «Керування базами…»).
    Bases {
        #[command(subcommand)]
        command: BasesCommand,
    },
    /// Адміністратор програми: пароль серверних дій.
    Server {
        #[command(subcommand)]
        command: ServerCommand,
    },
    /// Люди баз: пароль з консолі.
    User {
        #[command(subcommand)]
        command: UserCommand,
    },
    /// Надіслати звіт про проблему: опис, знімок екрана й контекст. Туди ж, куди й звіт із
    /// програми (сервер повідомлень, який назвала збірка, або репозиторії, задані змінними
    /// запуску). Без зв'язку звіт чекає в черзі теки даних (код виходу 2).
    BugReport(BugReportArgs),
    /// Запустити сервер (POST /rpc, GET /health і канали складу програми, якщо вони є): з однією
    /// базою (--db) або з текою даних багатьох баз на сервері підприємства (--data-dir, вхід
    /// обов'язковий).
    Serve(ServeArgs),
    /// Перевірити, чи відповідає сервер на цьому комп'ютері (healthcheck контейнера без
    /// shell): GET /health за адресою --addr або OBLIK_ADDR (0.0.0.0 означає 127.0.0.1).
    /// Код виходу 0 — сервер відповів «ok», 1 — ні.
    Health {
        /// Адреса сервера з портом; за замовчуванням — OBLIK_ADDR або 127.0.0.1:8080.
        #[arg(long, value_name = "АДРЕСА")]
        addr: Option<SocketAddr>,
        /// Скільки секунд чекати відповіді.
        #[arg(long, default_value_t = 5)]
        timeout: u64,
    },
    /// Оновити бази теки даних до цієї версії: міграції й дані нових версій, перед тим —
    /// резервна копія. Для сервера з --migrations external; можна, поки сервер працює.
    Migrate(MigrateArgs),
    /// Створити й ініціалізувати базу (міграції, план рахунків, довідники, параметри).
    Init {
        #[arg(long)]
        db: PathBuf,
    },
    /// Заповнити базу демонстраційними даними: короткий приклад за рік або, з --volume, кілька
    /// років із сотнями документів (місяць за місяцем, з поступом у stderr).
    SeedDemo {
        #[arg(long)]
        db: PathBuf,
        /// Шаблон демо-підприємства (demo_trade, demo_trade_retail, demo_production, demo_fop3,
        /// demo_it_diia); за замовчуванням — demo_trade.
        #[arg(long)]
        template: Option<String>,
        /// Рік короткого прикладу; за замовчуванням — минулий рік. З --volume не задається.
        #[arg(long)]
        year: Option<i32>,
        /// Обсяг: off — короткий приклад (за замовчуванням), smoke — у десять разів менше за
        /// повний, full — повний (з січня першого року шаблону).
        #[arg(long, value_enum, default_value_t = VolumeArg::Off)]
        volume: VolumeArg,
        /// Межа демо-даних з обсягом: РРРР-ММ або РРРР-ММ-ДД; за замовчуванням — вчора.
        #[arg(long, value_name = "РРРР-ММ[-ДД]")]
        through: Option<String>,
    },
    /// Готові образи демо-баз з обсягом для релізу (data/demo/<шаблон>.oblikdemo).
    DemoImage {
        #[command(subcommand)]
        command: DemoImageCommand,
    },
    /// Згенерувати документацію API: openrpc.json (OpenRPC 1.4.1), README.md, сторінку кожного
    /// модуля й agent-guide.md.
    ApiDocs {
        /// Тека документації (у репозиторії програми — engine/docs/api).
        #[arg(long, default_value = "engine/docs/api")]
        out: PathBuf,
        /// Нічого не записувати: код виходу 1, якщо файли відрізняються від згенерованих.
        #[arg(long)]
        check: bool,
    },
    /// Надрукувати в PDF зразки всіх друкованих форм на демо-даних (з переліком index.tsv і README.md).
    PrintSamples {
        /// Тека для PDF (створюється, якщо відсутня).
        #[arg(long)]
        out: PathBuf,
        /// Файл бази. Без демо-даних базу заповнює демо-рік; база з демо-організацією
        /// використовується як є. Без параметра — тимчасова база в пам'яті.
        #[arg(long)]
        db: Option<PathBuf>,
        /// Рік демо-даних і звітних періодів.
        #[arg(long, default_value_t = crate::samples::DEFAULT_YEAR)]
        year: i32,
        /// Не друкувати загальні форми для кожного типу документа і звіту.
        #[arg(long)]
        no_generic: bool,
    },
}

/// A progress line of a seeding: «demo_trade: до 2025-03-31, 1 234 документів (12.3 с)».
fn progress_line(template: &str, step: &crate::demo_image::Step<'_>) -> String {
    let s = step.summary;
    format!(
        "{template}: до {}, документів {} ({:.1} с){}",
        // saturate: a step without a cursor shows a question mark in the progress line
        s["cursor"].as_str().unwrap_or("?"),
        s["documents"],
        step.seconds,
        if s["complete"] == json!(true) {
            ", готово"
        } else {
            ""
        }
    )
}

/// `ledgerd demo-image …`.
fn demo_image(
    command: DemoImageCommand,
    composition: &Composition,
) -> Result<(), crate::ServerError> {
    match command {
        DemoImageCommand::Show { file } => {
            let manifest = crate::demo_image::read_manifest(&file)?;
            println!(
                "{}",
                // saturate: a manifest is a plain structure that always serializes
                serde_json::to_string_pretty(&manifest).unwrap_or_default()
            );
            let volume =
                // saturate: an unknown volume code in the manifest is read as the full volume, and the comparison below then reports the image as a mismatch
                engine::demo::Volume::parse(&manifest.volume).unwrap_or(engine::demo::Volume::Full);
            match manifest.mismatch(&manifest.template, volume) {
                None => println!("Образ підходить цій збірці"),
                Some(why) => println!("Образ не підходить цій збірці: {why}"),
            }
            Ok(())
        }
        DemoImageCommand::Build {
            out,
            templates,
            through,
            volume,
            jobs,
        } => {
            let volume = volume.volume();
            if !volume.is_on() {
                return Err(crate::ServerError::Incomplete(
                    "образ буває лише з обсягом: --volume smoke або full".into(),
                ));
            }
            let app = composition.build_app(None)?;
            crate::templates::check_reference_data(&app, crate::templates::DEMO_TRADE, false)?;
            let templates = if templates.is_empty() {
                crate::templates::list(&app)?
                    .into_iter()
                    .filter(|t| t.available && t.volume.is_some())
                    .map(|t| t.code)
                    .collect()
            } else {
                templates
            };
            if templates.is_empty() {
                return Err(crate::ServerError::Incomplete(
                    "немає шаблонів з обсягом для образів".into(),
                ));
            }
            let queue = std::sync::Mutex::new(templates.clone());
            let results = std::sync::Mutex::new(Vec::new());
            // One application of the composition per worker, assembled here: the modules of a
            // composition cannot be shared between threads, but its applications can.
            let apps = (0..jobs.clamp(1, templates.len()))
                .map(|_| composition.build_app(None))
                .collect::<Result<Vec<_>, _>>()?;
            std::thread::scope(|scope| {
                for app in &apps {
                    let (queue, results, through, out) = (&queue, &results, &through, &out);
                    scope.spawn(move || {
                        // saturate: a poisoned queue of templates ends the worker, as an empty queue does
                        while let Some(t) = queue.lock().ok().and_then(|mut q| q.pop()) {
                            let built = crate::demo_image::build(
                                app,
                                &t,
                                volume,
                                through.as_deref(),
                                out,
                                |step| eprintln!("{}", progress_line(&t, &step)),
                            );
                            if let Ok(mut r) = results.lock() {
                                r.push((t, built));
                            }
                        }
                    });
                }
            });
            // saturate: a list of results poisoned by a panicked worker is empty; the scope above propagates that panic first, so this is not reached
            let mut results = results.into_inner().unwrap_or_default();
            results.sort_by(|a, b| a.0.cmp(&b.0));
            let mut failed = Vec::new();
            println!("шаблон\tмежа\tдокументів\tс заповнення\tмс/док\tМБ образу");
            for (t, built) in results {
                match built {
                    Ok(b) => {
                        // saturate: a count of documents that does not fit u64 (never: it is at least 1) is one document
                        let docs = u64::try_from(b.manifest.counts.documents.max(1)).unwrap_or(1);
                        // Tenths of a millisecond a document, tenths of a megabyte.
                        let per_doc = b.seed_ms * 10 / docs;
                        let mb = b.image_bytes * 10 / 1_048_576;
                        println!(
                            "{t}\t{}\t{}\t{}\t{}.{}\t{}.{}",
                            b.manifest.through,
                            b.manifest.counts.documents,
                            b.seed_ms / 1000,
                            per_doc / 10,
                            per_doc % 10,
                            mb / 10,
                            mb % 10
                        );
                    }
                    Err(e) => {
                        eprintln!("{t}: образ не створено: {e}");
                        failed.push(t);
                    }
                }
            }
            if failed.is_empty() {
                Ok(())
            } else {
                Err(crate::ServerError::Incomplete(format!(
                    "образи не створено: {}",
                    failed.join(", ")
                )))
            }
        }
    }
}

fn long_version() -> String {
    format!(
        "{} (збірка {}; веб-клієнт: {})",
        env!("CARGO_PKG_VERSION"),
        crate::BUILD,
        if crate::web::embedded_web_available() {
            format!("вбудовано, {}", crate::web::embedded_web_copies())
        } else {
            "не вбудовано".to_string()
        }
    )
}

/// A command that an edition adds to the `ledgerd` command line ([`Composition::with_command`]; the
/// open build adds none). [`run`] adds its subcommand and runs it with its matches, after setting
/// up the console log and resolving the composition. Its error ends the process like an error of
/// any `ledgerd` command.
pub trait ExtraCommand: Send + Sync {
    /// The subcommand: its name, its help and its arguments (`clap::Args::augment_args` of a
    /// derived structure over `clap::Command::new(<name>)`).
    fn command(&self) -> clap::Command;

    /// Runs the command with the matches of its subcommand.
    fn run(&self, matches: &clap::ArgMatches) -> Result<(), crate::ServerError>;

    /// The environment variables the command reads (`crate::config::Var` with the scope
    /// `Scope::Command(<name>)`). On start, `ledgerd app` and `serve` of the composition know them
    /// along with the program's own (`crate::config::check_environment_with`). None by default.
    fn vars(&self) -> &'static [crate::config::Var] {
        &[]
    }
}

/// Runs `ledgerd` over `composition` with the options of the process (`std::env::args`, parsed
/// here): the given command, or app mode if there is none. The composition is resolved first
/// ([`Composition::resolve`]), so a build whose composition is invalid stops here, before any
/// command, with «Помилка: Склад програми: …».
pub fn run(composition: Composition) -> ExitCode {
    // Computed once for the process; clap keeps a `&'static str`.
    let version: &'static str = long_version().leak();
    let mut command = Cli::command().version(version);
    // The commands of the edition (`Composition::with_command`): a name of `ledgerd` or one twice
    // is not a composition.
    for extra in composition.commands() {
        let name = extra.command().get_name().to_string();
        if command.find_subcommand(&name).is_some() {
            crate::logging::init_console();
            let e = crate::ServerError::Composition(format!("команда «{name}» у складі двічі"));
            return failure(&e, false);
        }
        command = command.subcommand(extra.command());
    }
    let matches = command.get_matches();
    if let Some((name, sub)) = matches.subcommand()
        && let Some(extra) = composition
            .commands()
            .iter()
            .find(|c| c.command().get_name() == name)
    {
        crate::logging::init_console();
        let run = composition.clone().resolve().and_then(|_| extra.run(sub));
        return match run {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => failure(&e, false),
        };
    }
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(e) => e.exit(),
    };
    // saturate: without a subcommand the program starts the desktop app, as the double-click of the executable does
    let command = cli.command.unwrap_or(Command::App(AppArgs::default()));
    let app_mode = matches!(command, Command::App(_));
    // `serve` sets its log up itself (the format, the files of a data directory)
    if !app_mode && !matches!(command, Command::Serve(_)) {
        crate::logging::init_console();
    }
    let composition = match composition.resolve() {
        Ok(c) => c,
        Err(e) => return failure(&e, app_mode),
    };
    if let Command::BugReport(args) = command {
        return bug_report(args, &composition);
    }
    match execute(command, &composition) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => failure(&e, app_mode),
    }
}

/// The end of a run that failed: the message, and in the app mode on Windows the wait for Enter.
fn failure(e: &crate::ServerError, app_mode: bool) -> ExitCode {
    if app_mode {
        // The log file of the data directory, when it was already opened.
        tracing::error!("ledgerd app завершився з помилкою: {e}");
    }
    eprintln!("Помилка: {e}");
    // A double click on Windows opens a console that closes with the process: keep it
    // open so the tester can read (and photograph) the message.
    if app_mode && cfg!(windows) {
        eprintln!("Натисніть Enter, щоб закрити це вікно.");
        let mut line = String::new();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the error is already printed and the process ends; a console that cannot be read only closes sooner"
        )]
        let _ = std::io::stdin().read_line(&mut line);
    }
    ExitCode::FAILURE
}

fn execute(command: Command, composition: &Composition) -> Result<(), crate::ServerError> {
    match command {
        Command::App(a) => {
            let outcome = crate::app_mode::run(
                AppOptions {
                    data_dir: a.data_dir,
                    port: a.port,
                    no_browser: a.no_browser,
                    base: a.base,
                    allow_origins: a.allow_origins,
                    allow_local_origins: a.allow_local_origins,
                    web_dir: a.web_dir,
                    listen: a.listen,
                    exit_with_stdin: a.exit_with_stdin,
                    reclose_after_update: a.reclose_after_update.map(SwitchArg::on),
                },
                composition,
            )?;
            match outcome {
                Outcome::Stopped | Outcome::AlreadyRunning(_) => Ok(()),
            }
        }
        Command::Bases { command } => bases(command, composition),
        Command::Server { command } => server_command(command),
        Command::User { command } => user_command(command, composition),
        Command::BugReport(_) => unreachable!("handled in run"),
        Command::Serve(args) => serve(args, &crate::config::process_env, composition),
        Command::Migrate(args) => migrate(args, composition),
        Command::Health { addr, timeout } => health(addr, timeout, &crate::config::process_env),
        Command::Init { db } => {
            let app = composition.build_app(Some(&db.display().to_string()))?;
            open_db(&app, &db)?;
            println!("Базу ініціалізовано: {}", db.display());
            Ok(())
        }
        Command::SeedDemo {
            db,
            template,
            year,
            volume,
            through,
        } => {
            let app = composition.build_app(Some(&db.display().to_string()))?;
            // A new database is rejected before its file is made (an existing one has its own
            // sets).
            if !db.exists() {
                crate::templates::check_reference_data(&app, crate::templates::DEMO_TRADE, false)?;
            }
            let mut conn = open_db(&app, &db)?;
            if volume == VolumeArg::Off {
                if through.is_some() {
                    return Err(crate::ServerError::Incomplete(
                        "--through задається лише з --volume smoke або full".into(),
                    ));
                }
                let mut params = json!({ "year": year });
                if let Some(t) = &template {
                    params["template"] = json!(t);
                }
                let seed = crate::templates::seed_method(&app)?;
                let result = call_once(&app, &mut conn, seed, params)?;
                println!("Демо-дані створено: {result}");
                return Ok(());
            }
            if year.is_some() {
                return Err(crate::ServerError::Incomplete(
                    "--year задається лише для короткого прикладу (без --volume)".into(),
                ));
            }
            let template = template.unwrap_or_else(|| "demo_trade".into());
            let started = std::time::Instant::now();
            let result = crate::demo_image::seed_by_months(
                &app,
                &mut conn,
                &template,
                volume.volume(),
                through.as_deref(),
                |step| eprintln!("{}", progress_line(&template, &step)),
            )?;
            println!(
                "Демо-дані створено за {:.0} с: {result}",
                started.elapsed().as_secs_f64()
            );
            Ok(())
        }
        Command::DemoImage { command } => demo_image(command, composition),
        Command::ApiDocs { out, check } => {
            let app = composition.build_app(None)?;
            if check {
                let diffs = crate::api_docs::check(&app, &out)?;
                if diffs.is_empty() {
                    println!("Документація API актуальна: {}", out.display());
                    return Ok(());
                }
                for d in &diffs {
                    eprintln!("{d}");
                }
                return Err(crate::ServerError::Incomplete(format!(
                    "документація API застаріла ({} файлів); оновіть: ledgerd api-docs --out {}",
                    diffs.len(),
                    out.display()
                )));
            }
            let written = crate::api_docs::write(&app, &out)?;
            println!(
                "Документацію API записано в {}: {} файлів",
                out.display(),
                written.len()
            );
            Ok(())
        }
        Command::PrintSamples {
            out,
            db,
            year,
            no_generic,
        } => {
            // The samples are of a demo year: a database to be seeded is refused before its file is
            // made.
            let check = |app: &engine::app::App| {
                crate::templates::check_reference_data(app, crate::templates::DEMO_TRADE, false)
            };
            let (mut app, mut conn) = match &db {
                Some(path) => {
                    let app =
                        crate::samples::sample_app(composition, &path.display().to_string(), year)?;
                    if !path.exists() {
                        check(&app)?;
                    }
                    let conn = open_db(&app, path)?;
                    (app, conn)
                }
                None => {
                    // Its own database, so that the identifiers repeat from run to run as well.
                    crate::samples::use_sample_ids(year)?;
                    let app = crate::samples::sample_app(composition, ":memory:", year)?;
                    check(&app)?;
                    let conn = app.open_in_memory()?;
                    (app, conn)
                }
            };
            let options = crate::samples::SampleOptions {
                year,
                generic: !no_generic,
            };
            let report = crate::samples::print_samples(&mut app, &mut conn, &out, &options)?;
            print!("{}", report.summary());
            if report.is_complete() {
                Ok(())
            } else {
                Err(crate::ServerError::Incomplete(format!(
                    "не всі форми надруковано: без зразка {}, з помилкою {}",
                    report.missing.len(),
                    report.failed.len()
                )))
            }
        }
    }
}

/// The address `ledgerd health` queries: the flag, else `OBLIK_ADDR` (what `serve` listens on),
/// else the default of `serve`. An unspecified address (`0.0.0.0`, `::`) is queried on the loopback
/// of its address family.
fn health_addr(
    addr: Option<SocketAddr>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<SocketAddr, crate::ServerError> {
    use crate::config::{names, parse_addr, resolve};
    let mut addr = resolve(
        addr,
        env,
        names::ADDR,
        parse_addr,
        ADDR_EXPECTED,
        None,
        DEFAULT_SERVE_ADDR,
    )
    .map_err(crate::ServerError::Incomplete)?
    .value;
    if addr.ip().is_unspecified() {
        addr.set_ip(match addr {
            SocketAddr::V4(_) => std::net::Ipv4Addr::LOCALHOST.into(),
            SocketAddr::V6(_) => std::net::Ipv6Addr::LOCALHOST.into(),
        });
    }
    Ok(addr)
}

/// `ledgerd health`: the healthcheck of the `scratch` container image (the hosted build), which has
/// no shell and no HTTP client. It succeeds only when `GET /health` at that address is answered by
/// this program and says `"status": "ok"` (`crate::instance`, the same probe as on a second start
/// of `app`).
fn health(
    addr: Option<SocketAddr>,
    timeout: u64,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<(), crate::ServerError> {
    use crate::instance::{is_program, probe_health_at};
    let addr = health_addr(addr, env)?;
    let answer = probe_health_at(addr, std::time::Duration::from_secs(timeout.max(1)));
    match answer {
        Some(h) if is_program(&h) && h["status"] == "ok" => {
            println!(
                "ok: virno {}, збірка {}",
                // saturate: a health check response without a version is shown with a question mark
                h["version"].as_str().unwrap_or("?"),
                // saturate: a health check response without a build is shown with a question mark
                h["build"].as_str().unwrap_or("?")
            );
            Ok(())
        }
        Some(h) => Err(crate::ServerError::Incomplete(format!(
            "http://{addr}/health: не «ok» сервера virno: {h}"
        ))),
        None => Err(crate::ServerError::Incomplete(format!(
            "http://{addr}/health не відповідає"
        ))),
    }
}

/// `ledgerd serve`: one database (`--db`, profile `single`) or a data directory (`--data-dir` or
/// `OBLIK_DATA_DIR`, profile `server`, `crate::profile`).
fn serve(
    a: ServeArgs,
    env: &dyn Fn(&str) -> Option<String>,
    composition: &Composition,
) -> Result<(), crate::ServerError> {
    let plan = serve_plan(a, env)?;
    match plan {
        ServePlan::Server(opts) => crate::app_mode::run_server(opts, composition),
        ServePlan::Single(single) => serve_single(single, composition),
    }
}

/// What `ledgerd serve` runs, from its flags and the environment.
#[derive(Debug)]
enum ServePlan {
    Single(SingleOptions),
    Server(crate::app_mode::ServerOptions),
}

#[derive(Debug)]
struct SingleOptions {
    db: PathBuf,
    addr: SocketAddr,
    allow_origins: Vec<String>,
    auth: AuthArg,
    trusted_proxies: crate::profile::TrustedProxies,
    /// `OBLIK_CONNECTIONS`, `OBLIK_CLIENT_CONNECTIONS`.
    limits: crate::serve::Limits,
    log_format: crate::profile::LogFormat,
    /// `OBLIK_SESSION_IDLE_HOURS`.
    idle_hours: Option<u32>,
    /// `OBLIK_SERVER_ADMIN_PASSWORD`: a single database has no catalog, so there this variable is
    /// the only password of the server administrator (`auth.firstUser.create`, the bug tokens).
    admin_password: Option<crate::config::Secret>,
}

/// The value `OBLIK_ADDR` accepts, for messages.
const ADDR_EXPECTED: &str = "адреса з портом, наприклад 0.0.0.0:8080";

/// 127.0.0.1:8080: the address `serve` uses when none is given.
const DEFAULT_SERVE_ADDR: SocketAddr = SocketAddr::V4(std::net::SocketAddrV4::new(
    std::net::Ipv4Addr::LOCALHOST,
    8080,
));

fn serve_plan(
    a: ServeArgs,
    env: &dyn Fn(&str) -> Option<String>,
) -> Result<ServePlan, crate::ServerError> {
    use crate::config::{NetworkEnv, Source, names, parse_list, resolve};
    use crate::profile::{LogFormat, TrustedProxies};
    let bad = crate::ServerError::Incomplete;
    // One priority for each setting (crate::config): flag > environment > default.
    let trusted = resolve(
        (!a.trusted_proxies.is_empty()).then(|| a.trusted_proxies.clone()),
        env,
        names::TRUSTED_PROXIES,
        |t| Some(vec![t.to_string()]),
        "адреси чи мережі через кому",
        None,
        Vec::new(),
    )
    .map_err(bad)?;
    let trusted = TrustedProxies::parse(&trusted.value)
        .map_err(|e| bad(format!("--trusted-proxy / {}: {e}", names::TRUSTED_PROXIES)))?;
    let limits = crate::config::connection_limits(env).map_err(bad)?;
    let log_format = resolve(
        a.log_format.map(|f| match f {
            LogFormatArg::Json => LogFormat::Json,
            LogFormatArg::Text => LogFormat::Text,
        }),
        env,
        names::LOG_FORMAT,
        LogFormat::parse,
        "text або json",
        None,
        LogFormat::Text,
    )
    .map_err(bad)?
    .value;
    let network_env = NetworkEnv::read(env).map_err(bad)?;
    let admin_password = crate::config::server_admin_password(env).map_err(bad)?;
    if let Some(db) = a.db {
        if a.migrations.is_some() {
            return Err(bad(
                "--migrations задається лише з --data-dir: база --db оновлюється під час відкриття"
                    .into(),
            ));
        }
        // saturate: a serve without an address listens on the default address of the server
        let addr = a.addr.unwrap_or(DEFAULT_SERVE_ADDR);
        // saturate: `serve` without an auth mode uses the default one
        let auth = a.auth.unwrap_or_default();
        // A request without a token runs as «Система»: only this computer.
        if auth == AuthArg::Optional && !addr.ip().is_loopback() {
            return Err(bad(format!(
                "--auth optional (запит без входу — від «Система») — розробницький режим лише для цього комп'ютера: адреса {addr} не локальна. Слухайте 127.0.0.1 або вкажіть --auth required"
            )));
        }
        // Any page of the internet would call as «Система» through the browser of this computer:
        // the origins of the browser are bounded where a call needs no login.
        if auth == AuthArg::Optional
            && a.allow_origins
                .iter()
                .any(|o| o.trim().trim_end_matches('/') == "*")
        {
            return Err(bad(
                "--allow-origin '*' разом з --auth optional дозволив би будь-якій сторінці в браузері цього комп'ютера працювати з базою від імені «Система». Назвіть потрібні джерела (--allow-origin https://…) або вкажіть --auth required"
                    .into(),
            ));
        }
        return Ok(ServePlan::Single(SingleOptions {
            db,
            addr,
            allow_origins: a.allow_origins,
            auth,
            trusted_proxies: trusted,
            limits,
            log_format,
            idle_hours: network_env.idle_hours,
            admin_password,
        }));
    }
    let data_dir = resolve(
        a.data_dir.clone(),
        env,
        names::DATA_DIR,
        |t| Some(PathBuf::from(t)),
        "шлях",
        None,
        PathBuf::new(),
    )
    .map_err(bad)?;
    if data_dir.source == Source::Default {
        return Err(bad(
            "Вкажіть базу (--db ФАЙЛ) або теку даних багатьох баз (--data-dir ШЛЯХ чи змінна OBLIK_DATA_DIR)"
                .into(),
        ));
    }
    if a.auth == Some(AuthArg::Optional) {
        return Err(bad(
            "З --data-dir вхід обов'язковий: --auth optional можна лише з однією базою (--db)"
                .into(),
        ));
    }
    let addr = resolve(
        a.addr,
        env,
        names::ADDR,
        crate::config::parse_addr,
        ADDR_EXPECTED,
        None,
        DEFAULT_SERVE_ADDR,
    )
    .map_err(bad)?
    .value;
    let migrations = resolve(
        a.migrations.map(|m| match m {
            MigrationsArg::OnOpen => crate::directory::OpenPolicy::default(),
            MigrationsArg::External => crate::directory::OpenPolicy::RequireCurrent,
        }),
        env,
        names::MIGRATIONS,
        crate::directory::OpenPolicy::parse,
        "on-open або external",
        None,
        crate::directory::OpenPolicy::default(),
    )
    .map_err(bad)?
    .value;
    let allow_origins = resolve(
        (!a.allow_origins.is_empty()).then(|| a.allow_origins.clone()),
        env,
        names::ALLOW_ORIGINS,
        |t| Some(parse_list(t)),
        "джерела через кому",
        None,
        Vec::new(),
    )
    .map_err(bad)?
    .value;
    let reclose_after_update = resolve(
        a.reclose_after_update.map(SwitchArg::on),
        env,
        names::RECLOSE_AFTER_UPDATE,
        crate::config::parse_switch,
        crate::config::SWITCH,
        None,
        crate::upgrade::reclose_by_default(crate::profile::ServerProfile::Server),
    )
    .map_err(bad)?
    .value;
    let login_by_name = resolve(
        None,
        env,
        names::LOGIN_BY_NAME,
        crate::config::parse_switch,
        crate::config::SWITCH,
        None,
        false,
    )
    .map_err(bad)?
    .value;
    let login_names = crate::profile::LoginNames::of_switch(login_by_name);
    let offsite_status = crate::config::value(env, names::OFFSITE_STATUS)
        .map_err(bad)?
        .map(PathBuf::from);
    let log_files = resolve(
        None,
        env,
        names::LOG_FILES,
        crate::config::parse_switch,
        crate::config::SWITCH,
        None,
        false,
    )
    .map_err(bad)?
    .value;
    Ok(ServePlan::Server(crate::app_mode::ServerOptions {
        data_dir: data_dir.value,
        addr,
        allow_origins,
        migrations,
        trusted_proxies: trusted,
        log_format,
        log_files,
        network_env,
        admin_password,
        login_names,
        offsite_status,
        web_dir: a.web_dir.clone(),
        skip_instance_lock_for_tests: a.test_only_skip_instance_lock,
        reclose_after_update,
        limits,
    }))
}

/// `ledgerd serve --db`: one database (profile `single`).
fn serve_single(o: SingleOptions, composition: &Composition) -> Result<(), crate::ServerError> {
    match o.log_format {
        crate::profile::LogFormat::Json => {
            // A single database has no data directory: the JSON log goes to stdout only.
            crate::logging::init_json(None);
            crate::logging::set_request_log(true);
        }
        crate::profile::LogFormat::Text => crate::logging::init_console(),
    }
    crate::config::check_process_environment(crate::config::Started::Serve, &composition.vars())
        .map_err(crate::ServerError::Incomplete)?;
    let db = o.db;
    let addr = o.addr;
    let app = composition.build_app(Some(&db.display().to_string()))?;
    let conn = open_db(&app, &db)?;
    let outbox = db
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        // saturate: a database path without a directory part keeps the outbox in the current directory
        .unwrap_or(std::path::Path::new("."))
        .join("bug-reports");
    let state = AppState::with_origins(app, conn, OriginPolicy::with_origins(o.allow_origins))
        .with_channels_of(composition)?
        .with_extensions_of(composition)
        .with_port(addr.port())
        .with_bind(addr.ip())
        .with_bug_reports_of(crate::app_mode::start_bug_reports(outbox, None))
        .with_auth(match o.auth {
            AuthArg::Optional => crate::AuthMode::Optional,
            AuthArg::Required => crate::AuthMode::Required,
        });
    if let Some(hours) = o.idle_hours {
        state.services().auth.set_idle_hours(hours);
    }
    let trusted = o.trusted_proxies;
    let admin_password = o.admin_password;
    state.services().update_server(|s| {
        s.profile = crate::profile::ServerProfile::Single;
        s.trusted_proxies = trusted.clone();
        s.admin_password = admin_password;
    });
    // Service work for the single database, run as jobs of the process queue: the trial re-closing,
    // the checkpoints, the pruning of sessions (no catalog, so no upgrade work).
    crate::jobs::start_service_work(&state, false);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let listener = tokio::net::TcpListener::bind(addr).await?;
        tracing::info!("ledgerd слухає http://{addr} (база: {})", db.display());
        crate::serve::serve(
            listener,
            router(state.clone()),
            o.limits,
            trusted,
            crate::app_mode::stop_on_signal(state.clone()),
        )
        .await?;
        Ok::<(), crate::ServerError>(())
    })
}

/// `ledgerd migrate --base ID | --all`: exit code 0 if every database is now current, 1 if some
/// could not be upgraded (each is printed with the reason).
fn migrate(a: MigrateArgs, composition: &Composition) -> Result<(), crate::ServerError> {
    use crate::directory::{MigrateWhich, Upgrade};
    let layout = layout_of(a.data_dir)?;
    let which = match a.base {
        Some(id) => MigrateWhich::One(id),
        None => MigrateWhich::All,
    };
    let app = composition.build_app(None)?;
    let results = crate::directory::migrate(&app, &layout, &which)?;
    println!("Тека даних: {}", crate::paths::display_path(layout.root()));
    if results.is_empty() {
        println!("Баз немає.");
    }
    let mut failed = Vec::new();
    for m in &results {
        match &m.outcome {
            Ok(Upgrade::Current) => println!("{}\t{}\tуже поточна", m.id, m.name),
            Ok(Upgrade::Upgraded { backup }) => println!(
                "{}\t{}\tоновлено{}",
                m.id,
                m.name,
                backup
                    .as_ref()
                    .map(|b| format!(" (резервна копія backups/{}/{b})", m.id))
                    // saturate: an upgrade that made no backup copy prints no note of one
                    .unwrap_or_default()
            ),
            Err(e) => {
                println!("{}\t{}\tне оновлено: {e}", m.id, m.name);
                failed.push(m.id.clone());
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(crate::ServerError::Incomplete(format!(
            "не оновлено баз: {} ({})",
            failed.len(),
            failed.join(", ")
        )))
    }
}

/// `ledgerd bug-report`: exit code 0 if the report is delivered, 2 if it waits in the outbox, 1 on
/// an error (the parameters, the files).
fn bug_report(args: BugReportArgs, composition: &Composition) -> ExitCode {
    match bug_report_run(args, composition) {
        Ok(out) => {
            // saturate: a result of the bug report is a plain structure that always serializes
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            if out.queued {
                eprintln!(
                    "Звіт {} збережено в черзі, надішлемо пізніше: {}",
                    out.id,
                    // saturate: a queued report without a reason says that there is no connection
                    out.reason.as_deref().unwrap_or("немає зв'язку")
                );
                ExitCode::from(2)
            } else {
                match (out.number, out.url.as_deref()) {
                    (Some(n), Some(url)) => eprintln!("Повідомлення № {n} надіслано: {url}"),
                    _ => eprintln!("Повідомлення {} надіслано", out.id),
                }
                ExitCode::SUCCESS
            }
        }
        Err(e) => {
            eprintln!("Помилка: {e}");
            ExitCode::FAILURE
        }
    }
}

fn bug_report_run(
    a: BugReportArgs,
    composition: &Composition,
) -> Result<crate::usecases::bug::report::ReportOutput, crate::ServerError> {
    use base64::Engine as _;
    let incomplete = crate::ServerError::Incomplete;
    let mut params = json!({
        "title": a.title,
        "description": a.description,
        "source": "AGENT",
        "context": {},
    });
    if let Some(path) = &a.context {
        let text = std::fs::read_to_string(path).map_err(|e| {
            incomplete(format!(
                "файл контексту {} не прочитано: {e}",
                path.display()
            ))
        })?;
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| incomplete(format!("файл контексту не є JSON: {e}")))?;
        if !v.is_object() {
            return Err(incomplete("файл контексту має містити JSON-об'єкт".into()));
        }
        params["context"] = v;
    }
    if let Some(path) = &a.screenshot {
        let png = std::fs::read(path)
            .map_err(|e| incomplete(format!("знімок {} не прочитано: {e}", path.display())))?;
        params["screenshot"] = json!(base64::engine::general_purpose::STANDARD.encode(png));
    }
    if !a.labels.is_empty() {
        params["labels"] = json!(a.labels);
    }
    let layout = layout_of(a.data_dir)?;
    let delivery = match crate::bug_report::Delivery::from_env() {
        // The repositories of the start without tokens: those of `gh auth token`, if logged in.
        Some(crate::bug_report::Delivery::Github(mut github)) => {
            if !github.ready()
                && let Some(token) = gh_auth_token()
            {
                github.issues_token = github
                    .issues_token
                    .or_else(|| crate::bug_report::Secret::new(token.clone()));
                github.files_token = github
                    .files_token
                    .or_else(|| crate::bug_report::Secret::new(token));
            }
            crate::bug_report::Delivery::Github(github)
        }
        Some(relay) => relay,
        None => {
            return Err(incomplete(format!(
                "ця збірка не надсилає повідомлень про проблему: опишіть проблему на {}",
                crate::issues_url()
            )));
        }
    };
    let reporter = crate::bug_report::Reporter::of(layout.bug_reports_dir(), delivery);
    // The catalog of the data directory keeps the delivery state when there is one (the command
    // does not make it).
    let reporter = match crate::catalog::Catalog::open_existing(&layout)? {
        Some(catalog) => reporter.with_catalog(std::sync::Arc::new(catalog)),
        None => reporter,
    };
    let app = composition.build_app(None)?;
    Ok(crate::usecases::bug::report::submit(
        &app, &reporter, params,
    )?)
}

/// The token of the GitHub CLI of this computer (`gh auth token`), when it is installed and
/// logged in. Never printed.
fn gh_auth_token() -> Option<String> {
    let out = std::process::Command::new("gh")
        .args(["auth", "token"])
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let token = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !token.is_empty()).then_some(token)
}

/// The data directory of a service command.
/// The layout of the data directory `data_dir` (`--data-dir`), else `OBLIK_DATA_DIR`, else the
/// directory of the user's data; for a command of an edition too ([`ExtraCommand`]).
pub fn layout_of(data_dir: Option<PathBuf>) -> Result<crate::paths::Layout, crate::ServerError> {
    crate::paths::resolve_data_dir(
        data_dir.as_deref(),
        crate::portable::of_current_exe,
        &crate::config::process_env,
        crate::paths::platform_data_dir,
    )
    .map_err(crate::ServerError::Incomplete)?
    .map(|d| crate::paths::Layout::new(d.path))
    .ok_or_else(|| {
        crate::ServerError::Incomplete("Не вдалося визначити теку даних: вкажіть --data-dir".into())
    })
}

/// The catalog of the data directory, for a service command. `Catalog::open` creates it, migrates
/// it from `bases.json` or builds it from the database files when needed.
fn catalog_of(
    layout: &crate::paths::Layout,
) -> Result<crate::catalog::Catalog, crate::ServerError> {
    layout.create()?;
    Ok(crate::catalog::Catalog::open(layout)?)
}

/// Reads a new password from the first line of stdin, and asks for it twice when stdin is a
/// terminal (the characters are visible as they are typed, on the console of the server machine).
fn read_new_password(what: &str) -> Result<String, crate::ServerError> {
    use std::io::{BufRead, IsTerminal, Write};
    let stdin = std::io::stdin();
    let terminal = stdin.is_terminal();
    let read = |prompt: &str| -> Result<String, crate::ServerError> {
        if terminal {
            eprint!("{prompt}: ");
            std::io::stderr().flush()?;
        }
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    };
    let password = read(&format!("Новий {what}"))?;
    if terminal && read("Ще раз")? != password {
        return Err(crate::ServerError::Incomplete(
            "Паролі не збігаються: нічого не змінено".into(),
        ));
    }
    if password.is_empty() {
        return Err(crate::ServerError::Incomplete(
            "Порожній пароль: нічого не змінено (пароль читається з першого рядка stdin)".into(),
        ));
    }
    Ok(password)
}

/// `ledgerd server set-admin-password`.
fn server_command(command: ServerCommand) -> Result<(), crate::ServerError> {
    match command {
        ServerCommand::SetAdminPassword { data_dir } => {
            let layout = layout_of(data_dir)?;
            let catalog = catalog_of(&layout)?;
            let password = read_new_password("пароль адміністратора програми")?;
            crate::server_admin::set(
                &catalog,
                &password,
                &crate::server_admin::Write::Change,
                None,
            )?;
            println!("Пароль адміністратора програми задано.");
            if matches!(
                crate::config::server_admin_password(&crate::config::process_env),
                Ok(Some(_))
            ) {
                eprintln!(
                    "Увага: задано змінну OBLIK_SERVER_ADMIN_PASSWORD — поки вона є, сервер перевіряє її, а не цей пароль."
                );
            }
            Ok(())
        }
        ServerCommand::RotateSigningKeys {
            data_dir,
            db,
            drop_old,
        } => rotate_signing_keys(data_dir, db, drop_old),
    }
}

/// `ledgerd server rotate-signing-keys`: rotates the server's key file (`secrets.json` in the data
/// directory, or next to the file of `serve --db`) with `crate::secrets::rotate_from_console`.
/// Nothing is created: a missing data directory or database file is rejected.
fn rotate_signing_keys(
    data_dir: Option<PathBuf>,
    db: Option<PathBuf>,
    drop_old: bool,
) -> Result<(), crate::ServerError> {
    let rotation = if drop_old {
        crate::secrets::Rotation::DropOld
    } else {
        crate::secrets::Rotation::Normal
    };
    let (file, catalog) = match db {
        Some(db) => {
            if !db.is_file() {
                return Err(crate::ServerError::Incomplete(format!(
                    "Файлу бази {} немає: нічого не змінено",
                    db.display()
                )));
            }
            let dir = db
                .parent()
                .filter(|d| !d.as_os_str().is_empty())
                // saturate: a bare file name means the current directory, where the server keeps
                // its keys too (`signing_keys_file` of the library)
                .unwrap_or(std::path::Path::new("."));
            (dir.join(crate::secrets::SECRETS_FILE), None)
        }
        None => {
            let layout = layout_of(data_dir)?;
            if !layout.root().is_dir() {
                return Err(crate::ServerError::Incomplete(format!(
                    "Теки даних {} немає: нічого не змінено",
                    layout.root().display()
                )));
            }
            let catalog = crate::catalog::Catalog::open_existing(&layout)?;
            (layout.secrets_file(), catalog)
        }
    };
    let mut wait = |pause: std::time::Duration| {
        println!(
            "Новий ключ записано лише для перевірки. Чекаю {} с, доки всі запущені процеси сервера його перечитають, і лише тоді він почне підписувати: так жоден чинний токен не стане застарілим. Не переривайте команду (перервану продовжить наступний запуск).",
            pause.as_secs()
        );
        std::thread::sleep(pause);
    };
    let rotated = crate::secrets::rotate_from_console(
        &file,
        catalog.as_ref(),
        rotation,
        &crate::config::process_env,
        &mut wait,
    )
    .map_err(crate::ServerError::Incomplete)?;
    println!("{}", rotated.report());
    if catalog.is_some() {
        println!("Подію записано в журнал серверних дій.");
    } else {
        println!("Журналу серверних дій у сервера з однією базою (--db) немає: подію не записано.");
    }
    Ok(())
}

/// `ledgerd user set-password`.
fn user_command(command: UserCommand, composition: &Composition) -> Result<(), crate::ServerError> {
    match command {
        UserCommand::SetPassword {
            data_dir,
            base,
            db,
            user,
        } => {
            let app = composition.build_app(None)?;
            let (file, catalog, entry) = match (db, base) {
                (Some(db), _) => (db, None, None),
                (None, Some(base)) => {
                    let layout = layout_of(data_dir)?;
                    let catalog = catalog_of(&layout)?;
                    let registry = catalog.registry()?;
                    let key = crate::registry::name_key(&base);
                    let entry = registry
                        .bases
                        .iter()
                        .find(|b| b.id == base || crate::registry::name_key(&b.name) == key)
                        .cloned()
                        .ok_or_else(|| {
                            crate::ServerError::Incomplete(format!(
                                "Базу «{base}» не знайдено (див. ledgerd bases list)"
                            ))
                        })?;
                    (layout.resolve(&entry.file), Some(catalog), Some(entry))
                }
                (None, None) => {
                    return Err(crate::ServerError::Incomplete(
                        "Вкажіть базу: --base ID (з --data-dir) або --db ФАЙЛ".into(),
                    ));
                }
            };
            if !file.is_file() {
                return Err(crate::ServerError::Incomplete(format!(
                    "Файлу бази {} немає",
                    crate::paths::display_path(&file)
                )));
            }
            let mut conn = open_db(&app, &file)?;
            let key = engine::users::name_key(&user);
            let person = engine::ReadCtx::new(&app, &conn)
                .users(engine::users::UserFilter {
                    include_disabled: true,
                    include_system: false,
                })?
                .into_iter()
                .find(|u| u.is_person() && engine::users::name_key(&u.name) == key)
                .ok_or_else(|| {
                    crate::ServerError::Incomplete(format!(
                        "Людини «{user}» у базі немає (ім'я — як на екрані входу)"
                    ))
                })?;
            let password = read_new_password("пароль")?;
            // The new password and the end of every session of the user go in one transaction: a
            // server that is serving the database meanwhile reads the ended rows at the next call
            // of each session. The log of a session end names the database by its id; `--db` has no
            // catalog, so it gets the id of the single database.
            let base_id = match &entry {
                Some(e) => e.id.as_str(),
                None => crate::auth::SINGLE_BASE,
            };
            let sessions = crate::auth::AuthService::new(crate::AuthMode::Required, 12);
            // Through the session writer (the console keeps no live tokens in memory; a server of
            // the database learns of the ended sessions from the rows).
            sessions.write(&mut conn, |tx| {
                app.set_user_password_as(
                    tx.conn(),
                    engine::Actor::system(),
                    "ledgerd user set-password",
                    &person.id,
                    &password,
                    "Задано пароль з консолі",
                    false,
                )?;
                crate::usecases::session::end_user_sessions_on(
                    &app,
                    &sessions,
                    tx.conn(),
                    base_id,
                    &person.id,
                    None,
                    crate::usecases::session::PASSWORD_CHANGED,
                    engine::Actor::system(),
                )
            })?;
            // End the pause after failed logins, so that the user can log in with the new password
            // now.
            crate::auth::forget_failures(&conn, &person.id).map_err(|e| {
                crate::ServerError::Incomplete(format!("лічильник спроб не скинуто: {e}"))
            })?;
            crate::pool::close(conn);
            if let (Some(catalog), Some(entry)) = (catalog, entry) {
                catalog.record(
                    &crate::catalog::journal::Event::new(
                        crate::catalog::journal::Action::UserPasswordSet,
                        crate::catalog::journal::Via::Console,
                    )
                    .base(&entry.id, &entry.name)
                    .details(json!({"userId": person.id.to_string()})),
                );
            }
            println!("Пароль задано: «{}».", person.name);
            Ok(())
        }
    }
}

/// `ledgerd bases derived check|clear|rebuild <id>`: the derived data of a database.
fn derived(
    action: DerivedAction,
    id: &str,
    data_dir: Option<PathBuf>,
    composition: &Composition,
) -> Result<(), crate::ServerError> {
    let layout = layout_of(data_dir)?;
    let registry = catalog_of(&layout)?.registry()?;
    let entry = registry.get(id).ok_or_else(|| {
        crate::ServerError::Incomplete(format!("Базу «{id}» не знайдено (див. ledgerd bases list)"))
    })?;
    let path = layout.resolve(&entry.file);
    if !path.is_file() {
        return Err(crate::ServerError::Incomplete(format!(
            "Файлу бази «{id}» немає: {}",
            crate::paths::display_path(&path)
        )));
    }
    let app = composition.build_app(None)?;
    let mut conn = store::open(&path).map_err(engine::Error::from)?;
    app.prepare_connection(&mut conn)?;
    use engine::storage::tiers;
    match action {
        DerivedAction::Check => {
            let states = tiers::check_base(&app, &conn)?;
            let mut bad = 0_usize;
            for s in &states {
                let built = match (s.built, &s.built_at) {
                    (Some(v), Some(at)) => format!("версія {v}, побудовано {at}"),
                    _ => "не побудовано".to_string(),
                };
                let verdict = if s.is_sound() {
                    "гаразд"
                } else {
                    bad += 1;
                    if s.built != Some(s.version) {
                        "потрібна перебудова"
                    } else {
                        "відрізняється від книги"
                    }
                };
                println!(
                    "{}\t{}\t{built} (оголошено {})\t{verdict}",
                    s.name, s.title, s.version
                );
                for p in &s.problems {
                    println!("  {p}");
                }
            }
            if bad > 0 {
                return Err(crate::ServerError::Incomplete(format!(
                    "похідних даних, що потребують перебудови: {bad} (ledgerd bases derived rebuild {id})"
                )));
            }
            Ok(())
        }
        DerivedAction::Clear => {
            // The lock of the data directory, the same one `ledgerd serve` and `ledgerd app` hold:
            // a running server keeps the database open and would read empty totals until it
            // reopened it (a closing would write wrong numbers into the books).
            let _lock = match crate::instance::acquire(&layout)? {
                crate::instance::Acquire::Acquired(lock) => lock,
                crate::instance::Acquire::Busy => {
                    return Err(crate::ServerError::Incomplete(
                        "Сервер працює з цією текою даних: зупиніть його, потім очищайте похідні дані (ledgerd bases derived clear); перевірка й перебудова — і на запущеному сервері (адміністратор бази в програмі)".into(),
                    ));
                }
            };
            let cleared = tiers::clear(&app, &mut conn)?;
            store::checkpoint(&conn).map_err(engine::Error::from)?;
            println!(
                "Очищено таблиць: {} ({}). Наступне відкриття бази перебудує похідні дані.",
                cleared.len(),
                cleared.join(", ")
            );
            Ok(())
        }
        DerivedAction::Rebuild => {
            let started = std::time::Instant::now();
            let rebuilt = tiers::rebuild_all(&app, &mut conn)?;
            store::checkpoint(&conn).map_err(engine::Error::from)?;
            println!(
                "Перебудовано: {} за {} мс",
                rebuilt.join(", "),
                started.elapsed().as_millis()
            );
            Ok(())
        }
    }
}

/// `ledgerd bases reclose-after-update [--data-dir] [--base ID]`: exit code 0 if every database is
/// current and its months are closed again (or left as they are, with the reason printed), 1 if a
/// database could not be opened.
fn reclose_after_update(
    data_dir: Option<PathBuf>,
    only: Option<&str>,
    composition: &Composition,
) -> Result<(), crate::ServerError> {
    let layout = layout_of(data_dir)?;
    let app = composition.build_app(None)?;
    println!("Тека даних: {}", crate::paths::display_path(layout.root()));
    let results = crate::upgrade::reclose_directory(&app, &layout, only, &mut |id, p| {
        let s = p.step;
        let at = match s.period {
            Some(p) => p.label_ua(),
            None => String::new(),
        };
        let what = match s.did {
            engine::closing::usecases::AfterUpdateDid::Reopened => "відкрито",
            engine::closing::usecases::AfterUpdateDid::Closed => "перезакрито",
            // The trial re-closing gave the closing to the row.
            engine::closing::usecases::AfterUpdateDid::Kept => {
                "перевірено, зміни не впливають на закриття"
            }
            engine::closing::usecases::AfterUpdateDid::Nothing
            | engine::closing::usecases::AfterUpdateDid::Left
            | engine::closing::usecases::AfterUpdateDid::Failed
            | engine::closing::usecases::AfterUpdateDid::Stopped => return,
        };
        println!(
            "{id}\t{}\t{at} {what} ({} з {})",
            p.org_name, s.done, s.months
        );
    })?;
    if results.is_empty() {
        println!("Баз немає.");
    }
    let mut failed = Vec::new();
    for crate::upgrade::BaseReclose { id, name, result } in &results {
        match result {
            Ok(orgs) => {
                let months: usize = orgs.iter().map(|o| o.months.len()).sum();
                println!("{id}\t{name}\tперезакрито місяців: {months}");
                for line in orgs.iter().filter_map(crate::upgrade::left_line) {
                    println!("{id}\t{name}\tлишено: {line}");
                }
            }
            Err(e) => {
                println!("{id}\t{name}\tне оновлено: {e}");
                failed.push(id.clone());
            }
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(crate::ServerError::Incomplete(format!(
            "не оновлено баз: {} ({})",
            failed.len(),
            failed.join(", ")
        )))
    }
}

/// `ledgerd bases list` / `backup <id>` / `adopt <шлях>` / `reclose-after-update`.
fn bases(command: BasesCommand, composition: &Composition) -> Result<(), crate::ServerError> {
    match command {
        BasesCommand::List { data_dir } => {
            let layout = layout_of(data_dir)?;
            let registry = catalog_of(&layout)?.registry()?;
            println!("Тека даних: {}", layout.root().display());
            if registry.bases.is_empty() {
                println!("Баз немає.");
            }
            for b in &registry.bases {
                // saturate: a database without a template year prints no year
                let year = b.template_year.map(|y| format!(" {y}")).unwrap_or_default();
                println!("{}\t{}\t{}{year}\t{}", b.id, b.name, b.template, b.file);
            }
            Ok(())
        }
        BasesCommand::Backup { id, data_dir } => {
            let layout = layout_of(data_dir)?;
            let registry = catalog_of(&layout)?.registry()?;
            let entry = registry.get(&id).ok_or_else(|| {
                crate::ServerError::Incomplete(format!(
                    "Базу «{id}» не знайдено (див. ledgerd bases list)"
                ))
            })?;
            let file = crate::backups::create(
                &layout.resolve(&entry.file),
                &layout,
                &id,
                &crate::backups::Reason::Manual,
            )?;
            println!("Резервну копію створено: backups/{id}/{file}");
            Ok(())
        }
        BasesCommand::Derived {
            action,
            id,
            data_dir,
        } => derived(action, &id, data_dir, composition),
        BasesCommand::RecloseAfterUpdate { data_dir, base } => {
            reclose_after_update(data_dir, base.as_deref(), composition)
        }
        BasesCommand::Adopt { path, data_dir } => {
            let layout = layout_of(data_dir)?;
            let catalog = catalog_of(&layout)?;
            let files = crate::catalog::adopt::files_of(&path)?;
            if files.is_empty() {
                return Err(crate::ServerError::Incomplete(format!(
                    "У «{}» немає файлів баз (*.db або <тека>/oblik.db)",
                    path.display()
                )));
            }
            let mut failed = 0_usize;
            for file in &files {
                let shown = file.display();
                match crate::catalog::adopt::adopt_file(&catalog, &layout, file) {
                    Ok(a) => {
                        let new_id = if a.new_id {
                            " — новий ідентифікатор"
                        } else {
                            ""
                        };
                        println!("Додано: «{}» ({}){new_id} ← {shown}", a.name, a.id);
                    }
                    Err(e) => {
                        failed += 1;
                        eprintln!("Не додано: {shown}: {e}");
                    }
                }
            }
            if failed > 0 {
                return Err(crate::ServerError::Incomplete(format!(
                    "не додано {failed} з {} копій",
                    files.len()
                )));
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Cli, clap::Error> {
        Cli::try_parse_from(std::iter::once("ledgerd").chain(args.iter().copied()))
    }

    #[test]
    fn bug_report_arguments() {
        let cli = parse(&[
            "bug-report",
            "--title",
            "Не проводиться реалізація",
            "--description",
            "Натиснув «Провести»",
            "--screenshot",
            ".playwright-mcp/x.png",
            "--context",
            "ctx.json",
            "--label",
            "ux",
            "--label",
            "print",
            "--data-dir",
            "data",
        ])
        .unwrap();
        let Some(Command::BugReport(a)) = cli.command else {
            panic!("not bug-report");
        };
        assert_eq!(
            a,
            BugReportArgs {
                title: "Не проводиться реалізація".into(),
                description: "Натиснув «Провести»".into(),
                screenshot: Some(".playwright-mcp/x.png".into()),
                context: Some("ctx.json".into()),
                labels: vec!["ux".into(), "print".into()],
                data_dir: Some("data".into()),
            }
        );
    }

    /// `ledgerd bases adopt <файл чи тека> [--data-dir]`.
    #[test]
    fn bases_adopt_arguments() {
        let cli = parse(&["bases", "adopt", "copies", "--data-dir", "data"]).unwrap();
        let Some(Command::Bases {
            command: BasesCommand::Adopt { path, data_dir },
        }) = cli.command
        else {
            panic!("not bases adopt");
        };
        assert_eq!(path, PathBuf::from("copies"));
        assert_eq!(data_dir, Some(PathBuf::from("data")));
        let err = parse(&["bases", "adopt"]).err().unwrap();
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    /// Re-closing months after an upgrade is available as a console command, as a flag of `serve`
    /// and `app`, and as a variable; by default it is off in `serve` and on in `app`.
    #[test]
    fn the_re_closing_after_an_upgrade_is_a_command_a_flag_and_a_variable() {
        let cli = parse(&["bases", "reclose-after-update", "--data-dir", "d"]).unwrap();
        let Some(Command::Bases {
            command: BasesCommand::RecloseAfterUpdate { data_dir, base },
        }) = cli.command
        else {
            panic!("not bases reclose-after-update");
        };
        assert_eq!((data_dir, base), (Some(PathBuf::from("d")), None));
        let server = |args: &[&str], env: &[(&str, &str)]| match plan(args, env).unwrap() {
            ServePlan::Server(o) => o.reclose_after_update,
            ServePlan::Single(_) => panic!("not the profile server"),
        };
        assert!(!server(&["--data-dir", "/d"], &[]));
        assert!(server(
            &["--data-dir", "/d"],
            &[("OBLIK_RECLOSE_AFTER_UPDATE", "1")]
        ));
        assert!(!server(
            &["--data-dir", "/d", "--reclose-after-update", "off"],
            &[("OBLIK_RECLOSE_AFTER_UPDATE", "1")]
        ));
        assert!(server(
            &["--data-dir", "/d", "--reclose-after-update", "on"],
            &[]
        ));
        assert!(
            plan(
                &["--data-dir", "/d"],
                &[("OBLIK_RECLOSE_AFTER_UPDATE", "так")]
            )
            .is_err()
        );
        let app = parse(&["app", "--reclose-after-update", "off"]).unwrap();
        let Some(Command::App(a)) = app.command else {
            panic!("not app");
        };
        assert_eq!(a.reclose_after_update, Some(SwitchArg::Off));
    }

    #[test]
    fn bug_report_needs_only_a_title() {
        let cli = parse(&["bug-report", "--title", "x"]).unwrap();
        let Some(Command::BugReport(a)) = cli.command else {
            panic!("not bug-report");
        };
        assert_eq!(a.description, "");
        assert!(a.labels.is_empty() && a.screenshot.is_none() && a.context.is_none());
        let err = parse(&["bug-report", "--description", "без заголовка"])
            .err()
            .unwrap();
        assert_eq!(err.kind(), clap::error::ErrorKind::MissingRequiredArgument);
    }

    fn plan(args: &[&str], env: &[(&str, &str)]) -> Result<ServePlan, crate::ServerError> {
        let cli = parse(
            &std::iter::once("serve")
                .chain(args.iter().copied())
                .collect::<Vec<_>>(),
        )
        .unwrap();
        let Some(Command::Serve(a)) = cli.command else {
            panic!("not serve");
        };
        let env: Vec<(String, String)> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        serve_plan(a, &move |k| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        })
    }

    fn server_options(p: ServePlan) -> crate::app_mode::ServerOptions {
        match p {
            ServePlan::Server(o) => o,
            ServePlan::Single(s) => panic!("single: {s:?}"),
        }
    }

    /// `serve --db` with any origin and no login is rejected; with a login or with named origins it
    /// starts.
    #[test]
    fn any_origin_needs_a_login() {
        let err = plan(
            &["--db", "x.db", "--auth", "optional", "--allow-origin", "*"],
            &[],
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("--allow-origin '*'"), "{err}");
        assert!(
            plan(
                &["--db", "x.db", "--auth", "required", "--allow-origin", "*"],
                &[]
            )
            .is_ok()
        );
        assert!(
            plan(
                &[
                    "--db",
                    "x.db",
                    "--auth",
                    "optional",
                    "--allow-origin",
                    "https://a.example.com"
                ],
                &[]
            )
            .is_ok()
        );
    }

    /// `ledgerd health` queries the address `serve` listens on: the flag, `OBLIK_ADDR`, the
    /// default. The address of all interfaces is queried on the loopback.
    #[test]
    fn health_asks_where_serve_listens() {
        let none = |_: &str| None;
        let addr = |v: &'static str| move |k: &str| (k == "OBLIK_ADDR").then(|| v.to_string());
        let url = |a: Option<&str>, env: &dyn Fn(&str) -> Option<String>| {
            health_addr(a.map(|a| a.parse().unwrap()), env).map(|a| a.to_string())
        };
        assert_eq!(url(None, &none).unwrap(), "127.0.0.1:8080");
        assert_eq!(url(None, &addr("0.0.0.0:9000")).unwrap(), "127.0.0.1:9000");
        assert_eq!(url(None, &addr("[::]:8080")).unwrap(), "[::1]:8080");
        assert_eq!(
            url(Some("10.0.0.7:81"), &addr("0.0.0.0:9000")).unwrap(),
            "10.0.0.7:81"
        );
        let err = url(None, &addr("8080")).unwrap_err().to_string();
        assert!(err.contains("OBLIK_ADDR=8080"), "{err}");
    }

    /// `serve --db` serves a single database; `--data-dir` (or `OBLIK_DATA_DIR`) is the profile
    /// `server`, configured by flags first, then by the `OBLIK_*` variables.
    #[test]
    fn serve_takes_flags_then_the_environment() {
        let single = plan(&["--db", "x.db"], &[("OBLIK_DATA_DIR", "/srv/oblik")]).unwrap();
        let ServePlan::Single(single) = single else {
            panic!("--db is one base")
        };
        assert_eq!(single.addr.to_string(), "127.0.0.1:8080");
        // Without a session the program shows only the login screen.
        assert_eq!(single.auth, AuthArg::Required);

        let env = [
            ("OBLIK_DATA_DIR", "/srv/oblik"),
            ("OBLIK_ADDR", "0.0.0.0:9000"),
            ("OBLIK_MIGRATIONS", "external"),
            ("OBLIK_TRUSTED_PROXIES", "10.0.0.5, 127.0.0.1"),
            ("OBLIK_LOG_FORMAT", "json"),
            ("OBLIK_LOG_FILES", "on"),
            (
                "OBLIK_ALLOW_ORIGINS",
                "https://books.example.com, https://b.example.com",
            ),
        ];
        let o = server_options(plan(&[], &env).unwrap());
        assert_eq!(o.data_dir, PathBuf::from("/srv/oblik"));
        assert_eq!(o.addr.to_string(), "0.0.0.0:9000");
        assert_eq!(o.migrations, crate::directory::OpenPolicy::RequireCurrent);
        assert_eq!(o.trusted_proxies.describe(), "10.0.0.5, 127.0.0.1");
        assert_eq!(o.log_format, crate::profile::LogFormat::Json);
        assert!(o.log_files);
        assert_eq!(
            o.allow_origins,
            ["https://books.example.com", "https://b.example.com"]
        );
        assert!(!o.skip_instance_lock_for_tests);

        let o = server_options(
            plan(
                &[
                    "--data-dir",
                    "/data",
                    "--addr",
                    "127.0.0.1:7000",
                    "--migrations",
                    "on-open",
                    "--trusted-proxy",
                    "::1",
                    "--log-format",
                    "text",
                    "--allow-origin",
                    "https://c.example.com",
                    "--test-only-skip-instance-lock",
                ],
                &env,
            )
            .unwrap(),
        );
        assert_eq!(o.data_dir, PathBuf::from("/data"));
        assert_eq!(o.addr.to_string(), "127.0.0.1:7000");
        assert_eq!(o.migrations, crate::directory::OpenPolicy::default());
        assert_eq!(o.trusted_proxies.describe(), "::1");
        assert_eq!(o.log_format, crate::profile::LogFormat::Text);
        assert_eq!(o.allow_origins, ["https://c.example.com"]);
        assert!(o.skip_instance_lock_for_tests);
    }

    /// The session idle limit and the password of the server administrator also come from the
    /// environment, and the password from its file too (a Docker Swarm secret).
    #[test]
    fn serve_takes_the_settings_and_the_secrets_of_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("admin");
        std::fs::write(&file, "пароль\n").unwrap();
        let path = file.display().to_string();
        let o = server_options(
            plan(
                &["--data-dir", "/d"],
                &[
                    ("OBLIK_SESSION_IDLE_HOURS", "24"),
                    ("OBLIK_SERVER_ADMIN_PASSWORD_FILE", &path),
                ],
            )
            .unwrap(),
        );
        assert_eq!(o.network_env.idle_hours, Some(24));
        assert_eq!(o.admin_password.unwrap().expose(), "пароль");
        let o = server_options(plan(&["--data-dir", "/d"], &[]).unwrap());
        assert_eq!(o.network_env, crate::config::NetworkEnv::default());
        assert!(o.admin_password.is_none());
        let ServePlan::Single(single) =
            plan(&["--db", "x.db"], &[("OBLIK_SESSION_IDLE_HOURS", "2")]).unwrap()
        else {
            panic!("--db is one base")
        };
        assert_eq!(single.idle_hours, Some(2));
        let err = |env: &[(&str, &str)]| plan(&["--data-dir", "/d"], env).unwrap_err().to_string();
        assert!(err(&[("OBLIK_SESSION_IDLE_HOURS", "200")]).contains("від 1 до 168"));
        assert!(
            err(&[
                ("OBLIK_SERVER_ADMIN_PASSWORD", "x"),
                ("OBLIK_SERVER_ADMIN_PASSWORD_FILE", &path)
            ])
            .contains("водночас")
        );
    }

    #[test]
    fn serve_refuses_what_its_profile_does_not_have() {
        let err = |args: &[&str], env: &[(&str, &str)]| plan(args, env).unwrap_err().to_string();
        assert!(err(&[], &[]).contains("--data-dir"));
        assert!(err(&["--data-dir", "/d", "--auth", "optional"], &[]).contains("обов'язковий"));
        assert!(err(&["--db", "x.db", "--migrations", "external"], &[]).contains("--data-dir"));
        assert!(err(&["--data-dir", "/d"], &[("OBLIK_MIGRATIONS", "later")]).contains("external"));
        assert!(err(&["--data-dir", "/d"], &[("OBLIK_ADDR", "8080")]).contains("OBLIK_ADDR"));
        assert!(err(&["--data-dir", "/d", "--trusted-proxy", "proxy"], &[]).contains("«proxy»"));
        assert!(err(&["--data-dir", "/d"], &[("OBLIK_LOG_FORMAT", "xml")]).contains("json"));
        assert!(parse(&["serve", "--db", "x.db", "--data-dir", "/d"]).is_err());
        // `--auth required` with a data directory is what it is anyway
        server_options(plan(&["--data-dir", "/d", "--auth", "required"], &[]).unwrap());
        // The single-database development mode (a request without a login runs as «Система») is
        // allowed only on this computer.
        let open = err(
            &[
                "--db",
                "x.db",
                "--addr",
                "0.0.0.0:8080",
                "--auth",
                "optional",
            ],
            &[],
        );
        assert!(
            open.contains("розробницький") && open.contains("--auth required"),
            "{open}"
        );
        assert!(
            plan(
                &[
                    "--db",
                    "x.db",
                    "--addr",
                    "0.0.0.0:8080",
                    "--auth",
                    "required"
                ],
                &[]
            )
            .is_ok()
        );
        assert!(plan(&["--db", "x.db", "--addr", "127.0.0.1:8080"], &[]).is_ok());
        // The login is required by default: any address of the machine.
        assert!(plan(&["--db", "x.db", "--addr", "0.0.0.0:8080"], &[]).is_ok());
        let ServePlan::Single(single) = plan(
            &["--db", "x.db"],
            &[("OBLIK_SERVER_ADMIN_PASSWORD", "пароль")],
        )
        .unwrap() else {
            panic!("--db is one base")
        };
        assert_eq!(single.admin_password.unwrap().expose(), "пароль");
    }

    #[test]
    fn the_console_commands_of_the_passwords() {
        let cli = parse(&["server", "set-admin-password", "--data-dir", "/d"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Server {
                command: ServerCommand::SetAdminPassword { .. }
            })
        ));
        let cli = parse(&["user", "set-password", "--base", "alfa", "--user", "Анна"]).unwrap();
        let Some(Command::User {
            command: UserCommand::SetPassword { base, user, db, .. },
        }) = cli.command
        else {
            panic!("user set-password");
        };
        assert_eq!(
            (base.as_deref(), user.as_str(), db),
            (Some("alfa"), "Анна", None)
        );
        // Either a single database file or a database of a data directory, not both.
        assert!(
            parse(&[
                "user",
                "set-password",
                "--db",
                "x.db",
                "--base",
                "a",
                "--user",
                "А"
            ])
            .is_err()
        );
        assert!(
            parse(&["user", "set-password", "--base", "a"]).is_err(),
            "--user is required"
        );
    }

    #[test]
    fn migrate_needs_a_base_or_all() {
        let cli = parse(&["migrate", "--all", "--data-dir", "/d"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Command::Migrate(MigrateArgs { all: true, .. }))
        ));
        let cli = parse(&["migrate", "--base", "a-0001"]).unwrap();
        let Some(Command::Migrate(m)) = cli.command else {
            panic!("not migrate")
        };
        assert_eq!(m.base.as_deref(), Some("a-0001"));
        assert!(parse(&["migrate"]).is_err());
        assert!(parse(&["migrate", "--all", "--base", "a-0001"]).is_err());
    }
}
