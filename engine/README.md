# engine

Обліковий рушій і все спільне для модулів: крейти Rust, клієнт Flutter, архітектурні перевірки й документація.

| Тека | Що |
|---|---|
| `crates/` | `kernel`, `store`, `engine`, `print`, `regforms`, `module-sdk`, `module-host`, `server` і допоміжні — див. [docs/architecture.md](docs/architecture.md) |
| `xtask/` | `cargo xtask check-deps`: архітектурні перевірки ([xtask/README.md](xtask/README.md)) |
| `app/` | клієнт Flutter, веб і вікно програми ([app/README.md](app/README.md)) |
| `docs/` | [build.md](docs/build.md), [architecture.md](docs/architecture.md), [modules.md](docs/modules.md); `api/` — згенерований довідник API; `help/` — довідка для бухгалтера, яку показує програма |

Виконуваний файл `ledgerd` збирається з `edition/` у корені репозиторію: `make build` або `cargo build -p edition-community --bin ledgerd`.
