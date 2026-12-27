//! The desk of the support team inside the program: an extension of the server
//! (`server::extension`) that `serve --data-dir` of `ledgerd` and of the server image
//! (`virno-hosted`, `hosting/billing`) switches on with two variables.
//!
//! The desk itself is a page of Supporter (`https://…/desk/<uuid>`), and the client opens it in a
//! frame of another origin: no script of Supporter runs beside the session token of the program.
//! The server only tells the client the address of the page (`auth.status.get` →
//! `extensions.support`) and signs who the person is (`support.identity.get`), so their requests are
//! theirs on every computer and nobody else can open them.
//!
//! **What leaves the server.** Nothing by itself: the server never calls Supporter. The answer of
//! `support.identity.get` (an opaque id with its signature, the name of the person and of their
//! database) goes there when the client opens the desk. The id is a hash, because the id of a
//! database is made of the name of the company.
//!
//! **Off** without `VIRNO_SUPPORT_SECRET`: the address alone is what `/support` of the website leads
//! to (`deploy/Caddyfile`), and it needs no secret. `ledgerd app` and `serve --db` start no
//! extension, so there it is always off.
#![forbid(unsafe_code)]

use std::any::Any;
use std::sync::{Arc, LazyLock};

use engine::kernel::Id;
use engine::usecase::{Access, AgentPolicy, ErrorCode, NoInput};
use engine::{AuthErrorKind, Error};
use serde_json::{Value, json};
use server::config::{Env, Scope, Secret, Var};
use server::extension::{ExtensionHooks, ServerExtension};
use server::paths::Layout;
use server::usecases::{Ctx, Method, ServerAccess, ServerUseCase};
use sha2::{Digest, Sha256};

/// The code of the extension: the key of `auth.status.get` → `extensions`.
const CODE: &str = "support";

/// The page of the desk; `deploy/Caddyfile` leads `/support` there too.
const PAGE: &str = "VIRNO_SUPPORT_URL";
/// The key Supporter checks the signature of a person with.
const SECRET: &str = "VIRNO_SUPPORT_SECRET";

const PAGE_VAR: Var = server::config::active(
    PAGE,
    None,
    Scope::Serve,
    "Адреса сервісу в Supporter (`https://…/desk/<id>`); разом із секретом вмикає панель підтримки в програмі",
);
const SECRET_VAR: Var = server::config::secret(
    SECRET,
    None,
    Scope::Serve,
    "Секрет сервісу в Supporter, яким сервер підписує людину для панелі підтримки; без нього панелі немає",
);

/// The extension in the composition: off until both variables are set.
#[derive(Debug, Clone, Copy)]
pub struct Extension;

impl ServerExtension for Extension {
    fn code(&self) -> &'static str {
        CODE
    }

    fn methods(&self) -> &'static [Method] {
        static METHODS: LazyLock<[Method; 1]> =
            LazyLock::new(|| [server::usecases::method::<IdentityGet>()]);
        METHODS.as_slice()
    }

    fn vars(&self) -> &'static [Var] {
        &[PAGE_VAR, SECRET_VAR]
    }

    fn start(
        &self,
        env: Env<'_>,
        _layout: &Layout,
    ) -> Result<Option<Arc<dyn ExtensionHooks>>, String> {
        Ok(Desk::read(env)?.map(|desk| -> Arc<dyn ExtensionHooks> { Arc::new(desk) }))
    }
}

/// The desk of this server. `Debug` never shows the secret ([`Secret`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Desk {
    page: String,
    secret: Secret,
}

impl Desk {
    /// The desk of the environment; `None` without the secret.
    fn read(env: Env<'_>) -> Result<Option<Desk>, String> {
        let page = server::config::value_of(env, &PAGE_VAR)?;
        let secret =
            server::config::value_of(env, &SECRET_VAR)?.and_then(|t| Secret::new(t.trim()));
        let Some(secret) = secret else {
            return Ok(None);
        };
        // The value itself is not repeated: the secret may have been pasted into the wrong line.
        page.map(|p| p.trim().to_string())
            .filter(|p| is_page(p))
            .map(|page| Some(Desk { page, secret }))
            .ok_or_else(|| {
                format!(
                    "{SECRET} діє лише разом із {PAGE}: очікується адреса сервісу в Supporter виду https://<сервер>/desk/<id>, без «?» і «#»"
                )
            })
    }

