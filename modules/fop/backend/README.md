# mod-fop — ФОП і єдиний податок

Обліковий модуль. Облік платника єдиного податку: ФОП 1–3 груп або на загальній системі і юридична особа 3-ї групи. Модуль веде книгу обліку доходів за даними руху грошей, у закритті місяця нараховує єдиний податок, військовий збір, ЄСВ за себе і ПДФО загальної системи, рахує декларації та вивантажує їх у XML за XSD ДПС.

Документ «Податковий статус» і податковий профіль організації належать рушію (`engine::tax_profile`); модуль додає до статусу частину платника єдиного податку. Документи інших модулів (банк, каса, обмін валюти, взаємозалік) модуль знаходить за їхніми можливостями (`engine::caps`), а не за кодами.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** використовує, якщо є, `Staffing` (надає `mod-payroll`); надає `PreStartSource` (вступні дані `fop.opening`).
- **Довідка:** `engine/docs/help/16-fop.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `fop.income_entry`, `fop.opening`, `fop.tax_holiday`, `fop.esv_base`, `fop.declaration`, `fop.single_tax_legal_declaration` |
| Регістри | `fop.income`, `fop.expense`, `fop.income_src`, `fop.status_marks`, `fop.tax_status`, `fop.holiday`, `fop.esv_base` |
| Обчислювач | `fop.income` (книга обліку доходів) |
| Правила | `fop.income_book_matches_receipts`, `fop.non_cash_settlement`, `fop.income_limit`, `fop.group_staff_limits`, `fop.single_tax_rate`, `fop.military_levy`, `fop.esv_minimum` |
| Кроки закриття (порядок) | `income_check` (15), `limit_check` (16), `staff_check` (17), `single_tax` (64), `military_levy` (65), `esv_self` (66), `general_pdfo` (67) — усі з префіксом `fop.` |
| Звіти | `fop.income_book`, `fop.declaration_preview`, `fop.income_expense_book`, `fop.limit_monitor`, `fop.tax_calendar`, `fop.budget_settlements` |
| Друковані форми | `fop.income_book_form`, `fop.declaration_form` |
| Форми ДПС | `F0103309` з додатком `F0133109`, `F0103407` з додатком `F0134107`, `J0103509`, а також `J0103507`, `J0103508`, `J0103203` |
| Перевірка обліку | `fop.income_limit_use`, `fop.calendar` |
| Розділ облікової політики | `fop` |
| Предикат вибору | `@kvedOfStatus` |
| Крок створення організації | `fop.setup` |
| Методи RPC | `fop.status.get`, `fop.incomeLimit.get`, `fop.calendar.get`, `fop.declaration.get`, `fop.receipt.classify`; команда форми `fop.declaration.fill` |

Ще модуль додає попередження про ліміт доходу до надходжень грошей у банк і касу, свою частину ролі «Податковий бухгалтер» і вкладку «Єдиний податок» розділу «Регламентована звітність».

## Будова

```
src/
  lib.rs           FopModule: маніфест і register()
  model/           код модуля, розділ облікової політики, статус з датами, ставки, власна таблиця
  documents/       тека на кожен тип документа; fop_declaration/ — з друкованою формою
  registers/       файл на кожен регістр і його правила
  calculators/     обчислювач книги обліку доходів
  extensions/      що модуль додає до документів інших модулів і до «Податкового статусу»
  domain/          чисті розрахунки з unit-тестами
  queries/         типізовані читання
  closing/         файл на кожен крок закриття
  rules/           правила податків, які нараховує закриття
  review/          перевірки обліку: ліміт доходу, податковий календар
  reports/         звіти; fop_income_book/ — з друкованою формою
  print/           спільний блок платника друкованих форм
  regforms/        декларації F0103309, F0103407, J0103509 та інші форми юрособи
  usecases/        файл на кожен метод RPC
  setup/           крок створення організації, початкове заповнення, зразки друку
  sections.rs      доступи й частина ролі «Податковий бухгалтер»
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-fop`: unit-тести чистих розрахунків у `domain/`, форм ДПС і методів RPC; у `tests/it/` — властивості книги обліку доходів (proptest).
