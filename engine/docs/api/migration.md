<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `migration` — Перенесення з BAS / 1С

Довідники й залишки з файлів XLSX і CSV

[← Зміст](README.md). Методів: 5; типів документів: 0; звітів: 0. Для агента те саме дає `api.module {code: "migration"}`.

## Методи

- [`migration.analyze`](#migrationanalyze) — Розпізнавання файлів BAS / 1С: формат, кодування, вид таблиці, колонки
- [`migration.batch.list`](#migrationbatchlist) — Журнал перенесень організації
- [`migration.import`](#migrationimport) — Перенесення довідників і залишків з файлів BAS / 1С
- [`migration.preview`](#migrationpreview) — Попередній перегляд перенесення без збереження
- [`migration.template.get`](#migrationtemplateget) — XLSX-шаблон таблиць перенесення

### migration.analyze

Розпізнавання файлів BAS / 1С: формат, кодування, вид таблиці, колонки

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `files` | [об'єкт] | так | Файли | `["required","not_empty_list",{"list_of_objects":{"name":["required","trim","stri…` |
| `sheets` | [об'єкт] |  | Таблиці | `{"list_of_objects":{"file":["required","integer"],"sheet":[{"default":0},"intege…` |

Результат: об'єкт.
 Поля: `files`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Перенесення з BAS — невідомий рівень групування ОСВ і ОСВ без рівнів групування — помилки, невідома колонка списку не переноситься», крок 2):

```json
{"org":"$org","files":[{"name":"counterparties-extra-column.csv","content":"0J3QsNC50LzQtdC9…"}]}
→ {"files":[{"name":"counterparties-extra-column.csv","format":"csv","encoding":"utf-8","errors":[],"sheets":[{"sheet":0,"title":"","kind":"counterparties","kindLabel":"Контрагенти","confidence":18,"headerRow":1,"rowCount":1,"columns":[{"index":1,"header":"Найменування","field":"name","fieldLabel":"Найменування"},{"index":2,"header":"Код за ЄДРПОУ","field":"code","fieldLabel":"Код за ЄДРПОУ / РНОКПП"},{"index":3,"header":"Коментар","field":null,"fieldLabel":null}],"fields":[{"field":"name","label":"Найменування"},{"field":"fullName","label":"Повне найменування"},{"field":"code","label":"Код за Є…
```

Помилки з випадків:

- `1001` «Файли, рядок 1: поле «Вміст файлу»: некоректний base64» — Сценарій «Перенесення з BAS — помилки параметрів (1001, 1004)», крок 3

### migration.batch.list

Журнал перенесень організації

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `items`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Перенесення з BAS — повторний імпорт тих самих файлів без змін», крок 8):

```json
{"org":"$org"}
→ {"items":[{"id":"$id4","at":"2026-01-15T10:00:00Z","user":{"id":"$user:Система","name":"Система"},"date":"2025-12-31","files":[{"name":"counterparties-short.csv","size":205},{"name":"items.csv","size":685},{"name":"bank-accounts.csv","size":227}],"summary":{"counterparty":{"create":0,"update":0,"match":2,"duplicate":0,"skip":0},"contract":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"item":{"create":0,"update":0,"match":8,"duplicate":1,"skip":0},"unit":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"warehouse":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"pers…
```

### migration.import

Перенесення довідників і залишків з файлів BAS / 1С

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Перенести дані з BAS / 1С у базу: буде створено довідники й проведено документи; журнал `AUTO`/`IMPORT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `files` | [об'єкт] | так | Файли | `["required","not_empty_list",{"list_of_objects":{"name":["required","trim","stri…` |
| `date` | `Date` |  | Дата залишків | `"date"` |
| `sheets` | [об'єкт] |  | Таблиці | `{"list_of_objects":{"file":["required","integer"],"sheet":[{"default":0},"intege…` |
| `accounts` | [об'єкт] |  | Відповідність рахунків | `{"list_of_objects":{"from":["required","trim","string",{"max_length":10}],"to":"…` |
| `options` | об'єкт |  |  | `{"nested_object":{"update":[{"default":"FILL_EMPTY"},{"one_of":["FILL_EMPTY","OV…` |
| `expectedHash` | string |  | Відбиток перегляду | `"string"` |

Результат: об'єкт.
 Поля: `id`, `at`, `user`, `date`, `files`, `summary`, `documents`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Перенесення з BAS — номенклатура й одиниці виміру», крок 3):

```json
{"org":"$org","files":[{"name":"items.csv","content":"0J3QsNC50LzQtdC9…"}]}
→ {"id":"$id4","at":"2026-01-15T10:00:00Z","user":{"id":"$user:Система","name":"Система"},"date":null,"files":[{"name":"items.csv","size":685}],"summary":{"counterparty":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"contract":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"item":{"create":7,"update":1,"match":0,"duplicate":1,"skip":0},"unit":{"create":1,"update":0,"match":0,"duplicate":0,"skip":0},"warehouse":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"person":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"employee":{"create":0,"update":0,"match":0,…
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.12.2025. Документи з датою 31.12.2025 змінювати не можна» — Сценарій «Перенесення з BAS — попередження контролю і заборона змін на дату залишків», крок 2
- `1006` «Перенесення не виконано: 1 помилка. Виправте їх (див. попередній перегляд)» — Сценарій «Перенесення з BAS — договори контрагентів (власник, вид, валюта, організація)», крок 2
- `1005` «Дані в базі змінилися після попереднього перегляду — перегляньте ще раз» — Сценарій «Перенесення з BAS — попередній перегляд дорівнює імпорту і нічого не записує», крок 8

### migration.preview

Попередній перегляд перенесення без збереження

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`).

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `files` | [об'єкт] | так | Файли | `["required","not_empty_list",{"list_of_objects":{"name":["required","trim","stri…` |
| `date` | `Date` |  | Дата залишків | `"date"` |
| `sheets` | [об'єкт] |  | Таблиці | `{"list_of_objects":{"file":["required","integer"],"sheet":[{"default":0},"intege…` |
| `accounts` | [об'єкт] |  | Відповідність рахунків | `{"list_of_objects":{"from":["required","trim","string",{"max_length":10}],"to":"…` |
| `options` | об'єкт |  |  | `{"nested_object":{"update":[{"default":"FILL_EMPTY"},{"one_of":["FILL_EMPTY","OV…` |
| `expectedHash` | string |  | Відбиток перегляду | `"string"` |

Результат: об'єкт.
 Поля: `date`, `summary`, `items`, `accountMap`, `balances`, `errors`, `warnings`, `hash`, `batch`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перенесення з BAS — гривневий залишок 311 без IBAN знаходить рахунок з валютою «UAH» у картці», крок 1):

```json
{"org":"$org","date":"2025-12-31","files":[{"name":"balances-bank-hryvnia-no-iban.csv","content":"0KDQsNGF0YPQvdC+…"}]}
→ {"date":"2025-12-31","summary":{"counterparty":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"contract":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"item":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"unit":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"warehouse":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"person":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"employee":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"division":{"create":0,"update":0,"match":0,"duplicate":0,"skip":0},"position":{"create":0,"updat…
```

Помилки з випадків:

- `1001` «Поле «Організація»: некоректний ідентифікатор; Поле «Дата залишків»: некоректна дата (очікується РРРР-ММ-ДД); Не заповнено поле «Файли»» — Сценарій «Перенесення з BAS — помилки параметрів (1001, 1004)», крок 1
- `1004` «Організацію не знайдено» — Сценарій «Перенесення з BAS — помилки параметрів (1001, 1004)», крок 4

### migration.template.get

XLSX-шаблон таблиць перенесення

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `kinds` | [counterparties \| contracts \| items \| warehouses \| persons \| employees \| fixed_assets \| bank_accounts, …] |  | Види таблиць | `{"list_of":{"one_of":["counterparties","contracts","items","warehouses","persons…` |

Результат: об'єкт.
 Поля: `fileName`, `contentType`, `base64`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 19):

```json
{"kinds":["counterparties"]}
→ {"fileName":"Перенесення з BAS — шаблон.xlsx","contentType":"application/vnd.openxmlformats-officedocument.spreadsheetml.sheet","base64":"UEsDBBQACAAIAAAA…"}
```

