<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# API virno: довідник методів

Бухгалтерський і податковий облік за законодавством України (заміна BAS/1С): документи з проводками, ПДВ, зарплата, ОЗ, закриття періодів, звітність і XML для ДПС.

Версія програми 0.24.1, OpenRPC 1.4.1, `apiHash` sha256:dc69b66799ed5ec1. Методів: 370. Документ OpenRPC — [`openrpc.json`](openrpc.json), той самий, що віддає `rpc.discover`: повний опис без рецептів (`api.guide`) — що лишено, каже його корінь `x-unpublished`; частини повного опису для агентів — `api.*`. Як працювати агенту — [`agent-guide.md`](agent-guide.md).

## Модулі

| Модуль | Що в ньому | Потребує | Методів | Типів документів | Звітів |
|---|---|---|---:|---:|---:|
| [`engine`](engine.md) Ядро | Довідники, документи, проведення, план рахунків, звіти ГК |  | 152 | 4 | 17 |
| [`print`](print.md) Друковані форми | PDF документів і звітів, XLSX |  | 5 | 0 | 0 |
| [`regforms`](regforms.md) Регламентована звітність | XML для ДПС за XSD, перевірка, журнал подань |  | 12 | 0 | 0 |
| [`trade`](trade.md) Продаж і закупівля | Закупівля, продаж, повернення, розрахунки |  | 4 | 15 | 8 |
| [`inventory`](inventory.md) Склад і собівартість | Переміщення, списання, інвентаризація, собівартість |  | 4 | 8 | 3 |
| [`production`](production.md) Виробництво | Специфікації, випуск, собівартість | `inventory` | 8 | 9 | 8 |
| [`retail`](retail.md) Роздрібна торгівля | Z-звіти, торгова націнка | `inventory` | 4 | 14 | 5 |
| [`cash`](cash.md) Банк і каса | Банк, каса, виписки, підзвітні особи |  | 8 | 7 | 4 |
| [`vat`](vat.md) ПДВ | Податкові накладні, ЄРПН, декларація |  | 24 | 7 | 6 |
| [`assets`](assets.md) Необоротні активи | Введення, амортизація, вибуття |  | 5 | 10 | 4 |
| [`payroll`](payroll.md) Зарплата і кадри | Нарахування, податки, ЄСВ, табель |  | 28 | 34 | 29 |
| [`fop`](fop.md) ФОП і єдиний податок | Єдиний податок, книга доходів, декларація |  | 6 | 6 | 6 |
| [`finance`](finance.md) Кредити, депозити й оренда | Графік платежів, відсотки, оренда фінансова й операційна, дивіденди | `assets` | 4 | 5 | 3 |
| [`localtax`](localtax.md) Місцеві податки | Земля, нерухомість, транспорт |  | 6 | 2 | 5 |
| [`fuel`](fuel.md) Транспорт і ПММ | Подорожні листи, ПММ | `inventory` | 7 | 3 | 3 |
| [`consignment`](consignment.md) Комісія і переробка | Передача комісіонеру, його звіт і повернення, давальницька сировина, запаси в агентів | `inventory` | 1 | 7 | 1 |
| [`statements`](statements.md) Фінансова звітність | Баланс, звіт про фінрезультати, перевірка, затвердження |  | 17 | 0 | 6 |
| [`closing`](closing.md) Закриття періоду | Податок на прибуток і ПнВК (profitTax.*), річні коригування, журнал закриття; закриття місяця й року — closing.* ядра | `statements` | 9 | 6 | 3 |
| [`demo`](demo.md) Демо-дані | Шаблони демо-баз |  | 3 | 0 | 0 |
| [`migration`](migration.md) Перенесення з BAS / 1С | Довідники й залишки з файлів XLSX і CSV |  | 5 | 0 | 0 |
| [`server`](server.md) Сервер | Бази (режим app), вхід, сеанси |  | 47 | 0 | 0 |

## Простори імен методів

