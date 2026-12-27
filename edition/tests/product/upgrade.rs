//! The upgrade from the previous release of the same format epoch: after 0.15.0 every release opens
//! the accountants' databases without needing a new one.
//!
//! The binary of the previous release (`OBLIK_UPGRADE_FROM_BIN`: `ledgerd` from its archive, or
//! built from its tag) runs `ledgerd app` on a data directory and, through JSON-RPC as the program
//! does, creates a demo database from each template of [`TEMPLATES`] with a user with a password, a
//! copy of a role assigned to the user, a document in a closed month (the month reopened, the
//! document posted, the month and the year closed again) and one in an open month, the accountant's
//! version of a norm, a program setting and the accounting policy from the open month. It then runs
//! every probe of [`probes`] (closing, reports, regulatory XML, print, reconciliation, policy,
//! settings, norms, the role copy, the users, the control) and stops. This build then opens the
//! same directory:
//!
//! 1. open (the database list and the login screen of each database: migrations, no rejection),
//!    stop: every row of the previous release is still there unchanged (except the system roles,
//!    which an upgrade synchronizes), every migration of this build is applied, every item a fresh
//!    database of this build is seeded with is there, and the epoch is the same;
//! 2. open again, stop: no table changed (idempotence);
//! 3. open, the user logs in with the same password (a wrong one is rejected), and so does the
//!    administrator; every probe gives byte for byte the same text (canonical JSON; the program
//!    number in the XML's `SOFTWARE` is masked, [`without_program_version`]), the control
//!    (`integrity.start`, `integrity.repost.start`) has no finding the previous release did not
//!    have, the role copy is unchanged, and the system roles are those of a fresh database of this
//!    build; **no closed month became «потребує перезакриття»** ([`closed_months`]): a month whose
//!    used norm changed its value on a date it read it on is `stale norm <code> <period>` (a
//!    deliberate correction of a past value needs a line of `upgrade.allow` with the reason the
//!    release notes give the accountants), a new or corrected closing step is `stale step <code>
//!    <period>` (a line of `upgrade.allow` names it), other inputs give `stale inputs <period>`; a
//!    reason whose value is the same before and after is a defect of the stamp and is never
//!    allowed.
//!
//! Two more tests run a demo database with volume of the previous release, closed up to its cutoff
//! like the testers' databases: this build closes its months that became «потребує перезакриття»
//! again with «Дозаповнити демо-дані» (with the server's re-closing off) and, on the stand
//! ([`a_volume_base_is_closed_again_by_the_server_after_its_start`]), does so by itself after its
//! start, without a client call.
//!
//! A deliberate difference in the new release (a fixed report, a table rewritten by a data
//! migration) is named in `upgrade.allow` next to this file, with its reason. The dumps of both
//! sides go to `OBLIK_UPGRADE_DUMPS` (default: a directory kept under `TMPDIR`, which is printed)
//! for `diff -r`.
//!
//! ```text
//! OBLIK_UPGRADE_FROM_BIN=<the folder of the previous release>/ledgerd \
//!   cargo test -p edition-community --test product -- upgrade:: --ignored --nocapture
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// The demo templates both releases have (`infobase.template.list`).
const TEMPLATES: &[&str] = &["demo_trade", "demo_production", "demo_it_diia"];
/// The first user of every database: the administrator, with a password.
const ADMIN: (&str, &str) = ("Адміністратор Оновлення", "Адмін-оновлення-1");
/// The server administrator password (from 0.15.0): the previous release sets it in its catalog,
/// and it must still let this build create a database.
const SERVER_PASSWORD: &str = "Сервер-оновлення-1";
/// The user added by the scenario.
const PERSON: (&str, &str) = ("Олена Перевірна", "Пароль-оновлення-1");
/// The role copy: (source, code, name). Only an edition with its own roles makes it
/// ([`copies_roles`]); in the others the user of the scenario gets [`OPEN_ROLE`].
const COPY: (&str, &str, &str) = (
    "chief_accountant",
    "upgrade_chief_copy",
    "Головний бухгалтер (копія для оновлення)",
);
/// The accountant's role every edition has.
const OPEN_ROLE: &str = "accountant";
/// A program setting changed from its default.
const SETTING: (&str, i64) = ("attachment.max_kb", 10240);
/// A norm version in the accountant's layer: (code, from, value). It is in the future, so it
/// affects no closed month.
const NORM: (&str, &str, &str) = ("subsistence_min_able", "2027-07-01", "3500.00");
/// How many documents of one kind the per-document forms and printing are probed with (per
/// organization and type): enough for every form, yet bounded for a debug build.
const PER_TYPE: usize = 2;

/// The binary of the previous release.
fn previous() -> PathBuf {
    let bin = std::env::var_os("OBLIK_UPGRADE_FROM_BIN")
        .map(PathBuf::from)
        .expect("OBLIK_UPGRADE_FROM_BIN: the ledgerd of the previous release");
    assert!(bin.is_file(), "{}: no ledgerd", bin.display());
    bin
}

/// The version of a `ledgerd` («ledgerd 0.24.0 (…)» of `--version`): an expectation about what the
/// previous release does depends on it.
fn release_of(bin: &Path) -> (u32, u32, u32) {
    let out = Command::new(bin).arg("--version").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let numbers: Vec<u32> = text
        .split_whitespace()
        .nth(1)
        .into_iter()
        .flat_map(|v| v.split('.'))
        .map(|n| n.parse().unwrap_or_else(|_| panic!("no version: {text}")))
        .collect();
    match numbers[..] {
        [major, minor, patch] => (major, minor, patch),
        _ => panic!("no version: {text}"),
    }
}

pub(crate) fn this_build() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ledgerd"))
}

// ---------------------------------------------------------------------------------------------
// The `ledgerd app` process and its JSON-RPC

pub(crate) struct Server {
    child: Child,
    port: u16,
    token: std::cell::RefCell<Option<String>>,
    /// The `serverPassword` for the calls of the server administrator, once it is set.
    server_password: std::cell::RefCell<Option<String>>,
    /// The access token of the local clients of the `listening` line (`server::local_token`): a
    /// release before it has none, `serve` neither.
    local: Option<String>,
    name: String,
}

/// The variables of this build that keep the closed months as they are after the start: the main
/// test compares every row of the previous release, and the volume test closes them again with
/// «Дозаповнити демо-дані» (for the server's own re-closing see
/// [`a_volume_base_is_closed_again_by_the_server_after_its_start`]).
const NO_RECLOSE: &[(&str, &str)] = &[("OBLIK_RECLOSE_AFTER_UPDATE", "0")];

impl Server {
    /// Runs `ledgerd app` of `bin` on `data`, with its own HOME (`home`, also its working directory
    /// and the place of its log) and the variables `env`. Once it listens, waits for the
    /// after-start work (the database migrations in the background, `GET /health` → `upgrade`),
    /// because a call to a database that is being upgraded returns 1009.
    fn start(bin: &Path, data: &Path, home: &Path, name: &str, env: &[(&str, &str)]) -> Server {
        let mut cmd = Command::new(bin);
        cmd.args(["app", "--no-browser", "--port", "0", "--data-dir"])
            .arg(data);
        let s = Server::spawn(cmd, home, name, env, None);
        s.wait_upgrades(Duration::from_secs(1800));
        s
    }

    /// Runs `ledgerd serve --data-dir` of `bin` on `data` (the profile of the stand) on a free port
    /// with the variables `env`, without waiting for the after-start work.
    pub(crate) fn serve(
        bin: &Path,
        data: &Path,
        home: &Path,
        name: &str,
        env: &[(&str, &str)],
    ) -> Server {
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|l| l.local_addr())
            .map(|a| a.port())
            .expect("a free port");
        let mut cmd = Command::new(bin);
        cmd.args([
            "serve",
            "--addr",
            &format!("127.0.0.1:{port}"),
            "--data-dir",
        ])
        .arg(data);
        Server::spawn(cmd, home, name, env, Some(port))
    }

    /// The process of `cmd`: the `port` is known for `serve`, otherwise it is read from the
    /// `listening` line.
    fn spawn(
        mut cmd: Command,
        home: &Path,
        name: &str,
        env: &[(&str, &str)],
        port: Option<u16>,
    ) -> Server {
        let log = std::fs::File::create(home.join(format!("{name}.log"))).unwrap();
        cmd.current_dir(home)
            .env("HOME", home)
            .env("OBLIK_NO_BROWSER", "1")
            .env("RUST_LOG", "warn")
            .env_remove("OBLIK_DATA_DIR")
            .env_remove("OBLIK_PORT")
            .env_remove("OBLIK_ADDR")
            .env_remove("OBLIK_RECLOSE_AFTER_UPDATE")
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_CACHE_HOME")
            .env_remove("XDG_STATE_HOME")
            // No real bug reports from a test run.
            .env_remove("OBLIK_BUG_ISSUES_TOKEN")
            .env_remove("OBLIK_BUG_FILES_TOKEN")
            .env("OBLIK_BUG_API_URL", "http://127.0.0.1:9");
        for (k, v) in env {
            cmd.env(k, v);
        }
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let stdout = child.stdout.take().expect("stdout");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v["event"] == "listening"
                {
                    let _ = tx.send((
                        v["url"].as_str().unwrap_or_default().to_string(),
                        v["localToken"].as_str().map(str::to_string),
                    ));
                }
            }
        });
        let mut local = None;
        let port = match port {
            Some(p) => {
                let until = Instant::now() + Duration::from_secs(180);
                while health(p).is_none() {
                    assert!(Instant::now() < until, "{name}: ledgerd does not answer");
                    std::thread::sleep(Duration::from_millis(200));
                }
                p
            }
            None => {
                let (url, token) = rx
                    .recv_timeout(Duration::from_secs(180))
                    .unwrap_or_else(|_| panic!("{name}: ledgerd prints no listening line"));
                local = token;
                url.trim_end_matches('/')
                    .rsplit(':')
                    .next()
                    .and_then(|p| p.parse().ok())
                    .expect("the port in the url")
            }
        };
        Server {
            child,
            port,
            token: std::cell::RefCell::new(None),
            server_password: std::cell::RefCell::new(None),
            local,
            name: name.to_string(),
        }
    }

    /// Waits (at most `limit`) until the after-start work ends: `GET /health` → `upgrade.running`
    /// is not `true` (an earlier release has no `upgrade`). Only `/health` is queried, with no
    /// client call. Returns the last `upgrade`.
    fn wait_upgrades(&self, limit: Duration) -> Value {
        let until = Instant::now() + limit;
        loop {
            let h = health(self.port).unwrap_or_default();
            if h["upgrade"]["running"] != true {
                return h["upgrade"].clone();
            }
            assert!(
                Instant::now() < until,
                "{}: the work after the start runs longer than {limit:?}: {}",
                self.name,
                h["upgrade"]
            );
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    /// One call run to its end. A method the release does not have (-32601) is called by its name
    /// in the earlier releases. Starting a computation in parts returns its task immediately
    /// (`Later::Started`), so the response is the result of the task (`job.get` until it no longer
    /// runs), or `error` with the state and the reason of a task that did not finish.
    fn call_to_end(&self, method: &str, earlier: Option<&str>, params: &Value) -> Value {
        let mut answer = self.call(method, params);
        let mut called = method;
        if let Some(name) = earlier
            && answer["error"]["code"] == -32601
        {
            answer = self.call(name, params);
            called = name;
        }
        let task = &answer["result"];
        let Some(id) = task["id"].as_str().filter(|_| task["method"] == called) else {
            return answer;
        };
        let id = id.to_string();
        let until = Instant::now() + Duration::from_secs(1800);
        loop {
            let view = self.call("job.get", &json!({"id": id}));
            match view["result"]["state"].as_str() {
                Some("RUNNING") if Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(200));
                }
                Some("DONE") => return json!({"result": view["result"]["result"]}),
                _ => {
                    return json!({"error": {"state": view["result"]["state"],
                                            "reason": view["result"]["reason"]}});
                }
            }
        }
    }

    /// One call: the whole answer (`result` or `error`).
    pub(crate) fn call(&self, method: &str, params: &Value) -> Value {
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(900))).unwrap();
        let mut auth = match self.token.borrow().as_ref() {
            Some(t) => format!("Authorization: Bearer {t}\r\n"),
            None => String::new(),
        };
        if let Some(t) = &self.local {
            auth.push_str(&format!("X-Oblik-Local-Token: {t}\r\n"));
        }
        write!(
            s,
            "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n\
             {auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        let mut resp = Vec::new();
        s.read_to_end(&mut resp).unwrap();
        let resp = String::from_utf8_lossy(&resp).to_string();
        let (head, body) = resp.split_once("\r\n\r\n").expect("an http response");
        let body = if head
            .to_ascii_lowercase()
            .contains("transfer-encoding: chunked")
        {
            unchunk(body)
        } else {
            body.to_string()
        };
        serde_json::from_str(&body)
            .unwrap_or_else(|e| panic!("{}: {method}: {e}: {body:.300}", self.name))
    }

    /// The result of a call that must succeed.
    #[track_caller]
    pub(crate) fn ok(&self, method: &str, params: Value) -> Value {
        let v = self.call(method, &params);
        assert!(
            v.get("error").is_none(),
            "{}: {method} {params}: {v:#}",
            self.name
        );
        v["result"].clone()
    }

    /// The params of a server administrator call: with `serverPassword` once the server has one (an
    /// earlier release has none).
    fn as_server_admin(&self, mut params: Value) -> Value {
        if let Some(p) = self.server_password.borrow().as_ref() {
            params["serverPassword"] = json!(p);
        }
        params
    }

    /// Sets the first server administrator password (`server.adminPassword.set`); returns `false`
    /// when the release has no such method (an earlier one).
    fn set_server_password(&self) -> bool {
        let v = self.call(
            "server.adminPassword.set",
            &json!({"password": SERVER_PASSWORD}),
        );
        // No such method: -32601, or 1007 «увійдіть у базу» from an earlier release (there an
        // unknown method counts as a method of a database).
        if v["error"]["code"] == -32601 || v["error"]["data"]["kind"] == "NOT_LOGGED_IN" {
            return false;
        }
        assert!(v.get("error").is_none(), "{}: {v:#}", self.name);
        self.use_server_password();
        true
    }

    fn use_server_password(&self) {
        *self.server_password.borrow_mut() = Some(SERVER_PASSWORD.to_string());
    }

    pub(crate) fn set_token(&self, token: Option<&str>) {
        *self.token.borrow_mut() = token.map(str::to_string);
    }

    /// `server.shutdown` (the WAL checkpointed, the databases closed; it needs a login) or, without
    /// a login, SIGTERM (the same graceful stop), then the exit of the process.
    fn stop(mut self) {
        let v = self.call("server.shutdown", &json!({}));
        if v.get("error").is_some() {
            let term = Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status()
                .expect("kill -TERM");
            assert!(term.success(), "{}: kill -TERM", self.name);
        }
        let until = Instant::now() + Duration::from_secs(120);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                assert!(status.success(), "{}: exit {status:?}", self.name);
                return;
            }
            if Instant::now() > until {
                let _ = self.child.kill();
                panic!("{}: ledgerd did not stop in time", self.name);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

/// `GET /health` of the server on `port`; `None` if it does not answer (yet).
fn health(port: u16) -> Option<Value> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(30))).ok()?;
    write!(
        s,
        "GET /health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut resp = Vec::new();
    s.read_to_end(&mut resp).ok()?;
    let resp = String::from_utf8_lossy(&resp).to_string();
    let (head, body) = resp.split_once("\r\n\r\n")?;
    let body = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        unchunk(body)
    } else {
        body.to_string()
    };
    serde_json::from_str(&body).ok()
}

