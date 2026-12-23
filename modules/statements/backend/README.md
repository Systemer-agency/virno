# mod-statements — Фінансова звітність

Обліковий модуль. Фінансова звітність юридичної особи: форми 1–5, спрощені форми малого підприємства (1-м, 2-м) і мікропідприємства (1-мс, 2-мс), а також форма № 3-н. Форми описано як дані за редакціями; значення беруться з головної книги й округлюються до тисяч гривень. Модуль збирає комплект звітності підприємства з контролями між формами, затверджує його зі знімком, веде порівняльні показники (вручну або з поданого XML) і категорію підприємства, друкує форми й формує XML для ДПС і Держстату.

Від `mod-closing` модуль не залежить, і навпаки: закриття читає підсумки звітності через точки розширення рушія, а звітність бере декларацію з податку на прибуток через `ProfitTaxReturn`, якщо вона є.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** використовує, якщо є, `ProfitTaxReturn` (надає `mod-closing`) і `Staffing` (надає `mod-payroll`); збирає `RegForms`; надає `BalanceSheetTotals`, `IncomeStatementTotals`, `CashFlowMethod`, `CategoryOfYear`, `FiledStatements`, `PriorYear` і реалізація `YearCloseChecks`.
- **Довідка:** `engine/docs/help/15-statements.md`, `28-statistics.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Звіти | `statements.balance_sheet`, `statements.income_statement`, `statements.cash_flow_statement`, `statements.equity_statement`, `statements.statement_notes` — кожен зі своєю друкованою формою; `statements.enterprise_survey` (№ 1-підприємництво) |
| Форми ДПС | `J0900108`, `J0900207`, `J0900904`, `J0901005`, `J0901301`, `J0901602`, `J0901107`, `J0901205` |
| Форми Держстату | `S0110014`, `S0111007`, `S0400124` |
| Правила | `statements.bs_assets_eq_liabilities`; контролі комплекту перед затвердженням: `statements.cf_cash_eq_bs`, `.cf_indirect_eq_is`, `.equity_links`, `.profit_eq_retained_change`, `.oci_matches_equity`, `.notes_links`, `.profit_tax_return_matches_is`, `.framework_by_category`, `.lines_match_ledger`, `.comparatives_complete`, `.comparatives_eq_prior_approved`, `.edition_line_controls`, `.cash_flow_items_classified` |
| Перевірки закриття року | реалізація `YearCloseChecks` |
| Розширення довідників | розділ «Статистика» карток номенклатури, договору, працівника, статті витрат, основного засобу; «Використання позикових коштів» у картці договору; попередження в картці організації |
| Розділ облікової політики | `statements` |
| Довідкові дані | `statements.kved_nace` (КВЕД → NACE) |
| Методи RPC | `statements.form.get`, `statements.package.get`, `statements.edition.list`, `statements.category.get` / `.set`, `statements.comparatives.get` / `.set` / `.import`, `statements.roundingAdjustment.set`, `statements.manualLine.set`, `statements.approve`, `statements.approval.list` / `.setStatus`, `statements.shareEvents.get` / `.set`, `statements.check`, `statements.mapping.get` |

Модуль має власні таблиці: прогони й затвердження, порівняльні показники, коригування округлення, категорії, події з акціями, ручні рядки. Звіти розміщуються в розділі «Звітність».

## Будова

```
src/
  lib.rs           StatementsModule: маніфест і register()
  sections.rs      розміщення в меню
  model/           код модуля, редакції форм (editions/*.json), відповідність рядків рахункам, розділ облікової політики, власні таблиці
  extensions/      поля в картках довідників рушія
  domain/          чисті розрахунки: округлення, табличні форми, прибуток на акцію, категорія
  queries/         обчислення форм, комплект і його контролі, № 1-підприємництво, власні таблиці
  reports/         тека на кожен звіт з його друкованою формою
  print/           спільне для друкованих форм
  regforms/        XML для ДПС і Держстату, імпорт поданого XML у порівняльні показники
  closing/         перевірки закриття року
  rules/           правила й повідомлення
  review/          сигнали для перевірки обліку
  ports/           точки розширення, які модуль надає
  usecases/        файл на кожен метод RPC
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-statements`: unit-тести в `src/` — редакції форм і відповідність рядків рахункам, розділ облікової політики, обчислення форм 3–5, прибуток на акцію, категорія підприємства, № 1-підприємництво, XML та імпорт поданого XML.
