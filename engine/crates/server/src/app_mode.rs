//! `ledgerd app`: the desktop mode for testers. It serves the embedded web client and the API on
//! one `127.0.0.1` port, keeps the database registry in the per-user data directory and opens the
//! browser on start.
//!
//! Steps: resolve the data directory → take the single-instance lock (a second start opens the
//! browser on the running instance and exits with 0) → choose the port (`--port`, `OBLIK_PORT`,
//! `settings.json`, 17380; if it is taken, the next nine) → load the database registry (no database
//! is current: the client logs in to the one it remembers or picks, and a database opens on its
//! first request) → print the banner and `{"event":"listening","url":…}` → open the browser after
//! 300 ms. Ctrl+C, closing the console window, SIGTERM, `server.shutdown` or (with
//! `--exit-with-stdin`) the end of stdin stop it gracefully: the current request finishes, the WAL
//! is checkpointed, the database is closed and the lock released.
//!
//! The desktop client starts `ledgerd app --no-browser --exit-with-stdin` and reads one JSON line
//! from stdout: `{"event":"listening","url":…,"localToken":…}` (this process serves) or
//! `{"event":"alreadyRunning","url":…,"localToken":…}` (another instance serves this data
//! directory; this process exits with 0). It holds the stdin pipe open while its window lives, so
//! when the client ends, normally or not, the OS closes the pipe and the server stops by itself,
//! without `TerminateProcess` on Windows.
//!
//! The loopback counts as «this computer» only for a request with the access token of the local
//! clients (`crate::local_token`): the line on stdout gives it to the desktop client, and the
//! address opened in the browser (`?localToken=…`) gives it to the web client. The `url` in the
//! line stays the bare address (`/health`, a channel of agents).
//!
//! `ledgerd serve --data-dir` ([`run_server`], the `server` profile of `crate::profile`) is the
//! same database registry on a server: login is required, there is no browser and no local network
//! settings, and it takes the same single-instance lock on the data directory (a second process
//! does not start). The loopback gets no privileges there (no `server.shutdown`: the process stops
//! on SIGTERM / Ctrl+C once running requests finish), the client address comes from the
//! `X-Forwarded-For` of trusted proxies only, databases are upgraded on opening or only by
//! `ledgerd migrate` (`--migrations external`), and the log goes to files in the data directory or
//! to stdout as JSON lines.

use std::net::{SocketAddr, TcpListener};
use std::path::PathBuf;
use std::time::Duration;

use crate::directory::{CatalogDirectory, OpenPolicy};
use crate::instance::{self, Acquire, InstanceInfo};
use crate::paths::{self, DEFAULT_PORT, Layout, PORT_ATTEMPTS, Settings};
use crate::profile::{LogFormat, LoginNames, ServerProfile, TrustedProxies};
use crate::serve::{Limits, serve};
use crate::services::Services;
use crate::{
    AppState, Composition, OriginPolicy, ServerError, WebSource, desktop, logging, router,
};

/// Options of `ledgerd app`.
#[derive(Debug, Clone, Default)]
// Independent options of the desktop mode from the command line (one of them tri-state).
pub struct AppOptions {
    pub data_dir: Option<PathBuf>,
    pub port: Option<u16>,
    pub no_browser: bool,
    /// A database to open at start-up, so that its migrations and daily copy run before the first
    /// request.
    pub base: Option<String>,
    /// Extra browser origins (development: a client served by `flutter run`).
    pub allow_origins: Vec<String>,
    /// Allow pages of this machine on any port (development only).
    pub allow_local_origins: bool,
    /// Serve the web client from this directory instead of the embedded one.
    pub web_dir: Option<PathBuf>,
    /// Listen on this address instead of `127.0.0.1` (`--listen 0.0.0.0`, `OBLIK_LISTEN`): the
    /// access from the local network without changing `settings.json`.
    pub listen: Option<String>,
    /// Stop gracefully when stdin ends (the desktop client that started this process exited).
    pub exit_with_stdin: bool,
    /// `--reclose-after-update on|off` (`crate::upgrade`); `None` takes the variable, else on.
    pub reclose_after_update: Option<bool>,
}

/// How `ledgerd app` ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Served and stopped gracefully.
    Stopped,
    /// Another instance serves this data directory at the URL.
    AlreadyRunning(String),
}

/// The settings `ledgerd app` runs with, taken from its flags, the environment and `settings.json`
/// in the priority order of `crate::config` (flag > environment > `settings.json` > default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPlan {
    /// The port tried first.
    pub port: u16,
    /// The port came from `--port` / `OBLIK_PORT`, so the bound port is not remembered.
    pub port_explicit: bool,
    pub open_browser: bool,
    /// The address to listen on.
    pub ip: std::net::IpAddr,
    /// The settings of «Мережевий доступ» that act (the environment over `settings.json`).
    pub network: crate::paths::NetworkSettings,
    /// Which of those settings come from the environment.
    pub network_env: crate::config::NetworkEnv,
    pub allow_origins: Vec<String>,
    pub admin_password: Option<crate::config::Secret>,
    /// The months closed again after an upgrade (`crate::upgrade`).
    pub reclose_after_update: bool,
    /// What the clients may hold (`OBLIK_CONNECTIONS`, `OBLIK_CLIENT_CONNECTIONS`).
    pub limits: Limits,
}

