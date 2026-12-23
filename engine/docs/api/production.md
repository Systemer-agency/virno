<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `production` — Виробництво

Специфікації, випуск, собівартість

[← Зміст](README.md). Методів: 8; типів документів: 9; звітів: 8. Для агента те саме дає `api.module {code: "production"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:production.material_issue` | Накладна-вимога на відпуск матеріалів | так | `production.materials.fill` |
| `doc:production.output` | Звіт виробництва (випуск продукції) | так | `production.materials.fill`, `production.waste.fill` |
| `doc:production.aux_service_report` | Звіт допоміжного виробництва | так |  |
| `doc:production.defect_act` | Акт про брак | так |  |
| `doc:production.wip_count` | Інвентаризація незавершеного виробництва | так | `production.wipCount.fill` |
| `doc:production.allocation_base_input` | Дані для розподілу витрат | так |  |
| `doc:production.planned_cost_setting` | Встановлення планової собівартості | так | `production.plannedCost.fill` |
| `doc:production.order` | Виробниче замовлення | так |  |
| `doc:production.division_setup` | Налаштування виробничого підрозділу | так |  |

## Довідники

| Код | Назва |
|---|---|
| `catalog:production.bom` | Специфікація (норми витрат) |

## Звіти

| Код | Назва |
|---|---|
| `report:production.cost_sheet` | Калькуляція фактичної собівартості продукції |
| `report:production.overhead_allocation_sheet` | Відомість розподілу загальновиробничих витрат |
| `report:production.wip_statement` | Оборотна відомість незавершеного виробництва (рахунок 23) |
| `report:production.output_report` | Випуск продукції |
| `report:production.material_norms_report` | Витрати матеріалів проти норм |
| `report:production.aux_services_report` | Розподіл послуг допоміжних виробництв |
| `report:production.defects_report` | Втрати від браку |
| `report:production.orders_progress` | Виконання виробничих замовлень |

## Методи

