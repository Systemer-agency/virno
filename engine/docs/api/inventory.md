<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `inventory` — Склад і собівартість

Переміщення, списання, інвентаризація, собівартість

[← Зміст](README.md). Методів: 4; типів документів: 8; звітів: 3. Для агента те саме дає `api.module {code: "inventory"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:inventory.stock_transfer` | Переміщення товарів | так |  |
| `doc:inventory.stock_writeoff` | Списання товарів | так |  |
| `doc:inventory.free_receipt` | Безоплатне отримання запасів | так |  |
| `doc:inventory.free_transfer` | Безоплатна передача запасів | так |  |
| `doc:inventory.stock_surplus` | Оприбуткування лишків | так |  |
| `doc:inventory.count` | Інвентаризація товарів | ні | `inventory.count.fill` |
| `doc:inventory.regrading_offset` | Залік пересортиці | так |  |
| `doc:inventory.writedown` | Уцінка запасів до чистої вартості реалізації | так | `inventory.writedown.fill` |

## Довідники

| Код | Назва |
|---|---|
| `catalog:inventory.natural_loss_norm` | Норма природного убутку |

## Звіти

| Код | Назва |
|---|---|
| `report:inventory.stock_balance` | Залишки товарів |
| `report:inventory.stock_card` | Картка складського обліку |
| `report:inventory.writedowns` | Уцінка запасів до чистої вартості реалізації |

## Методи

- [`inventory.costing.check`](#inventorycostingcheck) — Перевірка: собівартість, розрахована під час проведення, проти повного перерахунку
- [`inventory.costing.recalculate`](#inventorycostingrecalculate) — Повний перерахунок собівартості організації з дати (типово — з першого відкритого дня)
- [`inventory.count.fill`](#inventorycountfill) — Рядки інвентаризації з облікових залишків складу, без запису
- [`inventory.writedown.fill`](#inventorywritedownfill) — Рядки уцінки запасів з товарів із залишком на складі, без запису

### inventory.costing.check

Перевірка: собівартість, розрахована під час проведення, проти повного перерахунку

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`).

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `reverseKeyOrder` | boolean |  | Перерахувати у зворотному порядку ключів (контроль незалежності від порядку) | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `ok`, `diffs`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Виправлення ціни надходження в закритому місяці — перерахунок ФІФО і перезакриття», крок 9):

```json
{"org":"$org"}
→ {"ok":true,"diffs":[]}
```

### inventory.costing.recalculate

Повний перерахунок собівартості організації з дати (типово — з першого відкритого дня)

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` |  | Початок періоду | `"date"` |

Результат: об'єкт.
 Поля: `keys`, `changedEntries`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Методи модулів торгівлі, складу, виробництва й роздробу — право обробки, документа, ролі модулів», крок 5):

```json
{"org":"$org"}
→ {"keys":0,"changedEntries":0}
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.03.2026. Документи з датою 01.03.2026 змінювати не можна» — Сценарій «Виправлення заднім числом перераховують ФІФО; інкрементний розрахунок = повний; закритий період», крок 13
- `1001` «Не заповнено поле «Організація»» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 11

### inventory.count.fill

Рядки інвентаризації з облікових залишків складу, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `inventory.count`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Стан екземпляра (fieldStates, availableActions) у кожній відповіді з документом чи елементом довідника», крок 10):

```json
{"doc":{"type":"inventory.count","org":"$org","date":"2026-03-15","header":{"warehouse":"$wh"},"tables":{"goods":[]}}}
→ {"id":"$id6","type":"inventory.count","org":"$org","number":"","date":"2026-03-15","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"warehouse":"$wh","warehouse$":"Основний склад","responsible$role":"MATERIALLY_RESPONSIBLE","responsible$role$":"Матеріально відповідальна особа"},"tables":{"goods":[],"commission":[]},"totals":{"bookAmount":"0.00","shortageAmount":"0.00","surplusAmount":"0.00","total":"0.00"},"parties":[],"typeLabel":"Інвентаризація товарів","org$":"ТОВ «Тестова організація»","availableActions":[{"id":"create","enabled":true},{"id":"…
```

Помилки з випадків:

- `1001` «Оберіть склад, щоб заповнити інвентаризацію» — Сценарій «Інвентаризація — нестача на винну особу (947, 375 / 716) і лишок (719) на підставі», крок 1

### inventory.writedown.fill

Рядки уцінки запасів з товарів із залишком на складі, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `inventory.writedown`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Крок закриття «Уцінка запасів до ЧВР» на дату балансу і заповнення документа за залишками», крок 5):

```json
{"doc":{"id":"$wd","type":"inventory.writedown","org":"$org","date":"2026-06-30","version":1,"header":{"derivedValues":{"expenseItem":"$expense_item:inventory_writedown","incomeItem":"$income_item:nrv_restoration"},"expenseItem":"$expense_item:inventory_writedown","incomeItem":"$income_item:nrv_restoration","warehouse":"$wh","warehouse$":"Основний склад","expenseItem$":"Уцінка запасів до чистої ва…
→ {"id":"$wd","type":"inventory.writedown","org":"$org","number":"","date":"2026-06-30","seq":0,"status":"DRAFT","deletionMark":false,"version":1,"basedOn":null,"comment":"","header":{"derivedValues":{"expenseItem":"$expense_item:inventory_writedown","incomeItem":"$income_item:nrv_restoration"},"expenseItem":"$expense_item:inventory_writedown","incomeItem":"$income_item:nrv_restoration","warehouse":"$wh","warehouse$":"Основний склад","expenseItem$":"Уцінка запасів до чистої вартості реалізації","incomeItem$":"Відновлення вартості запасів у межах попередньої уцінки"},"tables":{"goods":[{"item":"$…
```