    /// The person `user` of the database `base` for Supporter: the id and its signature.
    fn sign(&self, base: &str, user: &Id) -> (String, String) {
        let id = person_id(base, user);
        let hash = channel::hmac_sha256(self.secret.expose().as_bytes(), id.as_bytes());
        (id, hex::encode(hash))
    }
}

/// Whether `text` is `https://<host>[:<port>]/desk/<uuid>` and nothing more: the client adds the
/// person after `#`, and the frame must open the desk and no other page.
fn is_page(text: &str) -> bool {
    let Some((host, path)) = text
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    let host_ok = !host.is_empty()
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    host_ok
        && path
            .strip_prefix("desk/")
            // `Id::parse` also takes the forms without dashes and in braces.
            .is_some_and(|id| id.len() == 36 && Id::parse(id).is_ok())
}

/// The id of a person at Supporter. The same after a new name or password, another in every
/// database (a copy of a database keeps the ids of its users), and it tells nothing about either.
fn person_id(base: &str, user: &Id) -> String {
    let mut hash = Sha256::new();
    hash.update(b"virno/support/user\0");
    hash.update(base.as_bytes());
    hash.update(b"\0");
    hash.update(user.to_string().as_bytes());
    let hex: String = hex::encode(hash.finalize()).chars().take(32).collect();
    format!("virno_{hex}")
}

