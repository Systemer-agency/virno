//! The server part of the helper of the program: an extension of the server
//! (`server::extension`) with one method, [`reply`].
//!
//! **What it is for.** The client draws the helper beside the page and holds the conversation
//! (`engine/app/lib/features/helper/`). A language model writes the answers. The server is
//! between them for one reason: the key of the provider of the model must not reach a browser.
//!
//! **What it does not do.** It reads no base and keeps no conversation. What the model wants to know
//! it asks the client for ([`tools`]), and the client reads it as the person who asks, with a token
//! that only reads (`session.agentToken.create`). So the rights are those of the person, checked by
//! the program as always, and the helper has no way to write.
//!
//! **When it is on.** When the environment names a key or an address of a provider ([`VARS`]), on
//! `ledgerd serve --data-dir`. Otherwise the client learns nothing of it (`auth.status.get` →
//! `extensions.helper`), and its helper answers with the pages of the help.
//!
//! **What it costs.** Every answer is paid by the owner of the server, so there are limits
//! ([`limits`]).
#![forbid(unsafe_code)]

pub mod limits;
mod provider;
pub mod reply;
mod tools;

use std::any::Any;
use std::sync::{Arc, LazyLock, OnceLock};
use std::time::Instant;

use engine::platform::api::openrpc::prompt::{Transport, Way};
use engine::{App, Error};
use serde_json::{Value, json};
use server::config::{Env, Scope, Var};
use server::extension::{ExtensionHooks, ServerExtension};
use server::paths::Layout;
use server::usecases::Method;

pub use limits::Limits;
use limits::{Desk, Turn};
pub use provider::Provider;

/// The code of the extension: the key of `auth.status.get` → `extensions`.
pub const CODE: &str = "helper";

/// The key of the provider.
pub const KEY: &str = "VIRNO_HELPER_KEY";
/// The address of a provider other than OpenRouter.
pub const URL: &str = "VIRNO_HELPER_URL";
/// The model.
pub const MODEL: &str = "VIRNO_HELPER_MODEL";
/// The requests of a day.
pub const DAILY: &str = "VIRNO_HELPER_DAILY";

const VARS: &[Var] = &[
    server::config::secret(
        KEY,
        None,
        Scope::Serve,
        "Ключ постачальника мовної моделі для помічника (типово OpenRouter); без ключа й адреси помічник відповідає лише сторінками довідки",
    ),
    server::config::active(
        URL,
        None,
        Scope::Serve,
        "Адреса API постачальника моделі, сумісного з chat completions (типово `https://openrouter.ai/api/v1`); для своєї моделі — наприклад, `http://ollama:11434/v1`",
    ),
    server::config::active(
        MODEL,
        None,
        Scope::Serve,
        "Модель помічника, як її називає постачальник",
    ),
    server::config::active(
        DAILY,
        None,
        Scope::Serve,
        "Скільки разів на добу помічник може звернутися до моделі, разом для всіх (типово 1000); одній людині — третина",
    ),
];

/// The extension in the composition of a build.
#[derive(Debug, Clone, Copy)]
pub struct Extension;

impl ServerExtension for Extension {
    fn code(&self) -> &'static str {
        CODE
    }

    fn methods(&self) -> &'static [Method] {
        static METHODS: LazyLock<[Method; 1]> =
            LazyLock::new(|| [server::usecases::method::<reply::HelperReply>()]);
        METHODS.as_slice()
    }

    fn vars(&self) -> &'static [Var] {
        VARS
    }

    fn start(
        &self,
        env: Env<'_>,
        _layout: &Layout,
    ) -> Result<Option<Arc<dyn ExtensionHooks>>, String> {
        let mut limits = Limits::default();
        if let Some(text) = env(DAILY).filter(|t| !t.trim().is_empty()) {
            limits.daily = text
                .trim()
                .parse()
                .ok()
                .filter(|n| (1..=1_000_000).contains(n))
                .ok_or_else(|| server::config::bad_value(DAILY, &text, "число від 1 до 1000000"))?;
        }
        Ok(Provider::read(env)?
            .map(|provider| -> Arc<dyn ExtensionHooks> { Arc::new(Helper::new(provider, limits)) }))
    }
}

/// The started extension: the provider, its instruction and the limits.
pub struct Helper {
    provider: Provider,
    limits: Limits,
    desk: Desk,
    instruction: OnceLock<Arc<str>>,
}

impl Helper {
    pub fn new(provider: Provider, limits: Limits) -> Helper {
        Helper {
            provider,
            limits,
            desk: Desk::default(),
            instruction: OnceLock::new(),
        }
    }

    pub fn provider(&self) -> &Provider {
        &self.provider
    }

