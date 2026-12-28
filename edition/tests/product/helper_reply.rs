//! The helper of the program (`hosting/helper`) in the built `ledgerd serve --data-dir`, with a
//! provider of a language model that this test plays: what a client learns of it, what goes to the
//! provider and what comes back, and that the token the client reads the base with cannot write.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use helper::reply::MODEL_ROLE;
use serde_json::{Value, json};

use crate::upgrade::{Server, this_build};

const KEY: &str = "test-key-of-the-provider";
const SERVER_PASSWORD: &str = "Vyhadanyi-server-2026";

/// A provider of a model: answers with `answers` in their order and keeps what it was sent.
struct Provider {
    port: u16,
    /// The `Authorization` and the body of every request.
    asked: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Provider {
    fn start(answers: Vec<(u16, Value)>) -> Provider {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&asked);
        std::thread::spawn(move || {
            for (stream, (status, answer)) in listener.incoming().flatten().zip(answers) {
                kept.lock().unwrap().push(serve(stream, status, &answer));
            }
        });
        Provider { port, asked }
    }

    fn asked(&self) -> Vec<(String, Value)> {
        self.asked.lock().unwrap().clone()
    }
}

fn serve(mut stream: TcpStream, status: u16, answer: &Value) -> (String, Value) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let (mut length, mut key) = (0, String::new());
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(": ") {
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.parse().unwrap(),
                "authorization" => key = value.to_string(),
                _ => {}
            }
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let text = answer.to_string();
    write!(
        stream,
        "HTTP/1.1 {status} x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n{text}",
        text.len()
    )
    .unwrap();
    (key, serde_json::from_slice(&body).unwrap())
}

fn message(finish: &str, message: Value) -> (u16, Value) {
    (
        200,
        json!({"choices": [{"finish_reason": finish, "message": message}], "usage": {}}),
    )
}

/// A server on an empty folder with a base whose administrator is signed in, and their token.
fn signed_in(home: &std::path::Path, env: &[(&str, &str)]) -> (Server, String) {
    let data = home.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let mut env = env.to_vec();
    env.push(("OBLIK_SERVER_ADMIN_PASSWORD", SERVER_PASSWORD));
    let s = Server::serve(&this_build(), &data, home, "helper", &env);
    let created = s.ok(
        "infobase.create",
        json!({
            "serverPassword": SERVER_PASSWORD,
            "name": "ТОВ «Приклад»",
            "template": "empty",
            "firstUser": {"name": "Анна Приклад", "password": "Vyhadanyi-2026"},
        }),
    );
    let token = created["token"].as_str().unwrap().to_string();
    s.set_token(Some(&token));
    (s, token)
}

