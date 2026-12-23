# mod-closing — Закриття періоду

Обліковий модуль. Кроки закриття, які не є спільними для всіх ділянок: податок на прибуток (квартал або рік, декларація J0100130), податок на виведений капітал резидента Дія Сіті, резерв сумнівних боргів, відстрочені податки, річні перекласифікації й розподіл загальновиробничих витрат, коли модуля виробництва немає.

Сам механізм закриття — документ `month_closing`, порядок кроків, звіт про вплив змін і загальні кроки — належить рушію (`engine::closing`). Фінансова звітність — модуль `mod-statements`.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** потребує `IncomeStatementTotals` (надає `mod-statements`); використовує, якщо є, `AssetTaxes`, `VatReturn`, `DebtSettlement`, `DividendPayments`, `OverheadDistributor`; надає `ProfitTaxReturn`.
- **Довідка:** `engine/docs/help/13-profit-tax.md`, `14-closing.md`, `26-diia-city.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `closing.doubtful_debt_assessment`, `closing.loan_schedule`, `closing.capital_withdrawal` — кожен зі своєю друкованою формою |
| Кроки закриття (порядок) | `overhead_allocation` (40), `doubtful_debts_reserve` (46), `profit_tax` (80), `deferred_tax` (81), `liabilities_reclassification` (92), `close_443_to_441` (95), `cash_flow_and_equity_checks` (96) — усі з префіксом `closing.` |
| Звіти | `closing.journal`, `closing.profit_tax_declaration`, `closing.vat_declaration` |
| Форми ДПС | `J0100130` з додатками |
| Регістр | `closing.capital_withdrawal_tax` і правило його відповідності книзі |
| Розділ облікової політики | `closing` |
| Методи RPC | `profitTax.taxLoss.get` / `.set`, `profitTax.declaration.get`, `profitTax.regime.get`, `profitTax.priorYearIncome.set`, `profitTax.capitalWithdrawalTax.get` |

Ще модуль дає друковану форму документа рушія `month_closing` і екран форм ДПС розділу «Закриття».

## Будова

```
src/
  lib.rs           ClosingModule: маніфест і register()
  model/           код модуля, розділ облікової політики, власні таблиці
  documents/       тека на кожен тип документа з його друкованими формами
  closing/         файл на кожен крок закриття
  domain/          чисті розрахунки з unit-тестами
  queries/         типізовані читання
  reports/         звіти та їхні друковані форми
  regforms/        декларація J0100130
  registers/       регістр податку на виведений капітал
  ports/           точки розширення, які модуль надає й використовує
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-closing`: unit-тести чистих розрахунків у `domain/` і реєстрації модуля. Тести, яким потрібен звіт про фінансові результати, реєструють підставного постачальника (`ports::income_statement::stub`).
