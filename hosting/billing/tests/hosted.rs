//! The built `virno-hosted`: the program closes a database named in the list of `virno-pay`, tells
//! the person why, and opens it again. The other databases do not notice. It has the support desk of
//! `ledgerd` too, and a closed database has no way in through it.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message"
)]

use std::collections::BTreeSet;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use edition_billing::access::{CLOSED, FILE, List};
use serde_json::{Value, json};

const ADMIN: &str = "password-of-the-test";
const START: Duration = Duration::from_secs(60);

struct Program {
    process: Child,
    url: String,
    dir: tempfile::TempDir,
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Program {
    fn start() -> Program {
        Program::start_with(&[])
    }

    /// The program with the variables `vars`.
    fn start_with(vars: &[(&str, &str)]) -> Program {
        let dir = tempfile::tempdir().unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let process = Command::new(env!("CARGO_BIN_EXE_virno-hosted"))
            .args(["serve", "--data-dir"])
            .arg(dir.path().join("data"))
            .args(["--addr", &format!("127.0.0.1:{port}")])
            .env("OBLIK_SERVER_ADMIN_PASSWORD", ADMIN)
            .env(FILE, dir.path().join("access.json"))
            .envs(vars.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let program = Program {
            process,
            url: format!("http://127.0.0.1:{port}/rpc"),
            dir,
        };
        let begun = Instant::now();
        while program
            .try_call(None, "auth.status.get", json!({}))
            .is_none()
        {
            assert!(begun.elapsed() < START, "the program does not answer");
            std::thread::sleep(Duration::from_millis(100));
        }
        program
    }

    fn try_call(&self, token: Option<&str>, method: &str, params: Value) -> Option<Value> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = agent.post(&self.url);
        if let Some(t) = token {
            request = request.header("Authorization", format!("Bearer {t}"));
        }
        request
            .send_json(json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}))
            .ok()?
            .body_mut()
            .read_json()
            .ok()
    }

    fn call(&self, token: Option<&str>, method: &str, params: Value) -> Value {
        self.try_call(token, method, params).expect("an answer")
    }

    /// A new database: its id and the token of its first user.
    fn base(&self, name: &str) -> (String, String) {
        let v = self.call(
            None,
            "infobase.create",
            json!({"name": name, "template": "empty", "serverPassword": ADMIN,
                   "firstUser": {"name": "Олена", "password": "password-1"}}),
        );
        let text = |field: &str| {
            v["result"][field]
                .as_str()
                .unwrap_or_else(|| panic!("{v}"))
                .to_string()
        };
        (text("id"), text("token"))
    }

    fn close(&self, closed: &[&str]) {
        List {
            closed: closed
                .iter()
                .map(|b| (*b).to_string())
                .collect::<BTreeSet<_>>(),
        }
        .write(&self.dir.path().join("access.json"))
        .unwrap();
    }

    /// Waits until the list is read again (it is kept for ten seconds).
    fn until(&self, token: &str, open: bool) -> Value {
        let begun = Instant::now();
        loop {
            let v = self.call(Some(token), "doc.list", json!({"limit": 1}));
            if v["result"].is_object() == open {
                return v;
            }
            assert!(begun.elapsed() < Duration::from_secs(30), "{v}");
            std::thread::sleep(Duration::from_millis(250));
        }
    }
}

#[test]
fn a_closed_database_answers_why_and_opens_again() {
    let p = Program::start();
    let (one, token) = p.base("ТОВ «Приклад»");
    let (_, other) = p.base("ФОП Зразок");
    // no file yet: everything is open
    p.until(&token, true);

    p.close(&[&one]);
    let refused = p.until(&token, false);
    assert_eq!(refused["error"]["message"], CLOSED, "{refused}");
    // the code at which the client ends the session and shows the text on the login page
    assert_eq!(refused["error"]["code"], 1007, "{refused}");
    let v = p.call(Some(&other), "doc.list", json!({"limit": 1}));
    assert!(v["result"].is_object(), "{v}");
    // the administrator of the server still sees the database
    let all = p.call(None, "infobase.listAll", json!({"serverPassword": ADMIN}));
    assert_eq!(all["result"]["bases"].as_array().map(Vec::len), Some(2));

    p.close(&[]);
    p.until(&token, true);

    p.close(&[&one]);
    p.until(&token, false);
    let v = p.call(Some(&token), "auth.logout", json!({}));
    assert!(v["result"].is_object(), "a person can leave: {v}");
}

/// `virno-hosted` stands in the image in the place of `ledgerd`, so it has every extension of it.
#[test]
fn the_helper_works_here_as_in_ledgerd_but_not_in_a_closed_database() {
    // nobody answers there: no call of this test reaches the provider
    let p = Program::start_with(&[
        ("VIRNO_HELPER_URL", "http://127.0.0.1:9/v1"),
        ("VIRNO_HELPER_MODEL", "example-model"),
    ]);
    let (one, token) = p.base("ТОВ «Приклад»");
    let status = p.call(Some(&token), "auth.status.get", json!({}));
    assert_eq!(
        status["result"]["extensions"]["helper"],
        json!({"provider": "127.0.0.1", "model": "example-model"}),
        "{status}"
    );

    p.close(&[&one]);
    p.until(&token, false);
    let question = json!({"messages": [{"role": "USER", "text": "Що це?"}]});
    let refused = p.call(Some(&token), "helper.reply", question);
    assert_eq!(refused["error"]["message"], CLOSED, "{refused}");
}

/// The page and the secret of an invented support desk.
const DESK: &str = "https://support.example/desk/0b6f6a52-5d0c-4a43-9a53-3a1c4f0e7d11";
const DESK_SECRET: &str = "вигаданий-секрет-сервісу";

/// The image runs this program and not `ledgerd`, so the desk must be here as well. An unpaid
/// database is closed to `support.identity.get` as to everything else; the state of the server,
/// which the login page asks for, still names the desk.
#[test]
fn the_support_desk_signs_a_person_until_their_database_is_closed() {
    let p = Program::start_with(&[
        ("VIRNO_SUPPORT_URL", DESK),
        ("VIRNO_SUPPORT_SECRET", DESK_SECRET),
    ]);
    let (base, token) = p.base("ТОВ «Приклад»");
    let desk_is_named = |token: Option<&str>| {
        let status = p.call(token, "auth.status.get", json!({}));
        assert_eq!(
            status["result"]["extensions"]["support"],
            json!({"page": DESK}),
            "{status}"
        );
    };
    desk_is_named(None);
    let identity = || p.call(Some(&token), "support.identity.get", json!({}));
    let who = identity();
    let who = &who["result"];
    let id = who["id"].as_str().unwrap_or_else(|| panic!("{who}"));
    assert_eq!(
        who["hash"],
        hex::encode(channel::hmac_sha256(DESK_SECRET.as_bytes(), id.as_bytes()))
    );
    assert_eq!(who["name"], "Олена");
    assert_eq!(who["company"], "ТОВ «Приклад»");

    p.close(&[&base]);
    p.until(&token, false);
    let refused = identity();
    assert_eq!(refused["error"]["message"], CLOSED, "{refused}");
    assert_eq!(refused["error"]["code"], 1007, "{refused}");
    assert!(refused.get("result").is_none(), "{refused}");
    desk_is_named(Some(&token));
    desk_is_named(None);
    // The bug button of the login page asks where to lead, still with the session of the person.
    let info = p.call(Some(&token), "system.info.get", json!({}));
    assert!(info["result"]["bugReports"].is_boolean(), "{info}");
}
