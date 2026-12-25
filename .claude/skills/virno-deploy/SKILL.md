---
name: virno-deploy
description: Build the virno Docker image, deploy or update the server virno.com.ua, roll back, or find out why the deployed program does not work. Use for any request about deploy, Docker, ghcr.io, Actions Image/Deploy, the server, nginx/Caddy (деплой, образ, сервер, оновити, відкотити).
---

# Деплой virno

Повна інструкція — [deploy/README.md](../../../deploy/README.md); тут порядок дій і те, на чому вже спотикалися. Git і pull request — навичка `virno-git`.

## Правило

**Нічого не потрапляє на сервер без прямої згоди людини, яка дала завдання.** Злиття в `main` на сервері нічого не змінює. Збірку образу й оновлення сервера запускають лише на її слово; згода на одне не є згодою на інше. Кнопку Deploy в GitHub підтверджує людина — не підтверджуйте за неї.

Не просіть надсилати в чат паролі, ключі чи вміст `deploy/.env`. SSH до сервера з хмарної сесії немає: дайте людині команди й попросіть вивід без секретів.

## Як це влаштовано

- Образ `ghcr.io/systemer-agency/virno` (теги `latest` і 7 знаків коміту) збирає лише GitHub: `.github/workflows/image.yml`, тільки з `main`, 20–40 хвилин.
- Сервер: репозиторій у `/opt/virno`, `deploy/compose.yml` — контейнери `virno` і `caddy`, дані — том `virno_data`, налаштування — `deploy/.env` (не в git).
- Порти 80/443 тримає nginx сервера, Caddy слухає `127.0.0.1:8088` ([README](../../../deploy/README.md), «Якщо порти 80 і 443 зайняті»).

## Випустити нову версію

1. Переконайтеся, що CI на коміті `main` зелений.
2. Зберіть образ і дочекайтеся успіху:

   ```sh
   gh api -X POST repos/Systemer-agency/virno/actions/workflows/image.yml/dispatches -f ref=main
   gh api "repos/Systemer-agency/virno/actions/workflows/image.yml/runs?per_page=1" --jq '.workflow_runs[]|[.head_sha[0:7],.status,.conclusion,.html_url]|@tsv'
   ```

3. Оновіть сервер: **Actions → Deploy → Run workflow** на `main` і підтвердити. Або на сервері:

   ```sh
   cd /opt/virno && git pull && cd deploy && docker compose pull && docker compose up -d
   ```

Порядок важливий: **спершу образ, потім файли `deploy/`** — нові налаштування зі старим образом можуть відкрити те, що новий ховає. Deploy сам відмовляється, якщо останній успішний образ не з поточного коміту `main`: будь-яке злиття після збірки, навіть лише документів, вимагає нової збірки.

Якщо змінився `deploy/Caddyfile` і оновлюєте вручну — ще `docker compose up -d --force-recreate caddy`. Якщо змінився `deploy/virno-update` — його треба встановити на сервері знову (кнопка виконує встановлену копію).

## Відкотити

У `deploy/.env` записати `VIRNO_TAG=<7 знаків коміту>` і `docker compose up -d`. Базу, яку вже оновила новіша версія, стара не відкриє — потрібна копія, зроблена перед оновленням. Доки тег зафіксовано, Deploy нової версії не поставить; поверніть `latest`.

## Якщо не працює

| Ознака | Перевірити |
|---|---|
| `docker compose pull` → `unauthorized` | пакет `virno` на GitHub приватний: зробити публічним або `docker login ghcr.io` |
| домен відкриває інший сайт | у nginx немає блоків для домену: `deploy/nginx.conf.example`, `nginx -t` |
| сторінка не відкривається | `docker compose ps`, `docker compose logs --tail 100 virno caddy` |
| чи живий Caddy за nginx | `curl -sI http://127.0.0.1:8088/support` — переспрямування на підтримку |
| Deploy: «the environment «main» lacks: …» | у Settings → Environments → `main` немає названих секретів чи змінної: README, «Кнопка Deploy» |
| Deploy не з'єднується | SSH: порт, `PermitRootLogin`, брандмауер, `DEPLOY_KNOWN_HOSTS` |
| після оновлення стара сторінка | перезавантажити без кешу (Ctrl+F5) |
| сертифікат | чи увімкнене автопоновлення certbot: `certbot renew --dry-run` |

`docker compose down -v` **видаляє всі бази** — не пропонуйте цю команду.
