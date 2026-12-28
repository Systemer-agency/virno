//! The provider of the language model: where it is ([`Provider::read`]) and one request to it
//! ([`Provider::ask`]). The protocol is chat completions, which OpenRouter, OpenAI and the servers of
//! models on an own computer (Ollama, vLLM, LM Studio) speak, so the owner of a server chooses the
//! provider with two variables.
//!
//! The key goes to the provider only, in one header: neither the client nor the log sees it. The log
//! has the size of a request and how it ended, never its text.

use std::net::IpAddr;
use std::time::Duration;

use engine::Error;
use serde_json::{Map, Value, json};
use server::config::{Env, Secret, Var};

use crate::reply::{HelperCall, HelperEnd, MODEL_ROLE, Reply, TURN};
use crate::{KEY, MODEL, URL, VARS, tools};

/// The provider without `VIRNO_HELPER_URL`.
const OPEN_ROUTER: &str = "https://openrouter.ai/api/v1";
const OPEN_ROUTER_HOST: &str = "openrouter.ai";
/// The model of [`OPEN_ROUTER`] without `VIRNO_HELPER_MODEL`. Another provider names its models
/// its own way, so there the variable is required.
const OPEN_ROUTER_MODEL: &str = "anthropic/claude-sonnet-5.6";

/// The longest wait for one answer. The client waits longer (`longCalls` in `rpc_client.dart`), so a
/// person learns the reason instead of a lost call.
const PATIENCE: Duration = Duration::from_secs(100);
/// The most the model may write in one answer, its reasoning included.
const LONGEST_ANSWER: u32 = 16_000;
/// The largest response the server reads.
const LARGEST_RESPONSE: u64 = 4 * 1024 * 1024;

/// Where the model is and how to ask it.
#[derive(Debug, Clone)]
pub struct Provider {
    /// Ends with `/chat/completions`.
    address: String,
    /// The host the conversation goes to: the client names it before the first question.
    pub host: String,
    pub model: String,
    key: Option<Secret>,
}

impl Provider {
    /// The provider of the environment. `None`: neither a key nor an address, so the helper
    /// answers from the help only.
    pub fn read(env: Env<'_>) -> Result<Option<Provider>, String> {
        let key = value(env, KEY)?.and_then(Secret::new);
        let url = value(env, URL)?;
        let model = value(env, MODEL)?;
        if key.is_none() && url.is_none() {
            return Ok(None);
        }
        let own = url.is_some();
        // saturate: without an address of its own the server asks OpenRouter
        let url = url.unwrap_or_else(|| OPEN_ROUTER.to_string());
        let host = checked_host(&url)?;
        let model = match model {
            Some(m) => m,
            None if own && host != OPEN_ROUTER_HOST => {
                return Err(format!(
                    "{MODEL} не задано: для {URL} назвіть модель так, як її називає постачальник"
                ));
            }
            None => OPEN_ROUTER_MODEL.to_string(),
        };
        Ok(Some(Provider {
            address: format!("{}/chat/completions", url.trim_end_matches('/')),
            host,
            model,
            key,
        }))
    }

    /// The next message of the model in the conversation `messages` (after the instruction
    /// `system`).
    pub fn ask(&self, system: &str, messages: Vec<Value>) -> Result<Reply, Error> {
        let agent: ureq::Agent = server::https::agent_config()
            .timeout_global(Some(PATIENCE))
            .http_status_as_error(false)
            .build()
            .into();
        let mut request = agent.post(&self.address);
        if let Some(key) = &self.key {
            request = request.header("Authorization", format!("Bearer {}", key.expose()));
        }
        let mut response = request
            .send_json(self.body(system, messages))
            .map_err(|e| self.unreachable(&e))?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .with_config()
            .limit(LARGEST_RESPONSE)
            .read_json::<Value>();
        if !(200..300).contains(&status) {
            // saturate: a refusal without a JSON body is told by its status alone
            return Err(self.refused(status, &body.unwrap_or_default()));
        }
        let body = body.map_err(|e| self.unreachable(&e))?;
        // OpenRouter gives a failure of the model it asked as an answer 200 with `error`.
        if let Some(code) = body["error"].as_object().map(|e| e.get("code")) {
            // saturate: an error without a number is a failure of the provider
            let code = code
                .and_then(Value::as_u64)
                .and_then(|c| u16::try_from(c).ok())
                .unwrap_or(502);
            return Err(self.refused(code, &body));
        }
        let usage = &body["usage"];
        tracing::info!(
            model = %self.model,
            input = %usage["prompt_tokens"],
            cached = %usage["prompt_tokens_details"]["cached_tokens"],
            output = %usage["completion_tokens"],
            "помічник: відповідь моделі"
        );
        read_reply(&body).ok_or_else(|| {
            tracing::warn!(model = %self.model, "помічник: у відповіді моделі немає повідомлення");
            Error::business("Помічник не зміг відповісти. Спробуйте ще раз")
        })
    }