/// A failed check (a panic) does not leave the process behind.
impl Drop for Server {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn unchunk(body: &str) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim(), 16).unwrap_or(0);
        if n == 0 {
            break;
        }
        out.push_str(&tail[..n]);
        rest = tail[n..].trim_start_matches("\r\n");
    }
    out
}

// ---------------------------------------------------------------------------------------------
// The scenario of the previous release

/// A database made by the previous release.
#[derive(Debug, Clone)]
struct Base {
    template: String,
    id: String,
    file: PathBuf,
    admin: String,
    person: String,
    /// The role copy was made: the previous release has roles of its own.
    copied_role: bool,
    orgs: Vec<String>,
    /// The documents of the scenario: one in the closed month, one in the open month.
    docs: Vec<String>,
    /// The open month of the scenario (`YYYY-MM`): the policy is set from it.
    open: String,
}

fn str_of(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("a string: {v}"))
        .to_string()
}

fn next_month(period: &str) -> String {
    let (y, m) = period.split_once('-').expect("YYYY-MM");
    let (y, m): (i32, u32) = (y.parse().unwrap(), m.parse().unwrap());
    if m == 12 {
        format!("{}-01", y + 1)
    } else {
        format!("{y}-{:02}", m + 1)
    }
}

fn first_item(s: &Server, ty: &str, pred: impl Fn(&Value) -> bool) -> String {
    let items = s.ok("catalog.list", json!({"type": ty, "limit": 1000}));
    let item = items["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["isGroup"] != true && i["deletionMark"] != true && pred(i))
        .unwrap_or_else(|| panic!("{}: no {ty} item", s.name));
    str_of(&item["id"])
}

/// Whether the server makes copies of the system roles: the method is of the Enterprise edition.
fn copies_roles(s: &Server) -> bool {
    s.ok("rpc.discover", json!({}))["methods"]
        .as_array()
        .expect("the methods of rpc.discover")
        .iter()
        .any(|m| m["name"] == "access.role.copy")
}

/// A posted «Ручна операція» Дт 92 Кт 641 (a typical correspondence, so it raises no warnings
/// itself).
fn post_manual(s: &Server, org: &str, date: &str, what: &str) -> String {
    let expense = first_item(s, "expense_item", |i| i["data"]["account"] == "92");
    let tax = first_item(s, "tax", |i| i["data"]["account"] == "641");
    let mut d = s.ok(
        "doc.new",
        json!({"type": "manual_operation", "org": org, "date": date}),
    );
    d["comment"] = json!(format!("Перевірка оновлення: {what}"));
    d["tables"]["entries"] = json!([{
        "dr": "92", "drSub1": expense, "cr": "641", "crSub1": tax,
        "amount": "1234.56", "content": format!("Перевірка оновлення: {what}")
    }]);
    let saved = s.ok("doc.save", json!({"doc": d, "post": true}));
    assert_eq!(saved["status"], "POSTED", "{}: {saved:#}", s.name);
    str_of(&saved["id"])
}

fn scenario(s: &Server, data: &Path, template: &str) -> Base {
    let created = s.ok(
        "infobase.create",
        s.as_server_admin(
            json!({"name": format!("Оновлення {template}"), "template": template,
               "firstUser": {"name": ADMIN.0, "password": ADMIN.1}}),
        ),
    );
    let id = str_of(&created["id"]);
    s.set_token(created["token"].as_str());
    let admin = str_of(&created["session"]["user"]["id"]);
    let mut orgs: Vec<(String, String)> =
        s.ok("catalog.list", json!({"type": "organization"}))["items"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|o| (str_of(&o["code"]), str_of(&o["id"])))
            .collect();
    orgs.sort();
    let orgs: Vec<String> = orgs.into_iter().map(|(_, id)| id).collect();
    let org = orgs.first().cloned().expect("an organization");

    // The people and the roles.
    let copied_role = copies_roles(s);
    if copied_role {
        s.ok(
            "access.role.copy",
            json!({"code": COPY.0, "newCode": COPY.1, "newName": COPY.2}),
        );
    } else {
        eprintln!(
            "upgrade: {template}: the edition has no roles of its own, no role copy to check"
        );
    }
    let role = if copied_role { COPY.1 } else { OPEN_ROLE };
    let person = str_of(
        &s.ok(
            "user.create",
            json!({"name": PERSON.0, "password": PERSON.1, "roles": [role]}),
        )["id"],
    );

    // A document in a closed month: the last closed month reopened, the document posted, the month
    // closed again (and its year, when it is December).
    let lock = s.ok("period.lock.get", json!({"org": org}));
    let lock = lock["lockDate"]
        .as_str()
        .unwrap_or_else(|| panic!("{template}: no closed month: {lock}"));
    let closed = lock[..7].to_string();
    s.ok(
        "closing.month.reopen",
        json!({"org": org, "period": closed, "reason": "Перевірка оновлення"}),
    );
    let in_closed = post_manual(s, &org, &format!("{closed}-15"), "закритий місяць");
    let r = s.ok("closing.month.close", json!({"org": org, "period": closed}));
    assert_eq!(r["closed"], true, "{template}: {r:#}");
    if closed.ends_with("-12") {
        let year: i64 = closed[..4].parse().unwrap();
        let state = s.ok("closing.month.list", json!({"org": org, "year": year}));
        let can = state["availableActions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|a| a["id"] == "closeYear" && a["enabled"] == true);
        if can {
            let r = s.ok("closing.year.close", json!({"org": org, "year": year}));
            assert_eq!(r["closed"], true, "{template}: {r:#}");
        }
    }
    let after = s.ok("period.lock.get", json!({"org": org}));
    assert_eq!(after["lockDate"], json!(lock), "{template}: the lock moved");

    // A document in the open month after it.
    let open = next_month(&closed);
    let in_open = post_manual(s, &org, &format!("{open}-10"), "відкритий місяць");

    // The accountant's norm, the setting, the policy.
    s.ok(
        "norms.versions.set",
        json!({"code": NORM.0, "validFrom": NORM.1, "value": NORM.2,
               "note": "Перевірка оновлення"}),
    );
    s.ok(
        "settings.set",
        json!({"code": SETTING.0, "value": SETTING.1}),
    );
    let mut policy = s.ok("policy.get", json!({"org": org}));
    if let Some(p) = policy.as_object_mut() {
        for k in ["validFrom", "org", "warnings"] {
            p.remove(k);
        }
    }
    s.ok(
        "policy.set",
        json!({"org": org, "validFrom": format!("{open}-01"), "policy": policy}),
    );

    Base {
        template: template.to_string(),
        file: data.join("bases").join(&id).join("oblik.db"),
        id,
        admin,
        person,
        copied_role,
        orgs,
        docs: vec![in_closed, in_open],
        open,
    }
}

// ---------------------------------------------------------------------------------------------
// The probes: what both releases are asked, and how the answers are compared

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// The canonical JSON of the answer, byte for byte.
    Same,
    /// The print: the file name, the pages and the SHA-256 of the PDF.
    Print,
    /// The role copy: its composition (not the effective permissions, which follow the bricks).
    Role,
    /// The people: without the time of the last login.
    People,
    /// The control: no finding the previous release did not have.
    Control,
    /// A list of items with a `code` (`settings.list`), compared item by item: a difference is
    /// named `<key> <code>`, so a line of `upgrade.allow` names just the one setting a release
    /// added or changed, not the whole list.
    ByCode,
}

#[derive(Debug, Clone)]
struct Probe {
    key: String,
    method: String,
    /// The method's name in the earlier releases (a check that is a computation in parts:
    /// `integrity.check` → `integrity.start`), called when the release does not have `method`.
    earlier: Option<&'static str>,
    params: Value,
    kind: Kind,
}

impl Probe {
    fn new(kind: Kind, key: impl Into<String>, method: &str, params: Value) -> Probe {
        Probe {
            key: key.into(),
            method: method.to_string(),
            earlier: None,
            params,
            kind,
        }
    }

    /// The probe of a method that the earlier releases call `name`.
    fn earlier(mut self, name: &'static str) -> Probe {
        self.earlier = Some(name);
        self
    }
}

/// Values sorted by key at every depth: the order of the keys means nothing.
fn canon(v: &Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            let mut out = Map::new();
            for k in keys {
                out.insert(k.clone(), canon(&m[k]));
            }
            Value::Object(out)
        }
        Value::Array(a) => Value::Array(a.iter().map(canon).collect()),
        other => other.clone(),
    }
}

/// The items of a list response by their `code`, each as its canonical text ([`Kind::ByCode`]);
/// `None` if it is not such a list (an error is compared whole).
fn by_code(v: &Value) -> Option<BTreeMap<String, String>> {
    let a = answer(v);
    let items = match &a {
        Value::Array(items) => items,
        Value::Object(m) => m.values().find_map(Value::as_array)?,
        _ => return None,
    };
    items
        .iter()
        .map(|i| Some((i["code"].as_str()?.to_string(), text_of(Kind::Same, i))))
        .collect()
}

fn answer(v: &Value) -> Value {
    match v.get("error") {
        Some(e) => json!({"error": e}),
        None => v["result"].clone(),
    }
}

/// The response text that the comparison reads.
fn text_of(kind: Kind, v: &Value) -> String {
    let a = answer(v);
    let a = match kind {
        Kind::Print => match a.get("base64").and_then(Value::as_str) {
            Some(b) => json!({
                "fileName": a["fileName"], "pages": a["pages"], "contentType": a["contentType"],
                "sha256": hex::encode(Sha256::digest(b.as_bytes())),
            }),
            None => a,
        },
        Kind::Role => {
            let mut a = a;
            if let Some(m) = a.as_object_mut() {
                for k in ["permissions", "sourceAdds", "users"] {
                    m.remove(k);
                }
            }
            a
        }
        Kind::People => {
            let mut a = a;
            for u in a.as_array_mut().into_iter().flatten() {
                if let Some(m) = u.as_object_mut() {
                    m.remove("lastLoginAt");
                }
            }
            a
        }
        Kind::Same | Kind::Control | Kind::ByCode => without_file_hash(a),
    };
    without_program_version(&serde_json::to_string_pretty(&canon(&a)).unwrap())
}

/// The preview of a regulatory form without the hash of its files. The hash covers the name and the
/// bytes of every file, and the files name the release ([`without_program_version`]), so it differs
/// with every release number. The same answer holds the name and the whole XML of those files, and
/// they are compared; an answer without them keeps its hash.
fn without_file_hash(mut a: Value) -> Value {
    let shown = |f: &Value| f["fileName"].is_string() && f["xml"].is_string();
    let whole = a["files"]
        .as_array()
        .is_some_and(|files| !files.is_empty() && files.iter().all(shown));
    if whole && let Some(m) = a.as_object_mut() {
        m.remove("fingerprint");
    }
    a
}

/// The hash of the files is left out only of an answer that shows every file.
#[test]
fn the_hash_of_the_files_is_not_compared_beside_the_files() {
    let answer = |files: Value| json!({"files": files, "fingerprint": "9635"});
    let shown = without_file_hash(answer(json!([{"fileName": "a.xml", "xml": "<DECLAR/>"}])));
    assert_eq!(shown.get("fingerprint"), None);
    for files in [json!([]), json!([{"fileName": "a.xml"}]), Value::Null] {
        assert_eq!(without_file_hash(answer(files))["fingerprint"], "9635");
    }
}

/// The XML of a regulatory form names the program that made it with its number
/// (`<SOFTWARE>virno 0.23.0</SOFTWARE>`, `regforms`). A new release number is not a change of
/// the database's data, so the comparison masks the number; otherwise every XML of the previous
/// release would differ by it. The name of the program is not one either: earlier releases wrote
/// «Облік», the next ones a capitalised name, the later ones «chekchek» (the program virno is a fork
/// of), and now «virno», so all of them read as one program. Only a known name followed by a number of digits and dots is masked; any other text
/// in the element stays a difference.
fn without_program_version(text: &str) -> String {
    const OPEN: &str = "<SOFTWARE>";
    const CLOSE: &str = "</SOFTWARE>";
    const NAMES: [&str; 4] = ["virno ", "chekchek ", "Chekchek ", "Облік "];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(OPEN) {
        let start = i + OPEN.len();
        out.push_str(&rest[..start]);
        rest = &rest[start..];
        let Some(j) = rest.find(CLOSE) else { continue };
        let program = NAMES.iter().find_map(|name| rest[..j].strip_prefix(name));
        if let Some(number) = program
            && !number.is_empty()
            && number.chars().all(|c| c.is_ascii_digit() || c == '.')
        {
            out.push_str("<program> <number>");
            rest = &rest[j..];
        }
    }
    out.push_str(rest);
    out
}