#[test]
fn a_question_goes_to_the_model_and_the_client_runs_its_calls() {
    let home = tempfile::tempdir().unwrap();
    let call = json!({"id": "call-1", "type": "function", "function": {
        "name": "read",
        "arguments": "{\"method\":\"system.info\",\"params\":{},\"step\":\"версію\"}",
    }});
    let provider = Provider::start(vec![
        message(
            "tool_calls",
            json!({"role": MODEL_ROLE, "content": null, "tool_calls": [call.clone()]}),
        ),
        message("stop", json!({"role": MODEL_ROLE, "content": "Це virno."})),
        message(
            "stop",
            json!({"role": MODEL_ROLE, "content": "Це рахунок."}),
        ),
        (429, json!({"error": {"message": "slow down, account 42"}})),
    ]);
    let url = format!("http://127.0.0.1:{}/v1", provider.port);
    let (s, _) = signed_in(
        home.path(),
        &[
            ("VIRNO_HELPER_URL", &url),
            ("VIRNO_HELPER_KEY", KEY),
            ("VIRNO_HELPER_MODEL", "example-model"),
        ],
    );

    // The client learns where the questions go, and not with which key.
    let status = s.ok("auth.status.get", json!({}));
    assert_eq!(
        status["extensions"]["helper"],
        json!({"provider": "127.0.0.1", "model": "example-model"})
    );
    assert!(!status.to_string().contains(KEY));

    let question = json!({"role": "USER", "text": "Що це?", "context": "{\"page\":\"/\"}"});
    let first = s.ok("helper.reply", json!({"messages": [question]}));
    assert_eq!(first["end"], "CALLS", "{first:#}");
    assert_eq!(first["calls"][0]["tool"], "read");
    assert_eq!(first["calls"][0]["arguments"]["method"], "system.info");

    let second = s.ok(
        "helper.reply",
        json!({"messages": [
            question,
            {"role": "HELPER", "turn": first["turn"]},
            {"role": "TOOLS", "results": [{"id": "call-1", "content": "{\"name\":\"virno\"}"}]},
        ]}),
    );
    assert_eq!(second["end"], "ANSWER", "{second:#}");
    assert_eq!(second["text"], "Це virno.");

    // The provider got the key, the instruction and the conversation as it was.
    let asked = provider.asked();
    assert_eq!(asked.len(), 2);
    let (key, body) = &asked[1];
    assert_eq!(key, &format!("Bearer {KEY}"));
    assert_eq!(body["model"], "example-model");
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][0], asked[0].1["messages"][0]);
    assert_eq!(body["messages"][2]["tool_calls"][0], call);
    assert_eq!(body["messages"][3]["tool_call_id"], "call-1");

    // A file goes to the model beside the question; what it does not read stops
    // at the server.
    let with_file = |data: &str| {
        json!({"messages": [{"role": "USER", "text": "Що тут?", "context": "{}",
            "files": [{"name": "рахунок.pdf", "data": data}]}]})
    };
    let read = s.ok("helper.reply", with_file("JVBERi0xLjc="));
    assert_eq!(read["text"], "Це рахунок.");
    let asked = provider.asked();
    let parts = &asked[2].1["messages"][1]["content"];
    assert!(
        parts
            .to_string()
            .contains("data:application/pdf;base64,JVBERi0xLjc="),
        "{parts:#}"
    );
    let sheet = s.call("helper.reply", &with_file("UEsDBA=="));
    let why = sheet["error"]["message"].as_str().unwrap();
    assert!(why.contains("не прочитає"), "{sheet:#}");
    assert_eq!(provider.asked().len(), 3);

    // Why the provider refused is for the log of the server, not for the person.
    let refused = s.call("helper.reply", &json!({"messages": [question]}));
    let text = refused["error"]["message"].as_str().unwrap();
    assert!(text.contains("перевантажений"), "{refused:#}");
    assert!(!refused.to_string().contains("account 42"), "{refused:#}");
}

#[test]
fn the_token_of_the_helper_reads_and_writes_nothing() {
    let home = tempfile::tempdir().unwrap();
    // nobody answers there: the calls below do not reach the provider
    let (s, person) = signed_in(
        home.path(),
        &[
            ("VIRNO_HELPER_URL", "http://127.0.0.1:9/v1"),
            ("VIRNO_HELPER_MODEL", "example-model"),
        ],
    );
    let currency = json!({"type": "currency", "item": {"name": "Єна", "code": "JPY", "data": {}}});
    let token = s.ok(
        "session.agentToken.create",
        json!({"access": "READ", "label": "helper", "ttlSeconds": 600}),
    )["token"]
        .clone();
    s.set_token(token.as_str());
    s.ok("catalog.list", json!({"type": "organization"}));
    for (method, params) in [
        ("catalog.save", currency.clone()),
        ("ui.prefs.set", json!({"values": {"x": 1}})),
        ("server.shutdown", json!({})),
        // a token does not make another one, and does not spend the money of the helper
        (
            "session.agentToken.create",
            json!({"access": "READ", "label": "helper"}),
        ),
        (
            "helper.reply",
            json!({"messages": [{"role": "USER", "text": "Що це?"}]}),
        ),
    ] {
        let v = s.call(method, &params);
        assert_eq!(v["error"]["code"], 1007, "{method}: {v:#}");
    }

    // The person themselves may save it.
    s.set_token(Some(&person));
    s.ok("catalog.save", currency);

    // Without a session there is no helper.
    s.set_token(None);
    let v = s.call(
        "helper.reply",
        &json!({"messages": [{"role": "USER", "text": "Що це?"}]}),
    );
    assert_eq!(v["error"]["code"], 1007, "{v:#}");
}

#[test]
fn without_a_provider_the_client_learns_of_no_helper() {
    let home = tempfile::tempdir().unwrap();
    let (s, _) = signed_in(home.path(), &[]);
    let status = s.ok("auth.status.get", json!({}));
    assert!(status["extensions"].get("helper").is_none(), "{status:#}");
    let v = s.call(
        "helper.reply",
        &json!({"messages": [{"role": "USER", "text": "Що це?"}]}),
    );
    let text = v["error"]["message"].as_str().unwrap();
    assert!(text.contains("не ввімкнено"), "{v:#}");
}
