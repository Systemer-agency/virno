//! The built `virno-demo` as its visitors meet it: it starts on an empty folder, prepares the sample
//! companies, and gives a visitor a copy, or the shared sample, over HTTP.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message"
)]

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use engine::kernel::Period;
use serde_json::{Value, json};

const START: Duration = Duration::from_secs(120);

struct Demo {
    process: Child,
    url: String,
    data: tempfile::TempDir,
}

impl Drop for Demo {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn command(data: &std::path::Path, port: u16) -> Command {
    let packs = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../engine/crates/engine/testdata"
    );
    let mut c = Command::new(env!("CARGO_BIN_EXE_virno-demo"));
    c.args(["serve", "--data-dir"])
        .arg(data)
        .args(["--addr", &format!("127.0.0.1:{port}")])
        .env("OBLIK_DATA_PACKS", packs)
        .env("OBLIK_ALLOW_UNSIGNED_PACKS", "1")
        .env("OBLIK_LOGIN_BY_NAME", "on")
        // every visitor of the tests comes from an address of its own
        .env("OBLIK_TRUSTED_PROXIES", "127.0.0.0/8")
        .env("VIRNO_DEMO_COPIES", "3")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

impl Demo {
    fn start() -> Demo {
        let data = tempfile::tempdir().unwrap();
        let port = free_port();
        let process = command(data.path(), port).spawn().unwrap();
        let demo = Demo {
            process,
            url: format!("http://127.0.0.1:{port}/rpc"),
            data,
        };
        let begun = Instant::now();
        loop {
            let ready = demo
                .try_call("203.0.113.1", None, "auth.status.get", json!({}))
                .map(|v| v["result"]["extensions"]["guest"]["ready"].clone());
            if ready
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(|r| r.len() == 3)
            {
                return demo;
            }
            assert!(
                begun.elapsed() < START,
                "the samples are not ready: {ready:?}"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn try_call(
        &self,
        from: &str,
        token: Option<&str>,
        method: &str,
        params: Value,
    ) -> Option<Value> {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = agent.post(&self.url).header("X-Forwarded-For", from);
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

    fn call(&self, from: &str, token: Option<&str>, method: &str, params: Value) -> Value {
        self.try_call(from, token, method, params)
            .expect("an answer")
    }

    fn enter(&self, from: &str, company: &str) -> Visitor<'_> {
        let v = self.call(from, None, "guest.enter", json!({"company": company}));
        let r = &v["result"];
        Visitor {
            demo: self,
            from: from.to_string(),
            token: r["token"]
                .as_str()
                .unwrap_or_else(|| panic!("{v}"))
                .to_string(),
            base: r["session"]["base"]["id"].as_str().unwrap().to_string(),
            shared: r["shared"].as_bool().unwrap(),
        }
    }

    fn bases(&self) -> usize {
        std::fs::read_dir(self.data.path().join("bases"))
            .unwrap()
            .count()
    }
}

struct Visitor<'d> {
    demo: &'d Demo,
    from: String,
    token: String,
    base: String,
    shared: bool,
}

impl Visitor<'_> {
    fn ask(&self, method: &str, params: Value) -> Value {
        self.demo
            .call(&self.from, Some(&self.token), method, params)
    }

    /// The month of the server's business date.
    fn today(&self) -> Period {
        let v = self.ask("system.info.get", json!({}));
        let today = v["result"]["today"].as_str().and_then(|t| t.parse().ok());
        Period::of(today.unwrap_or_else(|| panic!("{v}")))
    }

    /// The last closed month of the current or the previous year.
    fn last_closed(&self, org: &Value) -> Period {
        let year = self.today().year();
        [year, year - 1]
            .into_iter()
            .find_map(|y| {
                let v = self.ask("closing.month.list", json!({"org": org, "year": y}));
                v["result"]["lastClosed"].as_str()?.parse().ok()
            })
            .expect("a closed month")
    }

    fn documents(&self) -> u64 {
        let v = self.ask("doc.list", json!({"limit": 1}));
        v["result"]["total"]
            .as_u64()
            .unwrap_or_else(|| panic!("{v}"))
    }

    /// Saves a copy of a payment of the sample as a new document.
    fn add_document(&self) -> Value {
        let list = self.ask(
            "doc.list",
            json!({"types": ["cash.bank_payment"], "limit": 1}),
        );
        let id = list["result"]["items"][0]["id"].clone();
        let draft = self.ask("doc.copy", json!({"id": id}));
        // A viewer may not even start a document: what they send is what they saw.
        let doc = draft.get("result").cloned();
        self.ask(
            "doc.save",
            json!({"doc": doc.unwrap_or_else(|| json!({"type": "cash.bank_payment"}))}),
        )
    }
}

/// One server for all the steps: its start prepares three companies.
#[test]
fn a_visitor_tries_the_program_without_a_password() {
    let demo = Demo::start();

    // A visitor gets a copy of their own and adds a document to it.
    let one = demo.enter("203.0.113.10", "trade");
    assert!(!one.shared);
    let before = one.documents();
    // in March the sample holds two months only (`Story::newest`)
    assert!(before > 50, "the company is full of documents: {before}");
    let saved = one.add_document();
    assert!(saved["result"]["id"].is_string(), "{saved}");
    assert_eq!(one.documents(), before + 1);

    // The books reach the last months, so the program does not greet the visitor with a year of
    // overdue tasks: at most one month that has ended is still to be closed.
    let (last, today) = (one.last_closed(&saved["result"]["org"]), one.today());
    let ago = last.months_until(today);
    assert!((1..=2).contains(&ago), "closed up to {last}, today {today}");

    // Nobody signs a visitor for the team: the support desk is not in this program (-32601).
    let desk = one.ask("support.identity.get", json!({}));
    assert_eq!(desk["error"]["code"], -32601, "{desk}");

    // Another visitor of the same company does not see it.
    let two = demo.enter("203.0.113.11", "trade");
    assert_ne!(two.base, one.base);
    assert_eq!(two.documents(), before);
    // A token opens its own copy only and names nobody else's.
    let bases = one.ask("infobase.list", json!({}));
    assert_eq!(
        bases["result"]["bases"].as_array().map(Vec::len),
        Some(1),
        "{bases}"
    );
    for (method, params) in [
        ("infobase.rename", json!({"id": two.base, "name": "x"})),
        ("infobase.backup.list", json!({"id": two.base})),
        ("infobase.derived.check", json!({"id": two.base})),
        ("auth.user.list", json!({"baseId": two.base})),
        ("infobase.listAll", json!({})),
        ("server.journal.list", json!({})),
    ] {
        let v = one.ask(method, params);
        assert!(v["error"].is_object(), "{method}: {v}");
        assert!(!v.to_string().contains(&two.base), "{method}: {v}");
    }

    // What a visitor does not need is closed, with and without a session.
    for (method, params) in [
        (
            "user.create",
            json!({"name": "x", "password": "123456", "roles": []}),
        ),
        ("user.agentToken.create", json!({"name": "x"})),
        ("infobase.copy", json!({"id": one.base, "name": "x"})),
        (
            "infobase.create",
            json!({"name": "x", "template": "empty", "serverPassword": "guess-guess"}),
        ),
        ("attachment.create", json!({})),
        ("migration.import", json!({})),
        (
            "auth.name.login",
            json!({"base": "x", "user": "x", "password": "x"}),
        ),
    ] {
        for token in [Some(one.token.as_str()), None] {
            let v = demo.call(&one.from, token, method, params.clone());
            assert_eq!(
                v["error"]["message"], "У демо цю дію вимкнено",
                "{method}: {v}"
            );
        }
    }

    // The other two companies open too.
    let fop = demo.enter("203.0.113.12", "fop");
    assert!(!fop.shared && fop.documents() > 0);

    // The server is full (three copies): the next visitor looks at the shared sample.
    let late = demo.enter("203.0.113.13", "it");
    assert!(late.shared);
    let seen = late.documents();
    assert!(seen > 0);
    let refused = late.add_document();
    assert!(
        refused["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("лише переглядати")),
        "{refused}"
    );
    assert_eq!(late.documents(), seen);

    // «Вийти» ends the copy at once for its visitor and soon on the disk.
    let bases = demo.bases();
    assert!(one.ask("auth.logout", json!({}))["result"].is_object());
    assert!(one.ask("doc.list", json!({"limit": 1}))["error"].is_object());
    let begun = Instant::now();
    while demo.bases() == bases {
        assert!(
            begun.elapsed() < Duration::from_secs(60),
            "the copy is still there"
        );
        std::thread::sleep(Duration::from_millis(500));
    }
    assert!(!demo.data.path().join("bases").join(&one.base).exists());
    // Its place is free again.
    assert!(!demo.enter("203.0.113.14", "it").shared);
    // An unknown company is an error of its field.
    let v = demo.call(
        "203.0.113.15",
        None,
        "guest.enter",
        json!({"company": "demo_trade"}),
    );
    assert_eq!(v["error"]["code"], 1001, "{v}");
}

#[test]
fn the_folder_of_another_server_stops_the_start() {
    let data = tempfile::tempdir().unwrap();
    let client = data.path().join("bases").join("client-1");
    std::fs::create_dir_all(&client).unwrap();
    std::fs::write(client.join("oblik.db"), "books").unwrap();
    let status = command(data.path(), free_port()).status().unwrap();
    assert!(!status.success());
    assert_eq!(std::fs::read(client.join("oblik.db")).unwrap(), b"books");
}

#[test]
fn a_server_that_would_name_the_copies_of_others_does_not_start() {
    let data = tempfile::tempdir().unwrap();
    for value in ["", "off"] {
        let status = command(data.path(), free_port())
            .env("OBLIK_LOGIN_BY_NAME", value)
            .status()
            .unwrap();
        assert!(!status.success(), "{value:?}");
    }
}
