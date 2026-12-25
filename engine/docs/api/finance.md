<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `finance` — Кредити, депозити й оренда

Графік платежів, відсотки, оренда фінансова й операційна, дивіденди

[← Зміст](README.md). Методів: 4; типів документів: 5; звітів: 3. Для агента те саме дає `api.module {code: "finance"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:finance.schedule` | Графік платежів | так |  |
| `doc:finance.lease_recognition` | Отримання в оренду | так |  |
| `doc:finance.lease_return` | Повернення орендованого об'єкта | так |  |
| `doc:finance.opening` | Введення залишків за фінансовими договорами | так |  |
| `doc:finance.dividends_accrual` | Нарахування дивідендів | так |  |

## Звіти

| Код | Назва |
|---|---|
| `report:finance.contracts` | Реєстр кредитів, позик, депозитів і оренди |
| `report:finance.interest_statement` | Довідка-розрахунок відсотків |
| `report:finance.lease_disclosure` | Розкриття інформації про оренду |

## Методи

- [`finance.contractState.get`](#financecontractstateget) — Стан фінансового договору на кінець дня: тіло, прострочення, відсотки, наступний платіж
- [`finance.interest.calculate`](#financeinterestcalculate) — Розрахунок відсотків за договором за днями: відрізки з однаковим залишком і ставкою
- [`finance.lease.calculate`](#financeleasecalculate) — Оцінка фінансової оренди: мінімальні орендні платежі, теперішня вартість, сума визнання
- [`finance.schedule.calculate`](#financeschedulecalculate) — Розрахунок графіка платежів без запису: за умовами (terms) або за договором на дату

### finance.contractState.get

Стан фінансового договору на кінець дня: тіло, прострочення, відсотки, наступний платіж

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `contract` | `Id` | так | Договір | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `["date"]` |

Результат: об'єкт.
 Поля: `contract`, `kind`, `currency`, `date`, `principal`, `principalCurrent`, `principalLongTerm`, `overdue`, `overdueSince`, `interestAccrued`, `interestToDate`, `next`, `schedule`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Прострочений кредит — перенесення на 605, підвищена ставка, погашення з відсотками», крок 12):

```json
{"contract":"$loan","date":"2026-06-30"}
→ {"contract":"$loan","kind":"LOAN_RECEIVED","currency":"UAH","date":"2026-06-30","principal":"50000.00","principalCurrent":"0.00","principalLongTerm":"0.00","overdue":"50000.00","overdueSince":"2026-06-01","interestAccrued":"1479.45","interestToDate":"1479.45","next":null,"schedule":{"docId":"$finance.schedule:ГФ-000001:2026-03-02","date":"2026-03-02"}}
```

### finance.interest.calculate

Розрахунок відсотків за договором за днями: відрізки з однаковим залишком і ставкою

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `contract` | `Id` | так | Договір | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |

Результат: об'єкт.
 Поля: `contract`, `from`, `to`, `dayCount`, `periods`, `segments`, `total`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Позика видана під 15 % (30/360) — нарахування 373/732, повернення тіла й відсотків», крок 3):

```json
{"contract":"$loan","from":"2026-03-16","to":"2026-03-31"}
→ {"contract":"$loan","from":"2026-03-16","to":"2026-03-31","dayCount":"30_360","periods":[{"from":"2026-03-16","to":"2026-03-31","days":"15","amount":"375.00"}],"segments":[{"from":"2026-03-16","to":"2026-03-31","days":"15","base":"60000.00","rate":"15","yearDays":"360","periodDays":null,"amount":"375.00","overdue":false}],"total":"375.00"}
```

### finance.lease.calculate

Оцінка фінансової оренди: мінімальні орендні платежі, теперішня вартість, сума визнання

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `contract` | `Id` |  | Договір | `["uuid"]` |
| `terms` | `ContractTerms` |  | Умови договору | `"object"` |

Результат: об'єкт.
 Поля: `minimumPayments`, `presentValue`, `fairValue`, `recognized`, `financeCost`, `rate`, `monthlyRate`, `payments`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «ФОП третьої групи — фінансовий лізинг вантажівки: договір записується, актив 112 550,77, платежі № 1–2, амортизація лютого 1 875,85 (fop3-carrier-15, O-38)», крок 2):

```json
{"contract":"$lease"}
→ {"minimumPayments":"120000.00","presentValue":"112550.77","fairValue":"120000.00","recognized":"112550.77","financeCost":"7449.23","rate":"12","monthlyRate":"1.00","payments":[{"n":1,"date":"2026-01-31","payment":"10000.00","factor":"0.990099","presentValue":"9900.99"},{"n":2,"date":"2026-02-28","payment":"10000.00","factor":"0.980296","presentValue":"9802.96"},{"n":3,"date":"2026-03-31","payment":"10000.00","factor":"0.970590","presentValue":"9705.90"}]}
```

### finance.schedule.calculate

Розрахунок графіка платежів без запису: за умовами (terms) або за договором на дату

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `contract` | `Id` |  | Договір | `["uuid"]` |
| `terms` | `ContractTerms` |  | Умови договору | `"object"` |
| `date` | `Date` |  | Дата | `["date"]` |
| `mode` | REDUCE_TERM \| REDUCE_PAYMENT |  | Новий графік після дострокового погашення | `{"one_of":["REDUCE_TERM","REDUCE_PAYMENT"]}` |

Результат: об'єкт.
 Поля: `rows`, `totals`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Графік платежів — ануїтетний, диференційований, тіло в кінці, база 30/360», крок 3):

```json
{"terms":{"principal":50000,"rate":24,"dayCount":"ACT_365","startDate":"2026-03-02","maturityDate":"2026-06-01","scheduleMethod":"BULLET","paymentDay":1,"firstPaymentDate":"2026-04-01"}}
→ {"rows":[{"date":"2026-04-01","days":"30","principal":"0.00","interest":"986.30","total":"986.30","balance":"50000.00"},{"date":"2026-05-01","days":"30","principal":"0.00","interest":"986.30","total":"986.30","balance":"50000.00"},{"date":"2026-06-01","days":"31","principal":"50000.00","interest":"1019.18","total":"51019.18","balance":"0.00"}],"totals":{"principal":"50000.00","interest":"2991.78","total":"52991.78"}}
```

Помилки з випадків:

- `1001` «Невідома база нарахування «act_999»: оберіть факт/факт, факт/365, факт/360 або 30/360; Сума договору має бути більшою за нуль; Процентна ставка не може бути від'ємною; Дата першого платежу 01.03.2026 …» — Сценарій «Графік платежів — ануїтетний, диференційований, тіло в кінці, база 30/360», крок 5