/// [`AppPlan`] of `opts`, `settings` and `env`; a value of the environment that cannot be read
/// is an error with the name of the variable.
pub fn app_plan(
    opts: &AppOptions,
    settings: &Settings,
    env: crate::config::Env<'_>,
) -> Result<AppPlan, ServerError> {
    use crate::config::{NetworkEnv, Source, names, parse_list, parse_switch, resolve};
    let bad = ServerError::Incomplete;
    let port = resolve(
        opts.port,
        env,
        names::PORT,
        crate::config::parse_port,
        "номер порту від 0 до 65535",
        (settings.port != 0).then_some(settings.port),
        DEFAULT_PORT,
    )
    .map_err(bad)?;
    // `OBLIK_NO_BROWSER=1` means «do not open», so the value of its switch is negated
    let open_browser = resolve(
        opts.no_browser.then_some(false),
        env,
        names::NO_BROWSER,
        |t| parse_switch(t).map(|no| !no),
        "1 (не відкривати браузер) або 0",
        Some(settings.open_browser),
        true,
    )
    .map_err(bad)?
    .value;
    let network_env = NetworkEnv::read(env).map_err(bad)?;
    let network = network_env.apply(&settings.network);
    // The local network after the setting (or `--listen`)
    let listen = resolve(
        opts.listen
            .clone()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.trim().to_string()),
        env,
        names::LISTEN,
        |t| Some(t.to_string()),
        "IP-адреса",
        network.enabled.then(|| network.bind.clone()),
        "127.0.0.1".to_string(),
    )
    .map_err(bad)?;
    let ip: std::net::IpAddr = listen.value.parse().map_err(|_| {
        let from = match listen.source {
            Source::Env(name) => format!(" ({name})"),
            Source::Flag | Source::File | Source::Default => String::new(),
        };
        bad(format!(
            "Некоректна адреса для прослуховування «{}»{from}",
            listen.value
        ))
    })?;
    let allow_origins = resolve(
        (!opts.allow_origins.is_empty()).then(|| opts.allow_origins.clone()),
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
        opts.reclose_after_update,
        env,
        names::RECLOSE_AFTER_UPDATE,
        parse_switch,
        crate::config::SWITCH,
        None,
        crate::upgrade::reclose_by_default(ServerProfile::Desktop),
    )
    .map_err(bad)?
    .value;
    Ok(AppPlan {
        port: port.value,
        port_explicit: matches!(port.source, Source::Flag | Source::Env(_)),
        open_browser,
        ip,
        network,
        network_env,
        allow_origins,
        admin_password: crate::config::server_admin_password(env).map_err(bad)?,
        reclose_after_update,
        limits: crate::config::connection_limits(env).map_err(bad)?,
    })
}

