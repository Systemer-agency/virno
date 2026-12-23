# mod-template — Відповідальне зберігання (шаблон облікового модуля)

Найменший повний обліковий модуль — з нього починають новий. Копію зі своїм кодом замість `template` робить `cargo xtask modules new <код> --tier ledger --name "<назва>"`; далі підмініть предмет. Коментарі у файлах пояснюють кожен механізм, яким вони користуються; загальний посібник — [engine/docs/modules.md](../../../engine/docs/modules.md).

Предмет невеликий, але справжній: організація-зберігач приймає цінності поклажодавців і веде їх на позабалансовому субрахунку 023 «Матеріальні цінності на відповідальному зберіганні» за цінами актів приймання.

- **Не входить у `ledgerd`.** Крейт — член робочого простору (його збирають, перевіряють лінтами й тестують), але жодна редакція його не реєструє, тож демо-бази й `rpc.discover` програми його не знають.
- **Залежить від:** `engine`, `kernel`, `print`; від інших модулів — ні, навіть у `[dev-dependencies]`.
- **Точки розширення:** використовує робочий календар (`dyn engine::WorkCalendar`, необов'язково; без нього вихідні — субота й неділя); вносить у `PolicyChecks`; нічого не потребує, тож збирається сам на рушії.
- Жодна перевірка `cargo xtask check-deps` не має винятків для цього крейта.

## Що реєструє

| Що | Код | Що це |
|---|---|---|
| Довідник | `template.item` | «Місце зберігання»: адреса, матеріально відповідальна особа, місткість, дата закриття |
| Регістр | `template.balance` | «Цінності на відповідальному зберіганні»: поклажодавець × номенклатура → кількість, сума; контроль від'ємного залишку |
| Регістр | `template.place_balance` | «Цінності на відповідальному зберіганні за місцями»: пише лише однойменний калькулятор |
| Калькулятор | `template.place_balance` | регістр за місцями з рухів `template.balance`; рушій сам виводить його правило `template.place_balance.incremental_equals_full` |
| Крок закриття | `template.closed_places` | попередження про цінності на місці, закритому до кінця місяця |
| Розширення | `TemplateContract` на `counterparty` | поля `templateContract` «Договір зберігання №» і `templateContractDate` «Договір зберігання від» у картці контрагента рушія; код модуля в назві — щоб два модулі не оголосили те саме поле |
| Дзеркало | `template.balance` на 023 | правила `template.balance_matches_ledger` (сума) і `template.balance_qty_matches_ledger` (кількість) |
| Документ | `template.operation` | «Операція відповідального зберігання»: приймання й повернення, рух регістру на кожен рядок, строк зберігання; повернення — на підставі приймання, приймання — на підставі повернення постачальнику |
| Правила | `template.place_within_capacity`, `template.amount_at_act_price`, `template.custody_returned_by_term`, `template.place_open_for_receipts`, `template.statement_matches_ledger`, `template.operation_reposts_identically`, `template.act_responsible_on_date`, `template.balance_equals_act_total` | по одному прикладу кожного шаблону правил рушія (`src/rules/`) |
| Друкована форма | `template.custody_act` | «Акт приймання-передачі цінностей на відповідальне зберігання» / «Акт повернення…» |
| Звіт | `template.statement` | «Відомість цінностей на відповідальному зберіганні» на дату, з розшифровкою до картки рахунку 023 |
| Методи RPC | `template.balance.get`, `template.terms.get`, `template.termReminder.list` | залишки (`TemplateBalance`, `TemplateBalanceRow`), норми модуля на дату, нагадування про строки (`TemplateTermReminders`) |
| Норми законодавства | `template.notice_days`, `template.fee_cap`, `template.term_moves_to_working_day`, `template.return_order`, `template.value_classes` | по одній кожного виду: значення, перемикач, вибір, перелік (`norms/template.yaml`) |
| Налаштування програми | `template.term_reminder_days`, `template.remind_overdue` | звички програми зі значенням за замовчуванням, без норми закону за ними |
| Роль сторони | `BAILOR` | «Поклажодавець» — роль контрагента акта |
| Облікова політика | `requirePlace` | `policy.template.requirePlace` «Вимагати місце зберігання в операціях» і її перевірка |
| Меню | розділ `template` «Відповідальне зберігання (шаблон модуля)» | власний розділ модуля: довідник, документ, звіт, налаштування програми розділу, дія «Створити»; у розділ рушія модуль може поставити свої об'єкти так само (`Section::Inventory.documents(900)`), але екран налаштувань у розділі — один |
| Права | `template.term_reminders`, `template.custody`, `template.custodian` | спеціальне право «Нагадування про строки зберігання» (`special:template.term_reminders`), набір прав «Відповідальне зберігання: робота», роль «Зберігач цінностей»; додає до наборів рушія `gl_reports`, `inventory_view` та `inventory_work` і до ролі рушія `inventory_accountant` |

## Будова

```
Cargo.toml              лише залежності від рушія (жодного mod-*)
templates/              макет акта на Typst (дані приходять готовими з Rust)
src/
  lib.rs                TemplateModule: manifest() і register(), що викликає кожну теку
  sections.rs           місця в меню
  model/                код модуля, права, рахунок 023, норми, налаштування, облікова політика,
                        роль сторони, довідник (catalogs/)
  registers/            регістр із дзеркалом на 023 і похідний регістр за місцями
  documents/            template_operation/: модель документа, проведення, перевірки,
                        «на підставі», друкована форма (print/)
  rules/                правила книги — по одному на шаблон рушія
  calculators/          калькулятор регістру за місцями
  closing/              крок закриття
  extensions/           поля модуля в картці контрагента рушія
  domain/               чисті правила з unit-тестами (без ctx, SQL, поточної дати й вводу-виводу)
  queries/              залишки, норми на дату, нагадування
  reports/              відомість
  usecases/             файл на кожен метод RPC
tests/it/               один інтеграційний бінарник: проведення, перевірки, «на підставі», розширення,
                        точки розширення, калькулятор, закриття, правила, друк, звіт і методи,
                        checklist.rs — перелік вимог до модуля як тести
```

Будова — як у решти модулів: тека чи файл названі кодом об'єкта, який у них лежить; `lib.rs` лише реєструє; друкована форма лежить у теці свого документа; порядок реєстрації — порядок викликів у `register()`. Теки перевіряють `cargo xtask check-deps module-tree` і `layout`, чистоту `domain/` — `domain-pure`.

Жодне поле, таблиця, регістр чи код не задається рядком: метадані й читання дають структури, посилання — `Ref<T>`, переліки — `FieldEnum`, рахунки — `engine::acc`, роль сторони — `party(role = …)`.

## Чого в шаблоні немає і де подивитися

| Потрібно | Куди | Приклад |
|---|---|---|
| можливість власного документа для інших модулів | `DocumentTypeMeta::capability(Cap::…)` | `mod-trade`, `mod-cash` |
| сервіс для інших модулів (порт) | `ports/<порт>.rs`, `m.contribute::<dyn T>(..)` | `modules/inventory/backend/src/ports/` |
| розширення документів іншого модуля | `extensions/<ціль>.rs`, `On = ByCap<C>` | `modules/localtax/backend/src/extensions/bank_payment.rs` |
| власні таблиці | міграції `template_001_…`, таблиці `template_*` | `mod-production` |
| початкове заповнення, зразки друку | `setup/seed.rs`, `setup/samples.rs` | `modules/inventory/backend/src/setup/` |
| обробка, екран форм | `sections.rs`, `m.menu(Menu::processor(..))` | `modules/inventory/backend/src/sections.rs` |
| XML-форма для ДПС | `regforms/<код форми>.rs`, реалізація `regforms::RegForms` | `modules/closing/backend/src/regforms/` |
| частина демо-шаблону | `setup/demo/` (`m.demo(..)`) | `modules/trade/backend/src/setup/demo/` |
| сума у валюті | `kernel::CurAmount` | `modules/cash/backend/src/documents/bank_payment/model.rs` |

Коли модуль стає частиною програми: додайте його в редакцію (маніфест `module.toml` і `cargo xtask modules sync`), сторінку довідки з блоками «Що варто протестувати» й «Обмеження» на кожен тип документа, перегенеруйте `engine/xtask/ownership.json` і довідник API (`ledgerd api-docs`).

## Тести

`cargo test -p mod-template`: unit-тести `domain/` та інтеграційний бінарник `tests/it/` на `engine::testing::TestApp` лише з `print` і цим модулем. `checklist.rs` перевіряє, зокрема, що цей README називає кожен код, який реєструє модуль.