    /// The body of a request. What only OpenRouter understands goes only to it: another server may
    /// refuse a field it does not know.
    fn body(&self, system: &str, messages: Vec<Value>) -> Value {
        let mut all = Vec::with_capacity(messages.len() + 1);
        let router = self.host == OPEN_ROUTER_HOST;
        all.push(if router {
            json!({"role": "system", "content": [
                {"type": "text", "text": system, "cache_control": {"type": "ephemeral"}},
            ]})
        } else {
            json!({"role": "system", "content": system})
        });
        all.extend(messages);
        let mut body = json!({
            "model": self.model,
            "messages": all,
            "tools": tools::declarations(),
        });
        if router && let Some(map) = body.as_object_mut() {
            map.insert("max_tokens".into(), json!(LONGEST_ANSWER));
            map.insert("reasoning".into(), json!({"effort": "low"}));
            // The conversation so far is read from the cache of the provider.
            map.insert("cache_control".into(), json!({"type": "ephemeral"}));
            // Only the companies that do not train their models on what they are sent.
            map.insert("provider".into(), json!({"data_collection": "deny"}));
        }
        body
    }

    fn unreachable(&self, e: &ureq::Error) -> Error {
        tracing::warn!(host = %self.host, "помічник: постачальник моделі не відповів: {e}");
        Error::business(if matches!(e, ureq::Error::Timeout(_)) {
            "Помічник думає надто довго. Спробуйте ще раз або поставте коротше запитання"
        } else {
            "Немає зв'язку з помічником. Спробуйте за хвилину; решта програми працює"
        })
    }

    /// What a person sees when the provider refuses. The reason of the provider is for the owner of
    /// the server, in the log.
    fn refused(&self, status: u16, body: &Value) -> Error {
        // saturate: a refusal without a message is told by its status
        let why: String = body["error"]["message"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(300)
            .collect();
        tracing::warn!(host = %self.host, status, why, "помічник: постачальник моделі відмовив");
        Error::business(match status {
            401 | 403 => {
                "Помічника налаштовано неправильно: ключ не прийнято. Повідомте адміністратора сервера"
            }
            402 => "На рахунку помічника закінчилися кошти. Повідомте адміністратора сервера",
            400 | 413 | 422 => "Помічник не зміг прочитати цю розмову. Почніть нову",
            404 => "Моделі помічника немає в постачальника. Повідомте адміністратора сервера",
            429 | 529 => "Помічник зараз перевантажений. Спробуйте за хвилину",
            _ => "Помічник тимчасово не працює. Спробуйте за хвилину",
        })
    }
}

/// The value of the variable `name` of the extension, also from its file (`<name>_FILE`).
fn value(env: Env<'_>, name: &str) -> Result<Option<String>, String> {
    let var: Option<&Var> = VARS.iter().find(|v| v.name == name);
    let text = var
        .map(|v| server::config::value_of(env, v))
        .transpose()?
        .flatten();
    Ok(text.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()))
}

