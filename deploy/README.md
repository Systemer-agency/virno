# virno на сервері в Docker

Три контейнери: `virno` (програма, дані — у томі `virno_data`), `caddy` (HTTPS із сертифікатом Let's Encrypt, адреса підтримки) і `backup` (копії баз поза сервером). Порт самої програми назовні не відкрито.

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

Доки контейнер програми замінюється, Caddy притримує запити до 45 секунд і передає їх новій версії: замість помилки сторінка трохи чекає. Зміну, яку сервер саме виконував у мить зупинки, Caddy не повторює, щоб документ не записався двічі, — людина побачить помилку й перевірить сама. Сайт на першій сторінці працює весь час.

Кнопка лишає на диску три найновіші образи virno, старіші видаляє; повернутися до будь-якої давнішої версії однаково можна — Docker завантажить її знову.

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

**На GitHub:** Settings → Environments → **New environment** `main`:

- **Required reviewers** — хто підтверджує кожне оновлення;
- **Deployment branches and tags** → Selected branches → `main`;
- **Environment secrets:** `DEPLOY_SSH_KEY` — увесь вивід `cat /root/virno-deploy-key`; `DEPLOY_KNOWN_HOSTS` — вивід `echo "virno.com.ua $(cat /etc/ssh/ssh_host_ed25519_key.pub)"`;
- **Environment variables:** `DEPLOY_HOST` — `virno.com.ua`; якщо SSH слухає не порт 22, ще `DEPLOY_PORT` (тоді в `DEPLOY_KNOWN_HOSTS` замість назви — `[virno.com.ua]:порт`).

Якщо в `main` змінився сам `deploy/virno-update`, повторіть на сервері команду `install` — кнопка виконує встановлену копію.

Після цього видаліть приватний ключ із сервера: `rm /root/virno-deploy-key`. Нікуди більше його не копіюйте.

Ключ дає лише оновлення до того, що є в `main`. Але `compose.yml` із `main` виконується з правами `root`, тож захистіть гілку `main` (Settings → Rules): зміни лише через pull request.

## Резервні копії

Програма щодня копіює кожну змінену базу в теку `backups` того самого тому `virno_data`, тобто на той самий диск. Контейнер `backup` щогодини надсилає ці копії в Cloudflare R2: зашифровано, лише нове. Стан видно в «Керування базами» на сторінці входу, а для окремої бази — в «Адміністрування → Ця база → Резервні копії…».

У сховищі лишаються всі стани за дві доби, далі 14 щоденних, 8 щотижневих і 12 щомісячних. Щотижня контейнер читає частину сховища назад і звіряє контрольні суми.

### Увімкнути

1. Cloudflare → **R2 → Create bucket**: назва `virno-backups`, доступ приватний.
2. **R2 → Manage API tokens → Create**: права **Object Read & Write**, лише на бакет `virno-backups`.
3. На сервері вписати в `/opt/virno/deploy/.env` ідентифікатор акаунта, обидва ключі токена й власний пароль копій:

   ```sh
   VIRNO_R2_ACCOUNT_ID=…
   VIRNO_R2_ACCESS_KEY_ID=…
   VIRNO_R2_SECRET_ACCESS_KEY=…
   VIRNO_BACKUP_PASSWORD=…
   ```

   Довгий випадковий пароль дає `openssl rand -hex 32`. **Збережіть його й поза сервером**, у менеджері паролів: без нього копій не відкриє ніхто.
4. Запустити й перевірити:

   ```sh
   cd /opt/virno/deploy && docker compose up -d backup
   docker compose exec backup sh /backup/virno-backup.sh list
   ```

### Перевірити сховище повністю

```sh
docker compose exec backup sh /backup/virno-backup.sh check
```

### Відновити

Одну базу з копії, що є на сервері, відновлює сама програма: «Резервні копії… → Відновити…».

Увесь сервер, коли диска більше немає: поставте virno на новому сервері («Перший запуск», ті самі значення R2 і пароль копій у `.env`), але перед першим запуском поверніть бази в порожній том:

```sh
cd /opt/virno/deploy
docker compose run --rm --no-deps --cap-add CHOWN --cap-add DAC_OVERRIDE --cap-add FOWNER \
  -v virno_data:/recover backup recover
docker compose up -d
```

Команда `recover` бере найновішу копію кожної бази й нічого не робить, якщо в томі вже є бази. Повертається стан останньої копії: зміни, зроблені після неї, втрачено.

`docker compose down` дані лишає; `docker compose down -v` **видаляє всі бази**.

## Керування базами

Під формою входу — «Керування базами…»: після пароля адміністратора програми (`VIRNO_ADMIN_PASSWORD`) там видно всі бази, їх можна створити, скинути чи видалити. Там само видно точну назву бази, якщо людина її забула.

**Окрема база для кожного клієнта.** Кожна база — окремий файл зі своїми людьми, паролями й сеансами: увійшовши в одну, іншої не видно. Свою робочу базу створіть так само, як клієнтську.

1. «Створити базу…» → своя компанія; назва бази — назва підприємства. Перший користувач стає її адміністратором.
2. Виділіть базу й натисніть «Скопіювати посилання для входу»: `https://virno.com.ua/login#/login?name=…`. За ним форма входу відкривається з назвою цієї бази.
3. Надішліть клієнтові посилання, а пароль — іншим шляхом. Решту людей адміністратор бази додає в «Адміністрування → Користувачі».

**Кілька баз одразу** — командою на сервері: назва бази та ім'я її адміністратора, пар може бути скільки завгодно.

```sh
sudo /opt/virno/deploy/virno-base add "ТОВ «Приклад»" "Олена Приклад" "ФОП Зразок" "Ігор Зразок"
```

Для кожної бази вона покаже посилання для входу й початковий пароль — один раз. Пароль адміністратора програми команда бере з контейнера сама й ніде не показує. `sudo /opt/virno/deploy/virno-base list` показує назви всіх баз.

Посилання не секрет і прав не дає: без імені й пароля з ним не ввійти. Якщо базу перейменовано, скопіюйте його знову. Сервер, оновлення й копії поза сервером у всіх баз спільні. Демо працює в окремому контейнері з окремим томом і клієнтських баз не бачить.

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

## Сайт на першій сторінці

З `VIRNO_WEBSITE=off` (так за замовчуванням) перша сторінка — вхід у програму. З `VIRNO_WEBSITE=on` за тією самою адресою відкривається [сайт](../site/README.md), а програма — на `/login`. Нових записів DNS, сертифікатів і змін у nginx не треба.

1. Оновіть сервер (див. [«Оновлення»](#оновлення)). Доки `.env` той самий, нічого не зміниться.
2. Запишіть у `.env` `VIRNO_WEBSITE=on` і виконайте `docker compose up -d`.
3. Перевірте: `virno.com.ua` — сайт, `virno.com.ua/login` — вхід, `virno.com.ua/support` — підтримка.

Бази, збережений вхід у браузерах і адреса `/rpc` для інтеграцій лишаються як були. Старі закладки виду `virno.com.ua/#/…` сайт сам веде в програму. Посилання одразу на базу — `virno.com.ua/login#/login?base=<назва>`.

Повернути все, як було: `VIRNO_WEBSITE=off` і `docker compose up -d`.

## Демо

На сайті є кнопки «Відкрити демо»: людина без пароля потрапляє у власну копію бази з вигаданими даними — торгівля, ФОП або IT-компанія — за адресою `demo.<домен>`. Що їй дозволено й де межі — [hosting/demo/README.md](../hosting/demo/README.md). Демо працює окремим контейнером: до баз клієнтів воно не має доступу, а пам'ять і процесор йому обмежено (1 ГБ, одне ядро).

Доки в `.env` немає `COMPOSE_PROFILES=demo`, контейнера немає, а кнопки сайту ведуть на сторінку «Почати облік». Увімкнути один раз:

1. DNS: запис `demo.virno.com.ua` на адресу цього сервера. Перевірте: `getent hosts demo.virno.com.ua`.
2. Якщо перед virno стоїть nginx ([вище](#якщо-порти-80-і-443-зайняті)): додайте друге ім'я в обидва блоки `server_name` і в сертифікат. `<файл>` — той, де блоки virno:

```sh
sudo sed -i.bak 's/server_name virno.com.ua;/server_name virno.com.ua demo.virno.com.ua;/' <файл>
sudo nginx -t && sudo systemctl reload nginx
sudo certbot certonly --webroot -w /var/www/virno-acme --cert-name virno.com.ua -d virno.com.ua -d demo.virno.com.ua --deploy-hook 'systemctl reload nginx'
```

3. Допишіть у `.env` рядок `COMPOSE_PROFILES=demo` і виконайте `docker compose up -d`. Образ має бути вже з демо (новіший за цей розділ).
4. Відкрийте `virno.com.ua/#demo` і будь-який приклад. Перші секунди після запуску демо готує приклади.

Без додаткових ключів демо захищають лише межі на копії, документи й адресу відвідувача. Щоб відсіювати ботів, створіть у Cloudflare віджет Turnstile для `demo.virno.com.ua` (безкоштовно, домен може бути й не в Cloudflare) і впишіть обидва ключі у `VIRNO_DEMO_TURNSTILE_SITEKEY` і `VIRNO_DEMO_TURNSTILE_SECRET`.

Вимкнути: прибрати рядок `COMPOSE_PROFILES`, `docker compose up -d --remove-orphans` і `docker compose --profile demo rm -sf demo`.

## Зібрати образ самому

Потрібно близько 8 ГБ пам'яті, 15 ГБ диска і від пів години:

```sh
docker build -f deploy/Dockerfile -t ghcr.io/systemer-agency/virno:latest .   # з кореня репозиторію
```
