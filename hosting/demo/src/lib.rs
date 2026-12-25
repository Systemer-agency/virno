//! The server where a visitor of the website tries the program without a password: an extension of
//! the server (`server::extension`) over the Community edition.
//!
//! **What a visitor gets.** `guest.enter {company}` makes a copy of one of three sample companies
//! ([`companies::Company`]) and signs the visitor in to it as its administrator. Nobody else sees the
//! copy; it is deleted [`Limits::idle`] after the last action. When no copy can be given (the
//! server is full, the address had its copies, the check for a person failed), the visitor gets the
//! sample company itself with the role «Лише перегляд», which is shared by everybody.
//!
//! **What keeps the server alive.** The limits of [`limits`]: copies at once, copies and calls of
//! one address, documents, writes and bytes of one copy. What a visitor never needs is closed
//! ([`Guests::closed`]): users, passwords and tokens, the databases, files and imports. The roles
//! of the program do the rest, as on any server. The process runs apart from the servers of the
//! clients, with its own memory and disk (`deploy/compose.yml`).
//!
//! **The data directory is disposable**: every start empties it ([`folder::empty`]), so the sample
//! companies are always of this build. A directory with other people's databases stops the start.
#![forbid(unsafe_code)]

mod bases;
pub mod companies;
mod enter;
pub mod folder;
pub mod limits;
mod person;

use std::any::Any;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use engine::usecase::Effect;
use engine::{App, Error};
use serde_json::{Value, json};
use server::auth::Caller;
use server::config::{Env, Scope, Secret, Var};
use server::extension::{Decision, ExtensionHooks, ServerExtension};
use server::paths::Layout;
use server::usecases::Method;

pub use companies::Company;
pub use limits::Limits;
use limits::{Desk, Token};
pub use person::Check;

/// The code of the extension: the key of `auth.status.get` → `extensions` and its name in the log.
pub const CODE: &str = "guest";

/// The page of this server where a visitor chooses a company (`site/`, `deploy/Caddyfile`). The
/// client sends a person without a session there instead of its login screen.
pub const ENTRY_PAGE: &str = "/";

/// The Cloudflare Turnstile keys: the public one of the page and the secret of the check.
pub const SITE_KEY: &str = "VIRNO_DEMO_TURNSTILE_SITEKEY";
pub const SECRET_KEY: &str = "VIRNO_DEMO_TURNSTILE_SECRET";
/// How many copies there may be at once.
pub const COPIES: &str = "VIRNO_DEMO_COPIES";

const VARS: &[Var] = &[
    server::config::active(
        SITE_KEY,
        None,
        Scope::Serve,
        "Публічний ключ Cloudflare Turnstile для сторінки входу в демо; без нього перевірки «людина чи бот» немає",
    ),
    server::config::secret(
        SECRET_KEY,
        None,
        Scope::Serve,
        "Секретний ключ Cloudflare Turnstile; задається разом із публічним",
    ),
    server::config::active(
        COPIES,
        None,
        Scope::Serve,
        "Скільки особистих копій демо може бути одночасно (типово 100)",
    ),
];

/// The composition of `virno-demo`: the Community edition and this extension.
pub fn composition() -> server::Composition {
    server::Composition::of(&edition_community::EDITION).with_extension(&Extension)
}

/// The extension in the composition: always on, because its server has no other purpose.
#[derive(Debug, Clone, Copy)]
pub struct Extension;

impl ServerExtension for Extension {
    fn code(&self) -> &'static str {
        CODE
    }

    fn methods(&self) -> &'static [Method] {
        static METHODS: LazyLock<[Method; 1]> = LazyLock::new(|| {
            [server::usecases::on_login_screen(
                server::usecases::method::<enter::Enter>(),
            )]
        });
        METHODS.as_slice()
    }

    fn vars(&self) -> &'static [Var] {
        VARS
    }

    fn start(
        &self,
        env: Env<'_>,
        layout: &Layout,
    ) -> Result<Option<Arc<dyn ExtensionHooks>>, String> {
        let mut limits = Limits::default();
        if let Some(text) = env(COPIES).filter(|t| !t.trim().is_empty()) {
            limits.copies = text
                .trim()
                .parse()
                .ok()
                .filter(|n| (1..=1000).contains(n))
                .ok_or_else(|| server::config::bad_value(COPIES, &text, "число від 1 до 1000"))?;
        }
        // Without it the server names the copies of the other visitors to each of them.
        let login_by_name = server::config::names::LOGIN_BY_NAME;
        if !env(login_by_name).is_some_and(|v| server::config::parse_switch(&v) == Some(true)) {
            return Err(format!(
                "демо працює лише з {login_by_name}=on: інакше відвідувачі бачать копії одне одного"
            ));
        }
        let check = Check::read(env)?;
        folder::empty(layout)?;
        Ok(Some(Arc::new(Guests::new(limits, check)?)))
    }
}