| Префікс | Що | Модулі | Методів |
|---|---|---|---:|
| `access.*` | Ролі й права | [`engine`](engine.md) | 5 |
| `analytics.*` | Аналітика | [`engine`](engine.md) | 7 |
| `api.*` | Опис API | [`engine`](engine.md) | 7 |
| `assets.*` | Необоротні активи | [`assets`](assets.md) | 5 |
| `attachment.*` | Файли документів і довідників | [`engine`](engine.md) | 4 |
| `audit.*` | Журнал змін | [`engine`](engine.md) | 6 |
| `auth.*` | Вхід і сеанс | [`server`](server.md) | 7 |
| `bug.*` | Повідомлення про проблему | [`server`](server.md) | 5 |
| `cash.*` | Банк і каса | [`cash`](cash.md) | 8 |
| `catalog.*` | Довідники | [`engine`](engine.md) | 9 |
| `changes.*` | Стрічка змін бази | [`engine`](engine.md) | 1 |
| `choice.*` | Зв'язки полів форми | [`engine`](engine.md) | 0 |
| `closing.*` | Закриття місяця і року | [`closing`](closing.md), [`engine`](engine.md) | 14 |
| `consignment.*` | Комісія і переробка | [`consignment`](consignment.md) | 1 |
| `costs.*` | Облік витрат | [`engine`](engine.md) | 2 |
| `demo.*` | Демо-дані | [`demo`](demo.md) | 3 |
| `doc.*` | Документи | [`engine`](engine.md) | 17 |
| `finance.*` | Кредити, депозити й оренда | [`finance`](finance.md) | 4 |
| `fop.*` | ФОП і єдиний податок | [`fop`](fop.md) | 6 |
| `fuel.*` | Транспорт і ПММ | [`fuel`](fuel.md) | 7 |
| `help.*` | Довідка й книга правил | [`server`](server.md) | 3 |
| `helper.*` | Помічник | [`server`](server.md) | 1 |
| `hr.*` | Кадри | [`payroll`](payroll.md) | 15 |
| `infobase.*` | Бази даних | [`server`](server.md) | 15 |
| `integrity.*` | Перевірка цілісності обліку | [`engine`](engine.md) | 3 |
| `inventory.*` | Склад і собівартість | [`inventory`](inventory.md) | 4 |
| `job.*` | Довгі операції бази | [`engine`](engine.md) | 3 |
| `ledger.*` | Читання книги | [`engine`](engine.md) | 1 |
| `links.*` | Пов'язані документи | [`engine`](engine.md) | 2 |
| `localtax.*` | Місцеві податки | [`localtax`](localtax.md) | 6 |
| `meta.*` | Модель: типи, звіти, регістри, план рахунків | [`engine`](engine.md) | 12 |
| `migration.*` | Перенесення з BAS / 1С | [`migration`](migration.md) | 5 |
| `norms.*` | Норми законодавства з датою дії | [`engine`](engine.md) | 9 |
| `notices.*` | Попередження | [`engine`](engine.md) | 1 |
| `numbering.*` | Нумерація документів | [`engine`](engine.md) | 2 |
| `org.*` | Організація | [`engine`](engine.md) | 5 |
| `payroll.*` | Зарплата: розрахунок, виплата, звіти | [`payroll`](payroll.md) | 13 |
| `period.*` | Дата заборони змін | [`engine`](engine.md) | 2 |
| `policy.*` | Облікова політика | [`engine`](engine.md) | 2 |
| `presence.*` | Хто що відкрив | [`engine`](engine.md) | 0 |
| `print.*` | Друк у PDF і XLSX | [`print`](print.md) | 5 |
| `production.*` | Виробництво | [`production`](production.md) | 8 |
| `profitTax.*` | Податок на прибуток і податок на виведений капітал | [`closing`](closing.md) | 7 |
| `rates.*` | Курси валют | [`engine`](engine.md) | 5 |
| `referenceData.*` | Довідкові дані | [`engine`](engine.md) | 3 |
| `regforms.*` | Регламентована звітність (XML для ДПС) | [`regforms`](regforms.md) | 12 |
| `report.*` | Звіти | [`engine`](engine.md) | 9 |
| `retail.*` | Роздрібна торгівля | [`retail`](retail.md) | 4 |
| `review.*` | Перевірка обліку | [`engine`](engine.md) | 6 |
| `rpc.*` | Документ OpenRPC | [`engine`](engine.md) | 1 |
| `server.*` | Керування сервером | [`server`](server.md) | 12 |
| `session.*` | Сеанси входу | [`server`](server.md) | 3 |
| `settings.*` | Налаштування програми | [`engine`](engine.md) | 3 |
| `settlements.*` | Розрахунки з контрагентами | [`engine`](engine.md) | 1 |
| `setup.*` | Майстер початкового налаштування | [`engine`](engine.md) | 0 |
| `statements.*` | Фінансова звітність | [`statements`](statements.md) | 17 |
| `support.*` |  | [`server`](server.md) | 1 |
| `system.*` | Система | [`engine`](engine.md) | 2 |
| `trade.*` | Продаж і закупівля | [`trade`](trade.md) | 4 |
| `ui.*` | Інтерфейс | [`engine`](engine.md) | 1 |
| `user.*` | Користувачі | [`engine`](engine.md) | 9 |
| `vat.*` | ПДВ | [`vat`](vat.md) | 24 |