/// XML from two releases that differs only in the program number in `SOFTWARE` compares as the
/// same.
#[test]
fn the_number_of_the_release_in_the_xml_is_not_a_difference() {
    let xml = |software: &str, value: &str| {
        format!("<DECLAR><SOFTWARE>{software}</SOFTWARE><R01G1>{value}</R01G1></DECLAR>")
    };
    let same = |a: &str, b: &str| without_program_version(a) == without_program_version(b);
    assert!(same(
        &xml("chekchek 0.15.0", "1"),
        &xml("chekchek 0.16.0", "1")
    ));
    assert!(!same(
        &xml("chekchek 0.15.0", "1"),
        &xml("chekchek 0.16.0", "2")
    ));
    assert!(!same(
        &xml("chekchek 0.16.0", "1"),
        &xml("chekchek 0.16.0 (збірка)", "1")
    ));
    assert!(!same(&xml("Інша 1.0", "1"), &xml("Інша 2.0", "1")));
    // The names used by the earlier, the next and the later releases all mean one program.
    assert!(same(
        &xml("Облік 0.22.0", "1"),
        &xml("Chekchek 0.23.0", "1")
    ));
    assert!(same(
        &xml("Chekchek 0.23.0", "1"),
        &xml("chekchek 0.24.0", "1")
    ));
    assert!(same(
        &xml("chekchek 0.23.0", "1"),
        &xml("virno 0.23.0", "1")
    ));
    assert!(!same(&xml("Облік 0.22.0", "1"), &xml("Інша 0.23.0", "1")));
}

/// The findings of the control: none of them may be new.
fn findings(method: &str, v: &Value) -> BTreeSet<String> {
    let a = answer(v);
    let mut out = BTreeSet::new();
    if a.get("error").is_some() {
        out.insert(format!("error {}", a["error"]));
        return out;
    }
    let lists: &[&str] = if method == "integrity.start" {
        &["violations", "findings"]
    } else {
        &["differences", "errors"]
    };
    for list in lists {
        for f in a[*list].as_array().into_iter().flatten() {
            let key = json!({"rule": f["rule"], "outcome": f["outcome"], "document": f["document"],
                             "period": f["period"], "key": f["key"], "org": f["org"],
                             "recorder": f["recorder"], "register": f["register"],
                             "message": f["message"]});
            out.insert(format!("{list} {}", canon(&key)));
        }
    }
    out
}

