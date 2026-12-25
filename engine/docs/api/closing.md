<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `closing` — Закриття періоду

Податок на прибуток і ПнВК (profitTax.*), річні коригування, журнал закриття; закриття місяця й року — closing.* ядра

[← Зміст](README.md). Методів: 9; типів документів: 6; звітів: 3. Для агента те саме дає `api.module {code: "closing"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:closing.doubtful_debt_assessment` | Оцінка сумнівної дебіторської заборгованості | так | `closing.doubtfulDebtAssessment.fill` |
| `doc:closing.bad_debt_writeoff` | Списання безнадійної дебіторської заборгованості | так |  |
| `doc:closing.loan_schedule` | Графік погашення довгострокової заборгованості | так |  |
| `doc:closing.capital_withdrawal` | Операція з виведення капіталу (Дія Сіті) | так | `closing.capitalWithdrawal.fill` |
| `doc:closing.capital_withdrawal_return` | Повернення за операцією з виведення капіталу (Дія Сіті) | так |  |
| `doc:closing.service_wip_count` | Інвентаризація незавершених послуг | так |  |

## Звіти

| Код | Назва |
|---|---|
| `report:closing.journal` | Журнал закриття періодів |
| `report:closing.profit_tax_declaration` | Декларація з податку на прибуток (J0100130) |
| `report:closing.vat_declaration` | Декларація з ПДВ |

## Методи

