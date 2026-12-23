<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `fuel` — Транспорт і ПММ

Подорожні листи, ПММ

[← Зміст](README.md). Методів: 7; типів документів: 3; звітів: 3. Для агента те саме дає `api.module {code: "fuel"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:fuel.norm_order` | Наказ про норми витрат палива | так |  |
| `doc:fuel.waybill` | Подорожній лист | так | `fuel.waybill.fill` |
| `doc:fuel.writeoff_act` | Акт списання паливно-мастильних матеріалів | так | `fuel.writeoffAct.fill` |

## Довідники

| Код | Назва |
|---|---|
| `catalog:fuel.card` | Паливна картка |
| `catalog:fuel.coefficient_kind` | Коригувальний коефіцієнт норми палива |

## Звіти

| Код | Назва |
|---|---|
| `report:fuel.waybill_journal` | Журнал обліку подорожніх листів |
| `report:fuel.norm_fact` | Витрата палива: норма і факт |
| `report:fuel.movement` | Відомість руху ПММ за місцями зберігання |

## Методи

- [`fuel.norm.calculate`](#fuelnormcalculate) — Розрахунок норми витрати палива за наказом, чинним на дату, за ділянками маршруту
- [`fuel.odometer.get`](#fuelodometerget) — Показник одометра при поверненні в останньому проведеному подорожньому листі ТЗ (або на початок обліку)
- [`fuel.tank.create`](#fueltankcreate) — Створити бак ТЗ — склад виду «Бак ТЗ» — і прив'язати його до картки ТЗ
- [`fuel.tankBalance.get`](#fueltankbalanceget) — Залишок пального в баку ТЗ на кінець дня і останній проведений подорожній лист
- [`fuel.waybill.fill`](#fuelwaybillfill) — Подорожній лист з картки ТЗ і попереднього листа (водій, одометр, рахунок витрат, маршрут), без запису
- [`fuel.waybill.repost`](#fuelwaybillrepost) — Перепровести подорожні листи з дати, у яких змінилися залишок при виїзді, заправки або норма
- [`fuel.writeoffAct.fill`](#fuelwriteoffactfill) — Рядки акта списання ПММ з проведених подорожніх листів періоду, без запису

### fuel.norm.calculate

Розрахунок норми витрати палива за наказом, чинним на дату, за ділянками маршруту

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `vehicle` | `Id` | так | Транспортний засіб | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `routes` | [об'єкт] |  | Маршрут | `[{"list_of_objects":{"kind":["required",{"one_of":["CITY","OUTSIDE","OFFROAD"]}]…` |
| `equipmentHours` | `Decimal` |  | Робота спецобладнання, год | `"number"` |
| `heaterHours` | `Decimal` |  | Робота обігрівача, год | `"number"` |
| `heaterPercent` | `Decimal` |  | Потужність обігрівача, % | `"number"` |

Результат: об'єкт.
 Поля: `baseNorm`, `rows`, `normQty`, `orderId`, `warnings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Розрахунок норми поїздки — без наказу про норми попередження, ділянка без пробігу не враховується, за наказом 120 км × 8,0 л/100 км = 9,60 л», крок 3):

```json
{"org":"$org","vehicle":"$car","date":"2026-04-30","routes":[{"kind":"OUTSIDE","km":120}]}
→ {"baseNorm":"8","rows":[{"part":"ROUTE","kind":"OUTSIDE","km":"120","tkm":"0","percent":"0","formula":"0,01 × 8,0 × 120 × (1 + 0) = 9,60","qty":"9.600"}],"normQty":"9.600","orderId":"$fuel.norm_order:НП-000001:2026-04-01","warnings":[]}
```

### fuel.odometer.get

Показник одометра при поверненні в останньому проведеному подорожньому листі ТЗ (або на початок обліку)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `vehicle` | `Id` | так | Транспортний засіб | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `excludeDoc` | `Id` |  | Документ, який не враховувати | `"uuid"` |

Результат: об'єкт.
 Поля: `odometer`, `source`, `waybill`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Квітень парку — 2 ТЗ, 2 водії, залишки в баках, журнал, норма і факт, рух ПММ, акт списання», крок 12):

```json
{"org":"$org","vehicle":"$car","date":"2026-04-30"}
→ {"odometer":"45350","source":"WAYBILL","waybill":{"id":"$w4","number":"ПЛ-000004","date":"2026-04-22"}}
```

### fuel.tank.create

Створити бак ТЗ — склад виду «Бак ТЗ» — і прив'язати його до картки ТЗ

вид `COMMAND`; ефект `DATA`; квитанція `ID`; журнал `AUTO`/`CATALOG`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `id` | `Id` | так | Транспортний засіб | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `name`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Картка ТЗ — перевірки полів, бак як місце зберігання, «Створити бак»», крок 9):

```json
{"org":"$org","id":"$van"}
→ {"id":"$newtank","name":"Бак АА 0002 ВВ"}
```

Помилки з випадків:

- `1006` «ТЗ «Фургон АА 0002 ВВ» уже має бак «Бак АА 0002 ВВ»» — Сценарій «Картка ТЗ — перевірки полів, бак як місце зберігання, «Створити бак»», крок 12
- `1001` «Не заповнено поле «Транспортний засіб»» — Сценарій «Картка ТЗ — перевірки полів, бак як місце зберігання, «Створити бак»», крок 8

### fuel.tankBalance.get

Залишок пального в баку ТЗ на кінець дня і останній проведений подорожній лист

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `vehicle` | `Id` | так | Транспортний засіб | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `excludeDoc` | `Id` |  | Документ, який не враховувати | `"uuid"` |

Результат: об'єкт.
 Поля: `tank`, `item`, `qty`, `amount`, `afterWaybill`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Квітень парку — 2 ТЗ, 2 водії, залишки в баках, журнал, норма і факт, рух ПММ, акт списання», крок 11):

```json
{"org":"$org","vehicle":"$car","date":"2026-04-30"}
→ {"tank":"$tank1","item":"$a95","qty":"25.000","amount":"1250.00","afterWaybill":{"id":"$w4","number":"ПЛ-000004","date":"2026-04-22"}}
```

### fuel.waybill.fill

Подорожній лист з картки ТЗ і попереднього листа (водій, одометр, рахунок витрат, маршрут), без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `fuel.waybill`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Квітень парку — 2 ТЗ, 2 водії, залишки в баках, журнал, норма і факт, рух ПММ, акт списання», крок 14):

```json
{"doc":{"type":"fuel.waybill","org":"$org","date":"2026-04-30","header":{"vehicle":"$car"},"tables":{}}}
→ {"id":"$id5","type":"fuel.waybill","org":"$org","number":"","date":"2026-04-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"vehicle":"$car","overNormReason":"UNJUSTIFIED","derivedValues":{"driver":"$drv1","dateTo":"2026-04-30","expense":{"account":"92","analytics":{"expense_item":"$expense_item:fuel"}},"odometerOut":"45350","conditionalSupply":true},"driver":"$drv1","dateTo":"2026-04-30","expense":{"account":"92","analytics":{"expense_item":"$expense_item:fuel"}},"odometerOut":"45350","conditionalSupply":true,"fuelItem":"$a95","tank":"$tank1…
```

### fuel.waybill.repost

Перепровести подорожні листи з дати, у яких змінилися залишок при виїзді, заправки або норма

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Перепровести з дати | `["required","date"]` |
| `vehicle` | `Id` |  | Транспортний засіб | `"uuid"` |

Результат: об'єкт.
 Поля: `checked`, `changed`, `errors`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Лист, введений заднім числом — розбіжність залишку в баку, перевірка закриття, перепроведення», крок 6):

```json
{"org":"$org","from":"2026-05-01"}
→ {"checked":2,"changed":1,"errors":[]}
```

### fuel.writeoffAct.fill

Рядки акта списання ПММ з проведених подорожніх листів періоду, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `fuel.writeoff_act`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Квітень парку — 2 ТЗ, 2 водії, залишки в баках, журнал, норма і факт, рух ПММ, акт списання», крок 10):

```json
{"doc":{"type":"fuel.writeoff_act","org":"$org","date":"2026-04-30","header":{},"tables":{"lines":[]}}}
→ {"id":"$id4","type":"fuel.writeoff_act","org":"$org","number":"","date":"2026-04-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"approvedBy$role":null,"approvedBy$role$":null},"tables":{"lines":["…","…","…"],"commission":[]},"totals":{"amount":"2825.00","normAmount":"2725.00","overNormAmount":"100.00","total":"2825.00"},"parties":[{"field":"driver","table":"lines","row":0,"role":"DRIVER","role$":"Водій","side":null,"settles":false,"id":"$drv1","name":"Водієнко Іван Петрович"},{"field":"driver","table":"lines","row":1,"role":"DRIVER","role$":…
```

