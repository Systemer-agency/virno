<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `server` — Сервер

Бази (режим app), вхід, сеанси

[← Зміст](README.md). Методів: 46; типів документів: 0; звітів: 0. Для агента те саме дає `api.module {code: "server"}`.

## Методи

- [`auth.firstUser.create`](#authfirstusercreate) — Перший користувач бази без користувачів і вхід від його імені
- [`auth.login`](#authlogin) — Вхід у базу від імені користувача
- [`auth.logout`](#authlogout) — Вихід: завершує сеанс
- [`auth.name.login`](#authnamelogin) — Вхід у базу за її назвою та ім'ям користувача
- [`auth.password.set`](#authpasswordset) — Пароль людини під час входу — перший або свій замість пароля від адміністратора — і вхід
- [`auth.status.get`](#authstatusget) — Стан входу: режим сервера, сеанс за токеном, остання база, мережевий доступ
- [`auth.user.list`](#authuserlist) — Користувачі бази для екрана входу і чи потрібен перший користувач
- [`bug.report`](#bugreport) — Повідомити про проблему: опис, знімок екрана й технічний журнал команді програми
- [`bug.token.check`](#bugtokencheck) — Перевірити токени GitHub для повідомлень про проблему: дійсні й мають доступ до репозиторіїв
- [`bug.token.get`](#bugtokenget) — Токени повідомлень про проблему: ваші чи вбудовані, логін GitHub, остання перевірка
- [`bug.token.reset`](#bugtokenreset) — Скинути власні токени повідомлень про проблему: знову вбудовані токени програми
- [`bug.token.set`](#bugtokenset) — Зберегти власні токени GitHub для повідомлень про проблему й перевірити їх
- [`help.page.get`](#helppageget) — Текст сторінки довідки або книги облікових правил
- [`help.page.list`](#helppagelist) — Сторінки довідки «Можливості програми» й книги облікових правил
- [`help.search`](#helpsearch) — Пошук у довідці «Можливості програми» й книзі облікових правил
- [`helper.reply`](#helperreply) — Відповідь помічника на запитання людини в програмі
- [`infobase.backup.create`](#infobasebackupcreate) — Створює резервну копію бази
- [`infobase.backup.list`](#infobasebackuplist) — Резервні копії бази, від найновішої
- [`infobase.copy`](#infobasecopy) — Копіює базу в нову базу
- [`infobase.create`](#infobasecreate) — Створює базу, порожню або з демо-шаблону; з firstUser — першого користувача і вхід
- [`infobase.delete`](#infobasedelete) — Переносить базу в кошик після резервної копії
- [`infobase.demo.extend`](#infobasedemoextend) — Дозаповнює демо-базу з обсягом наступними днями (до межі або до вчора)
- [`infobase.derived.check`](#infobasederivedcheck) — Звіряє похідні дані бази (обороти рахунків і регістрів за місяцями та інші таблиці drv_*) з перерахунком з книги
- [`infobase.derived.rebuild`](#infobasederivedrebuild) — Перебудовує всі похідні дані бази з книги однією транзакцією; первинних даних і проводок не змінює
- [`infobase.list`](#infobaselist) — Список баз теки даних
- [`infobase.listAll`](#infobaselistall) — Список усіх баз теки даних для адміністратора програми
- [`infobase.rename`](#infobaserename) — Перейменовує базу
- [`infobase.reset`](#infobasereset) — Скидає базу після резервної копії: порожня або демо-шаблон
- [`infobase.restore`](#infobaserestore) — Відновлює базу з резервної копії після копії поточного стану
- [`infobase.reveal`](#infobasereveal) — Відкриває теку бази у файловому менеджері
- [`infobase.template.list`](#infobasetemplatelist) — Шаблони демо-підприємств для нової бази
- [`server.adminPassword.set`](#serveradminpasswordset) — Задає пароль адміністратора програми: уперше — на цьому комп'ютері, далі — з чинним
- [`server.agentSetup.get`](#serveragentsetupget) — Підключення ШІ-агента: справжня адреса API цього сервера і шлях до програми ledgerd
- [`server.consent.get`](#serverconsentget) — Згода першого запуску: чи питає її збірка і який номер тексту прийнято
- [`server.consent.set`](#serverconsentset) — Дати згоду першого запуску (номер її тексту)
- [`server.journal.list`](#serverjournallist) — Журнал серверних дій, новіші першими
- [`server.network.get`](#servernetworkget) — Мережевий доступ: налаштування, чи слухає сервер мережу зараз, адреси для колег
- [`server.network.set`](#servernetworkset) — Увімкнути або вимкнути доступ з локальної мережі (після перезапуску)
- [`server.referenceData.applyAll`](#serverreferencedataapplyall) — Застосувати довідкові дані до всіх баз
- [`server.referenceData.upload`](#serverreferencedataupload) — Завантажити пакет довідкових даних з файлу
- [`server.shutdown`](#servershutdown) — Завершує роботу програми (режим app); лише з комп'ютера, де її запущено
- [`server.updateCheck.get`](#serverupdatecheckget) — Нові версії програми: поточна версія, останній випуск, чи вийшла новіша
- [`server.updateCheck.set`](#serverupdatecheckset) — Увімкнути чи вимкнути перевірку нових версій або відкласти повідомлення про версію
- [`session.agentToken.create`](#sessionagenttokencreate) — Делегований токен агента від свого сеансу: на хвилини, з правами людини
- [`session.end`](#sessionend) — Завершити сеанс іншого користувача цієї бази
- [`session.list`](#sessionlist) — Сеанси поточної бази: хто працює, з якого комп'ютера, що відкрито
- [`support.identity.get`](#supportidentityget) — Підписана особа людини для панелі підтримки Supporter

### auth.firstUser.create

Перший користувач бази без користувачів і вхід від його імені

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `baseId` | string | так | База | `["trim","required","string"]` |
| `name` | string | так | Ім'я | `["trim","required","string",{"max_length":100}]` |
| `password` | string | так | Пароль | `["required","string",{"max_length":128}]` |
| `serverPassword` | string | так | Пароль адміністратора програми | `["required","string",{"max_length":128}]` |
| `position` | string |  | Посада | `["trim","string",{"max_length":100}]` |

Результат: об'єкт.
 Поля: `token`, `session`, `metaHash`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 46):

```json
{"baseId":"$branch","name":"Олег Касир","password":"пароль-касира","serverPassword":"пароль-адміністратора"}
→ {"session":{"id":"$session:branch","base":{"id":"$branch","name":"Філія"},"user":{"id":"$id5","name":"Олег Касир","hasPassword":true},"since":"2026-11-02T10:00:00Z"}}
```

### auth.login

Вхід у базу від імені користувача

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `baseId` | string | так | База | `["trim","required","string"]` |
| `userId` | `Id` | так | Користувач | `["required","uuid"]` |
| `password` | string |  | Пароль | `"string"` |

Результат: об'єкт.
 Поля: `token`, `session`, `metaHash`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 49):

```json
{"baseId":"$base","userId":"$user:accountant","password":"пароль-ірини"}
→ {"session":{"id":"$id6","base":{"id":"$base","name":"Приклад 2026"},"user":{"id":"$user:accountant","name":"Ірина Бухгалтер","hasPassword":true},"since":"2026-11-02T10:00:00Z"}}
```

Помилки з випадків:

- `1006` «Адміністратор бази просить задати свій пароль: введіть новий пароль двічі» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 38

### auth.logout

Вихід: завершує сеанс

вид `COMMAND`; ефект `ACCESS`; квитанція `NONE`; журнал `AUTO`/`USERS`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `ok`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 35):

```json
{}
→ {"ok":true}
```

### auth.name.login

Вхід у базу за її назвою та ім'ям користувача

> Для сервера, який не показує переліку баз і людей до входу (auth.status.get → loginByName). Регістр літер, пробіли, лапки, апострофи й дефіси в назвах не мають значення. Невідома база, невідоме ім'я й неправильний пароль мають одну відповідь — 1001 на полі password. 1006 PASSWORD_CHANGE_REQUIRED містить baseId і userId для auth.password.set.

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `base` | string | так | Назва бази | `["trim","required","string",{"max_length":200}]` |
| `user` | string | так | Ваше ім'я | `["trim","required","string",{"max_length":200}]` |
| `password` | string |  | Пароль | `"string"` |

Результат: об'єкт.
 Поля: `token`, `session`, `metaHash`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: вхід за назвою бази», крок 1):

```json
{"base":"приклад 2026","user":"Ірина Бухгалтер","password":"пароль-ірини"}
→ {"session":{"id":"$id6","base":{"id":"$base","name":"Приклад 2026"},"user":{"id":"$user:accountant","name":"Ірина Бухгалтер","hasPassword":true},"since":"2026-11-02T10:00:00Z"}}
```

Помилки з випадків:

- `1001` «Неправильна назва бази, ім'я або пароль» — Сценарій «Рівень сервера: вхід за назвою бази», крок 2
- `1006` «Адміністратор бази просить задати свій пароль: введіть новий пароль двічі» — Сценарій «Рівень сервера: вхід за назвою бази», крок 3

### auth.password.set

Пароль людини під час входу — перший або свій замість пароля від адміністратора — і вхід

> Людина без пароля: лише на цьому комп'ютері (ledgerd app), з паролем адміністратора програми або в сеансі адміністратора бази (право «Користувачі й ролі»); з мережі без них — 1007 ADMIN_SETS_PASSWORD. Людина, якій адміністратор задав пароль із позначкою «попросити змінити» (auth.login — 1006 PASSWORD_CHANGE_REQUIRED): поточний пароль — той, що дав адміністратор, новий — інший. Людина зі своїм паролем — 1006 PASSWORD_ALREADY_SET.

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `baseId` | string | так | База | `["trim","required","string"]` |
| `userId` | `Id` | так | Користувач | `["required","uuid"]` |
| `password` | string | так | Пароль | `["required","string",{"max_length":128}]` |
| `currentPassword` | string |  | Пароль від адміністратора | `["string",{"max_length":128}]` |
| `serverPassword` | string |  | Пароль адміністратора програми | `["string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `token`, `session`, `metaHash`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 39):

```json
{"baseId":"$base","userId":"$user:newcomer","currentPassword":"пароль-від-адміна","password":"пароль-марії"}
→ {"session":{"id":"$id2","base":{"id":"$base","name":"Приклад 2026"},"user":{"id":"$user:newcomer","name":"Марія Нова","hasPassword":true},"since":"2026-11-02T10:00:00Z"}}
```

Помилки з випадків:

- `1006` «Пароль уже задано: увійдіть із ним» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 41

### auth.status.get

Стан входу: режим сервера, сеанс за токеном, остання база, мережевий доступ

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `mode`, `authenticated`, `session`, `agent`, `lastBase`, `loginByName`, `network`, `serverAdmin`, `bugReportWithoutLogin`, `extensions`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 6):

```json
{}
→ {"mode":"optional","authenticated":true,"session":{"id":"$id1","base":{"id":"$base","name":"Приклад"},"user":{"id":"$user:accountant","name":"Ірина Бухгалтер","hasPassword":true},"since":"2026-11-02T10:00:00Z"},"lastBase":"$base","loginByName":false,"network":{"enabled":false,"local":true},"serverAdmin":{"passwordSet":true,"source":"CATALOG","setAt":"2026-11-02T10:00:00Z","canSetFirst":false},"bugReportWithoutLogin":true}
```

### auth.user.list

Користувачі бази для екрана входу і чи потрібен перший користувач

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `baseId` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `base`, `needsFirstUser`, `canSetFirstPassword`, `users`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 7):

```json
{"baseId":"$base"}
→ {"base":{"id":"$base","name":"Приклад"},"needsFirstUser":false,"canSetFirstPassword":true,"users":[{"id":"$user:accountant","name":"Ірина Бухгалтер","position":"Головний бухгалтер","hasPassword":true}]}
```

### bug.report

Повідомити про проблему: опис, знімок екрана й технічний журнал команді програми

> Повідомлення про проблему: надсилає опис, знімок екрана й технічний журнал (дані бази — лише з позначкою «Додати дані з бази») на сервер повідомлень програми або ставить у чергу, якщо немає зв'язку; без входу — лише на комп'ютері, де запущено програму.

вид `COMMAND`; ефект `EXTERNAL`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `title` | string | так | Що сталося | `["trim","required","string",{"max_length":200}]` |
| `context` | `BugReportContext` | так | Контекст | `["required","object"]` |
| `description` | string |  | Опис | `["trim","string",{"max_length":20000}]` |
| `contact` | string |  | Контакт для відповіді | `["trim","string",{"max_length":200}]` |
| `includeData` | boolean |  | Додати дані з бази | `"boolean"` |
| `screenshot` | string |  | Знімок екрана | `["string",{"max_length":11200000}]` |
| `source` | APP \| AGENT |  | Джерело | `{"one_of":["APP","AGENT"]}` |
| `labels` | [об'єкт] |  | Мітки | `{"list_of":["trim","required",{"like":"^[a-z0-9][a-z0-9:._-]{0,49}$"}]}` |

Результат: об'єкт.
 Поля: `number`, `url`, `queued`, `id`, `reason`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 30):

```json
{"title":"Не друкується акт","description":"Після запису акта кнопка «Друк» неактивна","context":{"route":"/documents","appVersion":"0.24.1"}}
→ {"queued":true,"id":"$report","reason":"на цьому сервері не задано токенів GitHub для повідомлень"}
```

### bug.token.check

Перевірити токени GitHub для повідомлень про проблему: дійсні й мають доступ до репозиторіїв

вид `COMMAND`; ефект `EXTERNAL`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `issuesToken` | string |  | Токен для повідомлень | `["trim","string",{"max_length":255},{"like":"^[A-Za-z0-9_]*$"}]` |
| `filesToken` | string |  | Токен для файлів | `["trim","string",{"max_length":255},{"like":"^[A-Za-z0-9_]*$"}]` |

Результат: об'єкт.
 Поля: `state`, `issues`, `files`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 32):

```json
{"issuesToken":"ghp_example_token_1234"}
→ {"state":{"issues":{"source":"NONE","configured":false,"builtIn":false},"files":{"source":"NONE","configured":false,"builtIn":false},"repo":"example-org/oblik","filesRepo":"example-org/oblik-bug-files","webUrl":"http://127.0.0.1:9","canChange":true},"issues":{"ok":false,"code":"NETWORK","message":"Не вдалося перевірити: немає зв'язку з GitHub: io: Connection refused (os error 111). Перевірте з'єднання з інтернетом і спробуйте ще раз"}}
```

### bug.token.get

Токени повідомлень про проблему: ваші чи вбудовані, логін GitHub, остання перевірка

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `issues`, `files`, `repo`, `filesRepo`, `webUrl`, `author`, `canChange`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 31):

```json
{}
→ {"issues":{"source":"NONE","configured":false,"builtIn":false},"files":{"source":"NONE","configured":false,"builtIn":false},"repo":"example-org/oblik","filesRepo":"example-org/oblik-bug-files","webUrl":"http://127.0.0.1:9","canChange":true}
```

### bug.token.reset

Скинути власні токени повідомлень про проблему: знову вбудовані токени програми

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `issues`, `files`, `repo`, `filesRepo`, `webUrl`, `author`, `canChange`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 34):

```json
{"serverPassword":"пароль-адміністратора"}
→ {"issues":{"source":"NONE","configured":false,"builtIn":false},"files":{"source":"NONE","configured":false,"builtIn":false},"repo":"example-org/oblik","filesRepo":"example-org/oblik-bug-files","webUrl":"http://127.0.0.1:9","canChange":true}
```

### bug.token.set

Зберегти власні токени GitHub для повідомлень про проблему й перевірити їх

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |
| `issuesToken` | string |  | Токен для повідомлень | `["trim","string",{"max_length":255},{"like":"^[A-Za-z0-9_]*$"}]` |
| `filesToken` | string |  | Токен для файлів | `["trim","string",{"max_length":255},{"like":"^[A-Za-z0-9_]*$"}]` |

Результат: об'єкт.
 Поля: `state`, `issues`, `files`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 33):

```json
{"issuesToken":"ghp_example_token_1234","serverPassword":"пароль-адміністратора"}
→ {"state":{"issues":{"source":"USER","configured":true,"last4":"1234","checkedAt":"2026-11-02T10:00:00Z","checkError":"Не вдалося перевірити: немає зв'язку з GitHub: io: Connection refused (os error 111). Перевірте з'єднання з інтернетом і спробуйте ще раз","builtIn":false},"files":{"source":"NONE","configured":false,"builtIn":false},"repo":"example-org/oblik","filesRepo":"example-org/oblik-bug-files","webUrl":"http://127.0.0.1:9","canChange":true},"issues":{"ok":false,"code":"NETWORK","message":"Не вдалося перевірити: немає зв'язку з GitHub: io: Connection refused (os error 111). Перевірте з'є…
```

### help.page.get

Текст сторінки довідки або книги облікових правил

> Понад 32 КБ текст іде частинами: next — from наступного виклику. Розділ (правило книги) — anchor з headings або з help.search.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | об'єкт | так | Сторінка | `["trim","required",{"max_length":200}]` |
| `anchor` | об'єкт |  | Розділ сторінки | `["trim",{"max_length":200}]` |
| `from` | integer |  | З рядка | `["integer",{"min_number":0}]` |

Результат: об'єкт.
 Поля: `id`, `part`, `title`, `section`, `parent`, `status`, `partNumber`, `partCount`, `anchor`, `markdown`, `headings`, `size`, `from`, `next`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 20):

```json
{"id":"about","anchor":"help-api"}
→ {"id":"about","part":"FEATURES","title":"Про тестову версію","status":"PARTIAL","anchor":"help-api","markdown":"### Довідка для ШІ-агентів і скриптів {#help-api}\n\nТу саму довідку читають і ШІ-агенти та скрипти — через API програми. Її\nвбудовано в програму, тож агент читає той самий текст, що й бухгалтер, і\nсаме тієї версії, що запущена.\n\n- `help.page.list` — перелік сторінок довідки (`part`: `FEATURES` — лише…","headings":[{"level":3,"text":"Довідка для ШІ-агентів і скриптів","anchor":"help-api"},{"level":4,"text":"Як перевірити результат","anchor":"help-api-test"},{"level":4,"text":"Обм…
```

Помилки з випадків:

- `1004` «Сторінку довідки «no-such-page» не знайдено. Перелік — help.page.list, пошук — help.search» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 21

### help.page.list

Сторінки довідки «Можливості програми» й книги облікових правил

> Текст сторінки — help.page.get {id}, пошук — help.search {query}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `part` | FEATURES \| BOOK |  | Частина довідки | `{"one_of":["FEATURES","BOOK"]}` |

Результат: об'єкт.
 Поля: `pages`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 19):

```json
{"part":"FEATURES"}
→ {"pages":[{"id":"about","part":"FEATURES","title":"Про тестову версію","status":"PARTIAL"},{"id":"platform","part":"FEATURES","title":"Платформа і рушій","status":"READY"},{"id":"mobile","part":"FEATURES","title":"Телефон і планшет","status":"PARTIAL"}]}
```

### help.search

Пошук у довідці «Можливості програми» й книзі облікових правил

> Кожне слово запиту (до 10 різних) — початок слова сторінки; код об'єкта з підкресленням і номер пункту з крапкою (198.5) — одне слово; скорочення BAS (ПН, ОСВ, ЗП) шукаються й розгорнутими. Розділ уривка — help.page.get {id, anchor}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `query` | об'єкт | так | Запит | `["trim","required",{"max_length":200}]` |
| `part` | FEATURES \| BOOK |  | Частина довідки | `{"one_of":["FEATURES","BOOK"]}` |
| `limit` | integer |  | Скільки сторінок | `["positive_integer",{"max_number":50}]` |

Результат: об'єкт.
 Поля: `words`, `synonyms`, `total`, `hits`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 22):

```json
{"query":"ПН","part":"FEATURES","limit":1}
→ {"words":["пн"],"synonyms":[{"abbreviation":"ПН","expansion":"податкова накладна"}],"total":31,"hits":[{"id":"vat","part":"FEATURES","title":"ПДВ","section":"vat","status":"READY","score":12,"excerpts":[{"heading":"Податкова накладна","anchor":"doc-vat.tax_invoice","text":"…70,00, а не 178,33 (п. 193.1, 198.3 ПКУ; сам **податковий** кредит дає зареєстрована ПН постачальника, п. 198.6), — і для повернення авансу покупцю чи від…"},{"heading":"Вхідна податкова накладна","anchor":"doc-vat.incoming_tax_invoice","text":"**Податковий** кредит за ПН постачальника, зареєстрованою в ЄРПН: Дт 641 Кт 644.…
```

### helper.reply

Відповідь помічника на запитання людини в програмі

> Розмову тримає клієнт і надсилає повністю. calls виконує він сам, від імені людини, і повертає результати наступним викликом. Сервер розмови не зберігає й базу для неї не читає.

вид `COMMAND`; ефект `EXTERNAL`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `messages` | [об'єкт] | так | Розмова | `["required",{"list_of_objects":{"role":["required",{"one_of":["USER","HELPER","T…` |

Результат: об'єкт.
 Поля: `text`, `calls`, `turn`, `end`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

### infobase.backup.create

Створює резервну копію бази

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `file`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 24):

```json
{"id":"$base"}
→ {"file":"$backup"}
```

### infobase.backup.list

Резервні копії бази, від найновішої

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `id`, `backups`, `offsite`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 25):

```json
{"id":"$base"}
→ {"id":"$base","backups":[{"file":"$backup","createdAt":"2026-11-02T10:00:00Z","reason":"manual","sizeBytes":4947968}]}
```

### infobase.copy

Копіює базу в нову базу

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `name` | об'єкт | так | Назва бази | `["trim","required",{"max_length":100}]` |

Результат: об'єкт.
 Поля: `id`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 29):

```json
{"id":"$base","name":"Навчальна"}
→ {"id":"$copy"}
```

### infobase.create

Створює базу, порожню або з демо-шаблону; з firstUser — першого користувача і вхід

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `name` | об'єкт | так | Назва бази | `["trim","required",{"max_length":100}]` |
| `template` | empty \| demo_trade \| demo_trade_retail \| demo_production \| demo_fop3 \| demo_it_diia | так | Шаблон бази | `["trim","required",{"one_of":["empty","demo_trade","demo_trade_retail","demo_pro…` |
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |
| `year` | integer |  | Рік демо-даних | `"positive_integer"` |
| `volume` | OFF \| SMOKE \| FULL |  | Обсяг демо-даних | `["trim",{"one_of":["OFF","SMOKE","FULL"]}]` |
| `through` | string |  | Демо-дані до | `["trim","string"]` |
| `firstUser` | об'єкт |  | Перший користувач | `{"nested_object":{"name":["trim","required","string",{"max_length":100}],"positi…` |

Результат: об'єкт.
 Поля: `id`, `token`, `session`, `seeding`, `metaHash`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 45):

```json
{"name":"Філія","template":"empty","serverPassword":"пароль-адміністратора"}
→ {"id":"$branch"}
```

Помилки з випадків:

- `1007` «Пароль адміністратора програми ще не задано. Задайте його на екрані першого запуску програми» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 3

### infobase.delete

Переносить базу в кошик після резервної копії

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; **спитайте людину**: Видалити базу з переліку й з диска (резервні копії лишаються); **звичайним шляхом не відкотити** (`DELETES_BASE`); журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `confirm` | string | так | Назва бази для підтвердження | `["required","string"]` |
| `force` | boolean |  | Завершити сеанси інших користувачів | `"boolean"` |
| `serverPassword` | string |  |  | `["string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `trashPath`, `backup`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 47):

```json
{"id":"$branch","confirm":"Філія","force":true}
→ {"trashPath":"trash/$branch-2026-11-02_10-00-00","backup":"2026-11-02_10-00-00_before-delete.db"}
```

### infobase.demo.extend

Дозаповнює демо-базу з обсягом наступними днями (до межі або до вчора)

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `stop` | boolean |  | Зупинити заповнення | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `seeding`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 43):

```json
{"id":"$volume"}
→ {"seeding":{"volume":"SMOKE","from":"2025-01","through":"2025-02","cursor":"2025-02-28","complete":true,"months":2,"monthsDone":2,"image":false,"requested":"2025-02"}}
```

Помилки з випадків:

- `1007` «Дію над цією базою виконує лише той, хто в ній працює: увійдіть у неї» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 44

### infobase.derived.check

Звіряє похідні дані бази (обороти рахунків і регістрів за місяцями та інші таблиці drv_*) з перерахунком з книги

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `ok`, `derived`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 27):

```json
{"id":"$base"}
→ {"ok":true,"derived":[{"name":"drv_core_gl_totals","title":"Обороти рахунків за місяцями","version":2,"built":2,"builtAt":"2026-11-02T10:00:00Z","ok":true,"problems":[]},{"name":"drv_core_gl_sub1_totals","title":"Обороти рахунків за першою аналітикою за місяцями","version":2,"built":2,"builtAt":"2026-11-02T10:00:00Z","ok":true,"problems":[]},{"name":"drv_core_gl_analytics_totals","title":"Обороти рахунків за аналітикою R за місяцями","version":1,"built":1,"builtAt":"2026-11-02T10:00:00Z","ok":true,"problems":[]}]}
```

Помилки з випадків:

- `1004` «Базу «no-such-base» не знайдено в реєстрі баз» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 55

### infobase.derived.rebuild

Перебудовує всі похідні дані бази з книги однією транзакцією; первинних даних і проводок не змінює

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `rebuilt`, `durationMs`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 28):

```json
{"id":"$base"}
→ {"rebuilt":["drv_core_gl_totals","drv_core_gl_sub1_totals","drv_core_gl_analytics_totals"]}
```

Помилки з випадків:

- `1004` «Базу «no-such-base» не знайдено в реєстрі баз» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 56

### infobase.list

Список баз теки даних

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `dataDir`, `bases`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 2):

```json
{}
→ {"dataDir":"<path>","bases":[]}
```

### infobase.listAll

Список усіх баз теки даних для адміністратора програми

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `dataDir`, `bases`, `offsite`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: вхід за назвою бази», крок 4):

```json
{"serverPassword":"пароль-адміністратора"}
→ {"bases":[{"id":"$base","name":"Приклад 2026","template":"demo_trade","templateYear":2026,"createdAt":"2026-11-02T10:00:00Z","lastOpenedAt":"2026-11-02T10:00:00Z","sizeBytes":48234496,"schemaVersion":"migration_e9_001"},{"id":"$branch","name":"Філія","template":"empty","templateYear":null,"createdAt":"2026-11-02T10:00:00Z","lastOpenedAt":"2026-11-02T10:00:00Z","sizeBytes":3145728,"schemaVersion":"migration_e9_001"}]}
```

### infobase.rename

Перейменовує базу

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `name` | об'єкт | так | Назва бази | `["trim","required",{"max_length":100}]` |

Результат: об'єкт.
 Поля: `id`, `name`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 23):

```json
{"id":"$base","name":"Приклад 2026"}
→ {"id":"$base","name":"Приклад 2026"}
```

### infobase.reset

Скидає базу після резервної копії: порожня або демо-шаблон

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; **спитайте людину**: Скинути базу: усі дані бази буде видалено (перед цим робиться резервна копія). Підтвердьте назвою бази; **звичайним шляхом не відкотити** (`WIPES_BASE`); журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `confirm` | string | так | Назва бази для підтвердження | `["required","string"]` |
| `mode` | empty \| template | так | Якою стане база | `["required",{"one_of":["empty","template"]}]` |
| `template` | string |  | Шаблон бази | `["trim","string"]` |
| `year` | integer |  | Рік демо-даних | `"positive_integer"` |
| `volume` | OFF \| SMOKE \| FULL |  | Обсяг демо-даних | `["trim",{"one_of":["OFF","SMOKE","FULL"]}]` |
| `through` | string |  | Демо-дані до | `["trim","string"]` |
| `force` | boolean |  | Завершити сеанси інших користувачів | `"boolean"` |
| `serverPassword` | string |  |  | `["string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `backup`, `seeding`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 48):

```json
{"id":"$base","confirm":"Приклад 2026","mode":"empty"}
→ {"backup":"2026-11-02_10-00-00_before-reset.db"}
```

### infobase.restore

Відновлює базу з резервної копії після копії поточного стану

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; **спитайте людину**: Відновити базу з резервної копії: поточні дані бази буде замінено; **звичайним шляхом не відкотити** (`REPLACES_BASE`); журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |
| `backup` | string | так | Резервна копія | `["trim","required","string"]` |
| `confirm` | string | так | Назва бази для підтвердження | `["required","string"]` |
| `force` | boolean |  | Завершити сеанси інших користувачів | `"boolean"` |

Результат: об'єкт.
 Поля: `backup`, `restored`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 54):

```json
{"id":"$base","backup":"$backup","confirm":"Приклад 2026","force":true}
→ {"backup":"2026-11-02_10-00-00_before-restore.db","restored":"$backup"}
```

Помилки з випадків:

- `1006` «У базі зараз працюють: Ірина Бухгалтер (з 10:00, цей комп'ютер). Попросіть їх вийти або повторіть із «Завершити їхні сеанси»» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 53

### infobase.reveal

Відкриває теку бази у файловому менеджері

вид `COMMAND`; ефект `EXTERNAL`; квитанція `NONE`; журнал `AUTO`/`BASE`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | База | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 26):

```json
{"id":"$base"}
→ {"ok":true}
```

### infobase.template.list

Шаблони демо-підприємств для нової бази

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: [`BaseTemplate`].

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 1):

```json
{}
→ [{"code":"demo_trade","label":"ТОВ «Приклад Трейд» (торгівля)","description":"Оптова торгівля, платник ПДВ, ФІФО, загальна система оподаткування: документи за рік, імпорт, валюта, ОЗ, зарплата, 12 закритих місяців і закриття року","card":"…","available":true,"years":"…","workingPeriodHint":"2025-12","defaultYear":2025,"periods":"…","volume":"…"},{"code":"demo_trade_retail","label":"ТОВ «Приклад Трейд» з магазином (торгівля і роздріб)","description":"Той самий рік оптової торгівлі і магазин з обліком товарів за цінами продажу: передача в магазин, Z-звіт (готівка і картка), еквайринг, інкасація,…
```

### server.adminPassword.set

Задає пароль адміністратора програми: уперше — на цьому комп'ютері, далі — з чинним

вид `ADMIN`; ефект `ADMIN`; квитанція `NONE`; журнал `AUTO`/`OTHER`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `password` | string | так | Пароль адміністратора програми | `["required","string",{"max_length":128}]` |
| `serverPassword` | string |  | Чинний пароль адміністратора програми | `["string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 4):

```json
{"password":"пароль-адміністратора"}
→ {"ok":true}
```

### server.agentSetup.get

Підключення ШІ-агента: справжня адреса API цього сервера і шлях до програми ledgerd

> Адреса `POST /rpc` з фактичним портом запущеного сервера — для підстановки `{{url}}` у тексті `api.prompt` і для агента, що сам надсилає запити з токеном у `Authorization: Bearer`; `channels` — канали агентів, які змонтувала ця збірка (назва й адреса; порожньо, якщо каналів у збірці немає). `executable` — шлях до виконуваного файла `ledgerd`, `dataDir` — тека даних запущеної програми (`OBLIK_DATA_DIR`; `null` у `ledgerd serve`, де теки даних немає): для програми-агента, що сама запускає команду `ledgerd`. Лише для людини: токену агента — 1007 `FORBIDDEN`. Шляхи повертаються тільки на комп'ютері, де запущено програму (`local: true`), не потрапляють у журнал змін і у повідомлення про проблему.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `rpcUrl`, `channels`, `executable`, `dataDir`, `local`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 13):

```json
{}
→ {"rpcUrl":"http://127.0.0.1:17399/rpc","channels":[],"executable":"/opt/oblik/ledgerd","dataDir":"/var/lib/oblik","local":true}
```

### server.consent.get

Згода першого запуску: чи питає її збірка і який номер тексту прийнято

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `required`, `acceptedVersion`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 58):

```json
{}
→ {"required":true}
```

### server.consent.set

Дати згоду першого запуску (номер її тексту)

вид `COMMAND`; ефект `PREFERENCES`; квитанція `NONE`; журнал `AUTO`/`OTHER`; лише в режимі DESKTOP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `version` | integer | так | Номер тексту згоди | `["required","positive_integer",{"max_number":100000}]` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 59):

```json
{"version":1}
→ {"ok":true}
```

### server.journal.list

Журнал серверних дій, новіші першими

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |
| `limit` | integer |  | Скільки рядків | `["positive_integer",{"max_number":500}]` |
| `before` | integer |  | Старіші за рядок | `"positive_integer"` |

Результат: об'єкт.
 Поля: `items`, `nextBefore`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 62):

```json
{"serverPassword":"пароль-адміністратора","limit":5}
→ {"items":[{"id":14,"at":"2026-11-02T10:00:00Z","action":"BASE_RESTORED","outcome":"DONE","via":"RPC","peer":"local","baseId":"$base","baseName":"Приклад 2026","user":{"baseId":"$base","id":"$user:accountant","name":"Ірина Бухгалтер"},"details":{"backup":"$backup","before":"2026-11-02_10-00-00_before-restore.db"}},{"id":13,"at":"2026-11-02T10:00:00Z","action":"BASE_RESET","outcome":"DONE","via":"RPC","peer":"local","baseId":"$base","baseName":"Приклад 2026","user":{"baseId":"$base","id":"$user:accountant","name":"Ірина Бухгалтер"},"details":{"backup":"2026-11-02_10-00-00_before-reset.db","templ…
```

### server.network.get

Мережевий доступ: налаштування, чи слухає сервер мережу зараз, адреси для колег

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `enabled`, `active`, `bind`, `port`, `addresses`, `hostnames`, `idleHours`, `restartRequired`, `usersWithoutPassword`, `local`, `fixedByEnvironment`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 11):

```json
{}
→ {"enabled":false,"active":false,"bind":"0.0.0.0","port":17399,"addresses":["http://192.0.2.1:17399/"],"hostnames":[],"idleHours":12,"restartRequired":false,"usersWithoutPassword":0,"local":true}
```

### server.network.set

Увімкнути або вимкнути доступ з локальної мережі (після перезапуску)

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; **спитайте людину**: Змінити мережевий доступ до програми: інші комп'ютери зможуть (або перестануть) підключатися; журнал `AUTO`/`OTHER`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `enabled` | boolean | так | Мережевий доступ | `["required","boolean"]` |
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |
| `hostnames` | [string] |  | Додаткові імена комп'ютера | `{"list_of":["trim","string",{"max_length":63}]}` |
| `idleHours` | integer |  | Завершувати неактивний сеанс через, год | `["positive_integer",{"max_number":168}]` |

Результат: об'єкт.
 Поля: `restartRequired`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 12):

```json
{"enabled":true,"hostnames":["buh-pc"],"idleHours":8,"serverPassword":"пароль-адміністратора"}
→ {"restartRequired":true}
```

### server.referenceData.applyAll

Застосувати довідкові дані до всіх баз

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`OTHER`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `started`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 18):

```json
{"serverPassword":"пароль-адміністратора"}
→ {"started":false}
```

### server.referenceData.upload

Завантажити пакет довідкових даних з файлу

вид `ADMIN`; ефект `ADMIN`; квитанція `RECORD`; журнал `AUTO`/`OTHER`; лише в режимі APP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `file` | string | так | Файл пакета (base64) | `["required","string"]` |
| `serverPassword` | string | так |  | `["required","string",{"max_length":128}]` |

Результат: об'єкт.
 Поля: `pack`, `title`, `version`, `checkedThrough`, `signedBy`, `sets`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 14):

```json
{"file":"UEsDBBQAAAAIAAAA…","serverPassword":"пароль-адміністратора"}
→ {"pack":"ua-classifiers-test","title":"Довідкові дані для тестів (підмножина, тестовий ключ)","version":"2026.12.2","checkedThrough":"2026-12-15","signedBy":"test-2026","sets":[{"code":"cash.kyiv_payees","title":"Отримувачі податків районів м. Києва (демо)","version":"2026.12.2","rows":7},{"code":"engine.banks","title":"Банки за МФО","version":"2026.12.2","rows":15},{"code":"engine.countries","title":"Країни світу (ПК КС)","version":"2026.12.2","rows":17}]}
```

### server.shutdown

Завершує роботу програми (режим app); лише з комп'ютера, де її запущено

вид `COMMAND`; ефект `EXTERNAL`; квитанція `NONE`; **спитайте людину**: Зупинити програму: усі користувачі втратять з'єднання; журнал `AUTO`/`BASE`; лише в режимі DESKTOP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `force` | boolean |  |  | `"boolean"` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 64):

```json
{"force":true}
→ {"ok":true}
```

Помилки з випадків:

- `1006` «Зараз у програмі ще працюють користувачі (2): Ірина Бухгалтер (з 10:00, цей комп'ютер), Ірина Бухгалтер (з 10:00, цей комп'ютер). Попросіть їх вийти або завершіть роботу все одно» — Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 57

### server.updateCheck.get

Нові версії програми: поточна версія, останній випуск, чи вийшла новіша

вид `QUERY`; ефект `NONE`; швидкість `FAST`; лише в режимі APP.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `status`, `currentVersion`, `latest`, `checkedAt`, `postponed`, `mayChange`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 60):

```json
{}
→ {"status":"WAITING","currentVersion":"0.24.1","postponed":false,"mayChange":true}
```

### server.updateCheck.set

Увімкнути чи вимкнути перевірку нових версій або відкласти повідомлення про версію

вид `COMMAND`; ефект `PREFERENCES`; квитанція `NONE`; журнал `AUTO`/`OTHER`; лише в режимі DESKTOP.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `enabled` | boolean |  | Перевіряти нові версії | `"boolean"` |
| `postpone` | string |  | Версія, про яку нагадати пізніше | `["trim","string",{"max_length":64}]` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 61):

```json
{"enabled":false}
→ {"ok":true}
```

### session.agentToken.create

Делегований токен агента від свого сеансу: на хвилини, з правами людини

> Лише людина собі; WRITE — лише дією людини (без background). Строк 60–600 с (300).

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `access` | READ \| WRITE | так | Рівень | `["required",{"one_of":["READ","WRITE"]}]` |
| `label` | string | так | Мітка | `["required","string",{"like":"^[a-z][a-z0-9-]{0,31}$"}]` |
| `ttlSeconds` | integer |  | Строк | `["integer",{"number_between":[60,600]}]` |

Результат: об'єкт.
 Поля: `token`, `access`, `label`, `ttlSeconds`, `expiresAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 52):

```json
{"access":"READ","label":"helper"}
→ {"access":"READ","label":"helper","ttlSeconds":300,"expiresAt":"2026-11-02T10:00:00Z"}
```

### session.end

Завершити сеанс іншого користувача цієї бази

вид `COMMAND`; ефект `ACCESS`; квитанція `NONE`; **спитайте людину**: Завершити сеанс іншого користувача: незбережені зміни в його вікнах буде втрачено; **звичайним шляхом не відкотити** (`LOSES_UNSAVED_WORK`); журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | Сеанс | `["trim","required","string"]` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 51):

```json
{"id":"$session:second"}
→ {"ok":true}
```

### session.list

Сеанси поточної бази: хто працює, з якого комп'ютера, що відкрито

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: [`SessionRow`].

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 8):

```json
{}
→ [{"id":"$id1","user":{"id":"$user:accountant","name":"Ірина Бухгалтер"},"since":"2026-11-02T10:00:00Z","lastSeenAt":"2026-11-02T10:00:00Z","peer":"local","agent":"","self":true,"editing":[]}]
```

### support.identity.get

Підписана особа людини для панелі підтримки Supporter

> Лише людина зі свого сеансу. Без налаштованої підтримки на сервері — помилка.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `id`, `hash`, `name`, `company`.

| Помилка | Код | Що робити |
|---|---:|---|
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