/// Runs the app mode over the modules of `composition` until it is stopped.
pub fn run(opts: AppOptions, composition: &Composition) -> Result<Outcome, ServerError> {
    let env = &crate::config::process_env;
    let data_dir = paths::resolve_data_dir(
        opts.data_dir.as_deref(),
        crate::portable::of_current_exe,
        env,
        paths::platform_data_dir,
    )
    .map_err(ServerError::Incomplete)?
    .ok_or_else(|| {
        ServerError::Incomplete(
            "Не вдалося визначити теку даних користувача: вкажіть її параметром --data-dir або змінною OBLIK_DATA_DIR".into(),
        )
    })?;
    let layout = Layout::new(data_dir.path.clone());
    let portable = match &data_dir.source {
        paths::DataDirSource::Portable(config) => Some(config.clone()),
        paths::DataDirSource::Flag | paths::DataDirSource::Env | paths::DataDirSource::Platform => {
            None
        }
    };
    if let Err(e) = layout.create() {
        return Err(match &portable {
            // A write-protected flash drive, or a program folder the user cannot write to.
            Some(config) => ServerError::Incomplete(format!(
                "Тека даних портативного режиму {} недоступна для запису ({e}). Перенесіть теку програми туди, де можна писати, або вкажіть іншу теку в {}",
                layout.root().display(),
                config.display()
            )),
            None => e.into(),
        });
    }
    // The data directory of the user himself, not one somebody chose for the program.
    let closed =
        matches!(data_dir.source, paths::DataDirSource::Platform).then(|| layout.close_to_others());
    logging::init_with_file(&layout.logs_dir());
    match closed {
        Some(Ok(true)) => {
            tracing::info!("теку даних закрито для інших користувачів комп'ютера");
        }
        Some(Err(e)) => {
            tracing::warn!("права теки даних не змінено: {e}");
        }
        Some(Ok(false)) | None => {}
    }
    crate::config::check_process_environment(crate::config::Started::App, &composition.vars())
        .map_err(ServerError::Incomplete)?;
    let settings = Settings::load(&layout);
    let plan = app_plan(&opts, &settings, env)?;
    let open_browser = plan.open_browser;

    let mut lock = match instance::acquire(&layout)? {
        Acquire::Acquired(lock) => lock,
        Acquire::Busy => return already_running(&layout, open_browser),
    };
    let stdin_closed = if opts.exit_with_stdin {
        Some(watch_stdin()?)
    } else {
        None
    };

    // Created on the first start and unchanged by restarts (`crate::local_token`).
    let local_token = crate::local_token::for_app(&layout.secrets_file())?;
    let ip = plan.ip;
    let lan = !ip.is_loopback();
    let listener = bind(ip, plan.port)?;
    let port = listener.local_addr()?.port();
    // The port of a start without --port / OBLIK_PORT is remembered: it is the origin of the
    // browser (bookmarks, local storage). The first start also writes the defaults.
    let remember = !plan.port_explicit && port != settings.port;
    if remember || !layout.settings_file().exists() {
        let mut s = settings.clone();
        if remember {
            s.port = port;
        }
        if let Err(e) = s.save(&layout) {
            tracing::warn!("settings.json не записано: {e}");
        }
    }
    let url = format!("http://127.0.0.1:{port}/");

    let mut origins = OriginPolicy::own_origin(port).and_origins(plan.allow_origins.clone());
    origins.any_local |= opts.allow_local_origins;
    let web = opts
        .web_dir
        .clone()
        // saturate: without a web directory in the options the client embedded in the binary is served
        .map_or(WebSource::Embedded, WebSource::Dir);
    let has_web = web.is_available();
    let state = open_state(
        composition.build_app(None)?,
        layout.clone(),
        opts.base.clone(),
        origins,
        port,
    )?
    .with_channels_of(composition)?
    .with_extensions_of(composition)
    .with_web_source(web)
    .with_port(port)
    .with_bind(ip)
    .with_auth(crate::auth::AuthMode::Required)
    .with_local_token(local_token.clone());
    state
        .services()
        .auth
        .set_idle_hours(plan.network.idle_hours.clamp(1, 168));
    state.services().update_server(|s| {
        s.network_env = plan.network_env.clone();
        s.admin_password = plan.admin_password.clone();
    });
    let catalog = state.services().bases()?.catalog().clone();
    let state = state
        .with_bug_reports_of(start_bug_reports(layout.bug_reports_dir(), Some(catalog)))
        // The archives for download: the consent of the first start and the check for new versions,
        // of the build.
        .with_consent_asked(crate::consent::asked(env))
        .with_updates_of(crate::update_check::configured(&layout, env));
    let state = if lan {
        state.with_lan(crate::LanHosts {
            port,
            hostnames: plan
                .network
                .hostnames
                .iter()
                .map(|h| h.to_lowercase())
                .collect(),
        })
    } else {
        state
    };
    lock.write_info(&InstanceInfo {
        pid: std::process::id(),
        port,
        instance_id: state.instance_id().to_string(),
    })?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        build = crate::BUILD,
        port,
        pid = std::process::id(),
        portable = portable.is_some(),
        "ledgerd app запущено"
    );
    let lan_url = lan
        .then(crate::usecases::server::local_ip)
        .flatten()
        .map(|ip| format!("http://{ip}:{port}/"));
    // Starts the service work as jobs in the single queue of the process: upgrading databases of an
    // older build (and closing their months again; this is decided before the first request, and
    // calls to a waiting database are answered immediately), the trial re-closing, the copies, the
    // checkpoints and the pruning.
    crate::jobs::start_service_work(&state, plan.reclose_after_update);
    print_banner(
        &url,
        lan_url.as_deref(),
        &layout,
        portable.as_deref(),
        has_web,
        &local_token,
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        if open_browser {
            // The address with the token, which the web client picks up (`crate::local_token`).
            let open = crate::local_token::open_url(&url, &local_token);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                if let Err(e) = desktop::open_browser(&open) {
                    tracing::warn!("браузер не відкрито: {e}");
                    println!("Відкрийте в браузері: {open}");
                }
            });
        }
        let stop = state.clone();
        // Browser tabs hold no connection open (they poll `changes.since`), so the first SIGTERM /
        // Ctrl+C stops the process once running requests are answered.
        serve(
            listener,
            router(state.clone()),
            plan.limits,
            state.services().server().trusted_proxies.clone(),
            async move { stop_signal(&stop, stdin_closed).await },
        )
        .await?;
        Ok::<(), ServerError>(())
    })?;
    // A request still running on a blocking thread must not hold the exit for ever.
    runtime.shutdown_timeout(STOP_TIMEOUT);
    // Shut down, not just closed: a request that outlived the runtime must not reopen a database
    // after this, once the lock of the data directory is gone.
    state.shutdown_bases();
    tracing::info!("ledgerd app зупинено");
    println!("virno зупинено. Дані збережено.");
    drop(lock);
    Ok(Outcome::Stopped)
}

