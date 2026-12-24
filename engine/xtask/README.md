# xtask — архітектурні перевірки бекенду virno

`cargo xtask` тримає межі архітектури інструментом, а не домовленістю. Головне правило —
**мінімум зв'язків між модулями, максимум зв'язності всередині** — стає числами, які можуть лише
зменшуватися.

Крейт самостійний: залежить лише від `serde_json`, `toml` і стискачів `brotli` та `flate2`, читає `cargo metadata --no-deps` і
вихідні тексти, програму не збирає, тож компілюється за секунди. Це і бібліотека, і команда: інші
інструменти репозиторію стоять на тих самих перевірках.

```sh
cargo xtask check-deps                    # усі перевірки проти своїх списків; код 1, якщо є проблема
cargo xtask check-deps raw-sql coupling   # лише названі перевірки
cargo xtask check-deps --verbose          # усі місця ключа, що не пройшов (типово — 20)
cargo xtask check-deps --write-allowlists # переписати allow/*.txt з дерева
cargo xtask metrics [--codes]             # числа метрик (--codes — найчастіші коди)
cargo xtask rules [--verbose] [RULE…]     # статичні правила за місцями
cargo xtask modules …                     # інструменти автора модуля (нижче)
cargo xtask web-compress <тека>           # стиснені копії веб-клієнта; крок `make build-web`
```

## Перевірки

Подробиці кожної — у коментарі її файла `src/checks/<назва>.rs`; текст шапки списку
`allow/<назва>.txt` — з поля `about` у `src/checks/mod.rs`.

