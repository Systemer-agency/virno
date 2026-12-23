# mod-finance — Кредити, депозити й оренда

Обліковий модуль. Фінансові договори: отримані й видані кредити та позики, поворотна фінансова допомога, депозити, фінансова й операційна оренда, а також нарахування дивідендів. Умови договору зберігаються в картці договору рушія (`contract`, розділ «Фінансові умови»); модуль веде чинний графік платежів, тіло боргу й відсотки кожного договору, щомісяця нараховує відсотки, переносить прострочене тіло боргу, рівномірно визнає операційну оренду й розносить оплати, які документи модуля `mod-cash` проводять за цими договорами.

- **Залежить від:** `engine`, `kernel`, `print`; від інших модулів — ні.
- **Точки розширення:** потребує `AssetDisposals` (надає `mod-assets`); надає `DebtSettlement`, `PersonIncome`, `DividendPayments`; додає джерело умов договору (`ContractTermSources`) і субконто «Договори» на рахунки, де облікує договори модуль (`ChartPatches`).
- **Довідка:** `engine/docs/help/22-finance.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `schedule`, `lease_recognition`, `lease_return`, `dividends_accrual`, `opening` — усі з префіксом `finance.` |
| Друковані форми | `schedule_print`, `lease_present_value`, `dividends_statement`, `interest_statement_print` — усі з префіксом `finance.` |
| Розширення довідника | розділ «Фінансові умови» картки `contract`; регістри модуля в банківських документах `mod-cash` |
| Регістри | `finance.debt`, `finance.accrual` |
| Кроки закриття (порядок) | `overdue` (12), `interest` (13), `lease_straight_line` (14) — усі з префіксом `finance.` |
| Звіти | `finance.contracts`, `finance.interest_statement`, `finance.lease_disclosure` |
| Правила обліку | `debt_matches_ledger`, `lender_debt_matches_ledger`, `loan_principal_nonnegative`, `interest_accrued_each_period`, `overdue_principal_on_605`, `dividends_taxed_on_accrual` — усі з префіксом `finance.` |
| Розділ облікової політики | `finance` |
| Методи RPC | `finance.schedule.calculate`, `finance.contractState.get`, `finance.lease.calculate`, `finance.interest.calculate` |

Ще модуль розміщує свої документи й звіти в розділі меню «Банк і каса», створює потрібні йому статті витрат і доходів (`finance.items`), дає зразки друку й частину демоданих шаблону `demo_it_diia`.

## Будова

```
src/
  lib.rs           FinanceModule: маніфест і register()
  sections.rs      розміщення в меню
  model/           код модуля, види договорів, умови, розділ облікової політики, рахунки, статті
  extensions/      розширення картки рушія contract і банківських документів
  documents/       тека на кожен тип документа з його друкованими формами
  closing/         файл на кожен крок закриття
  domain/          чисті розрахунки з unit-тестами: дати платежів, відсотки, ануїтет, графік,
                   рівномірний метод, ефективна ставка, балансова вартість, дивіденди
  queries/         типізовані читання: хронологія договору, залишки, нарахування, моделі методів
  registers/       файл на кожен регістр
  reports/         звіти та їхні друковані форми
  rules/           правила обліку модуля й повідомлення
  ports/           точки розширення, які модуль надає
  print/           спільні помічники друкованих форм
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, зразки друку, демодані
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-finance`: unit-тести чистих розрахунків у `domain/` (з property-тестами), умов договору, видів договорів, облікової політики, хронології договору й відповідей методів RPC. Інтеграційних тестів у крейті немає.