/// The host of `url`. Without TLS the key and the conversation can be read on their way, so `http://`
/// is only for a model on the same computer or in the same private network.
fn checked_host(url: &str) -> Result<String, String> {
    let bad = |expect: &str| server::config::bad_value(URL, url, expect);
    let uri: http::Uri = url
        .parse()
        .map_err(|_| bad("адресу на зразок https://openrouter.ai/api/v1"))?;
    let host = uri
        .host()
        .map(|h| h.trim_matches(['[', ']']).to_ascii_lowercase())
        .filter(|h| !h.is_empty())
        .ok_or_else(|| bad("адресу на зразок https://openrouter.ai/api/v1"))?;
    match uri.scheme_str() {
        Some("https") => Ok(host),
        Some("http") if is_near(&host) => Ok(host),
        Some("http") => Err(bad(
            "https:// (http:// — лише для моделі на цьому комп'ютері чи в його приватній мережі)",
        )),
        _ => Err(bad("адресу, що починається з https://")),
    }
}

/// Whether `host` is this computer or its private network: a private address, or a name without a
/// domain (a neighbour container: `ollama`).
fn is_near(host: &str) -> bool {
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private(),
        Ok(IpAddr::V6(ip)) => ip.is_loopback() || ip.is_unique_local(),
        Err(_) => !host.contains('.') || host == "host.docker.internal",
    }
}

/// The message of the model in the response `body`; `None` if there is none.
fn read_reply(body: &Value) -> Option<Reply> {
    let choice = body["choices"].as_array()?.first()?;
    let message = choice["message"].as_object()?;
    let calls = read_calls(message.get("tool_calls"));
    let end = match choice["finish_reason"].as_str() {
        Some("content_filter") => HelperEnd::Refused,
        // A cut message may end inside a call: none of them is run.
        Some("length") => HelperEnd::Cut,
        _ if message.get("refusal").is_some_and(Value::is_string) => HelperEnd::Refused,
        _ if !calls.is_empty() => HelperEnd::Calls,
        _ => HelperEnd::Answer,
    };
    let mut turn = Map::new();
    turn.insert("role".into(), json!(MODEL_ROLE));
    for field in TURN {
        // The calls of a cut message are never run, and the provider wants a result of each.
        if field == "tool_calls" && end != HelperEnd::Calls {
            continue;
        }
        if let Some(v) = message.get(field).filter(|v| !v.is_null()) {
            turn.insert(field.into(), v.clone());
        }
    }
    Some(Reply {
        text: text_of(message.get("content")),
        calls: if end == HelperEnd::Calls {
            calls
        } else {
            Vec::new()
        },
        turn: Value::Object(turn).to_string(),
        end,
    })
}

/// The text of `content`: a string, or the text parts of a list.
fn text_of(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("")
            .trim()
            .to_string(),
        _ => String::new(),
    }
}

