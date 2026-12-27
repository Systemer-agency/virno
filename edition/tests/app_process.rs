//! Tests the real `ledgerd app` process: a posted document is still there after a graceful stop and
//! after the process is killed; the single-instance lock sends a second start to the running one
//! (and tells a desktop client so in a JSON line); `--exit-with-stdin` stops the server when its
//! client exits; the log gets a line per start; the loopback is «this computer» only with the
//! access token of the local clients that the JSON line gives (`server::local_token`); the support
//! desk of `ledgerd serve` (`edition_support`) is on only with its variables and signs only a person.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::as_conversions,
    clippy::wildcard_enum_match_arm,
    clippy::string_slice,
    clippy::let_underscore_must_use,
    reason = "test code: a failed step stops the test with its message; the rules guard \
              the production code"
)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

struct Server {
    /// The login session of the app mode (every request except the login screen needs one);
    /// obtained on the first 1007.
    token: std::cell::RefCell<Option<String>>,
    /// The local clients' access token from the `listening` line (`None` for `serve`, or for a
    /// request sent as another process of the machine would send it).
    local: Option<String>,
    child: Child,
    port: u16,
}

/// The server administrator password of the started servers, supplied the way a container supplies
/// it.
const ADMIN_PASSWORD: &str = "пароль-адміністратора-сервера";
/// The password of the users the tests create: a login always requires one.
const PASSWORD: &str = "пароль-тестувальника";

fn ledgerd() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ledgerd"));
    cmd.env("OBLIK_NO_BROWSER", "1")
        .env("OBLIK_SERVER_ADMIN_PASSWORD", ADMIN_PASSWORD)
        .env("RUST_LOG", "info")
        .env_remove("OBLIK_DATA_DIR")
        .env_remove("OBLIK_PORT")
        // No real bug reports from test runs.
        .env_remove("OBLIK_BUG_ISSUES_TOKEN")
        .env_remove("OBLIK_BUG_FILES_TOKEN")
        .env("OBLIK_BUG_API_URL", "http://127.0.0.1:9");
    cmd
}

/// Starts `ledgerd app` on a free port and waits for its `listening` line.
fn start(dir: &Path) -> Server {
    start_with(dir, &[], Stdio::null())
}

/// [`start`] with extra arguments and the given stdin.
fn start_with(dir: &Path, extra: &[&str], stdin: Stdio) -> Server {
    start_command(ledgerd(), dir, extra, stdin)
}

/// `ledgerd app` of `cmd` (its environment) on `dir`.
fn start_command(mut cmd: Command, dir: &Path, extra: &[&str], stdin: Stdio) -> Server {
    cmd.args(["app", "--no-browser", "--port", "0", "--data-dir"])
        .arg(dir)
        .args(extra)
        .stdin(stdin);
    listening(cmd)
}

/// Spawns `cmd` (a `ledgerd app` with its arguments) and waits for its `listening` line.
fn listening(mut cmd: Command) -> Server {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("ledgerd starts");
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
    let (url, local) = rx
        .recv_timeout(Duration::from_secs(120))
        .expect("ledgerd prints the listening line");
    let port = url
        .trim_end_matches('/')
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .expect("port in the url");
    Server {
        child,
        port,
        token: std::cell::RefCell::new(None),
        local: Some(
            local.expect("the listening line carries the access token of the local clients"),
        ),
    }
}

impl Server {
    fn send(&self, method: &str, params: &Value) -> Value {
        let body =
            json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).expect("connect");
        s.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
        let mut auth = match self.token.borrow().as_ref() {
            Some(t) => format!("Authorization: Bearer {t}\r\n"),
            None => String::new(),
        };
        if let Some(t) = &self.local {
            auth.push_str(&format!("X-Oblik-Local-Token: {t}\r\n"));
        }
        write!(
            s,
            "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\n{auth}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.port,
            body.len()
        )
        .unwrap();
        let mut resp = String::new();
        s.read_to_string(&mut resp).unwrap();
        let (_, body) = resp.split_once("\r\n\r\n").expect("http response");
        serde_json::from_str(body).expect("json body")
    }

    /// Logs into the database logged into (or created) last, `lastBase` of `auth.status.get`: as a
    /// newly created first user if the database has no users, otherwise as the first user in the
    /// list (every user of these tests has [`PASSWORD`]).
    fn login(&self) {
        let status = self.send("auth.status.get", &json!({}));
        let base = status["result"]["lastBase"]
            .as_str()
            .expect("a base")
            .to_string();
        let users = self.send("auth.user.list", &json!({"baseId": base}));
        let r = if users["result"]["needsFirstUser"] == true {
            self.send(
                "auth.firstUser.create",
                &json!({"serverPassword": ADMIN_PASSWORD, "baseId": base, "name": "Тестувальник", "password": PASSWORD}),
            )
        } else {
            let user = users["result"]["users"][0]["id"].clone();
            self.send(
                "auth.login",
                &json!({"baseId": base, "userId": user, "password": PASSWORD}),
            )
        };
        *self.token.borrow_mut() = r["result"]["token"].as_str().map(str::to_string);
        assert!(self.token.borrow().is_some(), "login: {r:#}");
    }

    fn rpc(&self, method: &str, params: Value) -> Value {
        let mut v = self.send(method, &params);
        if v["error"]["code"] == 1007 {
            self.login();
            v = self.send(method, &params);
        }
        assert!(v.get("error").is_none(), "{method}: {v:#}");
        if let Some(t) = v["result"]["token"].as_str() {
            *self.token.borrow_mut() = Some(t.to_string());
        }
        v["result"].clone()
    }

    /// `server.shutdown` and the exit code of the process.
    fn shutdown(mut self) {
        self.rpc("server.shutdown", json!({}));
        let status = wait(&mut self.child, Duration::from_secs(60));
        assert!(status.success(), "graceful exit: {status:?}");
    }

    /// kill -9: no checkpoint and no unlock; the OS releases the lock.
    fn kill(mut self) {
        self.child.kill().unwrap();
        let _ = self.child.wait();
    }
}

fn wait(child: &mut Child, timeout: Duration) -> std::process::ExitStatus {
    let until = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        assert!(Instant::now() < until, "ledgerd did not stop in time");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn data_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("oblik-process-")
        .tempdir()
        .unwrap()
}

