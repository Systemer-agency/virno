# virno на сервері в Docker

Два контейнери: `virno` (програма, дані — у томі `virno_data`) і `caddy` (HTTPS із сертифікатом Let's Encrypt, посилання для доступу, адреса підтримки). Порт самої програми назовні не відкрито.

**Чому посилання для доступу.** Мережевий сервер показує назви баз та імена людей ще до входу ([SECURITY.md](../SECURITY.md)). Тому програму бачить лише браузер, який один раз відкрив `https://virno.com.ua/enter/<ключ>`; решта бачить коротку сторінку з посиланням на підтримку. Після цього кожен входить своїм паролем, як звичайно.

## Що потрібно

- Linux (x86-64) з Docker 25 або новішим і плагіном Compose; 1 ГБ вільної пам'яті.
- Домен уже вказує на сервер; порти 80 і 443 відкриті й вільні. Якщо їх займає nginx чи інший проксі — див. [нижче](#якщо-порти-80-і-443-зайняті).
- Образ `ghcr.io/systemer-agency/virno`. Його збирає GitHub: **Actions → Image → Run workflow** на гілці `main`, близько години. Після першої збірки зробіть пакет публічним (сторінка організації → Packages → virno → Package settings → Change visibility) або увійдіть на сервері: `docker login ghcr.io`.

## Перший запуск

```sh
git clone --depth 1 https://github.com/Systemer-agency/virno.git /opt/virno
cd /opt/virno/deploy
cp .env.example .env && chmod 600 .env
sed -i "s/^VIRNO_ACCESS_KEY=.*/VIRNO_ACCESS_KEY=$(openssl rand -hex 24)/; s/^VIRNO_ADMIN_PASSWORD=.*/VIRNO_ADMIN_PASSWORD=$(openssl rand -hex 16)/" .env
nano .env                  # VIRNO_SUPPORT_URL — посилання на сервіс у Supporter
docker compose up -d
docker compose ps          # обидва контейнери працюють, virno — healthy
```

Далі відкрийте `https://virno.com.ua/enter/<VIRNO_ACCESS_KEY з .env>`, прийміть умови і створіть базу: програма спитає пароль адміністратора — це `VIRNO_ADMIN_PASSWORD` з `.env`.

Довідники (КВЕД, податкові інспекції, країни) у новій програмі порожні: завантажте файл `.oblikdata` в «Налаштування → Довідкові дані» ([де його взяти](../README.md#зібрати-з-коду)).

## Оновлення

Злиття в `main` на сервері нічого не змінює. Нова версія з'являється лише після двох ручних дій:

1. GitHub: **Actions → Image → Run workflow**.
2. На сервері:

```sh
cd /opt/virno && git pull && cd deploy
docker compose pull && docker compose up -d
```

Бази нова версія оновлює сама, з резервною копією перед тим. Повернутися до попередньої: запишіть у `.env` `VIRNO_TAG=<короткий коміт>` і повторіть `docker compose up -d`. Базу, яку вже оновила новіша версія, стара не відкриє — відновіть копію, зроблену перед оновленням.

## Резервні копії

Програма складає копії баз у тому `virno_data`, тобто на тому самому диску. Щодня забирайте їх на інший комп'ютер чи в сховище; ця команда складає теку копій в один архів:

```sh
docker run --rm -v virno_data:/data:ro -v "$PWD":/out busybox tar czf "/out/virno-backups-$(date +%F).tgz" -C /data backups
```

`docker compose down` дані лишає; `docker compose down -v` **видаляє всі бази**.

## Змінити ключ доступу

Новий `VIRNO_ACCESS_KEY` у `.env`, потім `docker compose up -d`. Старе посилання й браузери, які ним скористалися, доступ втратять; людям треба дати нове.

## Якщо порти 80 і 443 зайняті

Так буває, коли на сервері вже є nginx з іншими сайтами. Його не зупиняйте: virno стане ще одним сайтом за ним.

1. Розкоментуйте в `.env` три рядки `VIRNO_LISTEN`, `VIRNO_HTTP`, `VIRNO_HTTPS` і запустіть `docker compose up -d`: Caddy слухатиме лише `127.0.0.1:8088`, без HTTPS. Перевірте: `curl -sI http://127.0.0.1:8088/support` має показати адресу Supporter.
2. Отримайте сертифікат. Спершу додайте в nginx лише перший блок `server` (порт 80) з [nginx.conf.example](nginx.conf.example), далі:

```sh
sudo mkdir -p /var/www/virno-acme
sudo nginx -t && sudo systemctl reload nginx
sudo certbot certonly --webroot -w /var/www/virno-acme -d virno.com.ua --deploy-hook 'systemctl reload nginx'
```

3. Додайте другий блок `server` (порт 443) і знову `sudo nginx -t && sudo systemctl reload nginx`. Команда `nginx -t` перевіряє налаштування всіх сайтів: якщо вона показує помилку, `reload` не виконується й сайти працюють, як працювали.

## Зібрати образ самому

Потрібно близько 8 ГБ пам'яті, 15 ГБ диска і від пів години:

```sh
docker build -f deploy/Dockerfile -t ghcr.io/systemer-agency/virno:latest .   # з кореня репозиторію
```