- [`closing.capitalWithdrawal.fill`](#closingcapitalwithdrawalfill) — Суми операції з виведення капіталу з даних обліку: виплата дивідендів, зменшення за п. 60, база, без запису
- [`closing.doubtfulDebtAssessment.fill`](#closingdoubtfuldebtassessmentfill) — Рядки акта оцінки сумнівної заборгованості з сальдо дебіторів на дату оцінки, без запису
- [`profitTax.capitalWithdrawalKind.list`](#profittaxcapitalwithdrawalkindlist) — Види операцій, прирівняних до виведення капіталу (податок на виведений капітал)
- [`profitTax.capitalWithdrawalTax.get`](#profittaxcapitalwithdrawaltaxget) — Податок на виведений капітал резидента Дія Сіті на особливих умовах за рік
- [`profitTax.declaration.get`](#profittaxdeclarationget) — Декларація з податку на прибуток (J0100130): рядки, додаток РІ і XML для ДПС
- [`profitTax.priorYearIncome.set`](#profittaxprioryearincomeset) — Введення доходу попереднього року (рядок 2280) для визначення режиму податку на прибуток
- [`profitTax.regime.get`](#profittaxregimeget) — Режим податку на прибуток на рік за доходом попереднього року (поріг 40 млн грн)
- [`profitTax.taxLoss.get`](#profittaxtaxlossget) — Від'ємне значення об'єкта оподаткування минулих років на 1 січня року
- [`profitTax.taxLoss.set`](#profittaxtaxlossset) — Введення від'ємного значення об'єкта оподаткування минулих років на 1 січня року (0 — видалити)

### closing.capitalWithdrawal.fill

Суми операції з виведення капіталу з даних обліку: виплата дивідендів, зменшення за п. 60, база, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `closing.capital_withdrawal`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дія Сіті, особливі умови — база ПнВК пп. 141.9¹.2.12 з обліку (оплати платникам ЄП понад 20 % витрат 2025 року)», крок 7):

```json
{"doc":{"type":"closing.capital_withdrawal","org":"$org","date":"2026-12-31","header":{"kind":"SINGLE_TAX_PAYMENTS_EXCESS"},"tables":{}}}
→ {"id":"$id4","type":"closing.capital_withdrawal","org":"$org","number":"","date":"2026-12-31","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"kind":"SINGLE_TAX_PAYMENTS_EXCESS","base":"750000.00","ratePercent":"9","tax":"67500.00","kind$":"Оплата платникам єдиного податку понад 20 % витрат попереднього року (пп. 141.9¹.2.12 ПКУ)","counterparty$role":"CAPITAL_RECIPIENT","counterparty$role$":"Отримувач виведеного капіталу"},"tables":{},"totals":{"total":"67500.00"},"parties":[],"typeLabel":"Операція з виведення капіталу (Дія Сіті)","org$":"ТОВ «Пр…
```

### closing.doubtfulDebtAssessment.fill

Рядки акта оцінки сумнівної заборгованості з сальдо дебіторів на дату оцінки, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `closing.doubtful_debt_assessment`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Акт оцінки сумнівної заборгованості — «Заповнити дебіторами» за сальдо на дату оцінки», крок 5):

```json
{"doc":{"type":"closing.doubtful_debt_assessment","org":"$org","date":"2026-12-31","header":{"basis":"Наказ № 14 від 01.12.2026"},"tables":{"debts":[{"account":"361","counterparty":"$beta","contract":"$beta_sale","amount":6000}]}}}
→ {"id":"$id4","type":"closing.doubtful_debt_assessment","org":"$org","number":"","date":"2026-12-31","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"basis":"Наказ № 14 від 01.12.2026"},"tables":{"debts":[{"account":"361","counterparty":"$beta","contract":"$beta_sale","amount":"6000.00","balance":"12000.00","account$":"Розрахунки з вітчизняними покупцями","counterparty$":"ТОВ «Бета»","contract$":"Договір продажу Б-1","counterparty$role":"DEBTOR","counterparty$role$":"Дебітор"},{"account":"361","counterparty":"$alpha","contract":"$alpha_sale","amou…
```

### profitTax.capitalWithdrawalKind.list

Види операцій, прирівняних до виведення капіталу (податок на виведений капітал)

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: [`CapitalWithdrawalKind`].

Приклад (Сценарій «Методи модулів грошей, податків і звітності — право обробки, звіту, документа; закриті введення залишків», крок 24):

```json
{}
→ [{"code":"DIVIDENDS","label":"Виплата дивідендів"},{"code":"INTEREST_NONRESIDENT_RELATED","label":"Проценти за борговими зобов'язаннями перед пов'язаною особою — нерезидентом (пп. 135.2.1.4, 135.2.1.5 ПКУ)"},{"code":"INTEREST_OTHER","label":"Проценти особі, яка не є резидентом Дія Сіті на особливих умовах: резиденту України, крім банку (пп. 135.2.1.4 ПКУ), або непов'язаному нерезиденту (пп. 135.2.1.5 «б», «в» ПКУ)"}]
```

### profitTax.capitalWithdrawalTax.get

Податок на виведений капітал резидента Дія Сіті на особливих умовах за рік

> Податок на виведений капітал резидента Дія Сіті на особливих умовах за рік: база і податок за видами операцій наростаючим підсумком, строки подання і сплати.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `from`, `to`, `special`, `kinds`, `base`, `credit`, `tax`, `period`, `periodEnd`, `filingDeadline`, `paymentDeadline`, `lossOfStatusEnd`, `notes`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дивіденди резидента Дія Сіті на особливих умовах: ПДФО 5 % і ВЗ 5 % під час нарахування, ПнВК 9 % датою кожної виплати з суми до утримання податків (часткова виплата — з її частини)», крок 4):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"from":"2026-01-01","to":"2026-12-31","special":true,"kinds":[],"base":"0.00","credit":"0.00","tax":"0.00","period":"YEAR","periodEnd":"2026-12-31","filingDeadline":"2027-03-01","paymentDeadline":"2027-03-11","lossOfStatusEnd":null,"notes":[]}
```

### profitTax.declaration.get

Декларація з податку на прибуток (J0100130): рядки, додаток РІ і XML для ДПС

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |
| `quarter` | integer |  | Квартал | `["positive_integer",{"max_number":4}]` |

Результат: об'єкт.
 Поля: `org`, `year`, `quarter`, `periodLabel`, `from`, `to`, `lines`, `tax`, `taxPreviousPeriod`, `taxChange`, `lossCarriedForward`, `notes`, `differencesDecision`, `computation`, `regime`, `values`, `xml`, `fileName`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Податкові різниці — нарахування і зменшення резерву сумнівних боргів (пп. 139.2.1, 139.2.2 ПКУ)», крок 9):

```json
{"org":"$org","year":2026,"quarter":1}
→ {"org":"$org","year":2026,"quarter":1,"periodLabel":"I квартал 2026","from":"2026-01-01","to":"2026-03-31","lines":["…","…","…"],"tax":"1080.00","taxPreviousPeriod":"0.00","taxChange":"1080.00","lossCarriedForward":null,"notes":["…"],"differencesDecision":null,"computation":{"income":"6000.00","expenses":"6000.00","accountingProfit":"0.00","taxDifferences":true,"taxDifferencesUnavailable":false,"assets":"…","reserves":"…","singleTaxPurchases":"…","resultBeforeLosses":"6000.00","priorLosses":"0.00","priorLossesSource":"NONE","largeTaxpayer":false,"lossWithinTenPercent":false,"lossesDeducted":"0…
```

Помилки з випадків:

- `1006` «Організація «ТОВ «Спрощенка»» на спрощеній системі оподаткування: декларація з податку на прибуток не подається» — Сценарій «ТОВ на єдиному податку — податок на прибуток не нараховується, декларація не подається», крок 5
- `1001` «Поле «Квартал»: значення має бути не більше 4» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 12

### profitTax.priorYearIncome.set

Введення доходу попереднього року (рядок 2280) для визначення режиму податку на прибуток

> Введення доходу попереднього року (рядок 2280) для визначення режиму податку на прибуток року year; без amount — видалити введене значення.

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |
| `amount` | `Amount` |  | Дохід попереднього року | `["amount"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `entered`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Режим податку на прибуток — дохід попереднього року з обліку і нове підприємство», крок 6):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"entered":null}
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.01.2026. Документи з датою 01.01.2026 змінювати не можна» — Сценарій «Збиток минулих років і дохід попереднього року не змінюються в закритому періоді: заборону застосовує ядро», крок 3
- `1001` «Дохід за рік не може бути від'ємним» — Сценарій «Режим податку на прибуток — помилки параметрів», крок 2

### profitTax.regime.get

Режим податку на прибуток на рік за доходом попереднього року (поріг 40 млн грн)

> Режим податку на прибуток на рік за доходом попереднього року (поріг 40 млн грн): звітний період і обов'язковість різниць.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `priorYearIncome`, `incomeSource`, `entered`, `limit`, `overLimit`, `policyPeriod`, `policyDifferences`, `period`, `applyDifferences`, `overrides`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Методи модулів грошей, податків і звітності — право обробки, звіту, документа; закриті введення залишків», крок 21):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"priorYearIncome":null,"incomeSource":"NONE","entered":null,"limit":"40000000.00","overLimit":false,"policyPeriod":"YEAR","policyDifferences":false,"period":"YEAR","applyDifferences":false,"overrides":[]}
```

Помилки з випадків:

- `1004` «Організацію не знайдено» — Сценарій «Режим податку на прибуток — помилки параметрів», крок 4
- `1001` «Рік 1990 поза допустимим діапазоном 2000–2100» — Сценарій «Режим податку на прибуток — помилки параметрів», крок 3

### profitTax.taxLoss.get

Від'ємне значення об'єкта оподаткування минулих років на 1 січня року

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `opening`, `source`, `editable`, `entered`, `largeTaxpayer`, `deducted`, `carriedForward`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Відмова від особливих умов з 01.01.2027 — декларації 2026 і 2027 років», крок 13):

```json
{"org":"$org","year":2027}
→ {"org":"$org","year":2027,"opening":"0.00","source":"NONE","editable":false,"entered":null,"largeTaxpayer":false,"deducted":"0.00","carriedForward":null}
```

### profitTax.taxLoss.set

Введення від'ємного значення об'єкта оподаткування минулих років на 1 січня року (0 — видалити)

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |
| `amount` | `Amount` | так | Сума | `["required","amount"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `entered`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Змінено курс і таблицю модуля після закриття — звіт впливу називає обидві причини», крок 3):

```json
{"org":"$org","year":2026,"amount":5000}
→ {"org":"$org","year":2026,"entered":"5000.00"}
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.01.2026. Документи з датою 01.01.2026 змінювати не можна» — Сценарій «Збиток минулих років і дохід попереднього року не змінюються в закритому періоді: заборону застосовує ядро», крок 2
- `1001` «Поле «Сума»: некоректна сума» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 12
- `1006` «Від'ємне значення на 01.01.2027 розраховується автоматично за результатами закриття 2026 року; щоб змінити його, виправте дані 2026 року й перезакрийте грудень» — Сценарій «Збиток 2026 року зменшує об'єкт оподаткування 2027 року — перенесення за п. 140.4.4 ПКУ», крок 5