/// Opens the bug report outbox in `dir`, delivered as this process is configured
/// ([`crate::bug_report::Delivery::from_env`]: GitHub with the repositories set at start-up, else
/// the backend of the site the build names). For GitHub the user's own tokens come from
/// `secrets.json` beside the outbox (in the data directory for `ledgerd app`, in the directory of
/// the database for `ledgerd serve`). With a `catalog`, the catalog of the data directory keeps the
/// delivery state; `None` keeps it in the outbox files (`ledgerd serve --db`). Returns `None` if
/// neither delivery is configured: there is no outbox, and the program sends the user to the
/// support page.
pub fn start_bug_reports(
    dir: PathBuf,
    catalog: Option<std::sync::Arc<crate::catalog::Catalog>>,
) -> Option<std::sync::Arc<crate::bug_report::Reporter>> {
    use crate::bug_report::{Delivery, Reporter};
    let Some(delivery) = Delivery::from_env() else {
        tracing::info!(
            issues = crate::issues_url(),
            "повідомлення про проблему в цій збірці вимкнено: сторінка підтримки"
        );
        return None;
    };
    let secrets = dir
        .parent()
        .map(|p| p.join(crate::secrets::SECRETS_FILE))
        .unwrap_or_else(|| PathBuf::from(crate::secrets::SECRETS_FILE));
    let via = delivery.code();
    let reporter = Reporter::of(dir, delivery).with_user_tokens(secrets);
    let reporter = std::sync::Arc::new(match catalog {
        Some(catalog) => reporter.with_catalog(catalog),
        None => reporter,
    });
    tracing::info!(
        via,
        ready = reporter.ready(),
        waiting = reporter.pending().len(),
        "повідомлення про проблеми"
    );
    // The delivery again is a job of the queue (`crate::jobs::start_service_work`).
    Some(reporter)
}

/// Builds the app-mode state over a data directory: loads the registry and accepts only the
/// server's own origin and host on `port`. No database is current; `base` (`--base`) is opened in
/// the pool immediately (running its migrations and daily copy). A database that cannot be opened
/// is reported and left closed, and the client then shows the list of databases.
pub fn open_state(
    app: engine::App,
    layout: Layout,
    base: Option<String>,
    origins: OriginPolicy,
    port: u16,
) -> Result<AppState, ServerError> {
    // Also reads the reference data packs of the data directory.
    crate::reference_data::use_data_dir(layout.root());
    crate::reference_data::install(&app);
    let directory = CatalogDirectory::load(&app, layout)?;
    let state =
        AppState::with_services(app, Services::app_mode(directory), origins).with_allowed_hosts(
            vec![format!("127.0.0.1:{port}"), format!("localhost:{port}")],
        );
    if let Some(id) = base
        && let Err(e) = state.with_base(&id, |_| Ok(()))
    {
        tracing::error!(base = %id, "базу не відкрито: {e}");
        eprintln!("Базу «{id}» не відкрито: {e}");
    }
    Ok(state)
}

/// Options of `ledgerd serve --data-dir` (flags first, then the `OBLIK_*` variables: `cli.rs`).
#[derive(Debug, Clone)]
pub struct ServerOptions {
    pub data_dir: PathBuf,
    pub addr: SocketAddr,
    /// Origins of the web client besides the local ones (`https://books.example.com`).
    pub allow_origins: Vec<String>,
    pub migrations: OpenPolicy,
    pub trusted_proxies: TrustedProxies,
    pub log_format: LogFormat,
    /// The JSON log also into `logs/ledgerd-YYYY-MM-DD.jsonl` of the data directory
    /// (`OBLIK_LOG_FILES`; the text log always writes its files).
    pub log_files: bool,
    /// The `settings.json` settings set by the environment (the idle limit of a session).
    pub network_env: crate::config::NetworkEnv,
    /// `OBLIK_SERVER_ADMIN_PASSWORD` (or its `_FILE`).
    pub admin_password: Option<crate::config::Secret>,
    /// `OBLIK_LOGIN_BY_NAME`.
    pub login_names: LoginNames,
    /// `OBLIK_OFFSITE_STATUS`.
    pub offsite_status: Option<PathBuf>,
    /// Serves the web client from this directory instead of the embedded one (`serve --web-dir`: a
    /// developer build, or a driver session in the `server` profile).
    pub web_dir: Option<PathBuf>,
    /// **Tests only** (several processes over one data directory to prove the server
    /// keeps no state): do not take the single-instance lock. Not a supported topology.
    pub skip_instance_lock_for_tests: bool,
    /// The months closed again after an upgrade (`--reclose-after-update`,
    /// `OBLIK_RECLOSE_AFTER_UPDATE`; `crate::upgrade`).
    pub reclose_after_update: bool,
    /// What the clients may hold (`OBLIK_CONNECTIONS`, `OBLIK_CLIENT_CONNECTIONS`).
    pub limits: Limits,
}

/// What the state of a server is made of ([`server_state`]).
#[derive(Debug, Clone, Default)]
pub struct ServerConfig {
    pub port: u16,
    pub allow_origins: Vec<String>,
    pub migrations: OpenPolicy,
    pub trusted_proxies: TrustedProxies,
    /// The `settings.json` settings set by the environment (`crate::config`).
    pub network_env: crate::config::NetworkEnv,
    pub admin_password: Option<crate::config::Secret>,
    /// `OBLIK_LOGIN_BY_NAME`.
    pub login_names: LoginNames,
    /// `OBLIK_OFFSITE_STATUS` (`crate::offsite`).
    pub offsite_status: Option<PathBuf>,
}