## Рецепти (`api.guide`)

| Тема | Що зробити | Модуль |
|---|---|---|
| `getting_started` | Почати роботу з базою | `engine` |
| `receivables_payables` | Хто нам винен і кому винні ми | `trade` |
| `cash_position` | Гроші на рахунках і в касі | `cash` |
| `payroll_summary` | Зарплата за місяць — нараховано, утримано, до виплати | `payroll` |
| `taxes_due` | Податки — що і коли сплатити й подати | `vat` |
| `month_status` | Стан закриття місяця і що заважає закрити | `engine` |
| `sales_overview` | Продажі й валовий прибуток за період | `trade` |
| `account_balance` | Сальдо й обороти рахунку на дату чи за період | `engine` |
| `counterparty_payments` | Оплати від контрагента за період | `cash` |
| `post_sale` | Провести реалізацію товарів | `trade` |
| `receive_payment` | Отримати оплату від покупця | `cash` |
| `register_tax_invoices` | Сформувати й зареєструвати податкові накладні | `vat` |
| `close_month` | Закрити місяць | `engine` |
| `vat_declaration` | Сформувати декларацію з ПДВ | `vat` |
| `create_counterparty` | Створити контрагента і договір | `engine` |
| `create_document` | Створити документ будь-якого типу | `engine` |
| `purchase_goods` | Оприбуткувати товари від постачальника | `trade` |
| `enable_analytics` | Увімкнути аналітику організації | `engine` |
| `import_bank_statement` | Імпортувати банківську виписку | `cash` |
| `trial_balance` | Переглянути ОСВ і картку рахунку | `engine` |
| `vacation_pay` | Відпускні працівника — середньоденна зарплата, дні й сума | `payroll` |
| `fop_income_limit` | Дохід ФОП для ліміту єдиного податку і скільки ще можна отримати | `fop` |
| `review_period` | Перевірка обліку за період | `engine` |
| `opening_balances` | Ввести початкові залишки | `engine` |
| `fixed_asset` | Ввести основний засіб і нарахувати амортизацію | `assets` |
| `payroll_month` | Нарахувати й виплатити зарплату | `payroll` |
| `correct_closed_month` | Виправити документ у закритому місяці | `engine` |
| `close_year` | Закрити рік і затвердити фінзвітність | `statements` |

## Стан опису

- Методів з типізованим результатом: 370 з 370; решта — `x-untyped` (храповик: лише зменшується).
- Методів із прикладами з YAML-випадків: 367 з 370; решта — у `examples/MISSING.txt` (храповик: лише зменшується) і методи розширень сервера.
- Помилки — `components.errors` з підказками «що робити далі» (`x-errors`); тіла документів, довідників і параметри звітів — `components.schemas` `doc:<type>`, `catalog:<type>`, `report:<code>`.
