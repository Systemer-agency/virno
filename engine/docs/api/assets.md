<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `assets` — Необоротні активи

Введення, амортизація, вибуття

[← Зміст](README.md). Методів: 5; типів документів: 10; звітів: 4. Для агента те саме дає `api.module {code: "assets"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:assets.receipt` | Надходження необоротних активів | так |  |
| `doc:assets.commissioning` | Введення в експлуатацію необоротних активів | так |  |
| `doc:assets.held_for_sale` | Переведення до утримуваних для продажу | так |  |
| `doc:assets.disposal` | Вибуття необоротних активів | так |  |
| `doc:assets.output` | Виробіток необоротних активів | так |  |
| `doc:assets.opening` | Введення залишків необоротних активів | так |  |
| `doc:assets.improvement` | Поліпшення (модернізація) необоротних активів | так |  |
| `doc:assets.held_for_sale_valuation` | Оцінка утримуваних для продажу | так |  |
| `doc:assets.state_change` | Зміна стану необоротного активу | так |  |
| `doc:assets.untaxed_use` | Використання необоротних активів у неоподатковуваних операціях | так |  |

## Звіти

| Код | Назва |
|---|---|
| `report:assets.list` | Відомість необоротних активів |
| `report:assets.depreciation_sheet` | Відомість нарахування амортизації |
| `report:assets.card` | Картка необоротного активу |
| `report:assets.movement` | Рух необоротних активів (форма № 5, розділи I–II) |

## Методи

