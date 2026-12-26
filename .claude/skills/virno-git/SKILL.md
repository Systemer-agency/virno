---
name: virno-git
description: Start any change in the virno repository - connect to GitHub, branch, run the checks, commit, open a pull request, watch CI and merge. Use before the first commit, push or pull request of a task (git, GitHub, гілка, pull request, CI, злиття).
---

# Git і GitHub у virno

Репозиторій — `Systemer-agency/virno`, публічний, основна гілка `main`. Це форк chekchek Community Edition (AGPL-3.0-only): рядки про авторів оригіналу в `NOTICE` і `REUSE.toml` лишаються. Деплой — навичка `virno-deploy`.

## Почати

1. Якщо репозиторію в сесії немає — додайте його (`add_repo` з правом push) і клонуйте.
2. Нова робота — від свіжого `main`, окремою гілкою; якщо сесії вже призначено гілку, працюйте в ній:

   ```sh
   git fetch origin main && git checkout -b <гілка> origin/main
   ```

   Pull request гілки вже злито — не дописуйте поверх: почніть гілку знову від `origin/main`.
3. У хмарній сесії Claude Code працює лише `gh api` (REST): `gh pr`, `gh issue` і GraphQL відхиляються.

## Правила змін

- Назва програми — **virno**, завжди малими літерами. Технічна назва `oblik` (крейти, змінні `OBLIK_*`) лишається.
- Код, ідентифікатори, коментарі й повідомлення комітів — англійською; документи репозиторію й усе, що бачить користувач, — українською.
- У коді, тестах і прикладах — лише вигадані дані. Репозиторій публічний: жодних паролів, ключів, особистих адрес і подробиць сервера.
- Тест на кожну нову поведінку й виправлення; перевірки не послаблювати ([ENGINEERING.md](../../../ENGINEERING.md), [CONTRIBUTING.md](../../../CONTRIBUTING.md)).
- Workflow-файли — за правилами на початку `.github/workflows/ci.yml`; їх перевіряє job `policy`.

## Перевірити перед push

`make check` — усе, але довго. Зазвичай досить того, що зачеплено ([Makefile](../../../Makefile), `make help`):

| Змінили | Запустити |
|---|---|
| Rust | `make rust-style`, `make arch`, тести зачеплених крейтів |
| клієнт Flutter | `make app-lint`, `flutter test <файли>` |
| методи RPC | `make api-docs`, `cargo test -p server --test api_docs` |
| нові файли | `make licenses` (або `reuse lint`) |

Версії інструментів — у `.github/workflows/ci.yml`. Збірки великі: стежте за місцем на диску.

## Pull request і злиття

- Після push відкрийте **чернетку** pull request у `main` за шаблоном `.github/pull_request_template.md`; назвіть інструменти ШІ й чесно напишіть, чого не перевірено.

  ```sh
  gh api repos/Systemer-agency/virno/pulls -f title=… -f head=<гілка> -f base=main -F draft=true -F body=@<файл>
  ```

- CI (policy, rust, arch, flutter у шести частинах, build, audit, licenses) має бути повністю зеленим. Червоне — знайти причину й виправити.
- Рецензенти — `.github/CODEOWNERS`.
- **Зливає лише людина або на її пряме прохання**, одним комітом (squash); виняток — перенесення змін chekchek, його зливають merge-комітом (навичка `virno-upstream`):

  ```sh
  gh api -X PUT repos/Systemer-agency/virno/pulls/<N>/merge -f merge_method=squash
  ```

- Злиття не деплоїть. Але після нього потрібен новий образ, щоб кнопка Deploy спрацювала (навичка `virno-deploy`).
