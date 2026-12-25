# virno на сервері в Docker

Два контейнери: `virno` (програма, дані — у томі `virno_data`) і `caddy` (HTTPS із сертифікатом Let's Encrypt, адреса підтримки). Порт самої програми назовні не відкрито.

**Вхід.** Перша сторінка — вхід: людина вводить назву бази, своє ім'я і пароль. Браузер запам'ятовує назву й ім'я, тож наступного разу досить пароля; коли баз кілька, їх пропонує список «Нещодавні бази». Переліку баз і людей сервер стороннім не показує (`OBLIK_LOGIN_BY_NAME`), а неправильну назву, ім'я чи пароль відхиляє однаковою відповіддю. Програму видно з усього інтернету, тому паролі мають бути надійні: після кількох невдалих спроб вхід призупиняється, але іншого захисту, крім пароля, немає ([SECURITY.md](../SECURITY.md)).

## Що потрібно

- Linux (x86-64) з Docker 25 або новішим і плагіном Compose; 1 ГБ вільної пам'яті.
- Домен уже вказує на сервер; порти 80 і 443 відкриті й вільні. Якщо їх займає nginx чи інший проксі — див. [нижче](#якщо-порти-80-і-443-зайняті).
- Образ `ghcr.io/systemer-agency/virno`. Його збирає GitHub: **Actions → Image → Run workflow** на гілці `main`, близько години. Після першої збірки зробіть пакет публічним (сторінка організації → Packages → virno → Package settings → Change visibility) або увійдіть на сервері: `docker login ghcr.io`.

## Перший запуск

```sh
git clone --depth 1 https://github.com/Systemer-agency/virno.git /opt/virno
cd /opt/virno/deploy
cp .env.example .env && chmod 600 .env
sed -i "s/^VIRNO_ADMIN_PASSWORD=.*/VIRNO_ADMIN_PASSWORD=$(openssl rand -hex 16)/" .env
nano .env                  # VIRNO_SUPPORT_URL — посилання на сервіс у Supporter
docker compose up -d
docker compose ps          # обидва контейнери працюють, virno — healthy
```

Далі відкрийте `https://virno.com.ua`, прийміть умови і створіть базу: програма спитає пароль адміністратора — це `VIRNO_ADMIN_PASSWORD` з `.env`.

Довідники (КВЕД, податкові інспекції, країни) у новій програмі порожні: завантажте файл `.oblikdata` в «Налаштування → Довідкові дані» ([де його взяти](../README.md#зібрати-з-коду)).

## Оновлення

Злиття в `main` на сервері нічого не змінює. Нова версія з'являється лише після двох ручних дій, саме в такому порядку (налаштування розраховано на новий образ):

1. GitHub: **Actions → Image → Run workflow**.
2. GitHub: **Actions → Deploy → Run workflow** і підтвердити (див. [«Кнопка Deploy»](#кнопка-deploy)). Або те саме на сервері:

```sh
cd /opt/virno && git pull && cd deploy
docker compose pull && docker compose up -d
```

Якщо змінився `Caddyfile`, після цього ще `docker compose up -d --force-recreate caddy` (кнопка робить це сама).

Бази нова версія оновлює сама, з резервною копією перед тим. Повернутися до попередньої: запишіть у `.env` `VIRNO_TAG=<короткий коміт>` і повторіть `docker compose up -d`. Базу, яку вже оновила новіша версія, стара не відкриє — відновіть копію, зроблену перед оновленням.

## Кнопка Deploy

GitHub заходить на сервер по SSH ключем, яким можна виконати одну команду — [virno-update](virno-update): вона бере файли `deploy/` з `main` і новий образ. Налаштовується один раз.

**На сервері** (під `root`):

```sh
cd /opt/virno && git pull
install -m 755 deploy/virno-update /usr/local/sbin/virno-update
ssh-keygen -t ed25519 -N '' -C virno-deploy -f /root/virno-deploy-key
mkdir -p -m 700 /root/.ssh
echo "restrict,command=\"/usr/local/sbin/virno-update\" $(cat /root/virno-deploy-key.pub)" >> /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys
```

**На GitHub:** Settings → Environments → **New environment** `production`:

- **Required reviewers** — хто підтверджує кожне оновлення;
- **Deployment branches and tags** → Selected branches → `main`;
- **Environment secrets:** `DEPLOY_SSH_KEY` — увесь вивід `cat /root/virno-deploy-key`; `DEPLOY_KNOWN_HOSTS` — вивід `echo "virno.com.ua $(cat /etc/ssh/ssh_host_ed25519_key.pub)"`;
- **Environment variables:** `DEPLOY_HOST` — `virno.com.ua`; якщо SSH слухає не порт 22, ще `DEPLOY_PORT` (тоді в `DEPLOY_KNOWN_HOSTS` замість назви — `[virno.com.ua]:порт`).

Після цього видаліть приватний ключ із сервера: `rm /root/virno-deploy-key`. Нікуди більше його не копіюйте.

Ключ дає лише оновлення до того, що є в `main`. Але `compose.yml` із `main` виконується з правами `root`, тож захистіть гілку `main` (Settings → Rules): зміни лише через pull request.

## Резервні копії

Програма складає копії баз у тому `virno_data`, тобто на тому самому диску. Щодня забирайте їх на інший комп'ютер чи в сховище; ця команда складає теку копій в один архів:

```sh
docker run --rm -v virno_data:/data:ro -v "$PWD":/out busybox tar czf "/out/virno-backups-$(date +%F).tgz" -C /data backups
```

`docker compose down` дані лишає; `docker compose down -v` **видаляє всі бази**.

## Керування базами

Під формою входу — «Керування базами…»: після пароля адміністратора програми (`VIRNO_ADMIN_PASSWORD`) там видно всі бази, їх можна створити, скинути чи видалити. Там само видно точну назву бази, якщо людина її забула.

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

## Сайт і окрема адреса програми

Без `VIRNO_WWW` у `.env` сайту немає: за адресою `VIRNO_DOMAIN` відкривається вхід у програму. Щоб `virno.com.ua` показував [сайт](../site/README.md), програма переїздить на `app.virno.com.ua`:

1. У DNS додайте запис `A` для `app.virno.com.ua` на адресу цього сервера.
2. Оновіть сервер (див. [«Оновлення»](#оновлення)). Доки `.env` той самий, нічого не зміниться.
3. Лише якщо перед Caddy стоїть nginx: додайте з [nginx.conf.example](nginx.conf.example) блок порту 80 для `app.virno.com.ua`, отримайте сертифікат, потім додайте блок порту 443:

```sh
sudo nginx -t && sudo systemctl reload nginx
sudo certbot certonly --webroot -w /var/www/virno-acme -d app.virno.com.ua --deploy-hook 'systemctl reload nginx'
```

4. У `.env` запишіть обидві адреси й виконайте `docker compose up -d`:

```sh
VIRNO_DOMAIN=app.virno.com.ua
VIRNO_WWW=http://virno.com.ua    # без nginx перед Caddy — просто virno.com.ua
```

5. Перевірте: `virno.com.ua` — сайт, `app.virno.com.ua` — вхід, `virno.com.ua/support` — підтримка.

Бази лишаються на місці. Браузер зберігає вхід окремо для кожної адреси, тому кожен один раз знову введе назву бази, ім'я і пароль, а встановлену з браузера програму треба встановити з нової адреси. Старі закладки виду `virno.com.ua/#/…` сайт сам веде в програму. Інтеграціям і скриптам дайте нову адресу `https://app.virno.com.ua/rpc`: зі старої йде переспрямування 308, але не кожна програма передасть за ним ключ.

Повернути все, як було: у `.env` знову `VIRNO_DOMAIN=virno.com.ua`, порожній `VIRNO_WWW` і `docker compose up -d`.

## Зібрати образ самому

Потрібно близько 8 ГБ пам'яті, 15 ГБ диска і від пів години:

```sh
docker build -f deploy/Dockerfile -t ghcr.io/systemer-agency/virno:latest .   # з кореня репозиторію
```