/// The calls of the message. A call the client does not know, or with arguments that are not a JSON
/// object, still goes to it: the client answers the model what is wrong with it, because the
/// provider wants an answer to every call.
fn read_calls(calls: Option<&Value>) -> Vec<HelperCall> {
    // saturate: a message without calls has none
    calls
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| {
            let given = &c["function"]["arguments"];
            let arguments = match given.as_str() {
                Some(text) => serde_json::from_str::<Value>(text).ok(),
                None => Some(given.clone()),
            };
            Some(HelperCall {
                id: c["id"].as_str()?.to_string(),
                tool: c["function"]["name"].as_str()?.to_string(),
                arguments: match arguments {
                    Some(Value::Object(map)) => Some(map),
                    _ => None,
                },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(vars: &[(&str, &str)]) -> Result<Option<Provider>, String> {
        Provider::read(&|name: &str| {
            vars.iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v).to_string())
        })
    }

    #[test]
    fn a_key_is_enough_and_without_anything_there_is_no_provider() {
        assert!(read(&[]).unwrap().is_none());
        assert!(read(&[(KEY, " "), (URL, "")]).unwrap().is_none());
        let p = read(&[(KEY, "k")]).unwrap().unwrap();
        assert_eq!(p.host, OPEN_ROUTER_HOST);
        assert_eq!(p.model, OPEN_ROUTER_MODEL);
        assert_eq!(p.address, "https://openrouter.ai/api/v1/chat/completions");
        // the key of the environment is never printed
        assert!(!format!("{p:?}").contains("\"k\""), "{p:?}");
    }

    #[test]
    fn another_provider_names_its_model_and_may_have_no_key() {
        let e = read(&[(URL, "http://ollama:11434/v1")]).unwrap_err();
        assert!(e.contains(MODEL), "{e}");
        let p = read(&[(URL, "http://ollama:11434/v1/"), (MODEL, "qwen")])
            .unwrap()
            .unwrap();
        assert_eq!(p.address, "http://ollama:11434/v1/chat/completions");
        assert_eq!(p.host, "ollama");
        assert!(p.key.is_none());
    }

    #[test]
    fn a_conversation_does_not_leave_the_network_without_tls() {
        for near in [
            "http://127.0.0.1:1/v1",
            "http://localhost:1/v1",
            "http://192.168.1.5/v1",
            "http://[::1]:1/v1",
            "http://host.docker.internal:11434/v1",
            "https://api.example.com/v1",
        ] {
            assert!(checked_host(near).is_ok(), "{near}");
        }
        for far in [
            "http://api.example.com/v1",
            "http://203.0.113.7/v1",
            "ftp://ollama/v1",
            "openrouter.ai/api/v1",
            "",
        ] {
            let e = checked_host(far).unwrap_err();
            assert!(e.contains(URL), "{far}: {e}");
        }
    }

    #[test]
    fn only_openrouter_gets_its_own_fields() {
        let router = read(&[(KEY, "k")]).unwrap().unwrap();
        let body = router.body("S", vec![json!({"role": "user", "content": "Q"})]);
        assert_eq!(body["messages"][0]["content"][0]["text"], "S");
        assert_eq!(body["provider"]["data_collection"], "deny");
        assert_eq!(body["reasoning"]["effort"], "low");
        let own = read(&[(URL, "http://ollama:1/v1"), (MODEL, "m")])
            .unwrap()
            .unwrap();
        let body = own.body("S", vec![json!({"role": "user", "content": "Q"})]);
        let keys: Vec<&String> = body.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["model", "messages", "tools"]);
        assert_eq!(body["messages"][0]["content"], "S");
        assert_eq!(body["messages"][1]["content"], "Q");
    }

    fn answer(finish: &str, message: Value) -> Reply {
        read_reply(&json!({"choices": [{"finish_reason": finish, "message": message}]})).unwrap()
    }

    #[test]
    fn an_answer_and_a_call_are_told_apart() {
        let r = answer(
            "stop",
            json!({"role": MODEL_ROLE, "content": " Так. ", "refusal": null}),
        );
        assert_eq!((r.end, r.text.as_str()), (HelperEnd::Answer, "Так."));
        assert!(r.calls.is_empty());
        let r = answer(
            "tool_calls",
            json!({"content": null, "reasoning_details": [{"signature": "s"}], "tool_calls": [
                {"id": "1", "type": "function", "function": {"name": "read", "arguments": "{\"method\":\"api.guide\"}"}},
                {"id": "2", "type": "function", "function": {"name": "read", "arguments": "{oops"}},
            ]}),
        );
        assert_eq!(r.end, HelperEnd::Calls);
        assert_eq!(
            r.calls[0].arguments.as_ref().unwrap()["method"],
            "api.guide"
        );
        assert!(r.calls[1].arguments.is_none(), "not JSON, but still a call");
        // what goes back to the model is what it said, reasoning included
        let turn: Value = serde_json::from_str(&r.turn).unwrap();
        assert_eq!(turn["role"], MODEL_ROLE);
        assert_eq!(turn["reasoning_details"][0]["signature"], "s");
        assert_eq!(turn["tool_calls"][1]["id"], "2");
    }

    #[test]
    fn a_cut_message_runs_no_call_and_a_refusal_is_not_an_answer() {
        let call =
            json!({"id": "1", "function": {"name": "read", "arguments": "{\"method\":\"x\"}"}});
        let r = answer("length", json!({"content": "Поч", "tool_calls": [call]}));
        assert_eq!(r.end, HelperEnd::Cut);
        assert!(
            r.calls.is_empty() && !r.turn.contains("tool_calls"),
            "{r:?}"
        );
        assert_eq!(
            answer("content_filter", json!({"content": ""})).end,
            HelperEnd::Refused
        );
        assert_eq!(
            answer("stop", json!({"content": "", "refusal": "no"})).end,
            HelperEnd::Refused
        );
        assert!(read_reply(&json!({"choices": []})).is_none());
    }
}