- [`assets.card.get`](#assetscardget) — Стан необоротного активу на дату: вартість, знос, податкові дані
- [`assets.depreciation.preview`](#assetsdepreciationpreview) — Попередній розрахунок амортизації за місяць без запису
- [`assets.depreciationSchedule.get`](#assetsdepreciationscheduleget) — Плановий графік амортизації (бухгалтерський і податковий облік)
- [`assets.taxBase.list`](#assetstaxbaselist) — Балансова вартість і податкова база необоротних активів на дату (тимчасові різниці НП(С)БО 17)
- [`assets.taxDifferences.get`](#assetstaxdifferencesget) — Податкові різниці з амортизації (п. 138.1, 138.2 ПКУ)

### assets.card.get

Стан необоротного активу на дату: вартість, знос, податкові дані

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `asset` | `Id` | так | Необоротний актив | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `asset`, `asset$`, `inventoryNumber`, `status`, `status$`, `commissionedOn`, `commissionedBy`, `heldForSaleOn`, `heldForSaleBy`, `disposedOn`, `disposedBy`, `account`, `depreciationAccount`, `expenseAccount`, `oneOff`, `taxOneOff`, `division`, `estimates`, `method`, `method$`, `usefulLife`, `monthsUsed`, `residualValue`, `cost`, `accumulated`, `bookValue`, `heldForSale`, `capitalInvestments`, `tax`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Основний засіб — введення в експлуатацію і щомісячна амортизація при закритті», крок 12):

```json
{"asset":"$laptop","date":"2026-03-31"}
→ {"asset":"$laptop","asset$":"Ноутбук бухгалтера","inventoryNumber":"0001","status":"IN_USE","status$":"В експлуатації","commissionedOn":"2026-01-20","commissionedBy":"$commissioning","heldForSaleOn":null,"heldForSaleBy":null,"disposedOn":null,"disposedBy":null,"account":"104","depreciationAccount":"131","expenseAccount":"92","oneOff":false,"taxOneOff":false,"division":null,"estimates":true,"method":"STRAIGHT_LINE","method$":"Прямолінійний","usefulLife":36,"monthsUsed":2,"residualValue":"0.00","cost":"36000.00","accumulated":"2000.00","bookValue":"34000.00","heldForSale":"0.00","capitalInvestme…
```

### assets.depreciation.preview

Попередній розрахунок амортизації за місяць без запису

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |

Результат: об'єкт.
 Поля: `period`, `rows`, `totals`, `diagnostics`.

Таблиця «Амортизація за місяць» (`/rows`): `asset`, `inventoryNumber`, `method`, `expenseAccount`, `monthsUsed`, `cost`, `accumulatedBefore`, `accounting`, `taxCost`, `taxAccumulatedBefore`, `tax`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Утримуваний для продажу основний засіб — різниці залишкової вартості в місяці продажу, а не переведення — рядок 1.1.2 = залишкова вартість на день переведення 300 000,00, рядок 1.2.2 = податкова 350 000,00; податкова амортизація після переведення не нараховується», крок 6):

```json
{"org":"$org","period":"2026-10"}
→ {"period":"2026-10","rows":[],"totals":{"accounting":"0.00","tax":"0.00"},"diagnostics":[]}
```

Помилки з випадків:

- `1004` «Організацію не знайдено» — Сценарій «Попередній перегляд амортизації нічого не записує; закриття нараховує ті самі суми з підсумком «Нараховано … 2 об'єкти»», крок 8
- `1001` «Не заповнено поле «Місяць»» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 9

### assets.depreciationSchedule.get

Плановий графік амортизації (бухгалтерський і податковий облік)

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `asset` | `Id` | так | Необоротний актив | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `asset`, `asset$`, `planned`, `method`, `method$`, `taxMethod`, `taxMethod$`, `cost`, `taxCost`, `note`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Залишки ОЗ зі зносом, меншим за плановий, — листопад 1 000,00 без доганяння, графік до жовтня 2030 року», крок 5):

```json
{"asset":"$server","date":"2026-12-31"}
→ {"asset":"$server","asset$":"Сервер","planned":false,"method":"STRAIGHT_LINE","method$":"Прямолінійний","taxMethod":"STRAIGHT_LINE","taxMethod$":"Прямолінійний","cost":"60000.00","taxCost":"60000.00","note":null,"rows":[{"period":"2025-10","month":1,"accrued":true,"tax":"0.00","taxAccumulated":"0.00","taxBookValue":"0.00","accounting":"0.00","accountingAccumulated":"0.00","bookValue":"0.00"},{"period":"2025-11","month":2,"accrued":true,"tax":"0.00","taxAccumulated":"0.00","taxBookValue":"0.00","accounting":"0.00","accountingAccumulated":"0.00","bookValue":"0.00"},{"period":"2025-12","month":3,…
```

Помилки з випадків:

- `1006` «Для «Компресор (ще не придбано)» (інв. № 3507) немає вартості, з якої можна скласти графік амортизації» — Сценарій «Графік амортизації на весь строк — сума за строк = первісна − ліквідаційна за кожним методом; відмови графіка», крок 11

### assets.taxBase.list

Балансова вартість і податкова база необоротних активів на дату (тимчасові різниці НП(С)БО 17)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `date`, `carryingAmount`, `taxBase`, `taxable`, `deductible`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Утримуваний для продажу основний засіб — різниці залишкової вартості в місяці продажу, а не переведення — рядок 1.1.2 = залишкова вартість на день переведення 300 000,00, рядок 1.2.2 = податкова 350 000,00; податкова амортизація після переведення не нараховується», крок 29):

```json
{"org":"$org","date":"2027-04-30"}
→ {"date":"2027-04-30","carryingAmount":"0.00","taxBase":"0.00","taxable":"0.00","deductible":"0.00","rows":[]}
```

### assets.taxDifferences.get

Податкові різниці з амортизації (п. 138.1, 138.2 ПКУ)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |

Результат: об'єкт.
 Поля: `accountingDepreciation`, `taxDepreciation`, `disposedBookValue`, `disposedTaxBookValue`, `increase`, `decrease`, `net`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Основний засіб — введення в експлуатацію і щомісячна амортизація при закритті», крок 11):

```json
{"org":"$org","from":"2026-02-01","to":"2026-03-31"}
→ {"accountingDepreciation":"2000.00","taxDepreciation":"2000.00","disposedBookValue":"0.00","disposedTaxBookValue":"0.00","increase":"2000.00","decrease":"2000.00","net":"0.00","rows":[{"asset":"$laptop","accountingDepreciation":"2000.00","taxDepreciation":"2000.00","disposedBookValue":"0.00","disposedTaxBookValue":"0.00","asset$":"Ноутбук бухгалтера"}]}
```

