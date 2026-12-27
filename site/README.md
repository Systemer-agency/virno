# Сайт virno.com.ua

Статичні сторінки без сторонніх бібліотек. Сама програма — за адресою `virno.com.ua/login`; туди веде кнопка «Увійти».

Сайт і програма мають спільну адресу, тож скрипт на сайті міг би дістатися входу в програму. Тому сторонніх скриптів (аналітики, чатів, реклами) сайт не підключає, і `Caddyfile` їх забороняє.

| Де | Що |
|---|---|
| `src/pages/` | сторінки: `tsiny.html` → `/tsiny/`, `blog/crm-i-oblik.html` → `/blog/crm-i-oblik/`, `holovna.html` → `/` |
| `src/header.html`, `src/footer.html` | шапка й підвал усіх сторінок |
| `public/css`, `public/js`, `public/fonts`, `public/img` | стилі, скрипт, шрифти, картинки: їх змінюють просто тут, далі `make site` — він дописує в адресу `?v=…` за вмістом файлу |
| `public/**/*.html`, `sitemap.xml`, `robots.txt`, `manifest.json` | **створює `make site`** — руками не змінюйте |

## Змінити сторінку

1. Виправте файл у `src/`. Сторінка починається з коментаря: `title` — назва вкладки, `description` — опис для пошуку. Посилання на свої сторінки — від кореня: `/tsiny/`, `/vprovadzhennia/#koshtorys`.
2. `make site` — зібрати `public/`; закомітьте й `src/`, і `public/`.
3. `make site-check` — те саме перевіряє CI: посилання й якорі ведуть куди слід, `public/` зібрано з `src/`.

Подивитися в себе: `python3 -m http.server -d site/public 8000` і `http://localhost:8000`.

`src/pages/demo.html` — перша сторінка демо на `demo.virno.com.ua`: `Caddyfile` віддає її там на `/`, а `public/js/demo.js` відкриває копію й передає її програмі. Кнопки демо на сайті ведуть на `/demo/?company=…`, звідки сервер переспрямовує. Дозволений сторонній скрипт на ній один — перевірка Cloudflare Turnstile: адреса демо окрема, тож до входу клієнтів він не дістанеться. Сервер демо — [hosting/demo](../hosting/demo/README.md).

`src/pages/oplata.html` — оплата пакета карткою, `public/js/pay.js` звертається до `/oplata/api/` ([hosting/billing](../hosting/billing/README.md)). Ціни на ній і на `tsiny.html` мають збігатися з `hosting/billing/packages.json`: це перевіряє `make site-check`. Назву кнопки дозволяє брендбук еквайрингу, своїми словами її не змінюйте.

Тексти — за [брендбуком](../docs/brand/README.md): пишемо лише про те, що в програмі вже є; поруч із прикладом — «Приклад, дані вигадані».

Як увімкнути сайт на сервері — [deploy/README.md](../deploy/README.md#сайт-на-першій-сторінці).
