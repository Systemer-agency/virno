//! What a use case says about itself besides its name, input and output: who it is for, how stable
//! it is, since which version it has had its name, which methods come before and after it in a
//! business flow and how it pages its result (the kit types [`rpc_kit::Audience`],
//! [`rpc_kit::Stability`], [`rpc_kit::Workflow`], [`rpc_kit::Paging`]), plus how the server titles
//! a long call of it («Сервер виконує: …»). The OpenRPC generator publishes these as `x-audience`,
//! `x-stability`, `x-since`, `x-workflow`, `x-paging`; the server renders [`title`] for
//! `notify.busy`.

use serde_json::Value;

pub use rpc_kit::{Audience, Paging, Stability, Workflow};

/// The API version that gave every method of the build its current name: the default
/// [`crate::usecase::Query::SINCE`].
pub const API_BASELINE: &str = "0.6.0";

/// The [`crate::usecase::Query::SINCE`] of a method named or added after [`API_BASELINE`]
/// (`x-since`): the version of the program in which the architecture was completed (the rules of
/// the books carry it too).
pub const API_NEXT: &str = "0.8.0";

/// Builds the Ukrainian title of a call for «Сервер виконує: …» (`notify.busy`) from the template
/// of a use case ([`crate::usecase::Query::TITLE`]) and the params of the call.
///
/// A `{param}` placeholder becomes the text of the param, `{param:month}` turns `2026-03` into the
/// month «03.2026», `{param:date}` turns `2026-03-01` into the date «01.03.2026», `{param:quoted}`
/// gives «text», and `{param:report}` gives the label of the report with that code
/// (`report_label`). A part in `[…]` is dropped if one of its placeholders is empty, so «Закриття
/// місяця[ {period:month}]» becomes «Закриття місяця» when there is no period.
pub fn title(
    template: &str,
    params: &Value,
    report_label: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once('[') {
        // saturate: a piece of a template without a value of its placeholders is left out
        out.push_str(&fill(before, params, report_label).unwrap_or_default());
        let Some((optional, tail)) = after.split_once(']') else {
            rest = after;
            break;
        };
        if let Some(part) = fill(optional, params, report_label) {
            out.push_str(&part);
        }
        rest = tail;
    }
    // saturate: a piece of a template without a value of its placeholders is left out
    out.push_str(&fill(rest, params, report_label).unwrap_or_default());
    out.trim().to_string()
}

/// `text` with its placeholders filled; `None` if one of them is empty.
fn fill(
    text: &str,
    params: &Value,
    report_label: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let mut complete = true;
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((placeholder, tail)) = after.split_once('}') else {
            // An unclosed `{` stays as it is.
            out.push('{');
            out.push_str(after);
            rest = "";
            break;
        };
        // saturate: a placeholder without a format is plain
        let (name, format) = placeholder.split_once(':').unwrap_or((placeholder, ""));
        let raw = match &params[name] {
            Value::String(s) => s.trim().to_string(),
            Value::Number(n) => n.to_string(),
            Value::Null | Value::Bool(_) | Value::Array(_) | Value::Object(_) => String::new(),
        };
        let value = if raw.is_empty() {
            None
        } else {
            match format {
                "month" => Some(match raw.split_once('-') {
                    Some((y, m)) => format!("{m}.{y}"),
                    None => raw,
                }),
                "date" => Some(match raw.parse::<chrono::NaiveDate>() {
                    Ok(d) => d.format("%d.%m.%Y").to_string(),
                    Err(_) => raw,
                }),
                "quoted" => Some(format!("«{raw}»")),
                "report" => report_label(&raw).map(|l| format!("«{l}»")),
                _ => Some(raw),
            }
        };
        match value {
            Some(v) => out.push_str(&v),
            None => complete = false,
        }
        rest = tail;
    }
    out.push_str(rest);
    complete.then_some(out)
}

/// The placeholders of a title template: `(param, format)`.
pub fn title_placeholders(template: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some((_, after)) = rest.split_once('{') {
        let Some((placeholder, tail)) = after.split_once('}') else {
            break;
        };
        // saturate: a placeholder without a format is plain
        let (name, format) = placeholder.split_once(':').unwrap_or((placeholder, ""));
        out.push((name.to_string(), format.to_string()));
        rest = tail;
    }
    out
}

/// The formats a title placeholder may have.
pub const TITLE_FORMATS: &[&str] = &["", "month", "date", "quoted", "report"];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn none(_: &str) -> Option<String> {
        None
    }

    #[test]
    fn titles_fill_placeholders_and_drop_empty_parts() {
        let p = json!({"period": "2026-03", "from": "2026-01-01", "to": "2026-03-31", "name": " Нова ", "year": 2026});
        assert_eq!(
            title("Закриття місяця[ {period:month}]", &p, &none),
            "Закриття місяця 03.2026"
        );
        assert_eq!(
            title("Закриття місяця[ {period:month}]", &json!({}), &none),
            "Закриття місяця"
        );
        assert_eq!(
            title("Закриття року[ {year}]", &p, &none),
            "Закриття року 2026"
        );
        assert_eq!(
            title(
                "Перепроведення документів[ за {from:date} – {to:date}]",
                &p,
                &none
            ),
            "Перепроведення документів за 01.01.2026 – 31.03.2026"
        );
        assert_eq!(
            title(
                "Перепроведення документів[ за {from:date} – {to:date}]",
                &json!({"from": "2026-01-01"}),
                &none
            ),
            "Перепроведення документів"
        );
        assert_eq!(
            title("Створення бази[ {name:quoted}]", &p, &none),
            "Створення бази «Нова»"
        );
        let label = |code: &str| (code == "trial_balance").then(|| "ОСВ".to_string());
        assert_eq!(
            title(
                "Формування звіту[ {code:report}]",
                &json!({"code": "trial_balance"}),
                &label
            ),
            "Формування звіту «ОСВ»"
        );
        assert_eq!(
            title(
                "Формування звіту[ {code:report}]",
                &json!({"code": "x"}),
                &label
            ),
            "Формування звіту"
        );
        assert_eq!(
            title_placeholders("A[ {period:month}] {year}"),
            vec![
                ("period".to_string(), "month".to_string()),
                ("year".to_string(), String::new())
            ]
        );
    }
}