/// A read-only connection to a database (the server may be running: WAL readers do not block).
fn read_only(file: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open_with_flags(
        file,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}

fn strings(db: &rusqlite::Connection, sql: &str) -> Vec<String> {
    let mut st = db.prepare(sql).unwrap_or_else(|e| panic!("{sql}: {e}"));
    st.query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn q(s: &str) -> String {
    s.replace('\'', "''")
}

fn last_day(period: &str) -> String {
    let d = chrono::NaiveDate::parse_from_str(&format!("{period}-01"), "%Y-%m-%d").unwrap();
    let next = d.checked_add_months(chrono::Months::new(1)).unwrap();
    next.pred_opt().unwrap().to_string()
}

/// The parameters of a report as the client fills them, with the organization's last closed month
/// as the working period (as the snapshot does, `golden_tests::snapshot::dump`): a required
/// parameter that is still empty is picked from the data of the database.
fn report_params(
    db: &rusqlite::Connection,
    meta: &Value,
    doc_types: &BTreeSet<String>,
    org: &str,
    closed: &str,
) -> Value {
    let y: i32 = closed[..4].parse().unwrap();
    let to = last_day(closed);
    let from = format!("{y}-01-01");
    let mut p = Map::new();
    for f in meta["params"].as_array().into_iter().flatten() {
        let name = f["name"].as_str().unwrap_or_default();
        let kind = f["kind"].as_str().unwrap_or_default();
        let holds = |k: &str| kind == k || kind == "STRING";
        let v = match name {
            "org" if holds("REF") => Some(json!(org)),
            "from" if holds("DATE") => Some(json!(from)),
            "to" | "date" if holds("DATE") => Some(json!(to)),
            "period" if holds("PERIOD") => Some(json!(closed)),
            "year" if holds("INT") => Some(json!(y)),
            _ => f.get("default").filter(|d| !d.is_null()).cloned(),
        };
        let v = match v {
            Some(v) => Some(v),
            None if f["required"] == true => pick(db, f, kind, doc_types, org, &from, &to),
            None => None,
        };
        if let Some(v) = v {
            p.insert(name.to_string(), v);
        }
    }
    if !p.contains_key("org") {
        p.insert("org".into(), json!(org));
    }
    Value::Object(p)
}

fn pick(
    db: &rusqlite::Connection,
    f: &Value,
    kind: &str,
    doc_types: &BTreeSet<String>,
    org: &str,
    from: &str,
    to: &str,
) -> Option<Value> {
    let ref_type = f["refType"].as_str();
    let first = |sql: &str| strings(db, sql).into_iter().next().map(Value::String);
    match kind {
        "ENUM" => f["enumValues"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|e| e["value"].as_str().is_some_and(|v| !v.is_empty()))
            .map(|e| e["value"].clone()),
        "ACCOUNT" => first(&format!(
            "SELECT code FROM (SELECT dr_account AS code FROM led_core_gl_entries WHERE org_id = '{org}' \
             AND date BETWEEN '{from}' AND '{to}' UNION SELECT cr_account FROM led_core_gl_entries \
             WHERE org_id = '{org}' AND date BETWEEN '{from}' AND '{to}') WHERE code IS NOT NULL \
             AND code NOT IN (SELECT parent_code FROM pri_core_accounts WHERE parent_code IS NOT NULL) \
             ORDER BY code LIMIT 1"
        )),
        "REF" => match ref_type {
            Some(t) if doc_types.contains(t) => first(&format!(
                "SELECT d.id FROM pri_core_documents d WHERE d.org_id = '{org}' AND d.status = 'POSTED' \
                 AND d.type = '{}' AND EXISTS (SELECT 1 FROM led_core_gl_entries g WHERE g.recorder_id = \
                 d.id) ORDER BY d.date, d.seq LIMIT 1",
                q(t)
            )),
            Some(t) => first(&format!(
                "SELECT id FROM pri_core_catalog_items WHERE type = '{}' AND is_group = 0 AND \
                 deletion_mark = 0 AND (org_id IS NULL OR org_id = '{org}') \
                 ORDER BY code, name, id LIMIT 1",
                q(t)
            )),
            None => None,
        },
        _ => None,
    }
}

fn periods_of(y: i32, kind: &str) -> Vec<String> {
    match kind {
        "MONTH" => (1..=12).map(|m| format!("{y}-{m:02}")).collect(),
        "QUARTER" => (1..=4).map(|q| format!("{y}-Q{q}")).collect(),
        "HALF_YEAR" => vec![format!("{y}-H1")],
        "NINE_MONTHS" => vec![format!("{y}-9M")],
        "YEAR" => vec![format!("{y}")],
        _ => Vec::new(),
    }
}

/// Everything both releases are asked about one database (with the previous release logged in).
fn probes(s: &Server, base: &Base) -> Vec<Probe> {
    use Kind::*;
    let db = read_only(&base.file);
    let mut out = vec![
        Probe::new(ByCode, "settings.list", "settings.list", json!({})),
        Probe::new(
            Same,
            format!("norms.versions.list {}", NORM.0),
            "norms.versions.list",
            json!({"code": NORM.0}),
        ),
        Probe::new(
            People,
            "user.list",
            "user.list",
            json!({"includeDisabled": true}),
        ),
    ];
    if base.copied_role {
        out.push(Probe::new(
            Role,
            format!("access.role.get {}", COPY.1),
            "access.role.get",
            json!({"code": COPY.1}),
        ));
    }
    let reports = s.ok("meta.reports", json!({}));
    let doc_types: BTreeSet<String> = s
        .ok("meta.documentTypes", json!({}))
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["code"].as_str().map(str::to_string))
        .collect();
    let forms = s.ok("regforms.form.list", json!({}));
    for (n, org) in base.orgs.iter().enumerate() {
        let o = format!("org{}", n + 1);
        let lock = s.ok("period.lock.get", json!({"org": org}));
        let Some(lock) = lock["lockDate"].as_str().map(str::to_string) else {
            // For an organization with nothing closed, only its state is probed.
            out.push(Probe::new(
                Same,
                format!("policy.get {o}"),
                "policy.get",
                json!({"org": org}),
            ));
            continue;
        };
        let closed = lock[..7].to_string();
        let start = s.ok(
            "closing.month.list",
            json!({"org": org, "year": closed[..4].parse::<i32>().unwrap()}),
        )["accountingStart"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{}-01-01", &closed[..4]));
        let first_year: i32 = start[..4].parse().unwrap();
        let last_year: i32 = next_month(&closed)[..4].parse().unwrap();
        out.push(Probe::new(
            Same,
            format!("period.lock.get {o}"),
            "period.lock.get",
            json!({"org": org}),
        ));
        out.push(Probe::new(
            Same,
            format!("policy.get {o}"),
            "policy.get",
            json!({"org": org}),
        ));
        out.push(Probe::new(
            Same,
            format!("policy.get {o} {}", base.open),
            "policy.get",
            json!({"org": org, "date": format!("{}-01", base.open)}),
        ));
        for year in first_year..=last_year {
            out.push(Probe::new(
                Same,
                format!("closing.month.list {o} {year}"),
                "closing.month.list",
                json!({"org": org, "year": year, "steps": true}),
            ));
        }
        out.push(Probe::new(
            Same,
            format!("integrity.reconciliation.get {o} {lock}"),
            "integrity.reconciliation.get",
            json!({"org": org, "date": lock}),
        ));
        out.push(
            Probe::new(
                Control,
                format!("integrity.start {o}"),
                "integrity.start",
                json!({"org": org}),
            )
            .earlier("integrity.check"),
        );
        out.push(
            Probe::new(
                Control,
                format!("integrity.repost.start {o}"),
                "integrity.repost.start",
                json!({"org": org, "from": start, "to": format!("{last_year}-12-31")}),
            )
            .earlier("integrity.repost.check"),
        );
        // the reports
        for meta in reports.as_array().into_iter().flatten() {
            let code = meta["code"].as_str().unwrap_or_default();
            let params = report_params(&db, meta, &doc_types, org, &closed);
            out.push(Probe::new(
                Same,
                format!("report.run {code} {o}"),
                "report.run",
                json!({"code": code, "params": params}),
            ));
        }
        // The regulatory forms for every period of every year of the books.
        for f in forms.as_array().into_iter().flatten() {
            let code = f["code"].as_str().unwrap_or_default();
            if let Some(ty) = f["perDocument"].as_str() {
                let docs = strings(
                    &db,
                    &format!(
                        "SELECT id FROM pri_core_documents WHERE org_id = '{org}' AND type = '{}' AND \
                         status = 'POSTED' ORDER BY date, seq LIMIT {PER_TYPE}",
                        q(ty)
                    ),
                );
                for (i, d) in docs.iter().enumerate() {
                    let period = strings(
                        &db,
                        &format!(
                            "SELECT substr(date, 1, 7) FROM pri_core_documents WHERE id = '{d}'"
                        ),
                    )
                    .remove(0);
                    out.push(Probe::new(
                        Same,
                        format!("regforms.preview {code} {o} doc{}", i + 1),
                        "regforms.preview",
                        json!({"org": org, "form": code, "period": period, "document": d}),
                    ));
                }
            } else {
                for year in first_year..=last_year {
                    for kind in f["periodKinds"].as_array().into_iter().flatten() {
                        for p in periods_of(year, kind.as_str().unwrap_or_default()) {
                            out.push(Probe::new(
                                Same,
                                format!("regforms.preview {code} {o} {p}"),
                                "regforms.preview",
                                json!({"org": org, "form": code, "period": p}),
                            ));
                        }
                    }
                }
            }
        }
        // Printing: the documents of the scenario and the first posted ones of every type.
        let mut docs: Vec<String> = base
            .docs
            .iter()
            .filter(|d| {
                !strings(
                    &db,
                    &format!(
                        "SELECT id FROM pri_core_documents WHERE id = '{d}' AND org_id = '{org}'"
                    ),
                )
                .is_empty()
            })
            .cloned()
            .collect();
        for ty in strings(
            &db,
            &format!(
                "SELECT DISTINCT type FROM pri_core_documents WHERE org_id = '{org}' AND status = 'POSTED' \
                 ORDER BY type"
            ),
        ) {
            docs.extend(strings(
                &db,
                &format!(
                    "SELECT id FROM pri_core_documents WHERE org_id = '{org}' AND type = '{}' AND status = \
                     'POSTED' ORDER BY date, seq LIMIT {PER_TYPE}",
                    q(&ty)
                ),
            ));
        }
        let mut seen = BTreeSet::new();
        docs.retain(|d| seen.insert(d.clone()));
        for d in docs {
            // Named by what the document is, not by its id (new on every run), so that a line of
            // `upgrade.allow` can name a form of a document type.
            let what = strings(
                &db,
                &format!(
                    "SELECT type || ' ' || date || ' ' || coalesce(number, '') FROM pri_core_documents \
                     WHERE id = '{d}'"
                ),
            )
            .remove(0);
            let forms = s.call("print.form.list", &json!({"document": d}));
            for f in forms["result"].as_array().into_iter().flatten() {
                let form = f["code"].as_str().unwrap_or_default();
                let mut key = format!("print.document {o} {form} {}", what.trim_end());
                if out.iter().any(|p| p.key == key) {
                    // Two documents of one type, date and number: the id tells them apart.
                    key.push_str(&format!(" {d}"));
                }
                out.push(Probe::new(
                    Print,
                    key,
                    "print.document",
                    json!({"id": d, "form": form}),
                ));
            }
        }
    }
    out
}

/// The answers of one release: probe key → (kind, method, the answer as it came).
type Answers = BTreeMap<String, (Kind, String, Value)>;

fn ask(s: &Server, probes: &[Probe]) -> Answers {
    probes
        .iter()
        .map(|p| {
            (
                p.key.clone(),
                (
                    p.kind,
                    p.method.clone(),
                    s.call_to_end(&p.method, p.earlier, &p.params),
                ),
            )
        })
        .collect()
}

fn write_answers(dir: &Path, name: &str, answers: &Answers) {
    let mut text = String::new();
    for (key, (kind, _, v)) in answers {
        let _ = writeln!(text, "== {key}\n{}", text_of(*kind, v));
    }
    std::fs::write(dir.join(format!("{name}.txt")), text).unwrap();
}

/// The first line where two texts differ, for the message.
fn first_difference(a: &str, b: &str) -> String {
    for (n, (x, y)) in a.lines().zip(b.lines()).enumerate() {
        if x != y {
            return format!("line {}: «{}» → «{}»", n + 1, x.trim(), y.trim());
        }
    }
    format!("{} lines → {} lines", a.lines().count(), b.lines().count())
}

// ---------------------------------------------------------------------------------------------
// The tables of the files

#[derive(Debug, Clone, PartialEq, Eq)]
struct Table {
    cols: Vec<String>,
    /// The rows as text (`NULL` for a NULL), sorted.
    rows: Vec<Vec<String>>,
}

type Tables = BTreeMap<String, Table>;

/// Every table of a closed database file, plus its schema (`sqlite_master`) and epoch.
fn tables(file: &Path) -> Tables {
    let db = read_only(file);
    let mut out = Tables::new();
    let names = strings(
        &db,
        "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
    );
    for name in names {
        let mut st = db.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
        let cols: Vec<String> = st.column_names().map(str::to_string).collect();
        let n = cols.len();
        let mut rows: Vec<Vec<String>> = st
            .query_map([], |r| {
                (0..n)
                    .map(|i| {
                        Ok(match r.get_ref(i)? {
                            rusqlite::types::ValueRef::Null => "NULL".to_string(),
                            rusqlite::types::ValueRef::Integer(i) => i.to_string(),
                            rusqlite::types::ValueRef::Real(f) => format!("{f:?}"),
                            rusqlite::types::ValueRef::Text(t) => {
                                format!("'{}'", String::from_utf8_lossy(t))
                            }
                            rusqlite::types::ValueRef::Blob(b) => format!("x'{}'", hex::encode(b)),
                        })
                    })
                    .collect()
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.sort();
        out.insert(name, Table { cols, rows });
    }
    let schema = strings(
        &db,
        "SELECT type || ' ' || name || ' ' || coalesce(sql, '') FROM sqlite_master ORDER BY type, name",
    );
    let epoch: i64 = db
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap();
    out.insert(
        "(schema)".into(),
        Table {
            cols: vec!["sql".into()],
            rows: schema.into_iter().map(|s| vec![s]).collect(),
        },
    );
    out.insert(
        "(epoch)".into(),
        Table {
            cols: vec!["user_version".into()],
            rows: vec![vec![epoch.to_string()]],
        },
    );
    out
}

fn write_tables(dir: &Path, name: &str, t: &Tables) {
    let mut text = String::new();
    for (table, data) in t {
        let _ = writeln!(text, "== {table} ({})", data.cols.join(", "));
        for r in &data.rows {
            let _ = writeln!(text, "{}", r.join(" | "));
        }
    }
    std::fs::write(dir.join(format!("{name}.txt")), text).unwrap();
}

/// The rows of a table that an upgrade may change: the system roles (an upgrade synchronizes them
/// with the program), identified by the ids of the previous release's system roles.
fn synced(table: &str, cols: &[String], row: &[String], system_roles: &BTreeSet<String>) -> bool {
    let at = |c: &str| cols.iter().position(|x| x == c).map(|i| row[i].as_str());
    match table {
        "pri_core_access_roles" => at("system") == Some("1"),
        "pri_core_access_role_includes" | "pri_core_access_role_grants" => {
            at("role_id").is_some_and(|r| system_roles.contains(r))
        }
        _ => false,
    }
}

/// The columns an upgrade rewrites by design: the catalog of the data directory records which
/// migration a database has and when it was opened (`server::registry`), a closed month the
/// versions it is current for.
const REWRITTEN: &[(&str, &str)] = &[
    ("pri_server_bases", "schema_version"),
    ("pri_server_bases", "last_opened_at"),
    // The trial closing gives a kept month the versions of the steps it was tried with, and keeps
    // the answer of the month it could not keep.
    ("pri_core_closing_periods", "versions"),
    ("pri_core_closing_periods", "trial"),
];

/// Whether a table holds nothing of its own: the derived data (`drv_…`) are built again from the
/// books after every upgrade, and the change counter and
/// the numbers of the rows of the change feed grow with it. What they give is compared by the
/// answers of the program ([`probes`]).
fn derived(table: &str) -> bool {
    table.starts_with("drv_") || matches!(table, "sys_core_change_seq" | "sqlite_sequence")
}

/// Whether a row records the program the database is current for.
fn of_the_program(table: &str, cols: &[String], row: &[String]) -> bool {
    table == "sys_core_base_meta"
        && cols
            .iter()
            .position(|c| c == "key")
            .is_some_and(|i| matches!(row[i].as_str(), "'revision'" | "'release'"))
}

/// The tables whose changed rows are named by a column (`table <table> <value>`): the built-in norm
/// versions that a release synchronizes are named by the norm code.
const KEYED: &[(&str, &str)] = &[("pri_core_norm_versions", "code")];

/// Checks that every row of the previous release is still there, unchanged (in its columns except
/// [`REWRITTEN`]), and returns the list of what is missing, by table.
fn kept(before: &Tables, after: &Tables) -> Vec<(String, String)> {
    let system_roles: BTreeSet<String> =
        before
            .get("pri_core_access_roles")
            .map_or_else(BTreeSet::new, |t| {
                let id = t.cols.iter().position(|c| c == "id");
                let sys = t.cols.iter().position(|c| c == "system");
                match (id, sys) {
                    (Some(id), Some(sys)) => t
                        .rows
                        .iter()
                        .filter(|r| r[sys] == "1")
                        .map(|r| r[id].clone())
                        .collect(),
                    _ => BTreeSet::new(),
                }
            });
    let mut out = Vec::new();
    for (name, b) in before {
        if name == "(schema)" || derived(name) {
            continue;
        }
        let Some(a) = after.get(name) else {
            out.push((name.clone(), "the table is gone".to_string()));
            continue;
        };
        let idx: Vec<Option<usize>> = b
            .cols
            .iter()
            .map(|c| a.cols.iter().position(|x| x == c))
            .collect();
        let rewritten: Vec<bool> = b
            .cols
            .iter()
            .map(|c| REWRITTEN.contains(&(name.as_str(), c.as_str())))
            .collect();
        let project = |r: &[String], from_after: bool| -> Vec<String> {
            (0..b.cols.len())
                .filter(|&i| !rewritten[i])
                .map(|i| {
                    if from_after {
                        r[idx[i].unwrap()].clone()
                    } else {
                        r[i].clone()
                    }
                })
                .collect()
        };
        let gone: Vec<&String> = b
            .cols
            .iter()
            .zip(&idx)
            .filter(|(_, i)| i.is_none())
            .map(|(c, _)| c)
            .collect();
        if !gone.is_empty() {
            out.push((name.clone(), format!("columns gone: {gone:?}")));
            continue;
        }
        let mut have: BTreeMap<Vec<String>, usize> = BTreeMap::new();
        for r in &a.rows {
            *have.entry(project(r, true)).or_default() += 1;
        }
        // The rows of a table kept by a key are named by it (`pri_core_norm_versions <code>`): a
        // line of `upgrade.allow` names the norm a release corrected, not the whole table.
        let key = KEYED
            .iter()
            .find(|(t, _)| *t == name.as_str())
            .and_then(|(_, c)| b.cols.iter().position(|x| x == c));
        let mut missing: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for r in &b.rows {
            if synced(name, &b.cols, r, &system_roles) || of_the_program(name, &b.cols, r) {
                continue;
            }
            match have.get_mut(&project(r, false)) {
                Some(n) if *n > 0 => *n -= 1,
                _ => {
                    let check = match key {
                        Some(i) => format!("{name} {}", r[i].trim_matches('\'')),
                        None => name.clone(),
                    };
                    missing.entry(check).or_default().push(r.join(" | "));
                }
            }
        }
        for (check, missing) in missing {
            out.push((
                check,
                format!(
                    "{} row(s) changed or gone, e.g. {}",
                    missing.len(),
                    missing
                        .iter()
                        .take(2)
                        .map(|m| format!("«{m:.300}»"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ));
        }
    }
    out
}

/// What differs between two states of the same files (to check that opening is idempotent).
fn changed(a: &Tables, b: &Tables) -> Vec<String> {
    let names: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
    names
        .into_iter()
        .filter(|n| a.get(*n) != b.get(*n))
        .map(|n| {
            let (x, y) = (a.get(n), b.get(n));
            format!(
                "{n}: {} → {} rows",
                x.map_or(0, |t| t.rows.len()),
                y.map_or(0, |t| t.rows.len())
            )
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// The allowed differences

/// `upgrade.allow`: the prefixes of the checks a deliberate change of the new release differs in,
/// each with its reason (`<prefix>  # <reason>`).
fn allowed() -> Vec<String> {
    let text = include_str!("upgrade.allow");
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (prefix, reason) = l
                .split_once('#')
                .unwrap_or_else(|| panic!("upgrade.allow: «{l}» has no reason (# …)"));
            assert!(
                !reason.trim().is_empty(),
                "upgrade.allow: «{l}» has no reason"
            );
            prefix.trim().to_string()
        })
        .collect()
}

struct Report {
    allow: Vec<String>,
    failures: Vec<String>,
    allowed: Vec<String>,
}

impl Report {
    /// `check` is the key the allow-list matches: a line matches if it is a prefix of `check` or of
    /// `<template>: <check>` (a line that names the database:
    /// `demo_trade: closing.month.list org1`).
    fn fail(&mut self, template: &str, check: &str, what: String) {
        let line = format!("{template}: {check}: {what}");
        let named = format!("{template}: {check}");
        if self
            .allow
            .iter()
            .any(|p| check.starts_with(p.as_str()) || named.starts_with(p.as_str()))
        {
            self.allowed.push(line);
        } else {
            self.failures.push(line);
        }
    }
}

/// The months the answers of `closing.month.list` give as «потребує перезакриття», as
/// `org<N> <period>` (the names of the probes).
fn stale_months(answers: &Answers) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (key, (_, method, v)) in answers {
        if method != "closing.month.list" {
            continue;
        }
        // `closing.month.list org1 2025`
        let org = key.split_whitespace().nth(1).unwrap_or_default();
        for m in v["result"]["months"].as_array().into_iter().flatten() {
            if m["status"] == "NEEDS_RECLOSE" {
                out.insert(format!("{org} {}", str_of(&m["period"])));
            }
        }
    }
    out
}

/// The organization in a probe named `<method> org<N> …`.
fn org_of(key: &str) -> &str {
    key.split_whitespace().nth(1).unwrap_or_default()
}

/// The `now` response of `closing.month.list` with the months that became «потребує перезакриття»
/// (`became`, `org<N> <period>`) given what they had before (`was`): the status, its note and the
/// actions it opens, the counts of the year, and the actions of the year closed by such a month.
/// Such a month is judged by the reasons of [`closed_months`] (a stale norm or step that a line of
/// `upgrade.allow` names, or a failure), not by the list again. Every other response, and every
/// other field, is returned as it came.
fn stale_as_before(
    key: &str,
    method: &str,
    was: &Value,
    now: &Value,
    became: &BTreeSet<String>,
) -> Value {
    if method != "closing.month.list" || became.is_empty() {
        return now.clone();
    }
    let org = org_of(key);
    let months_was = months_by_period(was);
    let mut now = now.clone();
    let mut restored = 0;
    for m in now["result"]["months"].as_array_mut().into_iter().flatten() {
        let period = str_of(&m["period"]);
        if became.contains(&format!("{org} {period}"))
            && let Some(w) = months_was.get(&period)
        {
            restored += 1;
            for field in ["status", "note", "availableActions"] {
                restore(m, w, field);
            }
        }
    }
    if let Some(counts) = now
        .pointer_mut("/result/counts")
        .and_then(Value::as_object_mut)
    {
        for (field, by) in [("closed", restored), ("needsReclose", -restored)] {
            if let Some(n) = counts.get(field).and_then(Value::as_i64) {
                counts.insert(field.to_string(), json!(n + by));
            }
        }
    }
    if became.iter().any(|b| org_of(&format!("- {b}")) == org) {
        let actions_was = was["result"]["availableActions"].clone();
        for a in now
            .pointer_mut("/result/availableActions")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let by_stale = a["reason"]
                .as_str()
                .is_some_and(|r| r.contains("потребує перезакриття"));
            let w = actions_was
                .as_array()
                .into_iter()
                .flatten()
                .find(|w| w["id"] == a["id"]);
            if let (true, Some(w)) = (by_stale, w) {
                *a = w.clone();
            }
        }
    }
    now
}

/// The months of a response of `closing.month.list` by period.
fn months_by_period(v: &Value) -> BTreeMap<String, Value> {
    v["result"]["months"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| (str_of(&m["period"]), m.clone()))
        .collect()
}

/// Gives `field` of `m` the value it has in `was`, or takes it away when `was` has none.
fn restore(m: &mut Value, was: &Value, field: &str) {
    let Some(m) = m.as_object_mut() else { return };
    match was.get(field) {
        Some(v) => m.insert(field.to_string(), v.clone()),
        None => m.remove(field),
    };
}

/// The `now` response of `closing.month.list` without the closing steps this build added to the
/// months that are not closed, and those months: `<period> +<steps>` (a check of its own, `new steps
/// of an open month <org> <period>`). A step is added when the month counts as many more steps as it
/// counts more waiting ones, its status the same; in the list of the steps it is a waiting step the
/// month did not have.
fn without_new_steps(method: &str, was: &Value, now: &Value) -> (Value, Vec<(String, i64)>) {
    let mut now = now.clone();
    let mut added = Vec::new();
    if method != "closing.month.list" {
        return (now, added);
    }
    let months_was = months_by_period(was);
    for m in now["result"]["months"].as_array_mut().into_iter().flatten() {
        let period = str_of(&m["period"]);
        let Some(w) = months_was.get(&period) else {
            continue;
        };
        let grown = |m: &Value, field: &str| {
            m["summary"][field].as_i64().unwrap_or_default()
                - w["summary"][field].as_i64().unwrap_or_default()
        };
        let by = grown(m, "steps");
        if by > 0 && by == grown(m, "pending") && m["status"] == w["status"] {
            m["summary"]["steps"] = w["summary"]["steps"].clone();
            m["summary"]["pending"] = w["summary"]["pending"].clone();
            let codes_was: BTreeSet<String> = w["steps"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|step| str_of(&step["code"]))
                .collect();
            if let Some(steps) = m.get_mut("steps").and_then(Value::as_array_mut) {
                steps.retain(|step| {
                    step["status"] != "PENDING" || codes_was.contains(&str_of(&step["code"]))
                });
            }
            added.push((period, by));
        }
    }
    (now, added)
}

/// The `now` response of the control without its `engine.closed_month_is_current` findings about
/// the months that became «потребує перезакриття» (`became`): [`closed_months`] judges those, as in
/// [`stale_as_before`].
fn without_stale(key: &str, now: &Value, became: &BTreeSet<String>) -> Value {
    let org = org_of(key);
    let mut now = now.clone();
    if let Some(list) = now["result"]["violations"].as_array_mut() {
        list.retain(|f| {
            !(f["code"] == "engine.closed_month_is_current"
                && became.contains(&format!("{org} {}", str_of(&f["details"]["period"]))))
        });
    }
    now
}

/// Accountants must not notice an upgrade (otherwise a correction of the history of two VAT norms
/// in 2011–2015 could mark every closed month of 2025). A closed month of the previous release that
/// is «потребує перезакриття» after the upgrade is named by the reasons of `closing.impact.start`.
/// If a norm that the month used changed its value on a date the month read it on, the reason is
/// `stale norm <code> <period>`, which a line of `upgrade.allow` allows for a deliberate correction
/// of a past value (the text of the reason is what the accountant sees: the norm, the day, both
/// values, the source). A closing step this build added, corrected or removed is `stale step <code>
/// <period>`, allowed the same way: the step is the change of the program, and the other tests hold
/// that such months are current again. Other inputs give `stale inputs <period>`. A norm reason with
/// the same value before and after is a defect of the comparison, not a correction: it fails
/// whatever `upgrade.allow` says.
fn closed_months(s: &Server, b: &Base, before: &Answers, report: &mut Report) {
    let t = b.template.as_str();
    let was_stale = stale_months(before);
    for (n, org) in b.orgs.iter().enumerate() {
        let o = format!("org{}", n + 1);
        // A task in parts: its result.
        let r = s.call_to_end("closing.impact.start", None, &json!({"org": org}));
        if r.get("error").is_some() {
            report.fail(t, &format!("closing.impact.start {o}"), format!("{r}"));
            continue;
        }
        let r = &r["result"];
        if r["upToDate"] == true {
            continue;
        }
        for m in r["months"].as_array().into_iter().flatten() {
            let period = str_of(&m["period"]);
            if m["status"] != "NEEDS_RECLOSE" || was_stale.contains(&format!("{o} {period}")) {
                continue;
            }
            stale_month(t, &period, &m["reasons"], report);
        }
    }
}

/// The failures of one closed month that became «потребує перезакриття» (`reasons` of
/// `closing.impact.start`): see [`closed_months`].
fn stale_month(t: &str, period: &str, reasons: &Value, report: &mut Report) {
    let reasons: Vec<&Value> = reasons.as_array().into_iter().flatten().collect();
    if reasons.is_empty() {
        report.fail(t, &format!("stale inputs {period}"), "no reason".into());
    }
    for x in reasons {
        let text = str_of(&x["text"]);
        if x["kind"] == "NORM" {
            let code = str_of(&x["norm"]);
            if x["before"] == x["after"] {
                report.failures.push(format!(
                    "{t}: stale norm {code} {period}: the same value {} before and after — a \
                     defect of the stamp, not a correction: {text}",
                    x["before"]
                ));
            } else {
                report.fail(t, &format!("stale norm {code} {period}"), text);
            }
        } else if x["kind"] == "STEP" {
            let step = str_of(&x["cause"]["step"]);
            report.fail(t, &format!("stale step {step} {period}"), text);
        } else {
            report.fail(t, &format!("stale inputs {period}"), text);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The test

fn dumps_dir() -> PathBuf {
    match std::env::var_os("OBLIK_UPGRADE_DUMPS").filter(|d| !d.is_empty()) {
        Some(d) => {
            let d = PathBuf::from(d);
            std::fs::create_dir_all(&d).unwrap();
            d
        }
        None => tempfile::Builder::new()
            .prefix("oblik-upgrade-dumps-")
            .tempdir()
            .unwrap()
            .keep(),
    }
}

/// Calls `infobase.list` and the login screen of every database: the databases open (migrations)
/// with no rejection.
fn open_only(s: &Server, bases: &[Base]) {
    let list = s.ok("infobase.list", json!({}));
    let ids: Vec<&str> = list["bases"]
        .as_array()
        .unwrap_or_else(|| panic!("{list}"))
        .iter()
        .filter_map(|b| b["id"].as_str())
        .collect();
    for b in bases {
        assert!(
            ids.contains(&b.id.as_str()),
            "{}: not in the list: {list}",
            b.template
        );
        let users = s.call("auth.user.list", &json!({"baseId": b.id}));
        assert!(
            users.get("error").is_none(),
            "{}: the base is refused: {users:#}",
            b.template
        );
        let people: Vec<&str> = users["result"]["users"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| u["id"].as_str())
            .collect();
        assert!(
            people.contains(&b.person.as_str()),
            "{}: {users:#}",
            b.template
        );
        assert!(
            people.contains(&b.admin.as_str()),
            "{}: {users:#}",
            b.template
        );
    }
}

/// The files of the data directory whose tables are compared: every database and the catalog.
fn files(data: &Path, bases: &[Base]) -> Vec<(String, PathBuf)> {
    let mut out = vec![("catalog".to_string(), data.join("catalog.db"))];
    out.extend(bases.iter().map(|b| (b.template.clone(), b.file.clone())));
    out
}

/// The items the program finds by their codes: `<catalog> <code>` of every item that has one.
fn coded_items(file: &Path) -> BTreeSet<String> {
    strings(
        &read_only(file),
        "SELECT type || ' ' || code FROM pri_core_catalog_items WHERE code <> ''",
    )
    .into_iter()
    .collect()
}

/// A fresh database of this build (`ledgerd init`): its migrations, its schema and the items it is
/// seeded with ([`coded_items`]).
fn fresh(home: &Path) -> (BTreeSet<String>, Table, BTreeSet<String>) {
    let file = home.join("fresh.db");
    let out = Command::new(this_build())
        .args(["init", "--db"])
        .arg(&file)
        .current_dir(home)
        .env("HOME", home)
        .env("RUST_LOG", "warn")
        .output()
        .expect("ledgerd init");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let migrations = strings(&read_only(&file), "SELECT id FROM sys_core_migrations")
        .into_iter()
        .collect();
    let schema = tables(&file).remove("(schema)").expect("the schema");
    (migrations, schema, coded_items(&file))
}

/// The composition of a role, which a fresh database and an upgraded one must agree on.
fn role_text(v: &Value) -> String {
    let mut a = answer(v);
    if let Some(m) = a.as_object_mut() {
        for k in ["id", "users", "assigned", "version", "sourceAdds"] {
            m.remove(k);
        }
    }
    serde_json::to_string_pretty(&canon(&a)).unwrap()
}

#[test]
#[ignore = "needs the binary of the previous release: OBLIK_UPGRADE_FROM_BIN"]
fn a_base_of_the_previous_release_opens_with_its_data_unchanged() {
    let old = previous();
    let work = tempfile::Builder::new()
        .prefix("oblik-upgrade-")
        .tempdir()
        .unwrap();
    let home = work.path().join("home");
    let data = work.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    let dumps = dumps_dir();
    eprintln!(
        "upgrade: from {} ({}), dumps in {}",
        std::env::var("OBLIK_UPGRADE_FROM_REF").unwrap_or_default(),
        old.display(),
        dumps.display()
    );
    let mut report = Report {
        allow: allowed(),
        failures: Vec::new(),
        allowed: Vec::new(),
    };

    // The previous release: the databases, the scenario, the responses.
    let started = Instant::now();
    let s = Server::start(&old, &data, &home, "previous", &[]);
    let server_password = s.set_server_password();
    let templates: Vec<String> = s
        .ok("infobase.template.list", json!({}))
        .as_array()
        .into_iter()
        .flatten()
        .filter(|t| t["available"] != false)
        .filter_map(|t| t["code"].as_str().map(str::to_string))
        .collect();
    let mut bases = Vec::new();
    let mut probes_of = BTreeMap::new();
    let mut before = BTreeMap::new();
    for t in TEMPLATES {
        assert!(
            templates.iter().any(|x| x == t),
            "the previous release has no template {t}: {templates:?}"
        );
        let base = scenario(&s, &data, t);
        let p = probes(&s, &base);
        let answers = ask(&s, &p);
        write_answers(&dumps, &format!("previous-{t}"), &answers);
        eprintln!(
            "upgrade: {t}: {} probes on the previous release ({:.0?})",
            p.len(),
            started.elapsed()
        );
        probes_of.insert(t.to_string(), p);
        before.insert(t.to_string(), answers);
        bases.push(base);
    }
    s.stop();
    let tables_before: BTreeMap<String, Tables> = files(&data, &bases)
        .into_iter()
        .map(|(n, f)| (n, tables(&f)))
        .collect();
    for (n, t) in &tables_before {
        write_tables(&dumps, &format!("tables-previous-{n}"), t);
    }

    // 1. this build opens the directory: migrations, no refusal, the data kept
    let s = Server::start(&this_build(), &data, &home, "upgrade-1", NO_RECLOSE);
    open_only(&s, &bases);
    s.stop();
    let tables_1: BTreeMap<String, Tables> = files(&data, &bases)
        .into_iter()
        .map(|(n, f)| (n, tables(&f)))
        .collect();
    let (fresh, fresh_schema, fresh_items) = fresh(&home);
    for (n, t) in &tables_1 {
        write_tables(&dumps, &format!("tables-upgraded-{n}"), t);
        for (table, what) in kept(&tables_before[n], t) {
            report.fail(n, &format!("table {table}"), what);
        }
        if n == "catalog" {
            continue;
        }
        let applied: BTreeSet<String> = t["sys_core_migrations"]
            .rows
            .iter()
            .map(|r| r[0].trim_matches('\'').to_string())
            .collect();
        let missing: Vec<&String> = fresh.difference(&applied).collect();
        if !missing.is_empty() {
            report.fail(n, "migrations", format!("not applied: {missing:?}"));
        }
        // What this build seeds is in the upgraded database too: an item added to a seeder that has
        // already run needs a seeder of its own (`Seed::run` runs once per database).
        let file = &bases
            .iter()
            .find(|b| b.template == *n)
            .expect("a base")
            .file;
        for item in fresh_items.difference(&coded_items(file)) {
            report.fail(
                n,
                &format!("seeded item {item}"),
                "a fresh base has it, the upgraded one does not".into(),
            );
        }
        // The schema of an upgraded database is the schema of a fresh one: a migration that was
        // edited after the tag, and that the old database already has, shows here.
        let schema = &t["(schema)"];
        if schema != &fresh_schema {
            let a: BTreeSet<&Vec<String>> = schema.rows.iter().collect();
            let b: BTreeSet<&Vec<String>> = fresh_schema.rows.iter().collect();
            let only_upgraded: Vec<String> = a.difference(&b).map(|r| r.join("")).collect();
            let only_fresh: Vec<String> = b.difference(&a).map(|r| r.join("")).collect();
            report.fail(
                n,
                "schema",
                format!(
                    "differs from a fresh base: only upgraded {only_upgraded:.600?}, only fresh \
                     {only_fresh:.600?}"
                ),
            );
        }
        assert_eq!(
            t["(epoch)"].rows,
            vec![vec![store::FORMAT_EPOCH.to_string()]],
            "{n}: the epoch"
        );
    }

    // 2. Opened again: nothing changes.
    let s = Server::start(&this_build(), &data, &home, "upgrade-2", NO_RECLOSE);
    open_only(&s, &bases);
    s.stop();
    for (n, f) in files(&data, &bases) {
        for what in changed(&tables_1[&n], &tables(&f)) {
            report.fail(&n, "idempotence", what);
        }
    }

    // 3. The users log in with the same passwords; every response is the same.
    let s = Server::start(&this_build(), &data, &home, "upgrade-3", NO_RECLOSE);
    // The server administrator password set by the previous release still works.
    if server_password {
        s.use_server_password();
    } else {
        assert!(
            s.set_server_password(),
            "this build has no server.adminPassword.set"
        );
    }
    let fresh_base = s.call(
        "infobase.create",
        &s.as_server_admin(json!({"name": "Свіжа база", "template": "empty",
               "firstUser": {"name": ADMIN.0, "password": ADMIN.1}})),
    );
    assert!(
        fresh_base.get("error").is_none(),
        "the administrator of the server after the upgrade: {fresh_base:#}"
    );
    let fresh_base = fresh_base["result"].clone();
    s.set_token(fresh_base["token"].as_str());
    let system_roles: BTreeMap<String, String> = s
        .ok("access.role.list", json!({}))
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| r["system"] == true)
        .filter_map(|r| r["code"].as_str().map(str::to_string))
        .map(|code| {
            let v = s.call("access.role.get", &json!({"code": code}));
            (code, role_text(&v))
        })
        .collect();
    assert!(!system_roles.is_empty(), "a fresh base has no system roles");
    for b in &bases {
        let t = b.template.as_str();
        s.set_token(None);
        let wrong = s.call(
            "auth.login",
            &json!({"baseId": b.id, "userId": b.person, "password": "Не-той-пароль-1"}),
        );
        if wrong.get("error").is_none() {
            report.fail(t, "login", "a wrong password is accepted".into());
        }
        let person = s.call(
            "auth.login",
            &json!({"baseId": b.id, "userId": b.person, "password": PERSON.1}),
        );
        match person["result"]["token"].as_str() {
            Some(token) => {
                s.set_token(Some(token));
                let me = s.call("access.effective.get", &json!({}));
                if me.get("error").is_some() {
                    report.fail(t, "login", format!("the person has no rights: {me}"));
                }
                let _ = s.call("auth.logout", &json!({}));
            }
            None => report.fail(t, "login", format!("the person: {person}")),
        }
        let admin = s.ok(
            "auth.login",
            json!({"baseId": b.id, "userId": b.admin, "password": ADMIN.1}),
        );
        s.set_token(admin["token"].as_str());
        let after = ask(&s, &probes_of[t]);
        write_answers(&dumps, &format!("upgraded-{t}"), &after);
        // The closed months that became «потребує перезакриття»: each is judged by its reasons
        // ([`closed_months`]), so its status in the month list and the control's finding about it
        // are not separate differences.
        let became_stale: BTreeSet<String> = stale_months(&after)
            .difference(&stale_months(&before[t]))
            .cloned()
            .collect();
        for (key, (kind, method, v)) in &after {
            let (_, _, w) = &before[t][key];
            if *kind == Kind::Control {
                let was = findings(method, w);
                let new: Vec<String> = findings(method, &without_stale(key, v, &became_stale))
                    .difference(&was)
                    .cloned()
                    .collect();
                if !new.is_empty() {
                    report.fail(t, key, format!("new: {}", new.join("; ")));
                }
            } else if let (Kind::ByCode, Some(was), Some(now)) = (*kind, by_code(w), by_code(v)) {
                let codes: BTreeSet<&String> = was.keys().chain(now.keys()).collect();
                for code in codes {
                    let (x, y) = (was.get(code), now.get(code));
                    if x != y {
                        let empty = String::new();
                        report.fail(
                            t,
                            &format!("{key} {code}"),
                            first_difference(x.unwrap_or(&empty), y.unwrap_or(&empty)),
                        );
                    }
                }
            } else {
                let v = stale_as_before(key, method, w, v, &became_stale);
                let (v, added) = without_new_steps(method, w, &v);
                for (period, by) in added {
                    let check = format!("new steps of an open month {} {period}", org_of(key));
                    report.fail(t, &check, format!("+{by}"));
                }
                let v = &v;
                let (x, y) = (text_of(*kind, w), text_of(*kind, v));
                if x != y {
                    report.fail(t, key, first_difference(&x, &y));
                }
            }
        }
        // Closed months stay current unless a value they read has changed.
        closed_months(&s, b, &before[t], &mut report);
        // The system roles are those of this build.
        for (code, fresh_text) in &system_roles {
            let v = s.call("access.role.get", &json!({"code": code}));
            let text = role_text(&v);
            if &text != fresh_text {
                report.fail(
                    t,
                    &format!("system role {code}"),
                    first_difference(fresh_text, &text),
                );
            }
        }
        eprintln!(
            "upgrade: {t}: {} probes compared ({:.0?})",
            after.len(),
            started.elapsed()
        );
    }
    s.stop();

    for a in &report.allowed {
        eprintln!("upgrade: allowed (upgrade.allow): {a}");
    }
    assert!(
        report.failures.is_empty(),
        "the upgrade changed what it must keep ({} findings; dumps: {}):\n{}",
        report.failures.len(),
        dumps.display(),
        report.failures.join("\n")
    );
    eprintln!(
        "upgrade: ok — {} bases, {} probes ({:.0?})",
        bases.len(),
        probes_of.values().map(Vec::len).sum::<usize>(),
        started.elapsed()
    );
}

// ---------------------------------------------------------------------------------------------
// A demo database with volume: months closed up to the last whole one, and the seeding after the
// upgrade

/// The volume database of the previous release: (template, its cutoff, the cutoff after the
/// upgrade). The testers' 0.15.0 databases are full demo databases with every month closed up to
/// the last whole one, while the story databases of [`TEMPLATES`] close only their story year. So a
/// release that made the closed months «потребує перезакриття» passed the main test by its allowed
/// reasons, while the next month of such a database could not be closed («спершу перезакрийте
/// жовтень 2026»). `SMOKE` means the generators of `FULL` at a tenth of the volume (the debug
/// binary of the gate does not build the image of `FULL`), with the same months and closings.
const VOLUME: (&str, &str, &str) = ("demo_trade", "2026-09-30", "2026-10-31");

/// `period → status` for the months of `org` in the years of `years` (`closing.month.list`).
fn month_statuses(s: &Server, org: &str, years: &[i32]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for y in years {
        let r = s.ok("closing.month.list", json!({"org": org, "year": y}));
        for m in r["months"].as_array().into_iter().flatten() {
            out.insert(str_of(&m["period"]), str_of(&m["status"]));
        }
    }
    out
}

/// The months up to `through` (`YYYY-MM`) that are not closed and current: a calendar month of a
/// demo database is closed (or precedes the start of accounting) once it is whole.
fn not_closed(statuses: &BTreeMap<String, String>, through: &str) -> Vec<String> {
    statuses
        .iter()
        .filter(|(p, st)| p.as_str() <= through && *st != "CLOSED" && *st != "BEFORE_START")
        .map(|(p, st)| format!("{p} {st}"))
        .collect()
}

/// The [`VOLUME`] volume database made by the previous release in its own data directory, with
/// every whole month up to its cutoff closed.
struct VolumeBase {
    /// Keeps the directory while the test runs.
    _work: tempfile::TempDir,
    home: PathBuf,
    data: PathBuf,
    id: String,
    org: String,
    /// The month statuses on the previous release.
    before: BTreeMap<String, String>,
    /// Whether the previous release set the server administrator password.
    server_password: bool,
    started: Instant,
}

/// The years of the months of [`VOLUME`].
const VOLUME_YEARS: [i32; 2] = [2025, 2026];

fn volume_base(prefix: &str) -> VolumeBase {
    let old = previous();
    let work = tempfile::Builder::new().prefix(prefix).tempdir().unwrap();
    let home = work.path().join("home");
    let data = work.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    let started = Instant::now();
    let (template, cutoff, _) = VOLUME;
    let s = Server::start(&old, &data, &home, "previous-volume", &[]);
    let server_password = s.set_server_password();
    let created = s.ok(
        "infobase.create",
        s.as_server_admin(json!({"name": "Оновлення з обсягом", "template": template,
               "volume": "SMOKE", "through": cutoff,
               "firstUser": {"name": ADMIN.0, "password": ADMIN.1}})),
    );
    let id = str_of(&created["id"]);
    s.set_token(created["token"].as_str());
    let mut seeding = created["seeding"].clone();
    while seeding["complete"] != true {
        seeding = s.ok("infobase.demo.extend", json!({"id": id}))["seeding"].clone();
    }
    let org = s.ok("catalog.list", json!({"type": "organization"}))["items"][0]["id"].clone();
    let org = str_of(&org);
    let before = month_statuses(&s, &org, &VOLUME_YEARS);
    let open = not_closed(&before, &cutoff[..7]);
    assert!(
        open.is_empty(),
        "the previous release left months of its volume base not closed: {open:?}"
    );
    s.stop();
    eprintln!(
        "upgrade: {template} with volume to {cutoff} on the previous release ({:.0?})",
        started.elapsed()
    );
    VolumeBase {
        _work: work,
        home,
        data,
        id,
        org,
        before,
        server_password,
        started,
    }
}

impl Server {
    /// Logs in as the administrator of database `id` ([`ADMIN`]).
    fn login_admin(&self, id: &str) {
        let users = self.ok("auth.user.list", json!({"baseId": id}));
        let admin = users["users"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|u| u["name"] == ADMIN.0)
            .map(|u| str_of(&u["id"]))
            .expect("the administrator of the base");
        let login = self.ok(
            "auth.login",
            json!({"baseId": id, "userId": admin, "password": ADMIN.1}),
        );
        self.set_token(login["token"].as_str());
    }

    /// Runs `demo.extend` for the database of the session up to `through`, call after call, until
    /// it is complete; returns `Err` with the error of a call.
    fn extend_to(&self, through: &str) -> Result<(), String> {
        loop {
            let r = self.call(
                "demo.extend",
                &json!({"through": through, "budgetMs": 10_000}),
            );
            if r.get("error").is_some() {
                return Err(r["error"].to_string());
            }
            if r["result"]["complete"] == true {
                return Ok(());
            }
        }
    }
}

#[test]
#[ignore = "needs the binary of the previous release: OBLIK_UPGRADE_FROM_BIN"]
fn a_volume_demo_base_of_the_previous_release_goes_on_after_the_upgrade() {
    let VolumeBase {
        _work,
        home,
        data,
        id,
        org,
        before,
        server_password,
        started,
    } = volume_base("oblik-upgrade-volume-");
    let (template, cutoff, next_cutoff) = VOLUME;
    let years = VOLUME_YEARS;

    // With this build, first collect why months became stale, then continue seeding.
    let s = Server::start(&this_build(), &data, &home, "upgraded-volume", NO_RECLOSE);
    if server_password {
        s.use_server_password();
    }
    s.login_admin(&id);
    let mut report = Report {
        allow: allowed(),
        failures: Vec::new(),
        allowed: Vec::new(),
    };
    let upgraded = month_statuses(&s, &org, &years);
    let stale: Vec<&String> = upgraded
        .iter()
        .filter(|(p, st)| *st == "NEEDS_RECLOSE" && before.get(*p).is_some_and(|b| b != *st))
        .map(|(p, _)| p)
        .collect();
    if !stale.is_empty() {
        let r = s.call_to_end("closing.impact.start", None, &json!({"org": org}));
        assert!(r.get("error").is_none(), "closing.impact.start: {r:#}");
        let r = &r["result"];
        for m in r["months"].as_array().into_iter().flatten() {
            let period = str_of(&m["period"]);
            if stale.contains(&&period) {
                stale_month(template, &period, &m["reasons"], &mut report);
            }
        }
    }
    // The database list offers «Дозаповнити демо-дані» (the seeding is not complete), and the
    // client's loop for it closes those months again. An allowed reason for a stale month never
    // excuses a database whose next month cannot be closed.
    if !stale.is_empty() {
        let list = s.ok("infobase.list", json!({}));
        let seeding = list["bases"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|b| b["id"] == json!(id))
            .map(|b| b["seeding"].clone())
            .unwrap_or_default();
        if seeding["complete"] != false {
            report.failures.push(format!(
                "{template}: the list of the bases does not offer «Дозаповнити демо-дані» for a \
                 base whose closed months need closing again: {seeding}"
            ));
        }
        for _ in 0..200 {
            let r = s.call("infobase.demo.extend", &json!({"id": id}));
            if r.get("error").is_some() {
                report.failures.push(format!(
                    "{template}: «Дозаповнити демо-дані» after the upgrade: {}",
                    r["error"]
                ));
                break;
            }
            if r["result"]["seeding"]["complete"] == true {
                break;
            }
        }
        for m in not_closed(&month_statuses(&s, &org, &years), &cutoff[..7]) {
            report.failures.push(format!(
                "{template}: after «Дозаповнити демо-дані» the month is not closed and \
                 current: {m}"
            ));
        }
    }
    // The next month of the calendar closes.
    if let Err(e) = s.extend_to(next_cutoff) {
        report
            .failures
            .push(format!("{template}: demo.extend after the upgrade: {e}"));
    }
    let after = month_statuses(&s, &org, &years);
    for m in not_closed(&after, &next_cutoff[..7]) {
        report.failures.push(format!(
            "{template}: after demo.extend to {next_cutoff} the month is not closed and \
             current: {m} (stale after the upgrade: {stale:?})"
        ));
    }
    s.stop();
    for a in &report.allowed {
        eprintln!("upgrade: allowed (upgrade.allow): {a}");
    }
    assert!(
        report.failures.is_empty(),
        "the volume base of the previous release ({} findings):\n{}",
        report.failures.len(),
        report.failures.join("\n")
    );
    eprintln!(
        "upgrade: ok — {template} with volume: {} closed months stale after the upgrade, closed \
         again by the seeding to {next_cutoff} ({:.0?})",
        stale.len(),
        started.elapsed()
    );
}

/// How long this build's server may take after starting to upgrade the volume database and close
/// its months again (a debug build in the gate, on a loaded machine).
const AFTER_START: Duration = Duration::from_secs(40 * 60);

/// A document of `ty` on `date` made by the scenario of the changed rules: created (`basedOn` a
/// document, if any), its header fields and tables set, posted.
#[track_caller]
fn post_doc(
    s: &Server,
    org: &str,
    (ty, date): (&str, &str),
    based_on: Option<&str>,
    header: &Value,
    tables: Value,
) -> String {
    let mut params = json!({"type": ty, "org": org, "date": date});
    if let Some(b) = based_on {
        params["basedOn"] = json!(b);
    }
    let mut d = s.ok("doc.new", params);
    for (k, v) in header.as_object().into_iter().flatten() {
        d["header"][k] = v.clone();
    }
    for (k, v) in tables.as_object().into_iter().flatten() {
        d["tables"][k] = v.clone();
    }
    let saved = s.ok("doc.save", json!({"doc": d, "post": true}));
    assert_eq!(saved["status"], "POSTED", "{}: {ty} {saved:#}", s.name);
    str_of(&saved["id"])
}

/// An item of the catalog `ty` made by the scenario.
fn catalog_item(s: &Server, ty: &str, name: &str, data: Value) -> String {
    let saved = s.ok(
        "catalog.save",
        json!({"type": ty, "item": {"name": name, "data": data}}),
    );
    str_of(&saved["id"])
}

/// The value of a line of the VAT return of a month.
fn vat_line(s: &Server, org: &str, period: &str, code: &str) -> f64 {
    let d = s.ok("vat.declaration.get", json!({"org": org, "period": period}));
    let line = d["lines"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|l| l["code"] == code)
        .unwrap_or_else(|| panic!("{}: no line {code}: {d:#}", s.name));
    match &line["vat"] {
        Value::String(t) => t.parse().unwrap(),
        v => v.as_f64().unwrap_or_default(),
    }
}

/// A closed month keeps the rule it was closed by (`engine::rule_start`): the supplier lowered the
/// price, the adjustment is not registered, and the previous release closes the month, with line 15
/// for such a decrease or without it (its version tells). This build leaves the month as it was
/// closed: its entries and its return do not change, a payment of the same contract in the next
/// month is posted, and line 15 is booked in that month.
#[test]
#[ignore = "needs the binary of the previous release: OBLIK_UPGRADE_FROM_BIN"]
fn a_month_closed_by_the_previous_release_keeps_its_rule_and_does_not_stop_the_next_one() {
    let old = previous();
    let work = tempfile::Builder::new()
        .prefix("oblik-upgrade-rules-")
        .tempdir()
        .unwrap();
    let home = work.path().join("home");
    let data = work.path().join("data");
    std::fs::create_dir_all(&home).unwrap();
    let s = Server::start(&old, &data, &home, "previous-rules", &[]);
    let server_password = s.set_server_password();
    let created = s.ok(
        "infobase.create",
        s.as_server_admin(json!({"name": "Змінені правила", "template": "empty",
               "firstUser": {"name": ADMIN.0, "password": ADMIN.1}})),
    );
    let id = str_of(&created["id"]);
    s.set_token(created["token"].as_str());
    let org = catalog_item(
        &s,
        "organization",
        "ТОВ «Оновлення»",
        json!({"kind": "LEGAL", "edrpou": "12345678", "ipn": "123456789012", "vatPayer": true,
               "taxSystem": "GENERAL", "accountingStartDate": "2026-01-01"}),
    );
    let supplier = catalog_item(
        &s,
        "counterparty",
        "ТОВ «Постачальник»",
        json!({"kind": "LEGAL", "edrpou": "42000008", "ipn": "420000080001", "vatPayer": true}),
    );
    let contract = catalog_item(
        &s,
        "contract",
        "Договір постачання №1",
        json!({"counterparty": supplier, "kind": "PURCHASE", "vatMode": "EXCLUDED", "org": org}),
    );
    let bank = catalog_item(
        &s,
        "bank_account",
        "Поточний рахунок",
        json!({"org": org, "iban": "UA933000010000026001000000001", "kind": "CURRENT"}),
    );
    let warehouse = catalog_item(
        &s,
        "warehouse",
        "Основний склад",
        json!({"kind": "WHOLESALE"}),
    );
    let pieces = first_item(&s, "unit", |i| i["code"] == "pcs");
    let sugar = catalog_item(
        &s,
        "item",
        "Цукор",
        json!({"kind": "GOODS", "unit": pieces, "vatRate": "20", "uktzed": "1701"}),
    );
    // the money of the payment of April
    post_doc(
        &s,
        &org,
        ("cash.bank_receipt", "2026-01-15"),
        None,
        &json!({"bankAccount": bank, "operation": "OTHER", "corrAccount": "401",
                "amount": "20000"}),
        json!({}),
    );
    let receipt = post_doc(
        &s,
        &org,
        ("trade.purchase_receipt", "2026-03-10"),
        None,
        &json!({"counterparty": supplier, "contract": contract, "warehouse": warehouse,
                "vatMode": "EXCLUDED"}),
        json!({"goods": [{"item": sugar, "qty": "100", "price": "100"}]}),
    );
    post_doc(
        &s,
        &org,
        ("vat.incoming_tax_invoice", "2026-03-10"),
        Some(&receipt),
        &json!({"supplierNumber": "41", "registrationDate": "2026-03-10"}),
        json!({}),
    );
    let adjustment = post_doc(
        &s,
        &org,
        ("trade.purchase_adjustment", "2026-03-25"),
        Some(&receipt),
        &json!({"kind": "PRICE_DECREASE", "supplierNumber": "ДУ-1", "supplierDate": "2026-03-25"}),
        json!({"goods": [{"item": sugar, "qty": "100", "newPrice": "90"}]}),
    );
    for period in ["2026-01", "2026-02", "2026-03"] {
        let r = s.ok(
            "closing.month.close",
            json!({"org": org, "period": period, "lock": true}),
        );
        assert_eq!(r["closed"], true, "previous: {period}: {r:#}");
    }
    let entries = |s: &Server| s.ok("doc.movements.get", json!({"id": adjustment}))["gl"].clone();
    let (entries_before, line_before) = (entries(&s), vat_line(&s, &org, "2026-03", "15"));
    // The decrease of March: 100 × (100 − 90) = 1 000,00, VAT 200,00.
    let release = release_of(&old);
    let booked = if release < (0, 24, 0) { 0.0 } else { -200.0 };
    assert_eq!(line_before, booked, "line 15 of March of {release:?}");
    s.stop();

    let s = Server::start(&this_build(), &data, &home, "upgraded-rules", &[]);
    if server_password {
        s.use_server_password();
    }
    s.login_admin(&id);
    assert_eq!(entries(&s), entries_before, "the entries of March changed");
    // The payment of April runs the calculators of the contract from its first month.
    post_doc(
        &s,
        &org,
        ("cash.bank_payment", "2026-04-10"),
        None,
        &json!({"bankAccount": bank, "operation": "SUPPLIER_PAYMENT", "counterparty": supplier,
                "contract": contract, "amount": "10800"}),
        json!({}),
    );
    // The rule acts from April: −500,00, VAT −100,00 without a registered adjustment.
    post_doc(
        &s,
        &org,
        ("trade.purchase_adjustment", "2026-04-20"),
        Some(&receipt),
        &json!({"kind": "PRICE_DECREASE", "supplierNumber": "ДУ-2", "supplierDate": "2026-04-20"}),
        json!({"goods": [{"item": sugar, "qty": "100", "newPrice": "85"}]}),
    );
    assert_eq!(entries(&s), entries_before, "the entries of March changed");
    assert_eq!(vat_line(&s, &org, "2026-03", "15"), booked);
    assert_eq!(vat_line(&s, &org, "2026-04", "15"), -100.0);
    let march = month_statuses(&s, &org, &[2026])
        .remove("2026-03")
        .unwrap_or_default();
    assert_eq!(march, "CLOSED", "March is not closed after the upgrade");
    s.stop();
}

/// The test stand after an upgrade (accountants do not notice that the databases are upgraded):
/// this build's `ledgerd serve --data-dir`, with `OBLIK_RECLOSE_AFTER_UPDATE=1`, starts on the
/// previous release's data directory. **Without any client call** (only `GET /health` is polled
/// until `upgrade.running` is `false`), the database is upgraded and its closed months that became
/// «потребує перезакриття» are closed again: every whole month up to the cutoff is «Закритий», the
/// database list does not offer «Дозаповнити демо-дані», the server journal records both, and the
/// next calendar month (October 2026) closes. If the previous release's database is already current
/// for this build ([`current_for_this_build`]: it stores the revision of this build), the server
/// must leave it as it is (no upgrade, no re-closing, nothing in the journal), and
/// everything else still holds.
#[test]
#[ignore = "needs the binary of the previous release: OBLIK_UPGRADE_FROM_BIN"]
fn a_volume_base_is_closed_again_by_the_server_after_its_start() {
    let VolumeBase {
        _work,
        home,
        data,
        id,
        org,
        before,
        server_password,
        started,
    } = volume_base("oblik-upgrade-stand-");
    let (template, cutoff, next_cutoff) = VOLUME;
    let mut failures: Vec<String> = Vec::new();
    // Decided from the files, not by asking the server, before this build's server touches the
    // database: a database that stores the revision of this build is current, so the server has
    // nothing to upgrade and nothing to close again.
    let probe = _work.path().join("probe");
    std::fs::create_dir_all(&probe).unwrap();
    let current = current_for_this_build(&data.join("bases").join(&id).join("oblik.db"), &probe);

    let s = Server::serve(
        &this_build(),
        &data,
        &home,
        "stand",
        &[("OBLIK_RECLOSE_AFTER_UPDATE", "1")],
    );
    let after_start = Instant::now();
    let upgrade = s.wait_upgrades(AFTER_START);
    let waited = after_start.elapsed();
    let state = upgrade["bases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["id"] == json!(id))
        .map(|b| str_of(&b["state"]))
        .unwrap_or_default();
    if current {
        if !state.is_empty() {
            failures.push(format!(
                "{template}: the base of the previous release is current for this build, yet \
                 the server upgraded it after its start: {upgrade}"
            ));
        }
    } else if state != "DONE" {
        failures.push(format!(
            "{template}: after the start the base is not done: {upgrade}"
        ));
    }
    eprintln!("upgrade: the stand is done after its start ({waited:.0?}): {upgrade}");

    // The database list gives the state of the database and of its seeding.
    let list = s.ok("infobase.list", json!({}));
    let base = list["bases"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|b| b["id"] == json!(id))
        .cloned()
        .unwrap_or_default();
    let reclosed = base["upgrade"]["reclosed"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    if base["upgrade"]["left"]
        .as_array()
        .is_some_and(|l| !l.is_empty())
    {
        failures.push(format!(
            "{template}: the server left months that need a re-closing: {}",
            base["upgrade"]
        ));
    }
    if base["seeding"]["complete"] != true {
        failures.push(format!(
            "{template}: the list of the bases offers «Дозаповнити демо-дані» after the server \
             closed the months again: {}",
            base["seeding"]
        ));
    }
    // Every whole month is closed and current.
    s.login_admin(&id);
    let after = month_statuses(&s, &org, &VOLUME_YEARS);
    for m in not_closed(&after, &cutoff[..7]) {
        failures.push(format!(
            "{template}: after the start of the server the month is not closed and current: {m}"
        ));
    }
    let changed: Vec<&String> = after
        .iter()
        .filter(|(p, st)| before.get(*p).is_some_and(|b| b != *st))
        .map(|(p, _)| p)
        .collect();
    if !changed.is_empty() {
        failures.push(format!(
            "{template}: the statuses of the months differ from the previous release: {changed:?}"
        ));
    }
    // The server journal records the upgrade and the re-closing.
    if server_password {
        s.use_server_password();
        let journal = s.call("server.journal.list", &s.as_server_admin(json!({})));
        let actions: Vec<String> = journal["result"]["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["baseId"] == json!(id))
            .map(|r| str_of(&r["action"]))
            .collect();
        // The upgrade is recorded if the database was not current, and the re-closing if the server
        // closed months again: a release whose new migration changes no value that a closed month
        // read (engine_e8_006 removes a key nobody reads) upgrades the database and leaves every
        // month closed and current, with nothing to close again.
        for (a, wanted) in [("BASE_UPGRADED", !current), ("BASE_RECLOSED", reclosed > 0)] {
            let has = actions.iter().any(|x| x == a);
            if current && has {
                failures.push(format!(
                    "{template}: the base is current for this build, yet the journal of the \
                     server has {a}: {journal:.600}"
                ));
            } else if wanted && !has {
                failures.push(format!(
                    "{template}: the journal of the server has no {a}: {journal:.600}"
                ));
            } else if !wanted && has {
                failures.push(format!(
                    "{template}: the server closed no month again, yet its journal has {a}: \
                     {journal:.600}"
                ));
            }
        }
    }
    // The next month of the calendar closes.
    if let Err(e) = s.extend_to(next_cutoff) {
        failures.push(format!("{template}: demo.extend after the start: {e}"));
    }
    for m in not_closed(&month_statuses(&s, &org, &VOLUME_YEARS), &next_cutoff[..7]) {
        failures.push(format!(
            "{template}: after demo.extend to {next_cutoff} the month is not closed and \
             current: {m}"
        ));
    }
    s.stop();
    assert!(
        failures.is_empty(),
        "the stand after the upgrade ({} findings):\n{}",
        failures.len(),
        failures.join("\n")
    );
    if current {
        eprintln!(
            "upgrade: ok — {template} with volume: the base of the previous release is current \
             for this build, the server left it as it is ({waited:.0?}), October closed ({:.0?})",
            started.elapsed()
        );
    } else {
        eprintln!(
            "upgrade: ok — {template} with volume: the server closed {reclosed} months again \
             after its start without a call of a client ({waited:.0?}), October closed ({:.0?})",
            started.elapsed()
        );
    }
}

/// Whether the database at `file` (of the previous release) is current for this build: the revision
/// it stores is the one a fresh database of this build stores (`ledgerd init` in `dir`). Matches
/// `App::is_current`, but reads the files: it shows whether this build's server would upgrade the
/// database after starting. The build is part of the revision, so a database of another release is
/// not current even when this one brings no new migration.
fn current_for_this_build(file: &Path, dir: &Path) -> bool {
    let fresh = dir.join("fresh.db");
    let out = Command::new(this_build())
        .args(["init", "--db"])
        .arg(&fresh)
        .current_dir(dir)
        .env("HOME", dir)
        .env("RUST_LOG", "warn")
        .output()
        .expect("ledgerd init");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let (new, old) = (read_only(&fresh), read_only(file));
    let revision = |db: &rusqlite::Connection| {
        strings(
            db,
            "SELECT value FROM sys_core_base_meta WHERE key = 'revision'",
        )
    };
    let fresh = revision(&new);
    assert_eq!(fresh.len(), 1, "a fresh database stores its revision");
    fresh == revision(&old)
}

// ---------------------------------------------------------------------------------------------
// The comparisons themselves (no binary needed): a change is seen, an allowed one is not

fn table(cols: &[&str], rows: &[&[&str]]) -> Table {
    let mut rows: Vec<Vec<String>> = rows
        .iter()
        .map(|r| r.iter().map(|c| (*c).to_string()).collect())
        .collect();
    rows.sort();
    Table {
        cols: cols.iter().map(|c| (*c).to_string()).collect(),
        rows,
    }
}

#[test]
fn the_tables_check_sees_a_changed_or_gone_row_and_lets_new_rows_and_columns_be() {
    let before: Tables = [
        (
            "led_core_gl_entries".to_string(),
            table(
                &["id", "amount"],
                &[&["'a'", "'10.00'"], &["'b'", "'20.00'"]],
            ),
        ),
        (
            "pri_core_users".to_string(),
            table(&["id", "password_hash"], &[&["'u'", "'h1'"]]),
        ),
        (
            "pri_core_access_roles".to_string(),
            table(
                &["id", "code", "system"],
                &[&["'r1'", "'chief'", "1"], &["'r2'", "'copy'", "0"]],
            ),
        ),
        (
            "pri_core_access_role_grants".to_string(),
            table(
                &["role_id", "permission"],
                &[&["'r1'", "'doc.post'"], &["'r2'", "'doc.post'"]],
            ),
        ),
    ]
    .into_iter()
    .collect();
    // A new column, a new row, the system role synchronized: kept.
    let mut after = before.clone();
    after.insert(
        "led_core_gl_entries".into(),
        table(
            &["id", "amount", "note"],
            &[
                &["'a'", "'10.00'", "NULL"],
                &["'b'", "'20.00'", "NULL"],
                &["'c'", "'5.00'", "NULL"],
            ],
        ),
    );
    after.insert(
        "pri_core_access_roles".into(),
        table(
            &["id", "code", "system"],
            &[&["'r1'", "'chief_v2'", "1"], &["'r2'", "'copy'", "0"]],
        ),
    );
    after.insert(
        "pri_core_access_role_grants".into(),
        table(&["role_id", "permission"], &[&["'r2'", "'doc.post'"]]),
    );
    assert_eq!(kept(&before, &after), Vec::<(String, String)>::new());
    // An entry changed, a password lost, the role copy lost a permission, a column gone.
    let mut broken = after.clone();
    broken.insert(
        "led_core_gl_entries".into(),
        table(
            &["id", "amount"],
            &[&["'a'", "'10.00'"], &["'b'", "'20.01'"]],
        ),
    );
    broken.insert(
        "pri_core_users".into(),
        table(&["id", "password_hash"], &[&["'u'", "NULL"]]),
    );
    broken.insert(
        "pri_core_access_role_grants".into(),
        table(&["role_id", "permission"], &[&["'r1'", "'doc.post'"]]),
    );
    let tables: Vec<String> = kept(&before, &broken).into_iter().map(|(t, _)| t).collect();
    assert_eq!(
        tables,
        [
            "led_core_gl_entries",
            "pri_core_access_role_grants",
            "pri_core_users"
        ]
    );
    broken.insert("pri_core_users".into(), table(&["id"], &[&["'u'"]]));
    let gone = kept(&before, &broken);
    assert!(
        gone.iter()
            .any(|(t, w)| t == "pri_core_users" && w.contains("password_hash")),
        "{gone:?}"
    );
    // The catalog records the database's migration: rewriting it is by design, and the rest of the
    // row must be kept.
    let cat = |m: &str, name: &str| -> Tables {
        [(
            "pri_server_bases".to_string(),
            table(&["id", "name", "schema_version"], &[&["'b'", name, m]]),
        )]
        .into_iter()
        .collect()
    };
    let old = cat("'engine_e8_001'", "'Торгівля'");
    assert!(kept(&old, &cat("'engine_e8_002'", "'Торгівля'")).is_empty());
    assert_eq!(kept(&old, &cat("'engine_e8_002'", "'Інша'")).len(), 1);
    // idempotence: any difference at all
    assert!(changed(&after, &after).is_empty());
    assert_eq!(changed(&before, &after).len(), 3);
}

#[test]
fn the_control_sees_only_new_findings_and_the_answers_ignore_the_order_of_keys() {
    let was = json!({"result": {"ok": true, "violations": [], "findings": [
        {"rule": "engine.x", "outcome": "WARN", "document": "d1", "message": "m"}]}});
    let same = json!({"result": {"ok": true, "violations": [], "findings": [
        {"message": "m", "document": "d1", "outcome": "WARN", "rule": "engine.x", "label": "L"}]}});
    let more = json!({"result": {"ok": false, "violations": [
        {"rule": "engine.y", "outcome": "BUG", "document": "d2", "message": "n"}], "findings": []}});
    let m = "integrity.start";
    assert!(
        findings(m, &same)
            .difference(&findings(m, &was))
            .next()
            .is_none()
    );
    assert_eq!(findings(m, &more).difference(&findings(m, &was)).count(), 1);
    let repost =
        json!({"result": {"ok": false, "differences": [{"recorder": "d3"}], "errors": []}});
    let clean = json!({"result": {"ok": true, "differences": [], "errors": []}});
    let m = "integrity.repost.start";
    assert_eq!(
        findings(m, &repost)
            .difference(&findings(m, &clean))
            .count(),
        1
    );
    assert_eq!(
        text_of(
            Kind::Same,
            &json!({"result": {"b": 1, "a": [{"y": 2, "x": 1}]}})
        ),
        text_of(
            Kind::Same,
            &json!({"result": {"a": [{"x": 1, "y": 2}], "b": 1}})
        )
    );
    assert_ne!(
        text_of(Kind::Same, &json!({"result": {"a": [1, 2]}})),
        text_of(Kind::Same, &json!({"result": {"a": [2, 1]}}))
    );
    // The print: the bytes of the PDF, not their encoding of a moment.
    let pdf = |b: &str| json!({"result": {"fileName": "f.pdf", "pages": 1, "base64": b}});
    assert_ne!(
        text_of(Kind::Print, &pdf("QUJD")),
        text_of(Kind::Print, &pdf("QUJE"))
    );
}

#[test]
fn an_allowed_difference_needs_its_reason_and_matches_by_prefix() {
    // The lines of upgrade.allow parse (each has its reason).
    assert!(allowed().iter().all(|p| !p.is_empty()));
    let mut r = Report {
        allow: vec!["report.run trial_balance".into()],
        failures: Vec::new(),
        allowed: Vec::new(),
    };
    r.fail("demo_trade", "report.run trial_balance org1", "x".into());
    r.fail("demo_trade", "report.run general_ledger org1", "y".into());
    assert_eq!(r.allowed.len(), 1);
    assert_eq!(
        r.failures,
        ["demo_trade: report.run general_ledger org1: y"]
    );
}

/// A month of the calendar up to the cutoff that is not closed and current is named; a
/// month before the start of accounting and a later one are not.
#[test]
fn a_month_of_the_calendar_not_closed_after_the_seeding_is_named() {
    let statuses: BTreeMap<String, String> = [
        ("2025-12", "BEFORE_START"),
        ("2026-01", "CLOSED"),
        ("2026-02", "NEEDS_RECLOSE"),
        ("2026-03", "OPEN"),
        ("2026-04", "OPEN"),
    ]
    .into_iter()
    .map(|(p, s)| (p.to_string(), s.to_string()))
    .collect();
    assert_eq!(
        not_closed(&statuses, "2026-03"),
        ["2026-02 NEEDS_RECLOSE", "2026-03 OPEN"]
    );
    assert!(not_closed(&statuses, "2026-01").is_empty());
}

/// A closed month that became stale is reported by its reasons. A norm is allowed by its line in
/// `upgrade.allow`, but a reason with the same value before and after never is, and a month already
/// stale in the previous release is not the upgrade's doing.
#[test]
fn a_stale_closed_month_is_named_by_its_reasons_and_the_same_value_is_never_allowed() {
    let mut report = Report {
        allow: vec!["stale norm vat.tax_credit_days".into()],
        failures: Vec::new(),
        allowed: Vec::new(),
    };
    let norm = |code: &str, before: Value, after: Value| {
        json!({"kind": "NORM", "norm": code, "from": "2015-01-01", "before": before,
               "after": after, "text": format!("Змінилося значення норми «{code}»")})
    };
    stale_month(
        "demo_trade",
        "2025-03",
        &json!([
            norm("vat.tax_credit_days", json!("365"), json!("180")),
            norm("vat.reg_max_days", json!("1095"), Value::Null),
            norm("vat.tax_credit_days", json!("365"), json!("365")),
            {"kind": "STEP", "norm": null, "cause": {"step": "fop.new_step"},
             "text": "Оновлення програми додало крок закриття «Новий крок»"},
            {"kind": "INPUTS", "norm": null, "text": "Змінилися дані місяця після закриття"},
        ]),
        &mut report,
    );
    assert_eq!(report.allowed.len(), 1, "{:?}", report.allowed);
    assert!(report.allowed[0].starts_with("demo_trade: stale norm vat.tax_credit_days 2025-03"));
    let failed: Vec<&str> = report
        .failures
        .iter()
        .map(|f| f.split(':').take(2).collect::<Vec<_>>()[1].trim())
        .collect();
    assert_eq!(
        failed,
        [
            "stale norm vat.reg_max_days 2025-03",
            "stale norm vat.tax_credit_days 2025-03",
            "stale step fop.new_step 2025-03",
            "stale inputs 2025-03"
        ],
        "{:#?}",
        report.failures
    );
    assert!(report.failures[1].contains("defect of the stamp"));

    let answers: Answers = [(
        "closing.month.list org1 2025".to_string(),
        (
            Kind::Same,
            "closing.month.list".to_string(),
            json!({"result": {"months": [
                {"period": "2025-01", "status": "CLOSED"},
                {"period": "2025-02", "status": "NEEDS_RECLOSE"}
            ]}}),
        ),
    )]
    .into_iter()
    .collect();
    assert_eq!(
        stale_months(&answers),
        ["org1 2025-02".to_string()].into_iter().collect()
    );
}

/// The allow-list names the differences themselves, not whole methods: a changed built-in norm
/// version by its code, a line by the database it names, and a print form by its form and document
/// type. A closed month that became stale is judged by its reasons only, not a second time through
/// the month list and the integrity check.
#[test]
fn the_allowed_differences_are_named_narrowly() {
    // The built-in versions of the norms: by the code.
    let versions = |to: &str| -> Tables {
        [(
            "pri_core_norm_versions".to_string(),
            table(
                &["code", "valid_from", "valid_to"],
                &[
                    &["'payroll.indexation_reset_month'", "'2024-01-01'", to],
                    &["'min_wage'", "'2026-01-01'", "NULL"],
                ],
            ),
        )]
        .into_iter()
        .collect()
    };
    let named: Vec<String> = kept(&versions("NULL"), &versions("'2024-12-31'"))
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    assert_eq!(
        named,
        ["pri_core_norm_versions payroll.indexation_reset_month"]
    );

    // A line that names a database allows only that database.
    let mut r = Report {
        allow: vec!["demo_trade: print.document org1 generic_document vat.tax_adjustment".into()],
        failures: Vec::new(),
        allowed: Vec::new(),
    };
    let check = "print.document org1 generic_document vat.tax_adjustment 2025-05-15 РК-000001";
    r.fail("demo_trade", check, "x".into());
    r.fail("demo_production", check, "y".into());
    r.fail(
        "demo_trade",
        "print.document org1 generic_document trade.sales_invoice 2025-05-15 РН-000001",
        "z".into(),
    );
    assert_eq!(r.allowed.len(), 1, "{:?}", r.allowed);
    assert_eq!(r.failures.len(), 2, "{:?}", r.failures);

    // For a month that became stale, its status in the list and its finding in the integrity check
    // are explained by its reasons. Any other change of the list, or a finding for another month,
    // is still caught.
    let became: BTreeSet<String> = ["org1 2025-04".to_string()].into_iter().collect();
    let list = |april: &str, may: &str| {
        json!({"result": {"months": [
            {"period": "2025-04", "status": april},
            {"period": "2025-05", "status": may}
        ]}})
    };
    let key = "closing.month.list org1 2025";
    let m = "closing.month.list";
    let was = list("CLOSED", "CLOSED");
    let masked = stale_as_before(key, m, &was, &list("NEEDS_RECLOSE", "CLOSED"), &became);
    assert_eq!(text_of(Kind::Same, &masked), text_of(Kind::Same, &was));
    let masked = stale_as_before(key, m, &was, &list("NEEDS_RECLOSE", "OPEN"), &became);
    assert_ne!(text_of(Kind::Same, &masked), text_of(Kind::Same, &was));
    // The fields the status brings: the note, the actions of the month and of the year, the counts.
    let year = |april: Value, closed: i64, stale: i64, action: Value, steps: i64| {
        json!({"result": {
            "counts": {"closed": closed, "needsReclose": stale, "open": 1},
            "availableActions": [action],
            "months": [april, {"period": "2025-05", "status": "OPEN",
                               "summary": {"steps": steps, "pending": steps, "errors": 0}}]}})
    };
    let was = year(
        json!({"period": "2025-04", "status": "CLOSED", "availableActions": ["reopen"]}),
        1,
        0,
        json!({"id": "closeYear", "enabled": true}),
        42,
    );
    let stale = |closed: i64, reason: &str, steps: i64| {
        year(
            json!({"period": "2025-04", "status": "NEEDS_RECLOSE",
                   "availableActions": ["close"], "note": {"short": "Змінилося закриття"}}),
            closed,
            1,
            json!({"id": "closeYear", "enabled": false, "reason": reason}),
            steps,
        )
    };
    let by_april = "Квітень 2025 потребує перезакриття";
    let text = |v: &Value| text_of(Kind::Same, v);
    let masked = |now: &Value| stale_as_before(key, m, &was, now, &became);
    assert_eq!(text(&masked(&stale(0, by_april, 42))), text(&was));
    // another count, another reason of the year: a difference
    assert_ne!(text(&masked(&stale(1, by_april, 42))), text(&was));
    assert_ne!(text(&masked(&stale(0, "Немає прав", 42))), text(&was));
    // a step the release added to an open month: a check of its own; other counts stay
    let (now, added) = without_new_steps(m, &was, &masked(&stale(0, by_april, 43)));
    assert_eq!(text(&now), text(&was));
    assert_eq!(added, [("2025-05".to_string(), 1)]);
    // … and the step itself, when the months are asked with their steps
    let steps = |codes: &[(&str, &str)], n: i64| {
        let list: Vec<Value> = codes
            .iter()
            .map(|(code, status)| json!({"code": code, "status": status}))
            .collect();
        json!({"result": {"months": [{"period": "2025-05", "status": "OPEN", "steps": list,
                                      "summary": {"steps": n, "pending": n}}]}})
    };
    let one = steps(&[("a", "PENDING")], 1);
    let (now, _) = without_new_steps(m, &one, &steps(&[("a", "PENDING"), ("b", "PENDING")], 2));
    assert_eq!(text(&now), text(&one));
    let (now, _) = without_new_steps(m, &one, &steps(&[("a", "PENDING"), ("b", "DONE")], 2));
    assert_ne!(text(&now), text(&one));
    let mut other = was.clone();
    other["result"]["months"][1]["summary"]["steps"] = json!(43);
    let (now, added) = without_new_steps(m, &was, &other);
    assert_eq!(added, []);
    assert_ne!(text(&now), text(&was));
    let control = |periods: &[&str]| {
        let v: Vec<Value> = periods
            .iter()
            .map(|p| {
                json!({"code": "engine.closed_month_is_current", "details": {"period": p},
                       "message": format!("{p} потребує перезакриття")})
            })
            .collect();
        json!({"result": {"ok": v.is_empty(), "violations": v, "findings": []}})
    };
    let m = "integrity.start";
    let clean = control(&[]);
    let new = |now: &Value| {
        findings(m, &without_stale("integrity.start org1", now, &became))
            .difference(&findings(m, &clean))
            .count()
    };
    assert_eq!(new(&control(&["2025-04"])), 0);
    assert_eq!(new(&control(&["2025-04", "2025-05"])), 1);
    assert_eq!(
        findings(
            m,
            &without_stale("integrity.start org2", &control(&["2025-04"]), &became)
        )
        .difference(&findings(m, &clean))
        .count(),
        1,
        "the month of another organization"
    );
}
