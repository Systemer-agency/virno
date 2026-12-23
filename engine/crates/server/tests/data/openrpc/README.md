# Мета-схеми OpenRPC для тесту `tests/api_docs.rs`

Скопійовано без змін (08.11.2026), щоб тест перевіряв документ без мережі:

| Файл | Джерело |
|---|---|
| `openrpc-1.4.schema.json` | <https://raw.githubusercontent.com/open-rpc/spec/master/spec/1.4/schema.json> — репозиторій `open-rpc/spec`, файл `spec/1.4/schema.json`, останній коміт файлу `e51ee78e016254bb11d387480590fe2dce690347` (25.02.2026, OpenRPC 1.4.x) |
| `meta.json-schema.tools.json` | <https://meta.json-schema.tools/> — мета-схема JSON Schema, на яку посилається `definitions.JSONSchema` мета-схеми OpenRPC (`$ref: https://meta.json-schema.tools`) |

Оновлення: завантажити ті самі адреси й перезапустити `cargo test -p server --test api_docs`.
