# Збирання й тести

Усі команди — з кореня репозиторію. `make help` показує всі цілі.

## Що потрібно

| Інструмент | Версія | Для чого |
|---|---|---|
| Rust (з `rustfmt` і `clippy`) | 1.99 або новіша | сервер і всі перевірки Rust |
| Flutter (Dart) | 3.47 (Dart 3.13) | клієнт: веб, вікно програми, тести Flutter |
| `make`, `bash`, `curl`, `git` | будь-яка свіжа | цілі нижче |
| пакети розробки GTK 3, `clang`, `cmake`, `ninja`, `pkg-config` | — | лише `make build-desktop` у Linux ([налаштування Flutter для Linux](https://docs.flutter.dev/platform/desktop)) |
| [`cargo-deny`](https://github.com/EmbarkStudios/cargo-deny) | — | `make audit` і `make licenses` |
| [`reuse`](https://reuse.software) | — | `make licenses` |

`Cargo.lock` і `engine/app/pubspec.lock` — частина коду: кожен виклик `cargo` іде з `--locked`, а `flutter pub get` лишає файл блокування як є.

## Збирання

```sh
make build           # target/release/ledgerd з вбудованим веб-клієнтом
make build-desktop   # вікно програми для Linux: engine/app/build/linux/x64/release/bundle/virno, поруч ledgerd
make smoke           # після make build: запустити ledgerd на чистій теці даних і перевірити, що він відповідає
```

`make build` спершу збирає веб-клієнт (`engine/app/build/web`) і стискає його файли (`cargo xtask web-compress`: копії `.br` і `.gz` поруч із кожним файлом), потім сервер, який його вбудовує. `ledgerd`, зібраний без веб-клієнта, однаково обслуговує API, а його стартова сторінка каже, що веб-клієнт не вбудовано.

Виконуваний файл — ціль `ledgerd` крейта `edition-community` (`edition/`): редакція визначає, які модулі є в програмі, а крейт `server` однаковий для всіх редакцій. Налагоджувальна збірка:

```sh
cargo build -p edition-community --bin ledgerd     # target/debug/ledgerd
```

## Запуск

```sh
target/release/ledgerd                 # те саме, що `ledgerd app`: відкриває програму в браузері
target/release/ledgerd app --no-browser --port 0 --data-dir ~/virno-data
target/release/ledgerd serve --data-dir /srv/virno --addr 0.0.0.0:8080   # сервер для офісу, вхід обов'язковий
target/release/ledgerd --help          # усі команди
```

- **`app`** (типовий режим) віддає веб-клієнт і API з одного порту на `127.0.0.1` і відкриває браузер. Бази лежать у теці даних користувача: `~/.local/share/virno` у Linux, `~/Library/Application Support/virno` у macOS, `%LOCALAPPDATA%\virno` у Windows; інший задає `--data-dir`.
- **`serve`** — сервер для офісної мережі: одна база (`--db`) або тека баз (`--data-dir`). Слухає `127.0.0.1:8080`, якщо `--addr` не каже інакше. Перш ніж відкривати його за межі своєї мережі, прочитайте розділ «Відомі обмеження» в [SECURITY.md](../../SECURITY.md).
- `GET /health` відповідає JSON, у якому `"status":"ok"`; API — `POST /rpc`, JSON-RPC 2.0. `rpc.discover` повертає документ OpenRPC.

Приклад:

```sh
curl -s -X POST -H 'Content-Type: application/json' http://127.0.0.1:8080/rpc \
  -d '{"jsonrpc":"2.0","id":1,"method":"system.info.get"}'
```

Дії «цього комп'ютера» в режимі `app` (зупинка програми, перший пароль, мережевий доступ) потребують локального токена: `ledgerd` друкує його в першому рядку JSON (`"localToken"`), а клієнт передає в заголовку `X-Oblik-Local-Token`. Без токена запит з `127.0.0.1` — як від колеги з мережі: працюють загальнодоступні методи, а дані бази — лише після входу.

### Довідкові дані

Класифікатори — КВЕД, податкові інспекції, країни, банки тощо — приходять у підписаному пакеті даних (`*.oblikdata`), а не в коді. Без пакета програма працює, але ці довідники порожні й демо-підприємство не створюється. Пакет є в архівах релізів; `ledgerd` читає всі пакети, які знаходить:

1. у теці зі змінної `OBLIK_DATA_PACKS`;
2. у `data/packs/` поруч із виконуваним файлом `ledgerd`;
3. у теці `packs/` теки даних.

Ще його можна завантажити в програмі: «Адміністрування → Довідкові дані → Завантажити пакет з файлу». Підпис перевіряється до того, як прочитано дані; пакет, підписаний невідомим ключем, програма відхиляє.

План рахунків, ставки податків, ліміти й версії форм — не в пакеті: вони вбудовані в код як дані з датою дії.

## Розробка клієнта

Запустіть сервер, а потім клієнт з `engine/app/`:

```sh
export OBLIK_DATA_PACKS=~/virno-packs     # тека з файлом .oblikdata з архіву релізу
cargo run -p edition-community --bin ledgerd -- seed-demo --db ~/virno-data/demo.db
cargo run -p edition-community --bin ledgerd -- serve --db ~/virno-data/demo.db --addr 127.0.0.1:8080

cd engine/app
flutter pub get --enforce-lockfile
flutter run -d chrome          # або: flutter run -d linux
```

Демо-базі потрібен пакет довідкових даних: без нього `seed-demo` і створення демо-бази в програмі відмовляють ще до початку й кажуть, що зробити. Для розробки досить тестового пакета з репозиторію — малої вибірки кодів, підписаної ключем, якому звичайна збірка не довіряє: `OBLIK_DATA_PACKS=engine/crates/engine/testdata OBLIK_ALLOW_UNSIGNED_PACKS=1`. Для справжнього обліку він не годиться. Без пакета можна почати з порожньої бази: `ledgerd init --db ~/virno-data/empty.db`.

Типова адреса сервера — `http://127.0.0.1:8080`; змінити її можна через `--dart-define=LEDGER_URL=http://…` або в програмі, «Налаштування → База даних → Сервер обліку». Докладніше — [engine/app/README.md](../app/README.md).

## Тести й перевірки

```sh
make test        # тести Rust, потім клієнт Flutter: формат, аналіз, тести
make lint        # rustfmt, clippy -D warnings, cargo xtask check-deps, dart format, flutter analyze
make check       # lint + test; CI запускає ще build, smoke, audit і licenses
make audit       # серед залежностей Rust немає вразливих і відкликаних версій (RustSec)
make licenses    # кожна залежність Rust — під дозвільною ліцензією; кожен файл має позначку (REUSE)
```

Дрібніші цілі: `rust-test`, `app-test`, `app-unit-test`, `modules-client-test`, `rust-lint`, `app-lint`, `module-check M=<код>` (один модуль окремо). Тести Rust ідуть з `--no-fail-fast`, щоб одна помилка не ховала решту.

Окремий крейт чи тест — як звичайно:

```sh
cargo test -p kernel
cargo test -p mod-vat -- declaration
cargo xtask check-deps coupling      # одна архітектурна перевірка; див. engine/xtask/README.md
cd engine/app && flutter test test/core
```

`engine/app/integration_api/` — наскрізні тести клієнта проти запущеного `ledgerd` (`engine/app/tool/api_integration.sh` сам запускає його на свіжій демо-базі).

## Згенеровані файли

```sh
make api-docs        # перегенерувати engine/docs/api зі збірки: документ OpenRPC і сторінки методів
make print-samples   # PDF кожної друкованої форми на демо-даних, у print-samples/
```

Довідник API лежить у репозиторії; руками його не правлять (виняток — `engine/docs/api/guides/`). Зразки друку в репозиторій не входять. Демо-рік для них заповнюється з тестовим пакетом довідкових даних, якщо `OBLIK_DATA_PACKS` не задано.