/// The started extension: who holds which copy, and the limits.
pub struct Guests {
    limits: Limits,
    check: Option<Check>,
    /// The password of the server administrator of this process: it makes the sample companies, and
    /// nobody else knows it.
    password: Secret,
    desk: Mutex<Desk>,
}

impl Guests {
    pub fn new(limits: Limits, check: Option<Check>) -> Result<Guests, String> {
        let password = Secret::new(random_text()?).ok_or("випадковий пароль порожній")?;
        Ok(Guests {
            limits,
            check,
            password,
            desk: Mutex::new(Desk::default()),
        })
    }

    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The methods closed for every visitor whatever their effect: files and mass imports, which
    /// fill the disk and are of no use in a trial.
    fn closed(method: &str) -> bool {
        matches!(
            method,
            "attachment.create" | "migration.import" | "job.cancel" | "infobase.listAll"
        )
    }
}

/// 32 random bytes as text.
fn random_text() -> Result<String, String> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("випадкових чисел немає: {e}"))?;
    Ok(hex::encode(bytes))
}

/// What a method changes; an unknown one changes nothing (the dispatcher refuses it itself).
fn effect_of(app: &App, method: &str) -> Effect {
    if let Some(m) = app.rpc_method(method) {
        // The engine declares the effect of every method but a few that only calculate.
        return m.ext().effect.unwrap_or(Effect::None);
    }
    server::usecases::methods()
        .find(|m| m.name() == method)
        .map_or(Effect::None, |m| m.ext().effect)
}

const OFF: &str = "У демо цю дію вимкнено";
const VIEW_ONLY: &str = "Це спільний приклад, його можна лише переглядати. Щоб створювати документи, відкрийте свою копію: «Вийти» → оберіть компанію";

impl ExtensionHooks for Guests {
    fn admin_password(&self) -> Option<Secret> {
        Some(self.password.clone())
    }

    fn admit_rpc(&self, caller: &Caller) -> Result<(), Error> {
        self.desk()
            .admit(&limits::address(&caller.peer), Instant::now(), &self.limits)
    }

    fn decide(&self, app: &App, method: &str, params: &Value, caller: &Caller) -> Decision {
        // The server's own calls that prepare the sample companies (`bases`): nobody reaches the
        // process from its own address (compose.yml), and they carry the password of the process.
        if caller.is_local() && caller.agent == bases::AGENT {
            return Decision::Allow;
        }
        if Self::closed(method) {
            return Decision::Refuse(Error::business(OFF));
        }
        let now = Instant::now();
        let token = caller.token.as_deref().map(Token::of);
        let mut desk = self.desk();
        desk.count_call(&limits::address(&caller.peer), now);
        if let Some(t) = &token
            && !limits::is_background(method, params)
        {
            desk.touch(t, now);
        }
        let own = token.as_ref().is_some_and(|t| desk.holds(t));
        match effect_of(app, method) {
            Effect::None => Decision::Allow,
            Effect::Access => match method {
                enter::NAME => Decision::Allow,
                "auth.logout" => {
                    if let Some(t) = &token {
                        desk.leave(t);
                    }
                    Decision::Allow
                }
                _ => Decision::Refuse(Error::business(OFF)),
            },
            Effect::Admin | Effect::External => Decision::Refuse(Error::business(OFF)),
            Effect::Preferences | Effect::Data | Effect::Ledger | Effect::Reporting => {
                let Some(t) = token else {
                    // Without a session: the program refuses it.
                    return Decision::Allow;
                };
                if !own {
                    return Decision::Refuse(Error::business(VIEW_ONLY));
                }
                match desk.write(&t, limits::is_new_document(method, params), &self.limits) {
                    Ok(()) => Decision::Allow,
                    Err(e) => Decision::Refuse(e),
                }
            }
        }
    }

    fn hides_from_everybody(&self) -> bool {
        true
    }

    fn status(&self) -> Option<Value> {
        let ready: Vec<&str> = {
            let desk = self.desk();
            Company::ALL
                .into_iter()
                .filter(|c| desk.sample(*c).is_some())
                .map(Company::code)
                .collect()
        };
        Some(json!({
            "entryPage": ENTRY_PAGE,
            "ready": ready,
            "siteKey": self.check.as_ref().map(|c| c.site_key.as_str()),
        }))
    }

    fn run(self: Arc<Self>, state: &server::AppState) {
        let services = state.services();
        services
            .jobs
            .submit(bases::Keeper::new(self, state.job_server()));
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
