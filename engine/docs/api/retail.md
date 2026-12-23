<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `retail` — Роздрібна торгівля

Z-звіти, торгова націнка

[← Зміст](README.md). Методів: 4; типів документів: 14; звітів: 5. Для агента те саме дає `api.module {code: "retail"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:retail.opening` | Введення залишків роздробу | так |  |
| `doc:retail.transfer_in` | Передача товарів у магазин | так |  |
| `doc:retail.sales_report` | Звіт про роздрібні продажі (Z-звіт) | так | `retail.salesReport.reserveCashOrderNumber` |
| `doc:retail.price_setting` | Встановлення роздрібних цін | так |  |
| `doc:retail.transfer_out` | Повернення товарів з магазину | так |  |
| `doc:retail.inventory` | Інвентаризація товарів у магазині | ні | `retail.inventory.fill` |
| `doc:retail.regrading_offset` | Залік пересортиці в магазині | так |  |
| `doc:retail.writeoff` | Списання товарів у роздробі | так | `retail.writeoff.fillNaturalLoss` |
| `doc:retail.surplus` | Оприбуткування лишків у магазині | так |  |
| `doc:retail.agent_payment` | Оплата через платіжного агента | так |  |
| `doc:retail.agent_settlement` | Надходження від платіжного агента | так |  |
| `doc:retail.delivery_handover` | Передача службі доставки | так |  |
| `doc:retail.delivery_report` | Звіт служби доставки | так |  |
| `doc:retail.delivery_return` | Повернення від служби доставки | так |  |

## Довідники

| Код | Назва |
|---|---|
| `catalog:retail.store` | Магазин (торгова точка) |

## Звіти

| Код | Назва |
|---|---|
| `report:retail.goods_report` | Товарний звіт |
| `report:retail.markup_calc` | Розрахунок середнього відсотка торгової націнки |
| `report:retail.z_journal` | Журнал Z-звітів |
| `report:retail.sales_analysis` | Роздрібні продажі за товарами |
| `report:retail.stock_balance` | Залишки в магазинах |

## Методи