/// Builds the state of the `server` profile over a data directory: the database registry with the
/// opening policy, login required, no loopback privileges, the client address taken from the
/// trusted proxies, desktop integration off.
pub fn server_state(
    app: engine::App,
    layout: Layout,
    config: &ServerConfig,
) -> Result<AppState, ServerError> {
    // Also reads the reference data packs of the data directory.
    crate::reference_data::use_data_dir(layout.root());
    crate::reference_data::install(&app);
    let directory = CatalogDirectory::load(&app, layout.clone())?;
    directory.set_policy(config.migrations);
    let origins = OriginPolicy::with_origins(config.allow_origins.clone());
    let state = AppState::with_services(app, Services::app_mode(directory), origins)
        .with_auth(crate::auth::AuthMode::Required)
        .with_port(config.port);
    state.services().update_server(|s| {
        s.profile = ServerProfile::Server;
        s.trusted_proxies = config.trusted_proxies.clone();
        s.network_env = config.network_env.clone();
        s.admin_password = config.admin_password.clone();
        s.login_names = config.login_names;
        s.offsite_status = config.offsite_status.clone();
    });
    // `OBLIK_SESSION_IDLE_HOURS` > `settings.json` > 12
    let network = config.network_env.apply(&Settings::load(&layout).network);
    state
        .services()
        .auth
        .set_idle_hours(network.idle_hours.clamp(1, 168));
    desktop::set_headless(true);
    Ok(state)
}

/// The extensions of `composition` its variables switch on, in its order
/// ([`crate::extension::ServerExtension::start`]): a variable one cannot take stops the start.
fn start_extensions(
    composition: &Composition,
    layout: &Layout,
) -> Result<Vec<crate::extension::Started>, ServerError> {
    // saturate: a variable that is unset or not Unicode counts as not given (the variables of the
    // extensions are ASCII addresses and words)
    let env = |name: &str| std::env::var(name).ok();
    let mut started = Vec::new();
    for e in composition.extensions() {
        match e.start(&env, layout) {
            Ok(Some(hooks)) => started.push(crate::extension::Started {
                code: e.code(),
                hooks,
            }),
            Ok(None) => {}
            Err(problem) => return Err(ServerError::Incomplete(problem)),
        }
    }
    Ok(started)
}

/// Runs `ledgerd serve --data-dir` over the modules of `composition` until SIGTERM or Ctrl+C.
pub fn run_server(opts: ServerOptions, composition: &Composition) -> Result<(), ServerError> {
    let layout = Layout::new(opts.data_dir.clone());
    layout.create()?;
    match opts.log_format {
        LogFormat::Json => {
            let files = opts.log_files.then(|| layout.logs_dir());
            logging::init_json(files.as_deref())
        }
        LogFormat::Text => logging::init_with_file(&layout.logs_dir()),
    }
    logging::set_request_log(true);
    let mut lock = if opts.skip_instance_lock_for_tests {
        tracing::warn!(
            "перевірку «один процес на теку даних» вимкнено прапорцем тестів: так працюють лише тести st-multi"
        );
        None
    } else {
        match instance::acquire(&layout)? {
            Acquire::Acquired(lock) => Some(lock),
            Acquire::Busy => return Err(directory_busy(&layout)),
        }
    };
    // After the lock: a second process of the data directory stops without a word in its log.
    crate::config::check_process_environment(crate::config::Started::Serve, &composition.vars())
        .map_err(ServerError::Incomplete)?;
    // Start the extensions of the composition that its variables switch on (`crate::extension`);
    // one may replace the server administrator password with its own.
    let started = start_extensions(composition, &layout)?;
    let own_password = started.iter().find_map(|e| e.hooks.admin_password());
    let admin_password = match own_password {
        Some(own) => {
            if opts.admin_password.is_some() {
                tracing::warn!(
                    "OBLIK_SERVER_ADMIN_PASSWORD не діє: пароль адміністратора програми задає розширення сервера, його знає лише сам процес"
                );
            }
            Some(own)
        }
        None => opts.admin_password.clone(),
    };
    let listener = TcpListener::bind(opts.addr).map_err(|e| {
        ServerError::Incomplete(format!(
            "Адресу {} не вдалося зайняти ({e}). Звільніть порт або вкажіть іншу адресу параметром --addr чи змінною OBLIK_ADDR",
            opts.addr
        ))
    })?;
    let addr = listener.local_addr()?;
    let state = server_state(
        composition.build_app(None)?,
        layout.clone(),
        &ServerConfig {
            port: addr.port(),
            allow_origins: opts.allow_origins.clone(),
            migrations: opts.migrations,
            trusted_proxies: opts.trusted_proxies.clone(),
            network_env: opts.network_env.clone(),
            admin_password,
            login_names: opts.login_names,
            offsite_status: opts.offsite_status.clone(),
        },
    )?
    .with_channels_of(composition)?
    .with_extensions_of(composition)
    .with_started_extensions(started)
    .with_bind(addr.ip());
    let state = match &opts.web_dir {
        Some(dir) => state.with_web_source(WebSource::Dir(dir.clone())),
        None => state,
    };
    let catalog = state.services().bases()?.catalog().clone();
    let state =
        state.with_bug_reports_of(start_bug_reports(layout.bug_reports_dir(), Some(catalog)));
    if let Some(lock) = lock.as_mut() {
        lock.write_info(&InstanceInfo {
            pid: std::process::id(),
            port: addr.port(),
            instance_id: state.instance_id().to_string(),
        })?;
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        build = crate::BUILD,
        profile = ServerProfile::Server.code(),
        addr = %addr,
        data_dir = %paths::display_path(layout.root()),
        migrations = match opts.migrations {
            OpenPolicy::RequireCurrent => "external",
            OpenPolicy::MigrateOnOpen { .. } => "on-open",
        },
        trusted_proxies = %opts.trusted_proxies.describe(),
        pid = std::process::id(),
        reclose_after_update = opts.reclose_after_update,
        "ledgerd serve запущено"
    );
    // Databases of an older build are upgraded (and, if requested, their months closed again) in
    // the background, and calls to a waiting database are answered immediately; this is decided
    // before the first request (`crate::upgrade`).
    if !opts.skip_instance_lock_for_tests {
        crate::jobs::start_service_work(&state, opts.reclose_after_update);
    }
    state.run_extensions();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        listener.set_nonblocking(true)?;
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let stop = state.clone();
        serve(
            listener,
            router(state.clone()),
            opts.limits,
            opts.trusted_proxies.clone(),
            async move { stop_signal(&stop, None).await },
        )
        .await?;
        Ok::<(), ServerError>(())
    })?;
    runtime.shutdown_timeout(STOP_TIMEOUT);
    // Shut down, not just closed: a request that outlived the runtime must not reopen a database
    // after this, once the lock of the data directory is gone.
    state.shutdown_bases();
    tracing::info!("ledgerd serve зупинено");
    drop(lock);
    Ok(())
}

