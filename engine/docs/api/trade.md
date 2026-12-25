<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `trade` — Продаж і закупівля

Закупівля, продаж, повернення, розрахунки

[← Зміст](README.md). Методів: 4; типів документів: 15; звітів: 8. Для агента те саме дає `api.module {code: "trade"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:trade.customer_invoice` | Рахунок покупцю | ні |  |
| `doc:trade.sales_invoice` | Реалізація товарів і послуг | так |  |
| `doc:trade.customer_return` | Повернення товарів від покупця | так | `trade.basis.fill` |
| `doc:trade.sales_adjustment` | Коригування реалізації | так | `trade.basis.fill` |
| `doc:trade.purchase_receipt` | Надходження товарів і послуг | так |  |
| `doc:trade.supplier_return` | Повернення товарів постачальнику | так | `trade.basis.fill` |
| `doc:trade.purchase_adjustment` | Коригування надходження | так |  |
| `doc:trade.additional_costs` | Додаткові витрати на придбання | так |  |
| `doc:trade.debt_offset` | Взаємозалік заборгованостей | так |  |
| `doc:trade.refund_demand` | Вимога про повернення переплати | так |  |
| `doc:trade.debt_transfer` | Переведення боргу | так |  |
| `doc:trade.claim_assignment` | Відступлення права вимоги | так |  |
| `doc:trade.succession` | Правонаступництво контрагента | так |  |
| `doc:trade.customs_declaration` | Митна декларація (імпорт) | так | `trade.customsDeclaration.fill` |
| `doc:trade.transport_note` | Товарно-транспортна накладна | так |  |

## Звіти

| Код | Назва |
|---|---|
| `report:trade.settlements` | Стан розрахунків з контрагентами |
| `report:trade.reconciliation_act` | Акт звірки взаєморозрахунків |
| `report:trade.sales_gross_profit` | Валовий прибуток за номенклатурою |
| `report:trade.customs_declarations` | Реєстр митних декларацій |
| `report:trade.fx_settlement_terms` | Контроль граничних строків розрахунків ЗЕД |
| `report:trade.unpaid_invoices` | Рахунки покупцям без оплати |
| `report:trade.min_base` | Продажі нижче ціни придбання (п. 188.1 ПКУ) |
| `report:trade.stat_9zez` | № 9-ЗЕЗ «Звіт про експорт-імпорт послуг» (квартальна) |

## Методи

- [`trade.basis.fill`](#tradebasisfill) — Рядки повернення чи коригування реалізації з документа-підстави, без запису
- [`trade.customsDeclaration.fill`](#tradecustomsdeclarationfill) — Рядки митної декларації з товарів обраного надходження, ще не оформлених іншими деклараціями, без запису
- [`trade.debtOffset.calculate`](#tradedebtoffsetcalculate) — Взаємні борги з контрагентом і найбільша можлива сума заліку
- [`trade.returnableQty.get`](#tradereturnableqtyget) — Кількість товарів, доступна до повернення за реалізацією або надходженням

### trade.basis.fill

Рядки повернення чи коригування реалізації з документа-підстави, без запису

> Заповнити рядки документа з документа-підстави шапки: повернення — товарами, ще не поверненими за реалізацією (надходженням), за її цінами, коригування — рядками реалізації. Рядки замінюються; документ не записується.  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `trade.customer_return`, `trade.sales_adjustment`, `trade.supplier_return`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Повернення від покупця — рядки й ціна з реалізації, залишок до повернення, ціна не з реалізації», крок 5):

```json
{"doc":{"header":{"sale":"$s1"},"tables":{"goods":[{"item":"$sugar","qty":1,"price":1}]},"type":"trade.customer_return","org":"$org","date":"2026-03-10"}}
→ {"id":"$id6","type":"trade.customer_return","org":"$org","number":"","date":"2026-03-10","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"sale":"$s1","counterparty":"$customer","contract":"$c1","vatMode":"INCLUDED","manualFields":["vatMode"],"derivedValues":{"warehouse":"$wh"},"warehouse":"$wh","orgVatPayer":true,"counterparty$":"ТОВ «Покупець»","contract$":"Договір продажу №1","warehouse$":"Основний склад","sale$":"Реалізація товарів і послуг РН-000001 від 05.03.2026","vatMode$":"Ціни включають ПДВ","counterparty$role":"BUYER","counterparty$role…
```

### trade.customsDeclaration.fill

Рядки митної декларації з товарів обраного надходження, ще не оформлених іншими деклараціями, без запису

> Заповнює рядки митної декларації товарами надходження `receipt` (проведеного, імпортного), лишаючи рядки інших надходжень того самого договору, з кількістю, ще не оформленою іншими проведеними деклараціями, фактурною вартістю й ставкою ПДВ; кожен рядок називає надходження. Документ не записується.  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `trade.customs_declaration`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `receipt` | `Id` | так | Надходження товарів | `["required","uuid"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Той самий товар у двох надходженнях однієї митної декларації: залишок Н-1 до оформлення — 90 шт. і 4 500 USD, а не 40 шт.», крок 4):

```json
{"receipt":"$n1","doc":{"type":"trade.customs_declaration","org":"$org","date":"2026-11-20","header":{"declarationNumber":"26UA1001500078172A","counterparty":"$customs","contract":"$customs_c"},"tables":{"goods":[]}}}
→ {"id":"$id4","type":"trade.customs_declaration","org":"$org","number":"","date":"2026-11-20","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"declarationNumber":"26UA1001500078172A","counterparty":"$customs","contract":"$customs_c","customsAccount":"377","warehouse":"$wh1","currency":"$currency:USD","rate":"41.0000","counterparty$":"Митниця «Тестова»","contract$":"Митні платежі","customsAccount$":"Розрахунки з іншими дебіторами","warehouse$":"Основний склад","currency$":"USD Долар США","counterparty$role":"CUSTOMS","counterparty$role$":"Митниця"}…
```

Помилки з випадків:

- `1001` «Не заповнено поле «Надходження товарів»» — Сценарій «Митна декларація — рядки з надходження за вибором у рядку й командою «Заповнити»», крок 8

### trade.debtOffset.calculate

Взаємні борги з контрагентом і найбільша можлива сума заліку

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `counterparty` | `Id` | так | Контрагент | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `customer`, `supplier`, `suggestion`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Взаємозалік рівних зустрічних боргів на підставі надходження — обидва рахунки закрито; скасування відновлює борги; документ закритого періоду не змінюється», крок 4):

```json
{"org":"$org","counterparty":"$partner","date":"2026-03-31"}
→ {"customer":[],"supplier":[],"suggestion":null}
```

### trade.returnableQty.get

Кількість товарів, доступна до повернення за реалізацією або надходженням

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Реалізація або надходження | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `items`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Методи модулів торгівлі, складу, виробництва й роздробу — право обробки, документа, ролі модулів», крок 17):

```json
{"id":"$d_sale"}
→ {"items":[]}
```