| Перевірка | Що тримає | Ключ списку |
|---|---|---|
| `deps` | Граф Cargo йде шарами: `kernel` → нічого; `store` → kernel; `engine` → kernel, store; `print` → +engine; `regforms` → +print; `mod-*` → kernel, engine, print, regforms — **жодного `mod-*` → `mod-*`**; канал `channel-*` → лише `channel` і без SQLite; спільні листки (`mcp-protocol`, `rpc-kit`, `uk-words`) — без чужих крейтів, файлів і назви програми. Надбудова (`tier = "extension"`) залежить лише від `module-sdk`, від неї звичайною залежністю не залежить ніхто. Ознаку `test-stubs` вмикає лише `[dev-dependencies]`, і її немає в звичайному графі редакції | `<from> -> <to> <kind>`, `… feature test-stubs`, `<edition> normal graph: <crate>/test-stubs` |
| `layers` | `engine/src/platform/**` не називає `engine::accounting` (прямо, через `super::` чи псевдоніми кореня з `layers.txt` і `lib.rs`) | файл, посилання |
| `raw-sql` | Модулі й крейти платформи не пишуть сирий SQL до таблиць ядра (перелік — з охорони запису `engine/src/platform/write_guard.rs`); свої таблиці `<module>_*` вільні | файл, літерали |
| `engine-root` | У корені `engine/src` — лише `lib.rs`, `platform/`, `accounting/` і файли з самих `pub use` | файл кореня, `lib-lines … N` |
| `layout` | Шаблон модуля: `lib.rs` ≤ 150 рядків, файл ≤ 1 500; кожен трейт — у своїй теці (`documents/`, `closing/`, `reports/`, `usecases/`, `model/`, `rules/` …) | `lib-lines`, `file-lines`, `<Trait> <file> N` |
| `module-tree` | Закритий перелік тек модуля (`model`, `domain`, `registers`, `documents` …) і файлів кореня; нова ділянка — змінена константа | `folder`, `file`, `missing <path>` |
| `domain-pure` | Теки `domain/` чисті: без контексту, SQL, годинника, вводу-виводу й шару застосунку | `<kind> <file> N` |
| `coupling` | Місця, де крейт називає чужий модуль: код чужого об'єкта (`ownership.json`), код модуля, шлях крейта, чужий простір імен. Перепис лише зменшує; ріст — `COUPLING_ALLOW_GROWTH='чому'` | файл, місця |
| `ports` | Модуль читає лише точки, оголошені в маніфесті, дієсловом за їхньою арністю (`requires` / `uses` / `gathers`) | `<crate> -> <Point>` |
| `diia-regime` | Копії «чи резидент Дія Сіті на дату» поза єдиним джерелом `ctx.tax_regime` | файл, функції |
| `area-refs` | Посилання між ділянками «Кадри» і «Зарплата» `mod-payroll` — лише через фасад `mod.rs` | `<deep\|facade> <from>-><to> <file>` |
| `name-order` | Список, який читають за назвами, сортується ключем української абетки `engine::catalog::uk_sort_key` (`Names::sort_key`), а не кодами літер | файл, місця |
| `staff-days` | Дні в обліковому складі рахує лише `mod-payroll/src/hr/queries/staff_days.rs` (заборона) | файл, кількість |
| `module-api` | Старий API реєстрації в модулях (`AppBuilder`, `.legacy(`, `requires_port`, `Meta::new`); внутрішнє ядра (`CoreBuilder`, `WriteCtx::new`, власне з'єднання чи потік) — помилка без списку | `<kind> <file>`, місця |
| `blank-fills` | Поле, яке код заповнює «коли порожнє»: таке значення оголошується в метаданих (заборона) | файл, місця |
| `silent-fallbacks` | Тихі підміни у робочому коді (`.unwrap_or(`, `.ok()` без `?`, `Err(_) => None` …); місце з `// saturate: <чому>` не рахується. Перепис лише зменшує | файл, місця |
| `foreign-sql` | Сирий SQL модуля до таблиць **іншого** модуля і до таблиць ядра, яких не бачить `raw-sql` | `<kind> <file> -> <owner>` |
| `sql-format` | Текст SQL не складається з даних: підстановки — лише константи, числа, помічники `sql::…` | файл, шаблони |
| `law-literals` | Норми закону літералами в коді (дати, ставки, строки, межі, переліки); рядок реєстру — шаблон місця і вид (`pending <пакет>` або виняток з причиною) | `<file> \| <fragment> \| <kind>` |
| `sqlite-dialect` | Конструкції SQLite поза шаром діалекту (`IFNULL`, `json_*`, `PRAGMA`, `INSERT OR` …) | `<kind> <file>` |
| `module-surface` | Імена API реєстрації, які бачить модуль: не ростуть непомітно (`MODULE_SURFACE_ALLOW_GROWTH='чому'`) | `<group> <Type>::<name>` |
| `doc-readctx-hooks` | Інваріанти документа й «на підставі» ще на старому підписі з `&ReadCtx` | `<file> <T>` |
| `norm-fallback` | Читання норми з запасним значенням (заборона: норма сама каже, що означає дата без редакції) | файл, читання |
| `settings-scope` | Налаштування програми не читаються там, де робиться облік (проведення, розрахунки, закриття, XML); без списку | — |
| `norm-readers` | Оголошений ключ норми хтось читає | `<file> <NAME>` |
| `edition` | Програма і її реліз не знають сервісу помічника й редакції Enterprise: ні текстом (рядки з винятками `MENTIONS`), ні по суті (залежність поза репозиторієм, `include!` за межі крейта — для крейта модуля за межі теки модуля — поза `ESCAPES`, пакет сервісу в `Cargo.lock`, ціль `make` релізу); без списку | — |
| `modules` | `module.toml` кожного модуля відповідає модулю: читається, `code` — назва теки, крейт у `backend/` (`mod-<code>` для `ledger`, ярус `extension` і код у `[package.metadata.oblik]` для надбудови), `type` є в корені крейта, клієнтські файли оголошують свої модулі, `requires` і `name` збігаються з таблицею «Модулі» `engine/docs/api/README.md`; кожен `mod-*` і кожна надбудова мають маніфест; кожна редакція містить те, що пише `cargo xtask modules sync`; без списку | `<file>: <problem>` |

Перевірки текстів пропускають `#[cfg(test)]`, файли `#[cfg(test)] mod x;` і коментарі — власним
лексером (`src/lexer.rs`), без `syn`.

## Статичні правила

`src/rules/` — класи вад, яких не бачить компілятор (рахунок рядком, два сирі `Id` у підписі,
валютна сума як `Amount`, `match` рядком по кодах, тихий нуль у розрахунку …). Вони йдуть разом із
перевірками в `cargo xtask check-deps`, але **без списків і лічильників**:

- правило в гейті з нульовою терпимістю: одне порушення — червоне;
- де клас ще не переведено, правило лише звітує: місце й пакет, що його переведе, записано в самому
  правилі (`Gate::AllBut(&[Pending { place, by }])`); місце без порушень — `STALE`;
- виняток — лише оголошення в місці-власнику правила з причиною (`#[expect(…, reason)]`,
  `// saturate: <чому>`).

```sh
cargo xtask rules                              # кожне правило: у гейті чи звітує, з пакетом
cargo xtask rules account-literals --verbose   # усі місця
cargo xtask check-deps vat-formula             # одне правило як гейт
```

Перелік правил і гарантія кожного — `cargo xtask rules` і коментарі `src/rules/*.rs`. Правила
клієнта Flutter — його архітектурні тести `engine/app/test/architecture/` і аналізатор
(`engine/app/analysis_options.yaml`).

## Інструменти автора модуля

Як писати модуль — посібник `engine/docs/modules.md`. Тут — лише команди.

`modules/<код>/module.toml` — те, що інструменти читають без збірки модуля: `code`, `name`, `tier`
(`ledger` пише проводки, `extension` — надбудова: читає облік і веде свої дані), `type`, `order`
(місце облікового модуля в редакції — порядок усіх реєстрів), `requires`, `sdk` (версія
`module-sdk`, для надбудови обов'язкова), `example`, `[[client]]`. Правила формату —
`src/modules/manifest.rs`.

```sh
cargo xtask modules list                    # модулі: ярус, порядок, крейт, вимоги; склад редакцій
cargo xtask modules check <код>             # один модуль: маніфест і залежності його крейта
cargo xtask modules new <код> --tier ledger --name "Назва"
                                            # копія modules/template, член робочого простору,
                                            # модуль редакції (пише sync)
cargo xtask modules new <код>               # надбудова: копія modules/sample, член робочого простору
cargo xtask modules sync [--check]          # edition/: src/modules_generated.rs і залежності між
                                            # `# modules:begin` і `# modules:end`
make module-check M=<код>                   # модуль окремо: check, збірка лише з тим, що йому
                                            # треба, його тести; обліковий — ще module_closure
```

`new` замінює код шаблону в усіх формах — `template`, `template.item`, `mod-template`,
`TemplateItem`, `TEMPLATE_ITEM`, `sampleModule` — і його назву, у файлах і в їхніх іменах; довше
слово (`templates`) лишається. Рядок `example = true` з коментарем над ним не копіюється.
Надбудова не входить у жодну редакцію (перевірка `deps`: відкрита збірка зелена без неї); збірка
додає її через `server::Composition::with_extension_module`.

## Храповик

`allow/<перевірка>.txt` — прийняті сьогодні порушення, по одному в рядку:
`<ключ> [кількість]  [# причина]`.

| Результат | Що означає | Що робити |
|---|---|---|
| `NEW` | порушення, якого немає в списку | виправити код |
| `GREW` | кількість зросла | так само |
| `LOWER` | кількість зменшилась | добре: зменшити запис |
| `STALE` | запису більше немає в дереві | добре: прибрати запис |

Списки лише коротшають. Після виправлень — `cargo xtask check-deps --write-allowlists` (причини
записів зберігаються) і коміт коротших списків. Ріст списку — лише з причиною в рецензії
(наприклад, перейменування шляху: старий запис стає `STALE`, новий — `NEW`; переписати список у
тому самому коміті).

## ownership.json

Код кожного об'єкта → модуль-власник, а також модуль → крейт. Файл пише тест
`engine/crates/server/tests/ownership.rs` зі складу відкритої збірки; тест червоний, коли файл
розходиться зі збіркою. Після додавання, вилучення чи перенесення коду:

```sh
OWNERSHIP_UPDATE=1 cargo test -p server --test ownership
cargo xtask check-deps coupling
```

## lint-census

`cargo xtask lint-census` рахує місця правил компілятора з `[workspace.lints]` за крейтами: один
прогін clippy з `-W` для кожного правила, таблиця markdown або перелік місць. Місце під
`#[expect(…, reason)]` чи внутрішнім `#![allow(…, reason)]` не рахується.

```sh
cargo xtask lint-census                               # робочий код (--lib --bins)
cargo xtask lint-census --all-targets                 # разом із тестами
cargo xtask lint-census --crate mod-vat --lint expect_used --locations
cargo xtask lint-census --from messages.json          # збережені повідомлення clippy
```

## Межі

- Перевірки лексичні: коди й SQL, складені під час виконання (`format!`), не видно; змінна — одне
  ім'я на функцію (`sql-format`); тип поля не відомий.
- `foreign-sql` бачить лише цілі оператори SQL; префікс таблиці, заданий константою, не читається.
- `coupling` знаходить код модуля за контекстом; поле з назвою довідника (`"employee"`) теж
  рахується — це тренд, а не перелік вад.
- Тестовим кодом вважається лише простий `#[cfg(test)]`.
- `mod-demo` і `mod-migration` — крейти застосунку, але рахуються як модулі.
