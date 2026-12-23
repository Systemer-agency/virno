# mod-cash — Банк і каса

Обліковий модуль. Надходження й списання коштів за банківськими рахунками й касами з розподілом оплати на погашення боргу й аванс за договором, перша подія з ПДВ за оплатою, курсова різниця погашеного валютного боргу, підзвітні особи та авансові звіти, купівля й продаж валюти, імпорт банківської виписки й вивантаження платежів у клієнт-банк, касова дисципліна й щомісячний контроль «Контроль банку і каси».

Спільне належить рушію: довідники `bank_account` і `cash_desk`, регістр `cash` і нумерація касових ордерів (`engine::cash`), регістр `settlements` і розподіл оплати (`engine::settlements`), валюта (`engine::fx`), регістр підзвітних сум (`engine::accountable`).

- **Залежить від:** `engine`, `kernel`, `print`; від інших модулів — ні.
- **Точки розширення:** використовує, якщо є, `DebtSettlement` (надає `mod-finance`), `BudgetPayee` (надає `mod-localtax`), `PurchaseTaxInvoices` (надає `mod-vat`), `WagePayments` (надає `mod-payroll`); надає `AccountableDeadlines`, `InvoicePayments`, `CashOrderSeries`.
- **Довідка:** `engine/docs/help/08-cash.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `bank_receipt`, `bank_payment`, `receipt`, `expense`, `advance_report`, `currency_purchase`, `currency_sale` — усі з префіксом `cash.` |
| Друковані форми | `payment_instruction`, `receipt_order`, `payment_order`, `advance_report`, `currency_application`, `book_sheet` — усі з префіксом `cash.` |
| Розширення довідника | шаблон файлу для клієнт-банку в картці `bank_account` |
| Регістр | `cash.bank_payment_export` |
| Крок закриття (порядок) | `cash.control` (5) |
| Звіти | `cash.book`, `cash.bank_statement`, `cash.settlements_limit`, `cash.accountable_unreported` |
| Обробка | `cash.import` («Імпорт банківської виписки») |
| Розділ облікової політики | `cash` |
| Методи RPC | `cash.bankStatement.preview`, `cash.bankStatement.import`, `cash.bankPayments.export`, `cash.bankPayments.setExported`, `cash.balance.list`, `cash.accountableExcess.list`, `cash.daySettlements.get`, `cash.orderNumber.reserve` |

Ще модуль розміщує свої документи й звіти в розділі меню «Банк і каса», додає три показники на панель «Потребує уваги», має власні правила обліку (`cash.*`), правило розрахунку `cash.amount_uah`, початкові статті витрат і одержувачів податкових платежів, а також параметри законодавства з датами дії.

## Будова

```
src/
  lib.rs           CashModule: маніфест і register()
  sections.rs      розміщення в меню
  model/           код модуля, операції, розділ облікової політики, налаштування
  extensions/      розширення картки рушія bank_account
  documents/       тека на кожен тип документа з його друкованими формами;
                   money_common/ — спільна реалізація чотирьох документів руху коштів
  closing/         крок «Контроль банку і каси»
  domain/          чисті правила ліміту розрахунків готівкою, формат клієнт-банку
  statement/       імпорт банківської виписки: розбір, зіставлення, імпорт, два методи RPC
  queries/         типізовані читання
  registers/       регістр вивантаження платежів
  reports/         звіти та їхні друковані форми
  rules/           правила обліку модуля
  review/          показники панелі «Потребує уваги»
  ports/           точки розширення, які модуль надає й використовує
  print/           спільні помічники й касові ордери
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, параметри законодавства, зразки друку, демодані
templates/         шаблони Typst друкованих форм
guides/            рецепти для методу `api.guide`
fixtures/          виписка для демоданих
tests/it/          інтеграційні тести; tests/fixtures/ — файли виписок
```

## Тести

`cargo test -p mod-cash`: unit-тести правил ліміту, розбору виписки й відповідей методів RPC; інтеграційні тести в `tests/it/` охоплюють банк, касу, валюту, імпорт виписки, звіти, друковані форми й інваріанти (з property-тестами). Документи торгівлі в них замінено підставними (`tests/it/common.rs`).