/// The data directory is served by another process: the refusal with what is known of it.
fn directory_busy(layout: &Layout) -> ServerError {
    let who = instance::read_info(layout)
        .map(|i| format!(" (pid {}, порт {})", i.pid, i.port))
        // saturate: if the lock file cannot be read, the message omits the pid and the port
        .unwrap_or_default();
    ServerError::Incomplete(format!(
        "Тека даних {} уже обслуговує інший процес ledgerd{who}. З однією текою даних працює лише один процес. Зупиніть інший процес або вкажіть іншу теку",
        paths::display_path(layout.root())
    ))
}

/// Stops on Ctrl+C or SIGTERM: `ledgerd serve --db` (the requests that run are finished).
pub async fn stop_on_signal(state: AppState) {
    stop_signal(&state, None).await;
}

/// Binds `127.0.0.1:<port>`, trying the next ports when it is taken (port 0: any free port).
fn bind(ip: std::net::IpAddr, preferred: u16) -> Result<TcpListener, ServerError> {
    let last = if preferred == 0 {
        0
    } else {
        preferred.saturating_add(PORT_ATTEMPTS - 1)
    };
    for port in preferred..=last {
        match TcpListener::bind(SocketAddr::new(ip, port)) {
            Ok(l) => return Ok(l),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(ServerError::Incomplete(format!(
        "Порти {preferred}–{last} зайняті іншими програмами. Звільніть порт або вкажіть інший параметром --port"
    )))
}

#[expect(
    clippy::let_underscore_must_use,
    reason = "the banner is for the person at the console: a console that cannot be written to must not stop the start (the address also goes to the log)"
)]
fn print_banner(
    url: &str,
    lan_url: Option<&str>,
    layout: &Layout,
    portable: Option<&std::path::Path>,
    has_web: bool,
    local_token: &crate::local_token::LocalToken,
) {
    use std::io::Write;
    let line = "=".repeat(64);
    let data = layout.root().display();
    let logs = layout.logs_dir();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = writeln!(out, "  virno {} запущено: {url}", env!("CARGO_PKG_VERSION"));
    if let Some(lan) = lan_url {
        let _ = writeln!(out, "  У мережі: {lan} (для колег)");
    }
    let _ = writeln!(out, "  Не закривайте це вікно, доки працюєте з програмою.");
    let _ = writeln!(out, "  Дані: {data}    Журнал: {}", logs.display());
    if let Some(config) = portable {
        let _ = writeln!(
            out,
            "  Портативний режим: усі дані — у теці поруч із програмою ({})",
            config.display()
        );
    }
    if !has_web {
        let _ = writeln!(
            out,
            "  Увага: веб-клієнт не вбудовано в цю збірку (див. сторінку {url})."
        );
    }
    let _ = writeln!(out, "{line}");
    // The token goes to whoever started the process (the desktop client reads this line), never
    // into the log.
    let _ = writeln!(
        out,
        "{}",
        serde_json::json!({"event": "listening", "url": url, "localToken": local_token.expose()})
    );
    let _ = out.flush();
}