- [`retail.inventory.fill`](#retailinventoryfill) — Рядки інвентаризації магазину з облікових залишків у цінах продажу, без запису
- [`retail.salesReport.reserveCashOrderNumber`](#retailsalesreportreservecashordernumber) — Присвоїти Z-звіту номер прибуткового (видаткового) касового ордера з наскрізної нумерації каси
- [`retail.writeoff.fillNaturalLoss`](#retailwriteofffillnaturalloss) — Рядки природного убутку за нормами для списання товарів у роздробі, без запису
- [`retail.zReport.import`](#retailzreportimport) — Імпорт Z-звітів ПРРО (JSON-масив звітів) у документи «Звіт про роздрібні продажі»

### retail.inventory.fill

Рядки інвентаризації магазину з облікових залишків у цінах продажу, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`; заповнює документ `retail.inventory`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Природний убуток — норма більша за нестачу, уся нестача в межах норми; заповнення інвентаризації за залишками», крок 3):

```json
{"doc":{"type":"retail.inventory","org":"$org","date":"2026-11-30","header":{"store":"$store"}}}
→ {"id":"$id4","type":"retail.inventory","org":"$org","number":"","date":"2026-11-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"store":"$store","store$":"Магазин «Город»"},"tables":{"goods":[{"item":"$potato","qtyActual":"400.000","price":"20.0000","qtyBook":"400.000","diffQty":"0.000","saleActual":"8000.00","saleBook":"8000.00","diffSale":"0.00","item$":"Картопля"},{"item":"$onion","qtyActual":"200.000","price":"16.0000","qtyBook":"200.000","diffQty":"0.000","saleActual":"3200.00","saleBook":"3200.00","diffSale":"0.00","item$":"Цибуля ріпча…
```

### retail.salesReport.reserveCashOrderNumber

Присвоїти Z-звіту номер прибуткового (видаткового) касового ордера з наскрізної нумерації каси

вид `COMMAND`; ефект `DATA`; квитанція `DOC_NUMBER`; журнал `SKIP`/`OTHER`; заповнює документ `retail.sales_report`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: об'єкт.
 Поля: `cashOrderNumber`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Z-звіт — номер ПКО з наскрізної нумерації касових ордерів», крок 3):

```json
{"doc":{"type":"retail.sales_report","org":"$org","date":"2026-11-10","header":{"store":"$store","prroFiscalNumber":"4000123456","zFiscalNumber":"1","salesCash":100,"cashOrderNumber":"ПКО-000001"},"tables":{"goods":[{"item":"$b","qty":2,"amount":100}]}}}
→ {"cashOrderNumber":null}
```

### retail.writeoff.fillNaturalLoss

Рядки природного убутку за нормами для списання товарів у роздробі, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `retail.writeoff`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Природний убуток — норма однієї інвентаризації спільна для кількох списань», крок 8):

```json
{"doc":{"type":"retail.writeoff","org":"$org","date":"2026-11-30","header":{"store":"$store","inventory":"$count","reason":"SHORTAGE"},"tables":{"goods":[{"item":"$sugar","qty":"0.8","kind":"UNKNOWN"}]}}}
→ {"id":"$id6","type":"retail.writeoff","org":"$org","number":"","date":"2026-11-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"store":"$store","inventory":"$count","reason":"SHORTAGE","store$":"Магазин","inventory$":"Інвентаризація товарів у магазині ІНР-000001 від 30.11.2026","reason$":"Нестача"},"tables":{"goods":[{"item":"$sugar","qty":"0.800","kind":"UNKNOWN","conditionalSupply":true,"sale":"20.00","markup":"4.00","cost":"16.00","item$":"Цукор","kind$":"Нестача, винних не встановлено","culpablePerson$role":"CULPABLE_PERSON","culpablePers…
```

### retail.zReport.import

Імпорт Z-звітів ПРРО (JSON-масив звітів) у документи «Звіт про роздрібні продажі»

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`IMPORT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `store` | `Id` | так | Магазин | `["required","uuid"]` |
| `json` | string | так | Дані Z-звітів (JSON) | `["required","string"]` |
| `post` | boolean |  | Провести розпізнані звіти | `[{"default":true},"boolean"]` |

Результат: об'єкт.
 Поля: `created`, `skipped`, `totals`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Імпорт Z-звітів ПРРО — розпізнавання товарів, повторний імпорт без дублів, номер ПКО», крок 9):

```json
{"org":"$org","store":"$store","json":"[{\"prroFiscalNumber\":\"4000123456\",\"zFiscalNumber\":\"Z-3\",\"shiftNumber\":18,\n  \"openedAt\":\"2026-12-01T10:00:00Z\",\"closedAt\":\"2026-12-01T10:00:00Z\",\n  \"payments\":{\"cash\":\"150.00\"},\n  \"days\":[{\"date\":\"2026-11-20\",\"payments\":{\"cash\":\"100.00\"}},{\"date\":\"2026-11-21\",\"payments\":{\"cash\":\"50.00\"}}],\n  \"goods\":[{\"sku\"…
→ {"created":[{"index":0,"id":"$retail.sales_report:ЗРП-000003:2026-11-21","number":"ЗРП-000003","date":"2026-11-21","prroFiscalNumber":"4000123456","zFiscalNumber":"Z-3","status":"POSTED","shiftNumber":18,"cash":"150.00","card":"0.00","other":"0.00","sales":"150.00","returns":"0.00","goods":2,"returnGoods":0,"goodsTotal":"150.00","returnGoodsTotal":"0.00"}],"skipped":[],"totals":{"reports":1,"cash":"150.00","card":"0.00","other":"0.00","sales":"150.00","returns":"0.00"}}
```

Помилки з випадків:

- `1001` «Дані Z-звітів не є коректним JSON: expected value at line 1 column 1» — Сценарій «Імпорт Z-звітів ПРРО — розпізнавання товарів, повторний імпорт без дублів, номер ПКО», крок 7