- [`production.costArticle.list`](#productioncostarticlelist) — Статті калькуляції: статті витрат з атрибутами виробництва (стаття калькуляції, поведінка ЗВВ, елемент витрат)
- [`production.costArticle.set`](#productioncostarticleset) — Записати атрибути статей калькуляції
- [`production.divisionSettings.get`](#productiondivisionsettingsget) — Налаштування виробничих підрозділів на дату
- [`production.materials.fill`](#productionmaterialsfill) — Матеріали накладної-вимоги або звіту виробництва за специфікаціями продуктів, без запису
- [`production.plannedCost.calculate`](#productionplannedcostcalculate) — Запропонувати планову собівартість матеріалів продукту за специфікацією і собівартістю матеріалів на дату
- [`production.plannedCost.fill`](#productionplannedcostfill) — Статті специфікації продукту (або всіх продуктів калькуляції) за собівартістю матеріалів на дату документа, без запису
- [`production.waste.fill`](#productionwastefill) — Зворотні відходи звіту виробництва за специфікаціями продуктів, без запису
- [`production.wipCount.fill`](#productionwipcountfill) — Рядки інвентаризації НЗВ з продуктів підрозділу з витратами або залишком на рахунку 23, без запису

### production.costArticle.list

Статті калькуляції: статті витрат з атрибутами виробництва (стаття калькуляції, поведінка ЗВВ, елемент витрат)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

Параметрів немає (`{}`).

Результат: [`ArticleRow`].

Приклад (Сценарій «Статті калькуляції — атрибути в картці статті витрат», крок 2):

```json
{}
→ [{"expenseItem":"$shop_rent","code":"00001","name":"Оренда цеху","account":"91","costArticle":"OTHER_DIRECT","costArticle$":"Інші прямі витрати","overheadBehavior":"VARIABLE","overheadBehavior$":"змінні","element":"OTHER","element$":"Інші операційні витрати","typical":false},{"expenseItem":"$expense_item:acquiring_fee","code":"acquiring_fee","name":"Комісія за еквайринг","account":"92","costArticle":"OTHER_DIRECT","costArticle$":"Інші прямі витрати","overheadBehavior":"FIXED","overheadBehavior$":"постійні","element":"OTHER","element$":"Інші операційні витрати","typical":true},{"expenseItem":"$…
```

### production.costArticle.set

Записати атрибути статей калькуляції

вид `COMMAND`; ефект `DATA`; квитанція `LIST`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `items` | [об'єкт] | так | Статті | `["required",{"list_of_objects":{"expenseItem":["required","uuid"],"costArticle":…` |

Результат: [`Id`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Статті калькуляції — атрибути статей витрат і їх зміна», крок 2):

```json
{"items":[{"expenseItem":"$expense_item:rent","costArticle":"OTHER_DIRECT","overheadBehavior":"VARIABLE","element":"OTHER"}]}
→ ["$expense_item:rent"]
```

Помилки з випадків:

- `1001` «Статті, рядок 1: поле «Стаття калькуляції»: недопустиме значення «magic» (допустимі: MATERIALS, PURCHASED_SEMIS, SEMIS_OWN, FUEL_ENERGY, WAGES, SOCIAL, OTHER_DIRECT, AUX_SERVICES, OVERHEAD_VARIABLE, O…» — Сценарій «Статті калькуляції — атрибути статей витрат і їх зміна», крок 4

### production.divisionSettings.get

Налаштування виробничих підрозділів на дату

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: [`DivisionSettings`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування виробничого підрозділу — періодичні, з дати; типові значення», крок 1):

```json
{"org":"$org","date":"2026-11-30"}
→ [{"division":"$boiler","name":"Котельня","kind":"AUXILIARY","closingLevel":1,"warehouse":null,"wipMethod":"NONE","directBase":"DIRECT_MATERIALS","overheadBase":"DIRECT_WAGES","capacityMeasure":"OUTPUT_QTY","normalCapacity":null,"fixedOverheadNorm":null,"outputKind":"PRODUCTS","source":null},{"division":"$shop","name":"Цех","kind":"MAIN","closingLevel":2,"warehouse":null,"wipMethod":"NONE","directBase":"DIRECT_MATERIALS","overheadBase":"DIRECT_WAGES","capacityMeasure":"OUTPUT_QTY","normalCapacity":null,"fixedOverheadNorm":null,"outputKind":"PRODUCTS","source":null}]
```

### production.materials.fill

Матеріали накладної-вимоги або звіту виробництва за специфікаціями продуктів, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `production.material_issue`, `production.output`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «D1 Олійня — три місяці, супутня продукція, НЗВ з переходом, потужність, ціна заднім числом», крок 4):

```json
{"doc":{"type":"production.material_issue","org":"$org","date":"2026-09-02","header":{"outputQty":5000,"warehouse":"$raw","division":"$press","product":"$oil"},"tables":{}}}
→ {"id":"$fill1","type":"production.material_issue","org":"$org","number":"","date":"2026-09-02","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"outputQty":"5000.000","warehouse":"$raw","division":"$press","product":"$oil","expense":{"account":"23"},"derivedValues":{"division":"$press"},"warehouse$":"Склад сировини","division$":"Пресовий цех","expense$":"23","product$":"Олія соняшникова нерафінована","requestedBy$role":null,"requestedBy$role$":null,"approvedBy$role":null,"approvedBy$role$":null,"issuedBy$role":null,"issuedBy$role$":null,"receivedB…
```

Помилки з випадків:

- `1001` «Вкажіть продукт, щоб заповнити вимогу за специфікацією; Вкажіть кількість продукції, на яку потрібні матеріали» — Сценарій «Заповнення за специфікацією — вимога і списання матеріалів у звіті виробництва», крок 3

### production.plannedCost.calculate

Запропонувати планову собівартість матеріалів продукту за специфікацією і собівартістю матеріалів на дату

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `item` | `Id` | так | Продукт | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `item`, `bom`, `bom$`, `rows`, `total`, `missing`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «D2 Насосний завод — два переділи, середня, планова з НЗВ, корпуси через місяць, ціна заднім числом», крок 23):

```json
{"org":"$org","item":"$p50","date":"2026-10-31"}
→ {"item":"$p50","bom":"$production.bom:00001","bom$":"НЦ-50 — основна","rows":[{"item":"$p50","article":"$expense_item:semis_own","article$":"Напівфабрикати власного виробництва","amount":"895.5000"},{"item":"$p50","article":"$expense_item:purchased_semis","article$":"Купівельні напівфабрикати та комплектуючі","amount":"2000.0000"}],"total":"2895.5000","missing":[]}
```

Помилки з випадків:

- `1001` «Не заповнено поле «Продукт»; Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)» — Сценарій «Встановлення планової собівартості — правила і пропозиція за специфікацією», крок 6

### production.plannedCost.fill

Статті специфікації продукту (або всіх продуктів калькуляції) за собівартістю матеріалів на дату документа, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `production.planned_cost_setting`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `item` | `Id` |  | Продукт | `"uuid"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Встановлення планової собівартості — «Заповнити за специфікацією» ставить статтю «Матеріали»», крок 5):

```json
{"doc":{"type":"production.planned_cost_setting","org":"$org","date":"2026-11-30","header":{},"tables":{"rows":[{"product":"$bread","expenseItem":"$expense_item:production_materials","amount":"12.3000","product$":"Хліб","expenseItem$":"Матеріали, передані у виробництво"}]}}}
→ {"id":"$id5","type":"production.planned_cost_setting","org":"$org","number":"","date":"2026-11-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{},"tables":{"rows":[{"product":"$bread","expenseItem":"$expense_item:production_materials","amount":"12.3000","product$":"Хліб","expenseItem$":"Матеріали, передані у виробництво"}]},"totals":{"items":1},"parties":[],"typeLabel":"Встановлення планової собівартості","org$":"ТОВ «Тестова організація»","availableActions":[{"id":"create","enabled":true},{"id":"copy","enabled":false,"reason":"Документ ще не …
```

Помилки з випадків:

- `1001` «Вкажіть продукт: у калькуляції ще немає рядків» — Сценарій «Встановлення планової собівартості — «Заповнити за специфікацією» ставить статтю «Матеріали»», крок 6
- `1006` ««Батон»: немає собівартості матеріалів на 30.11.2026 — Сіль. Без неї стаття «Матеріали» була б меншою: оприбуткуйте матеріали або задайте напівфабрикатам планову собівартість» — Сценарій «Встановлення планової собівартості — «Заповнити за специфікацією» ставить статтю «Матеріали»», крок 7

### production.waste.fill

Зворотні відходи звіту виробництва за специфікаціями продуктів, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `production.output`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Звіт виробництва — зворотні відходи зі специфікації (35 кг × 2,00 = 70,00), без списання матеріалів у документі», крок 2):

```json
{"doc":{"type":"production.output","org":"$org","date":"2026-11-12","header":{"division":"$shop","warehouse":"$pantry"},"tables":{"products":[{"item":"$body","qty":10}]}}}
→ {"id":"$id4","type":"production.output","org":"$org","number":"","date":"2026-11-12","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"division":"$shop","warehouse":"$pantry","backflush":false,"derivedValues":{"division":"$shop"},"division$":"Цех корпусних меблів","warehouse$":"Комора цеху","master$role":null,"master$role$":null,"storekeeper$role":null,"storekeeper$role$":null,"inspector$role":null,"inspector$role$":null},"tables":{"products":[{"item":"$body","qty":"10.000","byProduct":false,"plannedPrice":"0.0000","plannedAmount":"0.00","item$":"…
```

### production.wipCount.fill

Рядки інвентаризації НЗВ з продуктів підрозділу з витратами або залишком на рахунку 23, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `production.wip_count`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Інвентаризація НЗВ — заповнення продуктами з витратами, попередження про ранню дату», крок 2):

```json
{"doc":{"type":"production.wip_count","org":"$org","date":"2026-11-30","header":{"division":"$shop"},"tables":{}}}
→ {"id":"$filled","type":"production.wip_count","org":"$org","number":"","date":"2026-11-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"division":"$shop","derivedValues":{"division":"$shop","conditionalSupply":null},"conditionalSupply":null,"division$":"Цех 1","responsible$role":"MATERIALLY_RESPONSIBLE","responsible$role$":"Матеріально відповідальна особа"},"tables":{"items":[{"product":"$bread","qty":"0.000","completion":"100","plannedPrice":"0.0000","amount":"0.00","product$":"Хліб"}],"manual":[],"commission":[]},"totals":{"total":"0.00"},"…
```