impl ExtensionHooks for Desk {
    fn status(&self) -> Option<Value> {
        Some(json!({"page": self.page}))
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// The signed person of the desk.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
struct Identity {
    /// The id of the person at Supporter, opaque.
    id: String,
    // Whoever holds the pair is this person at Supporter, so the answer is marked: it is never
    // compressed, and a client does not log it.
    /// The signature of `id`.
    hash: engine::usecase::Secret<String>,
    /// The name of the person.
    name: String,
    /// The name of their database.
    company: String,
}

/// `support.identity.get {}`: who the caller is, signed for the desk.
#[derive(Default)]
struct IdentityGet;

impl ServerUseCase for IdentityGet {
    const NAME: &'static str = "support.identity.get";
    const DESCRIPTION: &'static str = "Підписана особа людини для панелі підтримки Supporter";
    const DETAILS: &'static str =
        "Лише людина зі свого сеансу. Без налаштованої підтримки на сервері — помилка.";
    const ACCESS: ServerAccess = ServerAccess::Base(Access::Public);
    /// An agent with the pair would read what the person wrote to the team, and write in their name.
    const AGENT: AgentPolicy = AgentPolicy::Never;
    const SINCE: &'static str = engine::usecase::API_NEXT;
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Business];
    type Input = NoInput;
    type Output = Identity;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<Identity, Error> {
        let who = ctx.session_info()?;
        // The dispatcher refuses an agent already; here the signature itself depends on it.
        if who.grant.is_some() || who.token_hash.is_empty() {
            return Err(Error::auth(
                AuthErrorKind::Forbidden,
                "До підтримки звертається людина зі свого сеансу, а не агент",
            ));
        }
        let services = ctx.services();
        let desk = services
            .extension::<Desk>()
            .ok_or_else(|| Error::business("Панель підтримки на цьому сервері не налаштовано"))?;
        let (id, hash) = desk.sign(&who.base, &who.user_id);
        Ok(Identity {
            id,
            hash: engine::usecase::Secret::new(hash),
            name: who.user_name,
            company: services.base_name(&who.base),
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "test code")]
    use super::*;

    const ADDRESS: &str = "https://support.example/desk/0b6f6a52-5d0c-4a43-9a53-3a1c4f0e7d11";
    const KEY: &str = "вигаданий-секрет-сервісу";

    fn read(page: Option<&str>, secret: Option<&str>) -> Result<Option<Desk>, String> {
        let env = |name: &str| {
            match name {
                PAGE => page,
                SECRET => secret,
                _ => None,
            }
            .map(str::to_string)
        };
        Desk::read(&env)
    }

    /// The signature is the one Supporter computes: `createHmac('sha256', secret).update(id)`, the
    /// secret and the id as text, the result in hex. The vector is test case 2 of RFC 4231.
    #[test]
    fn the_signature_is_hmac_sha256_in_hex() {
        assert_eq!(
            hex::encode(channel::hmac_sha256(
                b"Jefe",
                b"what do ya want for nothing?"
            )),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        let desk = read(Some(ADDRESS), Some("Jefe")).unwrap().unwrap();
        // Both values are computed outside this program (python3 hashlib and hmac).
        assert_eq!(
            desk.sign("tov-pryklad-1a2b", &Id::from_u128(7)),
            (
                "virno_5c7cee341badca32c85ab31e1f12a5c5".to_string(),
                "32ee270a8d28eeb108c9d0ee857a46390bedfc87b3fd7caa3c9fc2e673aeeb83".to_string()
            )
        );
    }

    #[test]
    fn a_person_has_one_id_in_a_base_and_another_elsewhere() {
        let olena = Id::from_u128(1);
        let id = person_id("tov-pryklad-1a2b", &olena);
        assert_eq!(id, person_id("tov-pryklad-1a2b", &olena));
        assert_ne!(
            id,
            person_id("tov-pryklad-3c4d", &olena),
            "a copy of the base"
        );
        assert_ne!(id, person_id("tov-pryklad-1a2b", &Id::from_u128(2)));
        assert_eq!(id.len(), 38);
        assert!(!id.contains("pryklad"), "the company is not named: {id}");
    }

    #[test]
    fn both_variables_switch_the_desk_on() {
        assert_eq!(read(None, None), Ok(None));
        assert_eq!(read(Some(ADDRESS), None), Ok(None));
        // compose.yml passes a variable missing from .env as an empty one.
        assert_eq!(read(Some(ADDRESS), Some(" ")), Ok(None));
        // The address of /support alone may be any page, as before.
        assert_eq!(read(Some("https://example.com/help"), None), Ok(None));
        let desk = read(Some(&format!(" {ADDRESS} ")), Some(KEY))
            .unwrap()
            .unwrap();
        assert_eq!(desk.page, ADDRESS);
        assert_eq!(desk.secret.expose(), KEY);
    }

    #[test]
    fn a_secret_without_the_page_of_a_desk_stops_the_start() {
        let id = "0b6f6a52-5d0c-4a43-9a53-3a1c4f0e7d11";
        for page in [
            None,
            Some(String::new()),
            Some(format!("http://support.example/desk/{id}")),
            Some(format!("https:///desk/{id}")),
            Some(format!("https://name@support.example/desk/{id}")),
            Some(format!("https://support.example/chat/{id}")),
            Some(format!("https://support.example/desk/{id}/")),
            Some(format!("https://support.example/desk/{id}?a=1")),
            Some(format!("https://support.example/desk/{id}#uid=1")),
            Some(format!(
                "https://support.example/desk/{}",
                id.replace('-', "")
            )),
            Some("https://support.example/desk/first".to_string()),
            Some(KEY.to_string()),
        ] {
            let problem = read(page.as_deref(), Some(KEY)).unwrap_err();
            assert!(
                problem.contains(PAGE) && problem.contains("/desk/<id>"),
                "{page:?}: {problem}"
            );
            assert!(!problem.contains(KEY), "{page:?}: {problem}");
        }
    }

    #[test]
    fn the_client_is_told_the_page_and_nobody_the_secret() {
        let desk = read(Some(ADDRESS), Some(KEY)).unwrap().unwrap();
        assert_eq!(desk.status(), Some(json!({"page": ADDRESS})));
        assert!(!format!("{desk:?}").contains(KEY));
    }

    /// As every secret of the program: a file named by `<NAME>_FILE` instead of the variable.
    #[test]
    fn the_secret_may_come_from_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("secret");
        std::fs::write(&file, format!("{KEY}\n")).unwrap();
        let env = |name: &str| match name {
            PAGE => Some(ADDRESS.to_string()),
            "VIRNO_SUPPORT_SECRET_FILE" => Some(file.display().to_string()),
            _ => None,
        };
        let desk = Desk::read(&env).unwrap().unwrap();
        assert_eq!(desk.secret.expose(), KEY);
    }
}