/// Handles a lock held by another process: if that instance answers, opens the browser on it;
/// otherwise stops.
fn already_running(layout: &Layout, open_browser: bool) -> Result<Outcome, ServerError> {
    // The other instance may still be starting, so this waits a little for it and for its record.
    // Only the instance named in the record gets the browser and the local clients' token, because
    // another `ledgerd` on the port may belong to another user of the computer.
    for _ in 0..30 {
        if let Some(instance::InstanceInfo {
            port, instance_id, ..
        }) = instance::read_info(layout)
            && let Some(health) = instance::probe_health(port, Duration::from_millis(500))
            && instance::is_ours(&health, &instance_id)
        {
            let url = format!("http://127.0.0.1:{port}/");
            // The token of the running instance, read (never made) from its `secrets.json`.
            let token = crate::local_token::load(&layout.secrets_file());
            let open = token
                .as_ref()
                .map_or_else(|| url.clone(), |t| crate::local_token::open_url(&url, t));
            if open_browser && let Err(e) = desktop::open_browser(&open) {
                tracing::warn!("браузер не відкрито: {e}");
            }
            println!("virno уже запущено: {url}");
            let mut event = serde_json::json!({"event": "alreadyRunning", "url": url});
            if let (Some(t), Some(map)) = (&token, event.as_object_mut()) {
                map.insert("localToken".into(), t.expose().into());
            }
            println!("{event}");
            return Ok(Outcome::AlreadyRunning(url));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(ServerError::Incomplete(format!(
        "Попередній запуск не завершився коректно: тека даних {} зайнята іншим процесом ledgerd, який не відповідає. Закрийте його (або перезавантажте комп'ютер) і запустіть програму знову. Дані не змінено",
        layout.root().display()
    )))
}

/// How long the stop waits for the requests that still run on blocking threads.
const STOP_TIMEOUT: Duration = Duration::from_secs(5);

/// Reads stdin to the end on a separate thread; the receiver resolves when stdin is closed (or
/// cannot be read). It is started before the runtime, so a client that exits immediately still
/// stops the server.
fn watch_stdin() -> std::io::Result<tokio::sync::oneshot::Receiver<()>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("stdin-watch".into())
        .spawn(move || {
            let mut stdin = std::io::stdin().lock();
            // To the end of stdin; one that cannot be read ends here too (the doc comment above).
            if let Err(e) = std::io::copy(&mut stdin, &mut std::io::sink()) {
                tracing::debug!("stdin не прочитано до кінця: {e}");
            }
            // No receiver: the server has already stopped.
            if tx.send(()).is_err() {
                tracing::debug!("кінець stdin після зупинки сервера");
            }
        })?;
    Ok(rx)
}

/// Ctrl+C, SIGTERM, closing the console window (Windows), `server.shutdown` or the end of
/// stdin (`--exit-with-stdin`).
async fn stop_signal(state: &AppState, stdin_closed: Option<tokio::sync::oneshot::Receiver<()>>) {
    let stdin_closed = async {
        match stdin_closed {
            Some(rx) => {
                // The watcher ended without a word (its thread failed): stdin is gone as well.
                if rx.await.is_err() {
                    tracing::warn!("стеження за stdin обірвалося: сервер зупиняється");
                }
            }
            None => std::future::pending::<()>().await,
        }
    };
    let ctrl_c = async {
        // If the handler cannot be installed, there is no Ctrl+C: the server keeps running instead
        // of stopping immediately (as with SIGTERM below).
        if let Err(e) = tokio::signal::ctrl_c().await {
            tracing::warn!("Ctrl+C не перехоплюється: {e}");
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(windows)]
    let terminate = async {
        match tokio::signal::windows::ctrl_close() {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(any(unix, windows)))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => tracing::info!("отримано Ctrl+C"),
        _ = terminate => tracing::info!("отримано сигнал завершення"),
        _ = state.shutdown_requested() => {}
        _ = stdin_closed => tracing::info!("stdin закрито: клієнт, що запустив сервер, завершився"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::names;
    use std::collections::HashMap;

    fn plan(opts: &AppOptions, settings: &Settings, env: &[(&str, &str)]) -> AppPlan {
        try_plan(opts, settings, env).unwrap()
    }

    fn try_plan(
        opts: &AppOptions,
        settings: &Settings,
        env: &[(&str, &str)],
    ) -> Result<AppPlan, ServerError> {
        let map: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        app_plan(opts, settings, &move |k| map.get(k).cloned())
    }

    fn ip(s: &str) -> std::net::IpAddr {
        s.parse().unwrap()
    }

    /// Flag > environment > `settings.json` > default, for every setting of
    /// `ledgerd app`.
    #[test]
    fn the_desktop_takes_the_flag_then_the_environment_then_settings_json() {
        let none = AppOptions::default();
        let file = Settings::default();
        let p = plan(&none, &file, &[]);
        assert_eq!((p.port, p.port_explicit), (DEFAULT_PORT, false));
        assert!(p.open_browser);
        assert_eq!(p.ip, ip("127.0.0.1"));
        assert!(p.allow_origins.is_empty());
        assert_eq!(p.network_env, crate::config::NetworkEnv::default());
        assert_eq!(p.admin_password, None);

        // The port: the remembered one, the variable, the flag.
        let remembered = Settings {
            port: 17385,
            ..Settings::default()
        };
        assert_eq!(plan(&none, &remembered, &[]).port, 17385);
        let p = plan(&none, &remembered, &[(names::PORT, "17400")]);
        assert_eq!((p.port, p.port_explicit), (17400, true));
        let flag = AppOptions {
            port: Some(17500),
            ..AppOptions::default()
        };
        assert_eq!(
            plan(&flag, &remembered, &[(names::PORT, "17400")]).port,
            17500
        );

        // The browser: `--no-browser` > `OBLIK_NO_BROWSER` > `openBrowser`.
        let closed = Settings {
            open_browser: false,
            ..Settings::default()
        };
        assert!(!plan(&none, &closed, &[]).open_browser);
        assert!(plan(&none, &closed, &[(names::NO_BROWSER, "0")]).open_browser);
        assert!(!plan(&none, &file, &[(names::NO_BROWSER, "1")]).open_browser);
        let no_browser = AppOptions {
            no_browser: true,
            ..AppOptions::default()
        };
        assert!(!plan(&no_browser, &file, &[(names::NO_BROWSER, "0")]).open_browser);

        // The network: `--listen` > `OBLIK_LISTEN` > `OBLIK_NETWORK` > `network.enabled`.
        let lan = Settings {
            network: crate::paths::NetworkSettings {
                enabled: true,
                hostnames: vec!["old-pc".into()],
                ..Default::default()
            },
            ..Settings::default()
        };
        assert_eq!(plan(&none, &lan, &[]).ip, ip("0.0.0.0"));
        assert_eq!(
            plan(&none, &lan, &[(names::NETWORK, "off")]).ip,
            ip("127.0.0.1")
        );
        assert_eq!(
            plan(&none, &file, &[(names::NETWORK, "on")]).ip,
            ip("0.0.0.0")
        );
        assert_eq!(
            plan(
                &none,
                &file,
                &[(names::NETWORK, "off"), (names::LISTEN, "::")]
            )
            .ip,
            ip("::")
        );
        let listen = AppOptions {
            listen: Some("127.0.0.2".into()),
            ..AppOptions::default()
        };
        assert_eq!(
            plan(&listen, &lan, &[(names::LISTEN, "::")]).ip,
            ip("127.0.0.2")
        );
        let p = plan(
            &none,
            &lan,
            &[
                (names::ALLOW_HOSTS, "buh-pc"),
                (names::SESSION_IDLE_HOURS, "24"),
            ],
        );
        assert_eq!(p.network.hostnames, ["buh-pc"]);
        assert_eq!(p.network.idle_hours, 24);
        assert_eq!(plan(&none, &lan, &[]).network.hostnames, ["old-pc"]);

        // The origins: the flags > `OBLIK_ALLOW_ORIGINS`.
        let env = [(
            names::ALLOW_ORIGINS,
            "http://localhost:5000, https://a.example.com",
        )];
        assert_eq!(
            plan(&none, &file, &env).allow_origins,
            ["http://localhost:5000", "https://a.example.com"]
        );
        let origin = AppOptions {
            allow_origins: vec!["http://localhost:6000".into()],
            ..AppOptions::default()
        };
        assert_eq!(
            plan(&origin, &file, &env).allow_origins,
            ["http://localhost:6000"]
        );

        // The password of the administrator of the server, while it is set.
        let p = plan(&none, &file, &[(names::SERVER_ADMIN_PASSWORD, "секрет")]);
        assert_eq!(p.admin_password.unwrap().expose(), "секрет");

        // The months closed again after an upgrade: on in the desktop, the variable and the flag
        // turn it off.
        assert!(plan(&none, &file, &[]).reclose_after_update);
        assert!(!plan(&none, &file, &[(names::RECLOSE_AFTER_UPDATE, "0")]).reclose_after_update);
        let on = AppOptions {
            reclose_after_update: Some(true),
            ..AppOptions::default()
        };
        assert!(plan(&on, &file, &[(names::RECLOSE_AFTER_UPDATE, "off")]).reclose_after_update);
    }

    /// An environment value that cannot be read stops the start and is named in the error; a bad
    /// `OBLIK_PORT` is not dropped silently.
    #[test]
    fn a_bad_variable_stops_the_desktop() {
        let none = AppOptions::default();
        let file = Settings::default();
        for (name, value, why) in [
            (names::PORT, "17380x", "OBLIK_PORT=17380x"),
            (names::NO_BROWSER, "так", "OBLIK_NO_BROWSER=так"),
            (names::NETWORK, "maybe", "OBLIK_NETWORK=maybe"),
            (names::SESSION_IDLE_HOURS, "0", "OBLIK_SESSION_IDLE_HOURS=0"),
            (names::LISTEN, "localhost", "(OBLIK_LISTEN)"),
        ] {
            let e = try_plan(&none, &file, &[(name, value)])
                .unwrap_err()
                .to_string();
            assert!(e.contains(why), "{name}: {e}");
        }
    }
}