    /// Counts a request of `person`; an error when there is no place for it.
    pub fn take_turn(&self, person: &str) -> Result<Turn, Error> {
        self.desk.take(person, Instant::now(), &self.limits)
    }

    /// What the model is told before a conversation: who it is and how it answers (`prompt.md`), and
    /// how the API of this build is read, which the program writes itself (`api.prompt`). One text
    /// for every conversation of the process, so the provider keeps it in its cache.
    pub fn instruction(&self, app: &App) -> Arc<str> {
        self.instruction
            .get_or_init(|| {
                let doc = engine::platform::api::openrpc::document(app);
                let api =
                    engine::platform::api::openrpc::prompt::prompt(&doc, Transport::Way(&CALLING));
                format!(
                    "{}\n\n# API програми\n\n{}\n",
                    include_str!("prompt.md").trim_end(),
                    api.text
                )
                .into()
            })
            .clone()
    }
}

/// How the model calls the API: with a tool the client runs.
const CALLING: Way = Way {
    code: "HELPER",
    hint: "помічник у вікні програми",
    calling: |_| {
        "Інструмент `read` — один метод API: `method`, `params` і `step` (що ви дивитеся, словами для людини). Виклик виконує вікно програми від імені людини з токеном «лише читання». Довгу відповідь обрізано — тоді звузьте запит: `limit`, період, рахунок.".to_string()
    },
};

impl ExtensionHooks for Helper {
    /// Where the conversation goes: the client names it before the first question.
    fn status(&self) -> Option<Value> {
        Some(json!({
            "provider": self.provider.host,
            "model": self.provider.model,
        }))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(vars: &[(&str, &str)]) -> Result<Option<Arc<dyn ExtensionHooks>>, String> {
        let env = |name: &str| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_string())
        };
        let dir = std::env::temp_dir();
        Extension.start(&env, &Layout::new(&dir))
    }

    #[test]
    fn it_is_on_only_with_a_provider() {
        assert!(start(&[]).unwrap().is_none());
        assert!(start(&[(DAILY, "10")]).unwrap().is_none());
        let status = start(&[(KEY, "secret-key")]).unwrap().unwrap().status();
        assert_eq!(
            status,
            Some(json!({"provider": "openrouter.ai", "model": "anthropic/claude-sonnet-5.6"}))
        );
    }

    #[test]
    fn a_limit_that_is_not_a_number_stops_the_start() {
        for bad in ["0", "-1", "багато", "1.5"] {
            let e = start(&[(KEY, "k"), (DAILY, bad)]).map(|_| ()).unwrap_err();
            assert!(e.contains(DAILY), "{e}");
        }
    }

    #[test]
    fn the_instruction_is_of_this_build_and_names_only_the_tools_it_gives() {
        let app = server::build_app_of(&edition_community::EDITION, None).unwrap();
        let hooks = start(&[(KEY, "k")]).unwrap().unwrap();
        let helper = hooks.as_any().downcast_ref::<Helper>().unwrap();
        let text = helper.instruction(&app);
        // the recipes that only read come from the modules of the build
        for topic in ["receivables_payables", "cash_position", "taxes_due"] {
            assert!(text.contains(topic), "{topic}");
        }
        for tool in tools::ALL {
            assert!(text.contains(&format!("`{tool}`")), "{tool}");
        }
        // it calls with a tool, so there is no address and no token to fill in
        assert!(!text.contains("{{"), "{text}");
        assert!(Arc::ptr_eq(&text, &helper.instruction(&app)));
    }

    /// The screens the instruction names are kinds of the shared schema `Target` with its fields, so
    /// the client can open every link it teaches.
    #[test]
    fn the_links_of_the_instruction_are_screens_of_the_program() {
        let app = server::build_app_of(&edition_community::EDITION, None).unwrap();
        let doc = engine::platform::api::openrpc::document(&app);
        let kinds = doc.openrpc["components"]["schemas"]["Target"]["oneOf"]
            .as_array()
            .unwrap();
        let mut seen = 0;
        for link in include_str!("prompt.md").split("`virno:").skip(1) {
            let link = link.split('`').next().unwrap();
            let (kind, query) = link.split_once('?').unwrap_or((link, ""));
            let wire = kind.to_uppercase().replace('-', "_");
            let of = kinds
                .iter()
                .find(|k| k["properties"]["kind"]["const"] == wire.as_str())
                .unwrap_or_else(|| panic!("no screen {wire}"));
            for field in query.split('&').filter_map(|p| p.split('=').next()) {
                // what a report does not know itself is a parameter of it
                if !field.is_empty() && wire != "REPORT" {
                    assert!(of["properties"][field].is_object(), "{wire}: {field}");
                }
            }
            seen += 1;
        }
        assert!(seen > 10, "{seen}");
    }
}
