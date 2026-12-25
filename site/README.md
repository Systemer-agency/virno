# Сайт virno.com.ua

Статичні сторінки без сторонніх бібліотек. Сама програма живе за іншою адресою — `app.virno.com.ua`; туди веде кнопка «Увійти».

| Де | Що |
|---|---|
| `src/pages/` | сторінки: `tsiny.html` → `/tsiny/`, `blog/crm-i-oblik.html` → `/blog/crm-i-oblik/`, `holovna.html` → `/` |
| `src/header.html`, `src/footer.html` | шапка й підвал усіх сторінок |
| `public/css`, `public/js`, `public/fonts`, `public/img` | стилі, скрипт, шрифти, картинки: їх змінюють просто тут |
| `public/**/*.html`, `sitemap.xml`, `robots.txt` | **створює `make site`** — руками не змінюйте |

## Змінити сторінку

1. Виправте файл у `src/`. Сторінка починається з коментаря: `title` — назва вкладки, `description` — опис для пошуку. Посилання на свої сторінки — від кореня: `/tsiny/`, `/vprovadzhennia/#koshtorys`. Адресу програми пишіть як `{{app}}`.
2. `make site` — зібрати `public/`; закомітьте й `src/`, і `public/`.
3. `make site-check` — те саме перевіряє CI: посилання й якорі ведуть куди слід, `public/` зібрано з `src/`.

Подивитися в себе: `python3 -m http.server -d site/public 8000` і `http://localhost:8000`.

Адреси сайту й програми записано на початку `build.py`. Тексти — за [брендбуком](../docs/brand/README.md): пишемо лише про те, що в програмі вже є; поруч із прикладом — «Приклад, дані вигадані».

Як увімкнути сайт на сервері — [deploy/README.md](../deploy/README.md#сайт-і-окрема-адреса-програми).