#[test]
fn a_posted_document_survives_a_stop_and_a_kill() {
    let dir = data_dir();
    let s = start(dir.path());
    let id = s.rpc(
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": "Тест збереження", "template": "empty"}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let org = s.rpc(
        "catalog.save",
        json!({"type": "organization", "item": {"name": "ТОВ «Збереження»", "data": {
            "edrpou": "00032106", "vatPayer": false, "taxSystem": "GENERAL"}}}),
    )["id"]
        .clone();
    // The provision 471 names its part, the vacation pay (`engine.entry_required_subconto`).
    let salary = s.rpc(
        "catalog.list",
        json!({"type": "expense_item", "limit": 500}),
    )["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["code"] == "salary")
        .expect("the expense item «Заробітна плата»")["id"]
        .clone();
    let doc = s.rpc(
        "doc.save",
        json!({"doc": {"type": "manual_operation", "org": org, "date": "2026-02-02", "header": {},
            "comment": "Перевірка збереження",
            "tables": {"entries": [{"dr": "92", "cr": "471", "crSub2": salary, "amount": "1234.56"}]}}, "post": true}),
    );
    let doc_id = doc["id"].clone();
    let pid_before = std::fs::read_to_string(dir.path().join("ledgerd.lock")).unwrap();
    // The first start writes the settings; an explicit --port is not remembered.
    let settings: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(settings["port"], 17380);
    assert_eq!(settings["openBrowser"], true);
    // The client keeps its token across restarts, because the session is stored in the database.
    let token = s.token.borrow().clone();
    s.shutdown();

    // Graceful stop: the WAL is checkpointed into the database file.
    let wal = dir.path().join("bases").join(&id).join("oblik.db-wal");
    assert!(
        std::fs::metadata(&wal).map_or(true, |m| m.len() == 0),
        "the WAL is checkpointed on stop"
    );

    let s = start(dir.path());
    *s.token.borrow_mut() = token.clone();
    assert_eq!(
        s.rpc("infobase.list", json!({}))["bases"][0]["id"],
        id.as_str()
    );
    let got = s.rpc("doc.get", json!({"id": doc_id}));
    assert_eq!(got["status"], "POSTED", "{got:#}");
    assert_eq!(s.rpc("doc.list", json!({}))["total"], 1);
    let pid_after = std::fs::read_to_string(dir.path().join("ledgerd.lock")).unwrap();
    assert_ne!(
        pid_before, pid_after,
        "the lock is rewritten with the new pid"
    );
    // A second document, then the process is killed without any shutdown.
    s.rpc(
        "doc.save",
        json!({"doc": {"type": "manual_operation", "org": org, "date": "2026-02-03", "header": {},
            "comment": "Перевірка після аварійного завершення",
            "tables": {"entries": [{"dr": "92", "cr": "471", "crSub2": salary, "amount": "10.00"}]}}, "post": true}),
    );
    s.kill();

    let s = start(dir.path());
    *s.token.borrow_mut() = token;
    assert_eq!(
        s.rpc("infobase.list", json!({}))["bases"][0]["id"],
        id.as_str()
    );
    assert_eq!(
        s.rpc("doc.list", json!({}))["total"],
        2,
        "committed data survives kill -9"
    );
    s.shutdown();

    let log = std::fs::read_dir(dir.path().join("logs"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
        .collect::<String>();
    assert!(
        log.matches("ledgerd app запущено").count() >= 3,
        "a log line per start"
    );
    assert!(!log.contains("1234.56"), "request bodies are never logged");
}

#[test]
fn a_second_start_points_to_the_running_instance() {
    let dir = data_dir();
    let s = start(dir.path());
    let out = ledgerd()
        .args(["app", "--no-browser", "--port", "0", "--data-dir"])
        .arg(dir.path())
        .stderr(Stdio::null())
        .output()
        .expect("second ledgerd");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(&format!("virno уже запущено: http://127.0.0.1:{}/", s.port)),
        "{text}"
    );
    assert!(!text.contains("listening"), "no second server: {text}");
    // The desktop client reads the address and the access token of the running instance from a
    // JSON line: the token of the first start, read from its `secrets.json`.
    let event = text
        .lines()
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
        .expect("a JSON line");
    assert_eq!(
        event,
        json!({
            "event": "alreadyRunning",
            "url": format!("http://127.0.0.1:{}/", s.port),
            "localToken": s.local.clone().unwrap(),
        })
    );
    s.shutdown();
}

/// Another process of the machine can reach the loopback of `ledgerd app` but not its token, so it
/// gets the login screen, not «this computer» (no stop, no first server administrator password).
/// The token is kept in `secrets.json` (`0600`) and stays the same after a restart.
#[test]
fn the_loopback_is_this_computer_only_with_the_local_token() {
    let dir = data_dir();
    let mut s = start(dir.path());
    let token = s.local.clone().unwrap();
    let secrets: Value =
        serde_json::from_slice(&std::fs::read(dir.path().join("secrets.json")).unwrap()).unwrap();
    assert_eq!(secrets["localToken"], token.as_str());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(dir.path().join("secrets.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(
            mode & 0o077,
            0,
            "only the user of the OS reads it: {mode:o}"
        );
    }
    // Another process: no token, or a wrong one.
    for other in [None, Some("A".repeat(token.len()))] {
        s.local = other;
        let status = s.send("auth.status.get", &json!({}));
        assert_eq!(status["result"]["network"]["local"], false, "{status}");
        let stop = s.send("server.shutdown", &json!({"force": true}));
        assert_eq!(stop["error"]["code"], 1006, "{stop}");
        assert!(
            stop["error"]["message"]
                .as_str()
                .is_some_and(|m| m.contains("лише на комп'ютері")),
            "{stop}"
        );
        // The login screen still works: the database lists and the login itself.
        let bases = s.send("infobase.list", &json!({}));
        assert!(bases.get("result").is_some(), "{bases}");
    }
    assert!(s.child.try_wait().unwrap().is_none(), "still running");
    s.local = Some(token.clone());
    let status = s.send("auth.status.get", &json!({}));
    assert_eq!(status["result"]["network"]["local"], true, "{status}");
    s.shutdown();

    let again = start(dir.path());
    assert_eq!(
        again.local.as_deref(),
        Some(token.as_str()),
        "the same token after a restart"
    );
    let log = std::fs::read_dir(dir.path().join("logs"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| std::fs::read_to_string(e.path()).unwrap_or_default())
        .collect::<String>();
    assert!(!log.contains(&token), "the token never goes into the log");
    again.shutdown();
}

/// The desktop client holds the stdin of the ledgerd it started: when the client ends, the pipe
/// closes and the server stops gracefully, releasing the data directory for the next start.
#[test]
fn exit_with_stdin_stops_the_app_when_its_client_exits() {
    let dir = data_dir();
    let mut s = start_with(dir.path(), &["--exit-with-stdin"], Stdio::piped());
    // The server answers while its client lives.
    s.rpc("auth.status.get", json!({}));
    drop(s.child.stdin.take());
    let status = wait(&mut s.child, Duration::from_secs(60));
    assert!(status.success(), "graceful exit: {status:?}");
    let logs: String = std::fs::read_dir(dir.path().join("logs"))
        .unwrap()
        .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
        .collect();
    assert!(logs.contains("stdin закрито"), "{logs}");
    assert!(logs.contains("ledgerd app зупинено"), "{logs}");
    // The lock is released: the next start serves instead of pointing to a dead instance.
    start(dir.path()).shutdown();
}

#[test]
fn version_tells_whether_the_client_is_embedded() {
    let out = ledgerd().arg("--version").output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
    assert!(text.contains("веб-клієнт:"), "{text}");
}

#[test]
fn bases_list_is_a_read_only_service_command() {
    let dir = data_dir();
    let s = start(dir.path());
    s.rpc(
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": "Службова", "template": "empty"}),
    );
    let out = ledgerd()
        .args(["bases", "list", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("Службова"), "{text}");
    // No «current» mark: the server has no current database.
    assert!(!text.contains("* "), "{text}");
    let id = text
        .lines()
        .find(|l| l.starts_with("sluzhbova-"))
        .and_then(|l| l.split('\t').next())
        .unwrap()
        .to_string();
    let out = ledgerd()
        .args(["bases", "backup", &id, "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("_manual.db"));
    s.shutdown();
}

/// `ledgerd …` with `input` on its stdin: its output.
fn with_stdin(args: &[&str], dir: &Path, input: &str) -> std::process::Output {
    let mut child = ledgerd()
        .args(args)
        .arg("--data-dir")
        .arg(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ledgerd runs");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("the password written");
    child.wait_with_output().expect("ledgerd ends")
}

/// A forgotten password is set again only by commands on the server machine:
/// `ledgerd user set-password` for a user (the database journal records «Задано пароль з консолі»)
/// and `ledgerd server set-admin-password` for the server administrator (its hash is in
/// `catalog.db`). There is no «do not check passwords» option.
#[test]
fn the_console_sets_a_forgotten_password() {
    let dir = data_dir();
    let s = start(dir.path());
    let created = s.send(
        "infobase.create",
        &json!({"serverPassword": ADMIN_PASSWORD, "name": "Консоль", "template": "empty",
                "firstUser": {"name": "Ганна Консольна", "password": PASSWORD}}),
    );
    let id = created["result"]["id"]
        .as_str()
        .expect("created")
        .to_string();
    // The creator logs out: her session would keep the second server from stopping.
    *s.token.borrow_mut() = created["result"]["token"].as_str().map(str::to_string);
    s.send("auth.logout", &json!({}));
    *s.token.borrow_mut() = None;
    s.shutdown();
    let out = with_stdin(
        &[
            "user",
            "set-password",
            "--base",
            "Консоль",
            "--user",
            "ганна   консольна",
        ],
        dir.path(),
        "новий-пароль-ганни\n",
    );
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Ганна Консольна"),
        "{out:?}"
    );
    // No user by that name: rejected, nothing changed.
    let out = with_stdin(
        &[
            "user",
            "set-password",
            "--base",
            &id,
            "--user",
            "Нема Такої",
        ],
        dir.path(),
        "ще-один-пароль\n",
    );
    assert!(!out.status.success(), "{out:?}");
    let out = with_stdin(
        &["server", "set-admin-password"],
        dir.path(),
        "консольний-пароль\n",
    );
    assert!(out.status.success(), "{out:?}");
    // An empty password sets nothing.
    let out = with_stdin(&["server", "set-admin-password"], dir.path(), "\n");
    assert!(!out.status.success(), "{out:?}");
    // The server without the variable: the password of the console acts.
    let mut bare = ledgerd();
    bare.env_remove("OBLIK_SERVER_ADMIN_PASSWORD");
    let s = start_command(bare, dir.path(), &[], Stdio::null());
    let users = s.send("auth.user.list", &json!({"baseId": id}));
    let user = users["result"]["users"][0]["id"].clone();
    let old = s.send(
        "auth.login",
        &json!({"baseId": id, "userId": user, "password": PASSWORD}),
    );
    assert_eq!(old["error"]["code"], 1001, "{old}");
    let login = s.send(
        "auth.login",
        &json!({"baseId": id, "userId": user, "password": "новий-пароль-ганни"}),
    );
    assert!(login["result"]["token"].is_string(), "{login}");
    let made = s.send(
        "infobase.create",
        &json!({"serverPassword": "консольний-пароль", "name": "Друга", "template": "empty"}),
    );
    assert!(made["result"]["id"].is_string(), "{made}");
    *s.token.borrow_mut() = login["result"]["token"].as_str().map(str::to_string);
    let journal = s.send(
        "audit.operation.list",
        &json!({"kinds": ["USERS"], "limit": 5}),
    );
    assert!(
        journal.to_string().contains("Задано пароль з консолі"),
        "{journal}"
    );
    let server_journal = s.send(
        "server.journal.list",
        &json!({"serverPassword": "консольний-пароль"}),
    );
    let actions: Vec<String> = server_journal["result"]["items"]
        .as_array()
        .expect("the journal")
        .iter()
        .map(|i| {
            format!(
                "{}/{}",
                i["action"].as_str().unwrap(),
                i["via"].as_str().unwrap()
            )
        })
        .collect();
    for wanted in ["USER_PASSWORD_SET/CONSOLE", "ADMIN_PASSWORD_SET/CONSOLE"] {
        assert!(actions.iter().any(|a| a == wanted), "{wanted}: {actions:?}");
    }
    s.shutdown();
}

/// `ledgerd server rotate-signing-keys`, run as the binary: a normal and an emergency rotation of
/// the `secrets.json` of a data directory, reported to the operator and to the server journal (the
/// kids, never a key). The keys of the orchestrator (`OBLIK_SIGNING_KEYS`, its file) are rejected
/// with how to rotate them, and nothing changes. A data directory or a database file without keys
/// is rejected, and nothing is created. A normal rotation says why it waits between its phases; if
/// the command is killed in that pause, the next run continues with the same new key and nothing is
/// lost; the temporary file of a killed writer is removed. (The running server picking up the keys
/// is covered by `it::signing_keys`.)
#[test]
fn the_console_rotates_the_signing_keys() {
    let dir = data_dir();
    let s = start(dir.path());
    s.shutdown();
    let secrets = dir.path().join("secrets.json");
    let rotate = |extra: &[&str], env: &[(&str, &str)]| {
        let mut cmd = ledgerd();
        cmd.env_remove("OBLIK_SIGNING_KEYS")
            .env_remove("OBLIK_SIGNING_KEYS_FILE")
            .args(["server", "rotate-signing-keys"])
            .args(extra);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let out = cmd.output().expect("ledgerd runs");
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let data = dir.path().to_str().unwrap();
    // The temporary file of a writer killed earlier (a copy of the keys) is removed by the command.
    let stale = dir.path().join("secrets.json.99999-0.tmp");
    std::fs::write(&stale, "a copy of the keys").unwrap();
    let (ok, out, err) = rotate(&["--data-dir", data], &[]);
    assert!(ok, "{out}\n{err}");
    assert!(
        !stale.exists(),
        "the temporary file of a killed writer is left"
    );
    assert!(out.contains("звичайна заміна"), "{out}");
    assert!(out.contains("Чекаю 7 с"), "{out}");
    assert!(
        out.contains("жоден чинний токен не став застарілим"),
        "{out}"
    );
    assert!(
        out.contains("Подію записано в журнал серверних дій"),
        "{out}"
    );
    // Killed during its pause: the next run continues the same rotation, and no key is lost.
    let mut killed = ledgerd()
        .env_remove("OBLIK_SIGNING_KEYS")
        .env_remove("OBLIK_SIGNING_KEYS_FILE")
        .args(["server", "rotate-signing-keys", "--data-dir", data])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("ledgerd runs");
    let mut said = String::new();
    BufReader::new(killed.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    assert!(said.contains("Чекаю"), "{said}");
    killed.kill().unwrap();
    killed.wait().unwrap();
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&secrets).unwrap()).unwrap();
    let keys = file["signingKeys"].as_array().unwrap().clone();
    assert_eq!(keys.len(), 3, "{keys:?}");
    assert_eq!(keys[1]["pending"], true, "{keys:?}");
    let pending = keys[1]["kid"].as_str().unwrap().to_string();
    let (ok, out, err) = rotate(&["--data-dir", data], &[]);
    assert!(ok, "{out}\n{err}");
    assert!(out.contains("Продовжено заміну"), "{out}");
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&secrets).unwrap()).unwrap();
    let after: Vec<&str> = file["signingKeys"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["kid"].as_str().unwrap())
        .collect();
    assert_eq!(after[0], pending, "the pending key signs now");
    for k in &keys {
        assert!(after.contains(&k["kid"].as_str().unwrap()), "a key lost");
    }
    let (ok, out_drop, err) = rotate(&["--data-dir", data, "--drop-old"], &[]);
    assert!(ok, "{out_drop}\n{err}");
    assert!(out_drop.contains("аварійно"), "{out_drop}");
    assert!(
        out_drop.contains("усі делеговані токени агентів"),
        "{out_drop}"
    );
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&secrets).unwrap()).unwrap();
    let keys = file["signingKeys"].as_array().unwrap();
    assert_eq!(keys.len(), 1, "{keys:?}");
    let key = keys[0]["key"].as_str().unwrap();
    assert!(
        !out.contains(key) && !out_drop.contains(key),
        "a key is printed"
    );
    // The keys of the orchestrator: rejected, nothing changed.
    let before = std::fs::read(&secrets).unwrap();
    let (ok, out, err) = rotate(
        &["--data-dir", data],
        &[(
            "OBLIK_SIGNING_KEYS",
            r#"[{"kid": "made-up", "key": "AAAA"}]"#,
        )],
    );
    assert!(!ok, "{out}");
    assert!(err.contains("OBLIK_SIGNING_KEYS"), "{err}");
    assert!(err.contains("перезапустіть усі процеси"), "{err}");
    let (ok, _, err) = rotate(
        &["--data-dir", data, "--drop-old"],
        &[("OBLIK_SIGNING_KEYS_FILE", "/run/secrets/oblik_signing_keys")],
    );
    assert!(!ok);
    assert!(err.contains("перечитують цей файл"), "{err}");
    assert_eq!(std::fs::read(&secrets).unwrap(), before);
    // The journal of the server: three rotations and two refusals from the console.
    let catalog = server::catalog::Catalog::open_existing(&server::paths::Layout::new(dir.path()))
        .unwrap()
        .unwrap();
    let rows: Vec<String> = catalog
        .read(server::catalog::journal::list)
        .unwrap()
        .into_iter()
        .filter(|r| r.event.action == server::catalog::journal::Action::SigningKeysRotated)
        .map(|r| {
            format!(
                "{}/{}/{}",
                r.event.outcome.code(),
                r.event.via.code(),
                r.event.details.unwrap()["dropOld"]
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            "DONE/CONSOLE/false",
            // The killed run wrote no row; its continuation did.
            "DONE/CONSOLE/false",
            "DONE/CONSOLE/true",
            "REFUSED/CONSOLE/false",
            "REFUSED/CONSOLE/true"
        ]
    );
    // Nothing is created where no server has started.
    let empty = data_dir();
    let missing = empty.path().join("немає");
    let (ok, _, err) = rotate(&["--data-dir", missing.to_str().unwrap()], &[]);
    assert!(!ok);
    assert!(err.contains("Теки даних"), "{err}");
    assert!(!missing.exists());
    let (ok, _, err) = rotate(&["--data-dir", empty.path().to_str().unwrap()], &[]);
    assert!(!ok);
    assert!(err.contains("немає ключів підпису"), "{err}");
    let db = empty.path().join("one.db");
    std::fs::write(&db, b"").unwrap();
    let (ok, _, err) = rotate(&["--db", db.to_str().unwrap()], &[]);
    assert!(!ok);
    assert!(err.contains("немає ключів підпису"), "{err}");
    assert!(!empty.path().join("secrets.json").exists());
}

/// A password set from the console counts as a reset by the administrator: every session of the
/// user ends with `PASSWORD_CHANGED`. Sessions left open by a stopped server (here killed, so the
/// rows stay open in the file) do not come back.
#[test]
fn the_console_password_ends_the_sessions_of_the_person() {
    let dir = data_dir();
    let s = start(dir.path());
    let created = s.send(
        "infobase.create",
        &json!({"serverPassword": ADMIN_PASSWORD, "name": "Консоль і сеанси", "template": "empty",
                "firstUser": {"name": "Ганна Консольна", "password": PASSWORD}}),
    );
    let id = created["result"]["id"]
        .as_str()
        .expect("created")
        .to_string();
    let first = created["result"]["token"]
        .as_str()
        .expect("a token")
        .to_string();
    *s.token.borrow_mut() = Some(first.clone());
    let me = s.send("auth.status.get", &json!({}));
    let user = me["result"]["session"]["user"]["id"].clone();
    let second = s.send(
        "auth.login",
        &json!({"baseId": id, "userId": user, "password": PASSWORD}),
    )["result"]["token"]
        .as_str()
        .expect("a second session")
        .to_string();
    s.kill();
    let out = with_stdin(
        &[
            "user",
            "set-password",
            "--base",
            &id,
            "--user",
            "Ганна Консольна",
        ],
        dir.path(),
        "пароль-з-консолі\n",
    );
    assert!(out.status.success(), "{out:?}");
    let s = start(dir.path());
    for token in [&first, &second] {
        *s.token.borrow_mut() = Some(token.clone());
        let e = s.send("catalog.list", &json!({"type": "counterparty"}));
        assert_eq!(e["error"]["code"], 1007, "{e}");
        assert_eq!(e["error"]["data"]["reason"], "PASSWORD_CHANGED", "{e}");
    }
    let login = s.send(
        "auth.login",
        &json!({"baseId": id, "userId": user, "password": "пароль-з-консолі"}),
    );
    *s.token.borrow_mut() = login["result"]["token"].as_str().map(str::to_string);
    assert!(s.token.borrow().is_some(), "{login}");
    s.shutdown();
}

/// SIGTERM to the process (`kill -TERM <pid>`), as a service manager or `kill` sends it.
#[cfg(unix)]
fn terminate(child: &Child) {
    let ok = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status()
        .expect("kill runs")
        .success();
    assert!(ok, "SIGTERM sent");
}

/// The client's browser tabs poll `changes.since` and keep their HTTP connections alive between
/// polls (there is no WebSocket). The first SIGTERM still stops the process: the graceful shutdown
/// closes the idle connections instead of waiting for the tabs to close them.
#[cfg(unix)]
#[test]
fn sigterm_stops_the_app_with_open_tabs() {
    let dir = data_dir();
    let mut s = start(dir.path());
    // A logged-in tab: an open database and a session that polls.
    s.rpc(
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": "Вкладки", "template": "empty"}),
    );
    s.login();
    let token = s.token.borrow().clone().expect("a session");
    let body =
        json!({"jsonrpc": "2.0", "id": 1, "method": "changes.since", "params": {}}).to_string();
    let mut tabs = Vec::new();
    for _ in 0..2 {
        let mut tab = TcpStream::connect(("127.0.0.1", s.port)).expect("connect");
        tab.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        write!(
            tab,
            "POST /rpc HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n{body}",
            s.port,
            body.len()
        )
        .unwrap();
        // The response to the poll; the connection stays open for the next one.
        let mut buf = [0u8; 4096];
        let n = tab.read(&mut buf).expect("an answer to the poll");
        let answer = String::from_utf8_lossy(&buf[..n]).to_string();
        assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
        tabs.push(tab);
    }

    terminate(&s.child);
    let status = wait(&mut s.child, Duration::from_secs(10));
    assert!(status.success(), "graceful exit with open tabs: {status:?}");
    // Each idle connection is closed by the server, not left hanging.
    for tab in &mut tabs {
        let mut rest = Vec::new();
        let _ = tab.read_to_end(&mut rest);
    }
}

/// Starts `ledgerd serve --data-dir` (profile `server`) on a free port with the JSON log on stdout.
/// Returns the server and every line it has printed so far.
fn start_serve(
    dir: &Path,
    extra: &[&str],
) -> (Server, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    start_serve_command(ledgerd(), dir, extra)
}

/// [`start_serve`] of `cmd` (its environment).
fn start_serve_command(
    mut cmd: Command,
    dir: &Path,
    extra: &[&str],
) -> (Server, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    let mut child = cmd
        .args([
            "serve",
            "--addr",
            "127.0.0.1:0",
            "--log-format",
            "json",
            "--data-dir",
        ])
        .arg(dir)
        .args(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("ledgerd serve starts");
    let stdout = child.stdout.take().expect("stdout");
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let (tx, rx) = mpsc::channel();
    {
        let lines = lines.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str::<Value>(&line)
                    && v["msg"] == "ledgerd serve запущено"
                {
                    let _ = tx.send(v["addr"].as_str().unwrap_or_default().to_string());
                }
                lines.lock().unwrap().push(line);
            }
        });
    }
    let addr = rx
        .recv_timeout(Duration::from_secs(120))
        .expect("ledgerd serve logs its start");
    let port = addr
        .rsplit(':')
        .next()
        .and_then(|p| p.parse().ok())
        .expect("a port in the address");
    let server = Server {
        child,
        port,
        token: std::cell::RefCell::new(None),
        local: None,
    };
    (server, lines)
}

/// The stopped process and its exit status.
#[cfg(unix)]
fn stop_serve(mut s: Server) -> std::process::ExitStatus {
    terminate(&s.child);
    wait(&mut s.child, Duration::from_secs(60))
}

/// The page of an invented support desk.
#[cfg(unix)]
const DESK: &str = "https://support.example/desk/0b6f6a52-5d0c-4a43-9a53-3a1c4f0e7d11";
/// The secret of that desk, given to the server.
const DESK_SECRET: &str = "вигаданий-секрет-сервісу";

#[cfg(unix)]
fn with_desk(mut cmd: Command) -> Command {
    cmd.env("VIRNO_SUPPORT_URL", DESK)
        .env("VIRNO_SUPPORT_SECRET", DESK_SECRET);
    cmd
}

/// Creates database `name` with its first user «Олена Приклад» and gives the token of her session.
#[cfg(unix)]
fn a_base_with_olena(s: &Server, name: &str) -> String {
    let made = s.send(
        "infobase.create",
        &json!({"serverPassword": ADMIN_PASSWORD, "name": name, "template": "empty",
            "firstUser": {"name": "Олена Приклад", "password": PASSWORD}}),
    );
    made["result"]["token"]
        .as_str()
        .or(made["result"]["session"]["token"].as_str())
        .unwrap_or_else(|| panic!("a session: {made:#}"))
        .to_string()
}

/// `method` with `token` instead of the session of the server.
#[cfg(unix)]
fn send_as(s: &Server, token: Option<&str>, method: &str, params: &Value) -> Value {
    *s.token.borrow_mut() = token.map(str::to_string);
    s.send(method, params)
}

/// With both variables the client learns the page of the desk, and a person gets their signed
/// identity: the same at every call, another in another database, never for an agent or without a
/// session. The secret is in no answer and not in the log.
#[cfg(unix)]
#[test]
fn the_support_desk_knows_a_person_and_nobody_else() {
    let dir = data_dir();
    let (s, lines) = start_serve_command(with_desk(ledgerd()), dir.path(), &[]);
    let identity = "support.identity.get";
    let mut answers = Vec::new();

    let status = send_as(&s, None, "auth.status.get", &json!({}));
    assert_eq!(
        status["result"]["extensions"],
        json!({"support": {"page": DESK}}),
        "{status:#}"
    );
    answers.push(status);
    let stranger = send_as(&s, None, identity, &json!({}));
    assert_eq!(stranger["error"]["code"], 1007, "{stranger:#}");
    answers.push(stranger);

    let first = a_base_with_olena(&s, "ТОВ «Перший приклад»");
    let one = send_as(&s, Some(&first), identity, &json!({}));
    let me = &one["result"];
    let id = me["id"].as_str().unwrap_or_else(|| panic!("{one:#}"));
    assert!(id.starts_with("virno_") && id.len() == 38, "{id}");
    let signature: [u8; 32] = channel::hmac_sha256(DESK_SECRET.as_bytes(), id.as_bytes());
    assert_eq!(me["hash"], hex::encode(signature));
    assert_eq!(me["name"], "Олена Приклад");
    assert_eq!(me["company"], "ТОВ «Перший приклад»");
    let again = send_as(&s, Some(&first), identity, &json!({}));
    assert_eq!(again["result"], *me);

    let second = a_base_with_olena(&s, "ТОВ «Другий приклад»");
    let other = send_as(&s, Some(&second), identity, &json!({}));
    assert_eq!(other["result"]["name"], "Олена Приклад");
    assert_ne!(other["result"]["id"], me["id"]);
    assert_ne!(other["result"]["hash"], me["hash"]);

    // An agent acts with the rights of the person, but it is not the person.
    for (method, params) in [
        (
            "user.agentToken.create",
            json!({"label": "тест", "access": "WRITE"}),
        ),
        (
            "session.agentToken.create",
            json!({"label": "test", "access": "READ"}),
        ),
    ] {
        let issued = send_as(&s, Some(&first), method, &params);
        let token = issued["result"]["token"]
            .as_str()
            .unwrap_or_else(|| panic!("{issued:#}"));
        let refused = send_as(&s, Some(token), identity, &json!({}));
        assert_eq!(refused["error"]["code"], 1007, "{method}: {refused:#}");
        assert_eq!(
            refused["error"]["data"]["kind"], "FORBIDDEN",
            "{method}: {refused:#}"
        );
        answers.push(refused);
    }
    answers.extend([one, again, other]);

    let served = format!("{answers:?}{}", lines.lock().unwrap().join("\n"));
    assert!(!served.contains(DESK_SECRET), "the secret came out");
    assert!(
        served.contains("розширення сервера запущено"),
        "the log names the extension"
    );
    assert!(stop_serve(s).success());
}

/// Without the secret the server is as it was: the address alone (the redirect of `/support`) turns
/// nothing on, and the client is told of no extension. `ledgerd app` starts no extension at all,
/// even with both variables.
#[cfg(unix)]
#[test]
fn the_support_desk_is_off_without_its_secret_and_in_the_app() {
    let off = |s: &Server, token: &str| {
        let status = send_as(s, Some(token), "auth.status.get", &json!({}));
        assert!(status["result"].get("extensions").is_none(), "{status:#}");
        let refused = send_as(s, Some(token), "support.identity.get", &json!({}));
        assert_eq!(
            refused["error"]["message"], "Панель підтримки на цьому сервері не налаштовано",
            "{refused:#}"
        );
        assert!(refused.get("result").is_none());
    };
    let dir = data_dir();
    let mut cmd = ledgerd();
    // As deploy/compose.yml passes a variable that .env does not name.
    cmd.env("VIRNO_SUPPORT_URL", DESK)
        .env("VIRNO_SUPPORT_SECRET", "");
    let (s, _lines) = start_serve_command(cmd, dir.path(), &[]);
    let olena = a_base_with_olena(&s, "ТОВ «Приклад»");
    off(&s, &olena);
    assert!(stop_serve(s).success());

    let dir = data_dir();
    let s = start_command(with_desk(ledgerd()), dir.path(), &[], Stdio::null());
    let olena = a_base_with_olena(&s, "ТОВ «Приклад»");
    off(&s, &olena);
    *s.token.borrow_mut() = Some(olena);
    s.shutdown();
}

/// A secret without the address of the desk stops the start, and the message says what is missing
/// without the secret.
#[test]
fn a_support_secret_without_its_page_stops_the_start() {
    let dir = data_dir();
    let out = ledgerd()
        .env_remove("VIRNO_SUPPORT_URL")
        .env("VIRNO_SUPPORT_SECRET", DESK_SECRET)
        .args(["serve", "--addr", "127.0.0.1:0", "--data-dir"])
        .arg(dir.path())
        .output()
        .expect("ledgerd serve");
    assert!(!out.status.success(), "{out:?}");
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(said.contains("VIRNO_SUPPORT_URL"), "{said}");
    assert!(!said.contains(DESK_SECRET), "{said}");
}

/// `ledgerd health` (the health check of the image on `scratch`, the container image of the hosted
/// build) succeeds while `serve` answers on the address and fails once it is stopped.
#[cfg(unix)]
#[test]
fn health_succeeds_while_serve_answers_and_fails_after_it_stops() {
    let dir = data_dir();
    let (s, _lines) = start_serve(dir.path(), &[]);
    let addr = format!("127.0.0.1:{}", s.port);
    let probe = || {
        ledgerd()
            .env_remove("OBLIK_ADDR")
            .args(["health", "--timeout", "5", "--addr", &addr])
            .output()
            .expect("ledgerd health runs")
    };
    let up = probe();
    assert!(up.status.success(), "{up:?}");
    let said = String::from_utf8_lossy(&up.stdout);
    assert!(said.starts_with("ok: virno "), "{said}");
    assert!(stop_serve(s).success());
    let down = probe();
    assert!(!down.status.success(), "{down:?}");
    let why = String::from_utf8_lossy(&down.stderr);
    assert!(why.contains(&format!("http://{addr}/health")), "{why}");
}

/// The `server` profile: databases are created, opened and deleted as in `ledgerd app`; a login is
/// required (creating a database takes the server administrator password); the loopback cannot stop
/// the server and gives out no bug report tokens; a second process on the data directory does not
/// start; SIGTERM stops it gracefully; and the JSON log has a line per request without its
/// parameters.
#[cfg(unix)]
#[test]
fn serve_with_a_data_directory_works_with_bases_like_the_app() {
    let dir = data_dir();
    let (mut s, lines) = start_serve(dir.path(), &[]);
    let first = s.send(
        "infobase.create",
        &json!({"serverPassword": ADMIN_PASSWORD, "name": "Перша серверна", "template": "empty",
                "firstUser": {"name": "Ганна Серверна", "password": PASSWORD}}),
    );
    let first_id = first["result"]["id"].as_str().expect("created").to_string();
    *s.token.borrow_mut() = first["result"]["token"].as_str().map(str::to_string);
    let token = s.token.borrow().clone();
    // Every database takes the server administrator password; a session allows none of it.
    let refused = s.send(
        "infobase.create",
        &json!({"name": "Друга серверна", "template": "empty"}),
    );
    assert_eq!(
        (
            refused["error"]["code"].clone(),
            refused["error"]["data"]["reason"].clone()
        ),
        (json!(1007), json!("SERVER_PASSWORD")),
        "{refused}"
    );
    *s.token.borrow_mut() = token.clone();
    let second = s.rpc(
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": "Друга серверна", "template": "empty",
               "firstUser": {"name": "Петро Серверний", "password": PASSWORD}}),
    );
    let second_id = second["id"].as_str().unwrap().to_string();
    let bases = s.rpc("infobase.list", json!({}));
    assert_eq!(bases["bases"].as_array().unwrap().len(), 2, "{bases}");
    // A document in the second database, through its own session.
    *s.token.borrow_mut() = second["token"].as_str().map(str::to_string);
    s.rpc(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "ТОВ «Сервер»", "data": {"kind": "LEGAL"}}}),
    );
    let deleted = s.rpc(
        "infobase.delete",
        json!({"id": second_id, "confirm": "Друга серверна", "force": true}),
    );
    assert!(
        deleted["trashPath"]
            .as_str()
            .is_some_and(|p| p.starts_with("trash/")),
        "{deleted}"
    );
    *s.token.borrow_mut() = token.clone();
    let bases = s.rpc("infobase.list", json!({}));
    assert_eq!(bases["bases"][0]["id"], first_id.as_str(), "{bases}");
    assert_eq!(bases["bases"].as_array().unwrap().len(), 1, "{bases}");

    // The loopback is not «this computer» here.
    let stop = s.send("server.shutdown", &json!({"force": true}));
    assert_eq!(stop["error"]["code"], -32601, "{stop}");
    *s.token.borrow_mut() = None;
    let tokens = s.send("bug.token.get", &json!({}));
    assert_eq!(tokens["error"]["code"], 1007, "{tokens}");
    assert!(s.child_alive(), "the server still runs");

    // One process per data directory.
    let second_process = ledgerd()
        .args(["serve", "--addr", "127.0.0.1:0", "--data-dir"])
        .arg(dir.path())
        .output()
        .expect("a second ledgerd serve");
    assert!(!second_process.status.success(), "{second_process:?}");
    let why = String::from_utf8_lossy(&second_process.stderr);
    assert!(why.contains("уже обслуговує інший процес ledgerd"), "{why}");
    assert!(why.contains("вкажіть іншу теку"), "{why}");

    let status = stop_serve(s);
    assert!(status.success(), "a graceful stop on SIGTERM: {status:?}");
    let lines = lines.lock().unwrap().clone();
    let requests: Vec<Value> = lines
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["target"] == "oblik::rpc")
        .collect();
    let created = requests
        .iter()
        .find(|r| r["method"] == "infobase.create" && r["baseId"] == first_id.as_str())
        .unwrap_or_else(|| panic!("a line of the request: {requests:#?}"));
    assert!(created["ms"].is_u64(), "{created}");
    assert!(
        requests
            .iter()
            .any(|r| r["method"] == "server.shutdown" && r["code"] == -32601),
        "{requests:#?}"
    );
    let all = lines.join("\n");
    // The request lines carry no parameters; the data of a call is nowhere in the log, and neither
    // are the user names (the «вхід у базу» line gives the id of the user).
    let logins: Vec<Value> = lines
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v["msg"] == "вхід у базу")
        .collect();
    assert!(!logins.is_empty(), "the logins are logged");
    assert!(
        !all.contains("Ганна Серверна") && !all.contains("Петро Серверний"),
        "no user name in the log: {logins:#?}"
    );
    let leaked: Vec<&Value> = requests
        .iter()
        .filter(|r| r.to_string().contains("Серверн") || r.get("params").is_some())
        .collect();
    assert!(
        leaked.is_empty(),
        "parameters are never logged: {leaked:#?}"
    );
    assert!(
        !all.contains("ТОВ «Сервер»"),
        "the data of a call is never logged"
    );
    assert!(all.contains("ledgerd serve зупинено"), "{all}");
    // The JSON log writes no files.
    let files = std::fs::read_dir(dir.path().join("logs")).unwrap().count();
    assert_eq!(files, 0, "no log files with --log-format json");

    // `ledgerd migrate`: the databases are current, so there is nothing to do.
    let out = ledgerd()
        .args(["migrate", "--all", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(&format!("{first_id}\tПерша серверна\tуже поточна")),
        "{text}"
    );
    let unknown = ledgerd()
        .args(["migrate", "--base", "nemaie-0000", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!unknown.status.success(), "{unknown:?}");
    let neither = ledgerd()
        .args(["migrate", "--data-dir"])
        .arg(dir.path())
        .output()
        .unwrap();
    assert!(!neither.status.success(), "--base or --all is required");

    // `--migrations external` opens a current database; the session survived the restart.
    let (s, _) = start_serve(dir.path(), &["--migrations", "external"]);
    *s.token.borrow_mut() = token;
    let list = s.send("catalog.list", &json!({"type": "counterparty"}));
    assert!(list["result"]["items"].is_array(), "{list}");
    assert!(stop_serve(s).success());
}

impl Server {
    fn child_alive(&mut self) -> bool {
        self.child.try_wait().ok().flatten().is_none()
    }
}

/// A copy of `ledgerd` in its own folder (a hard link, because `current_exe` of a symbolic link is
/// its target). Returns the folder and the executable.
fn portable_copy() -> (tempfile::TempDir, std::path::PathBuf) {
    let original = Path::new(env!("CARGO_BIN_EXE_ledgerd"));
    // Next to the binary: a hard link must be on the same file system.
    let folder = tempfile::Builder::new()
        .prefix("portable-copy-")
        .tempdir_in(original.parent().unwrap())
        .unwrap();
    let exe = folder.path().join(original.file_name().unwrap());
    if std::fs::hard_link(original, &exe).is_err() {
        std::fs::copy(original, &exe).unwrap();
    }
    (folder, exe)
}

/// Every file under `dir` (relative paths), sorted.
fn files_under(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let path = e.unwrap().path();
            if path.is_dir() {
                walk(root, &path, out);
            } else {
                out.push(path.strip_prefix(root).unwrap().display().to_string());
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

/// The portable mode (`server::portable`, engine/docs/help/19-admin.md «Портативний режим»):
/// `virno.portable.json` next to the executable keeps the data directory in `virno-data` beside it,
/// for the app mode and a service command alike. Nothing goes to the folders of the OS user or to
/// `OBLIK_DATA_DIR`; a broken file stops the start and creates nothing; `--data-dir` still takes
/// precedence.
#[test]
fn a_portable_copy_keeps_its_data_next_to_itself() {
    let home = data_dir();
    let (folder, exe) = portable_copy();
    let config = folder.path().join("virno.portable.json");
    let data = folder.path().join("virno-data");
    let fresh = || portable_copy_command(&exe, home.path());

    // A typo in the key: the start stops, names the file and creates nothing.
    std::fs::write(&config, r#"{"datadir": "elsewhere"}"#).unwrap();
    let out = fresh()
        .args(["app", "--no-browser", "--port", "0"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(!out.status.success(), "{out:?}");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("virno.portable.json"), "{err}");
    assert!(err.contains("datadir"), "{err}");
    assert!(!data.exists() && !folder.path().join("elsewhere").exists());
    assert_eq!(files_under(home.path()), Vec::<String>::new());

    // An empty file: the defaults.
    std::fs::write(&config, "").unwrap();
    let mut cmd = fresh();
    cmd.args(["app", "--no-browser", "--port", "0"])
        .stdin(Stdio::null());
    let s = listening(cmd);
    s.rpc(
        "infobase.create",
        json!({"serverPassword": ADMIN_PASSWORD, "name": "Портативна", "template": "empty"}),
    );
    let list = s.rpc("infobase.list", json!({}));
    assert!(
        list["dataDir"]
            .as_str()
            .is_some_and(|d| d.ends_with("virno-data")),
        "{list:#}"
    );
    s.shutdown();
    let kept = files_under(&data);
    for f in ["catalog.db", "settings.json"] {
        assert!(kept.iter().any(|k| k == f), "{f}: {kept:?}");
    }
    assert!(kept.iter().any(|k| k.starts_with("logs")), "{kept:?}");
    assert!(
        kept.iter()
            .any(|k| k.starts_with("bases") && k.ends_with("oblik.db")),
        "{kept:?}"
    );
    assert_eq!(files_under(home.path()), Vec::<String>::new());

    // A service command of the copy reads the same directory.
    let out = fresh().args(["bases", "list"]).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("Портативна"),
        "{out:?}"
    );

    // `--data-dir` wins over the file
    let other = data_dir();
    let out = fresh()
        .args(["bases", "list", "--data-dir"])
        .arg(other.path())
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("Портативна"),
        "{out:?}"
    );
    assert_eq!(files_under(home.path()), Vec::<String>::new());
}

/// A command for the portable copy `exe`, with the folders of the OS user (where the program would
/// write without the portable mode) in `home`.
fn portable_copy_command(exe: &Path, home: &Path) -> Command {
    let mut cmd = Command::new(exe);
    for (k, v) in ledgerd().get_envs() {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    cmd.env("HOME", home)
        .env("XDG_DATA_HOME", home.join("xdg"))
        .env("LOCALAPPDATA", home.join("local"))
        .env("APPDATA", home.join("roaming"))
        // The portable file wins over the variable of the computer.
        .env("OBLIK_DATA_DIR", home.join("env-dir"));
    cmd
}
