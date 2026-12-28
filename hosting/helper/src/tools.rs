//! What the model may ask the client to do. The server runs none of it: the client does, as the
//! person who asks, and with a token that only reads (`session.agentToken.create {access: "READ"}`).

use std::sync::LazyLock;

use serde_json::{Value, json};

/// Searches the help of the program.
pub const HELP_SEARCH: &str = "help_search";
/// Reads a page of the help or one section of it.
pub const HELP_PAGE: &str = "help_page";
/// Calls one method of the program that only reads.
pub const READ: &str = "read";
/// Fills in a document that the person checks and saves: the client opens it as an unsaved form.
pub const DRAFT: &str = "draft";

/// The names the client knows.
#[cfg(test)]
pub const ALL: [&str; 4] = [HELP_SEARCH, HELP_PAGE, READ, DRAFT];

/// The tools as the chat completions API takes them. The same bytes in every request, so the
/// provider keeps the beginning of the conversation in its cache.
pub fn declarations() -> &'static Value {
    static TOOLS: LazyLock<Value> = LazyLock::new(|| {
        json!([
            tool(
                HELP_SEARCH,
                "Пошук у довідці програми: «Можливості програми» і книга облікових правил. Дає сторінки з розділами (`anchor`) і уривками. Починайте з нього, коли питають, як щось зробити, де щось знайти чи чому програма так рахує.",
                json!({
                    "query": {"type": "string", "description": "Слова бухгалтера, 1–5 слів: «повернення від покупця», «ставка ПДВ», «361»"},
                }),
                &["query"],
            ),
            tool(
                HELP_PAGE,
                "Текст сторінки довідки. З `anchor` — лише цей розділ: так коротше й точніше. Довга сторінка приходить частинами: `next` передайте в `from`.",
                json!({
                    "id": {"type": "string", "description": "`id` сторінки з help_search"},
                    "anchor": {"type": "string", "description": "`anchor` розділу з help_search"},
                    "from": {"type": "integer", "description": "`next` попередньої частини"},
                }),
                &["id"],
            ),
            tool(
                READ,
                "Виклик одного методу API програми, що лише читає (x-effect NONE), або пробний запуск запису чи проведення документа (`dryRun: true` у params: програма виконає всі перевірки й нічого не збереже — так видно, чому документ не проводиться). Програма перевіряє права людини; запис вона відхилить. Коли не знаєте методу чи параметрів, спершу `api.guide {topic}` або `api.search {query}`, потім `api.method {name}`.",
                json!({
                    "method": {"type": "string", "description": "Назва методу: «report.run», «catalog.list», «api.guide»"},
                    "params": {"type": "object", "description": "Параметри методу за назвами", "additionalProperties": true},
                    "step": {"type": "string", "description": "Що ви зараз дивитеся, 2–6 слів для людини: «борги покупців», «залишки на рахунках»"},
                }),
                &["method", "params", "step"],
            ),
            tool(
                DRAFT,
                "Заповнює документ для людини. Програма перевіряє поля, підставляє похідні значення, рахує суми й показує людині картку з кнопкою, яка відкриває незаписану форму; у базі нічого не з'являється, доки людина сама не запише. Викликайте, коли просять створити, оформити чи заповнити документ, лише після того, як `read` дав поля виду документа (`api.method doc.save` і `meta.documentTypes`) та id з довідників. Відповідь: `shown` — чи є картка, `notAccepted` — чого програма не взяла (виправте й викличте ще раз), `missing` — обов'язкове, що лишилося порожнім, `warnings`, `totals` і номер `draft`.",
                json!({
                    "type": {"type": "string", "description": "Код виду документа"},
                    "open": {"type": "boolean", "description": "true — вписати у форму документа, відкриту на екрані; інакше новий документ"},
                    "date": {"type": "string", "description": "Дата документа, РРРР-ММ-ДД; без неї — сьогодні"},
                    "basedOn": {"type": "string", "description": "id документа-підстави: програма заповнить з нього решту"},
                    "comment": {"type": "string", "description": "Коментар, лише якщо людина його назвала"},
                    "header": {"type": "object", "description": "Поля шапки за назвами: посилання — id, суми й кількості — рядком з крапкою. З `open` клітинка наявного рядка — «таблиця[номер з 0].поле»", "additionalProperties": true},
                    "tables": {"type": "object", "description": "Табличні частини: назва → масив рядків. З `open` рядки додаються до наявних", "additionalProperties": true},
                    "fix": {"type": "integer", "description": "Номер `draft` з цієї ж відповіді, який треба замінити виправленим"},
                }),
                &["type"],
            ),
        ])
    });
    &TOOLS
}

fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": {
                "type": "object",
                "properties": properties,
                "required": required,
                "additionalProperties": false,
            },
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_is_declared_once_and_requires_only_its_own_fields() {
        let tools = declarations().as_array().unwrap();
        let names: Vec<&str> = tools
            .iter()
            .map(|t| t["function"]["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, ALL);
        for t in tools {
            let p = &t["function"]["parameters"];
            for field in p["required"].as_array().unwrap() {
                assert!(p["properties"][field.as_str().unwrap()].is_object(), "{t}");
            }
        }
    }
}
