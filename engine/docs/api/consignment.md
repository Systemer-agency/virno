<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `consignment` — Комісія і переробка

Передача комісіонеру, його звіт і повернення, давальницька сировина, запаси в агентів

[← Зміст](README.md). Методів: 1; типів документів: 7; звітів: 1. Для агента те саме дає `api.module {code: "consignment"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:consignment.transfer` | Передача на комісію | так |  |
| `doc:consignment.report` | Звіт комісіонера | так | `consignment.goods.fill` |
| `doc:consignment.return` | Повернення від комісіонера | так | `consignment.goods.fill` |
| `doc:consignment.processing_transfer` | Передача в переробку | так |  |
| `doc:consignment.processing_receipt` | Надходження з переробки | так |  |
| `doc:consignment.processing_return` | Повернення матеріалів з переробки | так | `consignment.goods.fill` |
| `doc:consignment.agent_stock_writeoff` | Списання запасів у комісіонера (переробника) | так | `consignment.goods.fill` |

## Звіти

| Код | Назва |
|---|---|
| `report:consignment.agent_stock_balance` | Запаси в комісіонерів і переробників |

## Методи

- [`consignment.goods.fill`](#consignmentgoodsfill) — Рядки документа із залишку запасів у комісіонера (переробника) за договором на дату документа, без запису

### consignment.goods.fill

Рядки документа із залишку запасів у комісіонера (переробника) за договором на дату документа, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `consignment.report`, `consignment.return`, `consignment.processing_return`, `consignment.agent_stock_writeoff`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Нестача 10 кг зерна в переробника — Дт 947 Кт 206 80,00 і претензія 120,00; помилки списання й звіту; заповнення залишком», крок 7):

```json
{"doc":{"type":"consignment.processing_return","org":"$org","date":"2026-03-20","header":{"warehouse":"$wh","counterparty":"$mill","contract":"$processing"},"tables":{}}}
→ {"id":"$id6","type":"consignment.processing_return","org":"$org","number":"","date":"2026-03-20","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"warehouse":"$wh","counterparty":"$mill","contract":"$processing","counterparty$":"ТОВ «Млин-Сервіс»","contract$":"Договір переробки №П-3","warehouse$":"Склад сировини","counterparty$role":"PROCESSOR","counterparty$role$":"Переробник"},"tables":{"goods":[{"item":"$grain","qty":"90.000","item$":"Зерно пшениці"}]},"totals":{},"parties":[{"field":"counterparty","table":null,"row":null,"role":"PROCESSOR","ro…
```

