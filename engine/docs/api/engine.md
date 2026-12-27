<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `engine` — Ядро

Довідники, документи, проведення, план рахунків, звіти ГК

[← Зміст](README.md). Методів: 152; типів документів: 4; звітів: 17. Для агента те саме дає `api.module {code: "engine"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:tax_status` | Податковий статус | так |  |
| `doc:opening_balance` | Введення залишків | так |  |
| `doc:manual_operation` | Ручна операція | так |  |
| `doc:pre_start_turnovers` | Обороти до початку обліку | так |  |

## Довідники

| Код | Назва |
|---|---|
| `catalog:organization` | Організація |
| `catalog:counterparty` | Контрагент |
| `catalog:contract` | Договір |
| `catalog:item` | Номенклатура |
| `catalog:division` | Підрозділ |
| `catalog:person` | Фізична особа |
| `catalog:cash_flow_item` | Стаття руху грошових коштів |
| `catalog:equity_movement` | Стаття руху капіталу |
| `catalog:tax_office` | Податкова інспекція |
| `catalog:kved` | Вид економічної діяльності (КВЕД) |
| `catalog:country` | Країна світу (ПК КС) |
| `catalog:kzep` | Послуга за КЗЕП |
| `catalog:vehicle` | Транспортний засіб |
| `catalog:warehouse` | Склад |
| `catalog:currency` | Валюта |
| `catalog:unit` | Одиниця виміру |
| `catalog:expense_item` | Стаття витрат |
| `catalog:income_item` | Стаття доходів |
| `catalog:term` | Строк забезпечення |
| `catalog:receivable_item` | Стаття дебіторської заборгованості |
| `catalog:vat_balance_kind` | Вид залишку ПДВ |
| `catalog:tax` | Податок |
| `catalog:bank_account` | Банківський рахунок |
| `catalog:cash_desk` | Каса |
| `catalog:fixed_asset` | Необоротний актив |
| `catalog:employee` | Працівник |
| `catalog:position` | Посада |
| `catalog:deferral` | Об'єкт розподілу в часі |
| `catalog:analytic_type` | Вид аналітики |
| `catalog:analytic_object` | Об'єкт аналітики |

## Звіти

| Код | Назва |
|---|---|
| `report:trial_balance` | Оборотно-сальдова відомість |
| `report:account_card` | Картка рахунку |
| `report:account_analysis` | Аналіз рахунку |
| `report:subconto_analysis` | Аналіз аналітики |
| `report:subconto_card` | Картка аналітики |
| `report:chess_sheet` | Шахова відомість |
| `report:entries_journal` | Журнал проводок |
| `report:wip_by_cost_object` | Незавершене виробництво за об'єктами витрат |
| `report:turnovers_by_cost_object` | Обороти за об'єктами витрат |
| `report:document_movements` | Результат проведення |
| `report:journal_order` | Журнал-ордер і відомість за рахунком |
| `report:register_356` | Регістри обліку (журнали й відомості, наказ № 356) |
| `report:general_ledger` | Головна книга |
| `report:accounting_policy` | Наказ про облікову політику |
| `report:register_report` | Регістри накопичення |
| `report:audit_journal` | Журнал змін |
| `report:register_reconciliation` | Звірка регістрів з рахунками |

## Методи

- [`access.effective.get`](#accesseffectiveget) — Права користувача з поясненням
- [`access.permissionTree.get`](#accesspermissiontreeget) — Каталог прав для редактора ролей
- [`access.role.get`](#accessroleget) — Роль: склад, права, користувачі
- [`access.role.list`](#accessrolelist) — Ролі бази
- [`access.userRoles.set`](#accessuserrolesset) — Ролі користувача
- [`analytics.derived.list`](#analyticsderivedlist) — Похідна аналітика елемента з дати
- [`analytics.derived.set`](#analyticsderivedset) — Похідне значення виду аналітики від елемента з дати
- [`analytics.field.list`](#analyticsfieldlist) — Поля блоку «Аналітика» документів на дату
- [`analytics.price.list`](#analyticspricelist) — Ціна об'єкта витрат з дати
- [`analytics.price.set`](#analyticspriceset) — Ціна об'єкта витрат з дати
- [`analytics.rule.list`](#analyticsrulelist) — Правила аналітики організації на дату
- [`analytics.rule.set`](#analyticsruleset) — Нова редакція правил аналітики з дати
- [`api.guide`](#apiguide) — Рецепти типових завдань: перелік або кроки з викликами й шаблонами параметрів
- [`api.method`](#apimethod) — Повний опис методу: параметри, результат, помилки з підказками, пов'язані методи
- [`api.module`](#apimodule) — Модуль, область або простір методів: методи одним рядком, простори, модель даних
- [`api.overview`](#apioverview) — Огляд API: система, поняття, конвенції, помилки, модулі й рецепти — перший виклик
- [`api.prompt`](#apiprompt) — Інструкція для ШІ-агента: знайомство з API, домовленості, безпека, спосіб виклику
- [`api.schema`](#apischema) — Схема: тіло документа, елемент довідника, параметри звіту, форма ДПС, спільна схема або дані помилки
- [`api.search`](#apisearch) — Пошук методів, типів документів, довідників, звітів, форм ДПС і рецептів за словами назв
- [`attachment.create`](#attachmentcreate) — Прикріпити файли до документа чи елемента довідника
- [`attachment.get`](#attachmentget) — Файл, прикріплений до документа чи елемента довідника, з вмістом
- [`attachment.list`](#attachmentlist) — Файли документа чи елемента довідника (для документа — і файли його договору)
- [`attachment.markDeleted`](#attachmentmarkdeleted) — Позначка на вилучення файлу (файл лишається в базі)
- [`audit.chain.check`](#auditchaincheck) — Перевірка цілісності журналу змін (ланцюжок SHA-256) порціями
- [`audit.entry.list`](#auditentrylist) — Історія змін одного об'єкта з журналу, від новіших
- [`audit.kind.list`](#auditkindlist) — Групи операцій, види об'єктів і дії журналу змін з назвами
- [`audit.operation.get`](#auditoperationget) — Операція журналу змін з усіма записами об'єктів
- [`audit.operation.list`](#auditoperationlist) — Журнал змін: операції з фільтрами, від новіших
- [`audit.stats.get`](#auditstatsget) — Обсяг журналу змін та історії версій, мінімальний строк зберігання
- [`catalog.get`](#catalogget) — Елемент довідника
- [`catalog.list`](#cataloglist) — Список елементів довідника
- [`catalog.markDeleted`](#catalogmarkdeleted) — Позначка на вилучення елемента довідника
- [`catalog.new`](#catalognew) — Шаблон нового елемента довідника для створення з поля вибору
- [`catalog.save`](#catalogsave) — Створення або зміна елемента довідника
- [`catalog.version.diff`](#catalogversiondiff) — Порівняння двох версій елемента довідника або версії з незаписаною карткою
- [`catalog.version.get`](#catalogversionget) — Елемент довідника певної версії з автором
- [`catalog.version.list`](#catalogversionlist) — Історія версій елемента довідника: автор, час, дія і що змінилося
- [`catalog.version.restore`](#catalogversionrestore) — Відновлення попередньої версії елемента довідника як нової версії
- [`changes.since`](#changessince) — Зміни бази після курсора, збірка, присутність
- [`choice.links.calculate`](#choicelinkscalculate) — Зв'язки полів форми довідника чи параметрів звіту після зміни поля
- [`closing.afterUpdate.step`](#closingafterupdatestep) — Крок перезакриття місяців після оновлення програми
- [`closing.impact.start`](#closingimpactstart) — Звіт впливу перезакриття: зміни проводок закриття, ОСВ і декларації ПДВ
- [`closing.impactProgress.get`](#closingimpactprogressget) — Поступ звіту впливу: місяць і крок закриття
- [`closing.month.close`](#closingmonthclose) — Закриття місяця з установленням дати заборони
- [`closing.month.get`](#closingmonthget) — Стан закриття місяця з кроками: результат, проводки й діагностики кожного кроку
- [`closing.month.list`](#closingmonthlist) — Стан закриття місяців року (місяці до початку обліку — before_start)
- [`closing.month.preview`](#closingmonthpreview) — Попередній перегляд закриття місяця без збереження
- [`closing.month.reopen`](#closingmonthreopen) — Відкриття місяця: скасовує закриття цього і всіх пізніших місяців
- [`closing.plan.get`](#closingplanget) — План закриття
- [`closing.plan.step`](#closingplanstep) — Наступний крок плану закриття місяця
- [`closing.trial.step`](#closingtrialstep) — Пробне перезакриття закритого місяця
- [`closing.year.close`](#closingyearclose) — Закриття року: незакриті місяці й контрольні перевірки
- [`costs.mapping.list`](#costsmappinglist) — Відповідність витрат класу 8: рядки на дату чи всі зміни
- [`costs.mapping.set`](#costsmappingset) — Рядок відповідності витрат класу 8 з дати
- [`doc.basedOnOption.list`](#docbasedonoptionlist) — Пункти «Ввести на підставі» документа з доступністю і причиною
- [`doc.copy`](#doccopy) — Копія документа (незбережена чернетка)
- [`doc.get`](#docget) — Документ
- [`doc.list`](#doclist) — Журнал документів
- [`doc.markDeleted`](#docmarkdeleted) — Позначка на вилучення документа
- [`doc.movements.get`](#docmovementsget) — Проводки й рухи регістрів документа
- [`doc.new`](#docnew) — Нова незбережена чернетка (типова або на підставі)
- [`doc.number.set`](#docnumberset) — Новий внутрішній № документа
- [`doc.post`](#docpost) — Проведення (перепроведення) документа
- [`doc.recalculate`](#docrecalculate) — Перерахунок сум документа без збереження (зі зв'язками змінених полів)
- [`doc.repost`](#docrepost) — Перепроведення документів за період
- [`doc.save`](#docsave) — Запис документа
- [`doc.unpost`](#docunpost) — Скасування проведення
- [`doc.version.diff`](#docversiondiff) — Порівняння двох версій документа або версії з незаписаною формою
- [`doc.version.get`](#docversionget) — Знімок документа певної версії з автором
- [`doc.version.list`](#docversionlist) — Історія версій документа: автор, час, дія і що змінилося
- [`doc.version.restore`](#docversionrestore) — Відновлення вмісту попередньої версії документа як нової версії
- [`integrity.reconciliation.get`](#integrityreconciliationget) — Звірка на дату: регістри-дзеркала проти сальдо рахунків
- [`integrity.repost.start`](#integrityrepoststart) — Пробне перепроведення документів періоду з порівнянням рухів
- [`integrity.start`](#integritystart) — Перевірка цілісності обліку: регістри й проводки, сальдо після закриття
- [`job.cancel`](#jobcancel) — Скасувати задачу
- [`job.get`](#jobget) — Стан задачі
- [`job.list`](#joblist) — Довгі операції бази
- [`job.step`](#jobstep) — Наступний крок довгої операції
- [`ledger.query.run`](#ledgerqueryrun) — Читання книги за планом запиту
- [`links.get`](#linksget) — Дерево
- [`links.group.list`](#linksgrouplist) — Решта
- [`meta.accounts`](#metaaccounts) — План рахунків
- [`meta.catalogTypes`](#metacatalogtypes) — Типи довідників з правилами LIVR (livr.item, livr.group)
- [`meta.closingSteps`](#metaclosingsteps) — Кроки закриття місяця: модуль і рахунки
- [`meta.documentTypes`](#metadocumenttypes) — Типи документів з правилами LIVR (livr.save, livr.post)
- [`meta.infoRegisters`](#metainforegisters) — Регістри відомостей
- [`meta.invariants`](#metainvariants) — Правила цілісності обліку з нормами й випадками-доказами
- [`meta.model`](#metamodel) — Уся модель одним викликом
- [`meta.policyOptions`](#metapolicyoptions) — Опції облікової політики
- [`meta.registers`](#metaregisters) — Регістри накопичення
- [`meta.reports`](#metareports) — Перелік звітів з параметрами
- [`meta.sections`](#metasections) — Розділи інтерфейсу з вмістом для організації
- [`meta.subcontoKinds`](#metasubcontokinds) — Види аналітики
- [`norms.effective.get`](#normseffectiveget) — Чинна версія норми на дату
- [`norms.list`](#normslist) — Норми законодавства і їхній стан на дату
- [`norms.series.get`](#normsseriesget) — Помісячний ряд норми (ІСЦ)
- [`norms.series.import`](#normsseriesimport) — Імпорт ряду норми з CSV
- [`norms.versions.acceptBuiltin`](#normsversionsacceptbuiltin) — Прийняти вбудовану версію норми
- [`norms.versions.diff`](#normsversionsdiff) — Порівняння двох редакцій норми
- [`norms.versions.list`](#normsversionslist) — Версії норм законодавства
- [`norms.versions.set`](#normsversionsset) — Запис версії норми
- [`norms.versions.withdraw`](#normsversionswithdraw) — Вилучення своєї версії норми
- [`notices.list`](#noticeslist) — Каталог попереджень
- [`numbering.list`](#numberinglist) — Нумерація документів за рік
- [`numbering.start.set`](#numberingstartset) — Початковий номер нумерації
- [`org.create`](#orgcreate) — Організація з політикою, рахунками, касою, складом і залишками
- [`org.diiaCityStatus.get`](#orgdiiacitystatusget) — Статус Дія Сіті на дату
- [`org.diiaCityStatus.list`](#orgdiiacitystatuslist) — Історія статусу Дія Сіті
- [`org.diiaCityStatus.set`](#orgdiiacitystatusset) — Встановлення статусу резидента Дія Сіті з дати
- [`org.requisites.validate`](#orgrequisitesvalidate) — Перевірка кодів реквізитів
- [`period.lock.get`](#periodlockget) — Дата заборони змін
- [`period.lock.set`](#periodlockset) — Встановлення або зняття дати заборони змін
- [`policy.get`](#policyget) — Облікова політика організації на дату
- [`policy.set`](#policyset) — Встановлення облікової політики з дати
- [`presence.set`](#presenceset) — Що відкрито в цьому вікні: документ або елемент довідника, перегляд чи редагування
- [`rates.check`](#ratescheck) — Що змінить новий курс з дати: курс, який він замінить, і закриті періоди
- [`rates.get`](#ratesget) — Курс валюти на дату
- [`rates.import`](#ratesimport) — Курси НБУ з файлу bank.gov.ua
- [`rates.list`](#rateslist) — Історія курсів
- [`rates.set`](#ratesset) — Встановлення курсу валюти; наявний курс на ту саму дату замінюється
- [`referenceData.apply`](#referencedataapply) — Застосувати довідкові дані
- [`referenceData.diff`](#referencedatadiff) — Довідкові дані: що зміниться під час застосування
- [`referenceData.list`](#referencedatalist) — Довідкові дані: пакети й набори
- [`report.keyBalance.list`](#reportkeybalancelist) — Ключові залишки на кінець дня
- [`report.run`](#reportrun) — Формування звіту
- [`report.variant.get`](#reportvariantget) — Варіант звіту з налаштуваннями й параметрами форми
- [`report.variant.import`](#reportvariantimport) — Перенесення локальних варіантів параметрів звітів у базу
- [`report.variant.list`](#reportvariantlist) — Збережені варіанти звітів
- [`report.variant.listVersions`](#reportvariantlistversions) — Історія змін варіанта звіту
- [`report.variant.markDeleted`](#reportvariantmarkdeleted) — Позначка на вилучення варіанта звіту
- [`report.variant.save`](#reportvariantsave) — Збереження варіанта звіту (спільного для бази)
- [`report.variant.setDefault`](#reportvariantsetdefault) — Типовий варіант звіту для користувача
- [`review.attention.list`](#reviewattentionlist) — Панель «Потребує уваги»
- [`review.check`](#reviewcheck) — Перевірка за період
- [`review.check.list`](#reviewchecklist) — Перелік перевірок
- [`review.recalculation.start`](#reviewrecalculationstart) — Перевірка з перерахунком
- [`review.remark.get`](#reviewremarkget) — Зауваження перевірки
- [`review.signal.list`](#reviewsignallist) — Що потребує уваги в розділі чи в усіх розділах разом
- [`rpc.discover`](#rpcdiscover) — Документ OpenRPC 1.4 збірки; чого в ньому немає — x-unpublished
- [`settings.list`](#settingslist) — Налаштування програми: типове й поточне значення
- [`settings.reset`](#settingsreset) — Повернення налаштуванню програми типового значення
- [`settings.set`](#settingsset) — Зміна налаштування програми
- [`settlements.balance.list`](#settlementsbalancelist) — Залишки розрахунків з контрагентами за договорами
- [`setup.balanceTables.get`](#setupbalancetablesget) — Таблиці «Інших залишків» майстра: рахунки «Капітал і інше», рахунки податків, рахунок і сторона нового рядка
- [`setup.draft.get`](#setupdraftget) — Чернетка майстра
- [`setup.draft.set`](#setupdraftset) — Збереження чернетки майстра
- [`setup.preview`](#setuppreview) — Перегляд створення
- [`setup.profileDefault.get`](#setupprofiledefaultget) — Типові опції облікової політики й ознаки профілю нової організації за профілем; ознаки, які для профілю щось вмикають
- [`setup.taxOption.list`](#setuptaxoptionlist) — Системи оподаткування для виду суб'єкта
- [`system.info.get`](#systeminfoget) — Версія, шлях до бази, модулі, поточна дата
- [`system.reset`](#systemreset) — Перестворює базу (лише для демо)
- [`ui.prefs.get`](#uiprefsget) — Налаштування користувача в базі
- [`ui.prefs.set`](#uiprefsset) — Зміна налаштувань користувача (null — видалити)
- [`ui.target.resolve`](#uitargetresolve) — Посилання на екрани
- [`user.agentToken.create`](#useragenttokencreate) — Видати собі токен ШІ-агента (показується один раз): агент діятиме від вашого імені
- [`user.agentToken.list`](#useragenttokenlist) — Токени ШІ-агентів користувачів бази
- [`user.agentToken.revoke`](#useragenttokenrevoke) — Відкликати токен агента
- [`user.create`](#usercreate) — Створення користувача
- [`user.disable`](#userdisable) — Вимкнути користувача: без входу й сеансів, ім'я лишається в журналі
- [`user.enable`](#userenable) — Увімкнути вимкненого користувача
- [`user.list`](#userlist) — Користувачі бази
- [`user.setPassword`](#usersetpassword) — Задати пароль користувача
- [`user.update`](#userupdate) — Зміна імені або посади користувача

### access.effective.get

Права користувача з поясненням

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `user` | `Id` |  | Користувач | `"uuid"` |
| `permission` | string |  | Право | `["trim","string"]` |
| `brief` | boolean |  | Лише ролі й кількість прав | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `user`, `roles`, `all`, `count`, `permissions`, `givenBy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Цеглинка «Базовий доступ» — у кожного, і в користувача без ролей», крок 7):

```json
{"permission":"catalog:organization:CHOOSE"}
→ {"user":{"id":"$intern","name":"Стажер Тимчасовий"},"roles":[],"all":false,"count":20,"permissions":[{"code":"catalog:organization:CHOOSE","label":"Вибір: Організація","granted":true,"reason":"«Базовий доступ»","via":[{"kind":"BRICK","code":"base","label":"Базовий доступ"}]}],"givenBy":[]}
```

### access.permissionTree.get

Каталог прав для редактора ролей

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `brick` | string |  | Цеглинка | `["trim","string"]` |

Результат: об'єкт.
 Поля: `count`, `sections`, `kinds`, `bricks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Вузька роль — чужий документ і методи ролей недоступні (1007), «Адміністратор» і своє — доступні», крок 12):

```json
{}
→ {"count":1521,"sections":[{"code":"main","label":"Головне"},{"code":"sales","label":"Продаж"},{"code":"purchases","label":"Закупівля"}],"kinds":[{"kind":"document","label":"Документи","objects":[{"object":"assets.commissioning","label":"Введення в експлуатацію необоротних активів","module":"assets","sections":["assets"],"actions":["…","…","…"]},{"object":"assets.disposal","label":"Вибуття необоротних активів","module":"assets","sections":["assets"],"actions":["…","…","…"]},{"object":"assets.held_for_sale","label":"Переведення до утримуваних для продажу","module":"assets","sections":["assets"],…
```

### access.role.get

Роль: склад, права, користувачі

> Роль — за id або code.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` |  | Роль | `"uuid"` |
| `code` | string |  | Код ролі | `["trim","string"]` |

Результат: об'єкт.
 Поля: `id`, `code`, `name`, `description`, `system`, `seed`, `startSection`, `deleted`, `version`, `users`, `includes`, `grants`, `permissions`, `assigned`, `sourceAdds`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 35):

```json
{"code":"accountant"}
→ {"id":"$id2","code":"accountant","name":"Бухгалтер","description":"Увесь облік: робота в усіх розділах, звіти ГК, ручні операції, закриття, налаштування обліку — без користувачів, бази й налаштувань програми","system":true,"seed":"accountant","startSection":null,"deleted":false,"version":1,"users":2,"includes":[{"kind":"BRICK","code":"assets_work","label":"ОЗ і НМА: робота","known":true},{"kind":"BRICK","code":"audit","label":"Журнал змін і цілісність","known":true},{"kind":"BRICK","code":"cash_work","label":"Банк і каса: робота","known":true}],"grants":[{"kind":"PERMISSION","code":"catalog:or…
```

### access.role.list

Ролі бази

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `includeDeleted` | boolean |  | Показати позначені на вилучення | `[{"default":false},"boolean"]` |

Результат: [`RoleSummary`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», підготовка (setup)):

```json
{}
→ [{"id":"$id1","code":"administrator","name":"Адміністратор","description":"Усі права, зокрема ті, що з'являться в нових версіях програми","system":true,"seed":"administrator","startSection":null,"deleted":false,"version":1,"users":0},{"id":"$id2","code":"accountant","name":"Бухгалтер","description":"Увесь облік: робота в усіх розділах, звіти ГК, ручні операції, закриття, налаштування обліку — без користувачів, бази й налаштувань програми","system":true,"seed":"accountant","startSection":null,"deleted":false,"version":1,"users":1},{"id":"$id3","code":"viewer","name":"Лише перегляд","description…
```

### access.userRoles.set

Ролі користувача

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `user` | `Id` | так | Користувач | `["required","uuid"]` |
| `roles` | [string] | так | Ролі | `["required",{"list_of":["required","string"]}]` |

Результат: об'єкт.
 Поля: `user`, `roles`, `all`, `count`, `permissions`, `givenBy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 34):

```json
{"user":"$accountant","roles":["accountant"]}
→ {"user":{"id":"$accountant","name":"Ірина Тестова"},"roles":[{"code":"accountant","name":"Бухгалтер"}],"all":false,"count":1513,"permissions":[{"code":"document:assets.commissioning:READ","label":"Перегляд: Введення в експлуатацію необоротних активів","granted":true,"reason":"через роль «Бухгалтер» → «ОЗ і НМА: робота»","via":[{"kind":"ROLE","code":"accountant","label":"Бухгалтер"},{"kind":"BRICK","code":"assets_work","label":"ОЗ і НМА: робота"}]},{"code":"document:assets.commissioning:CREATE","label":"Створення: Введення в експлуатацію необоротних активів","granted":true,"reason":"через роль …
```

Помилки з випадків:

- `1004` «Користувача не знайдено» — Сценарій «Ролі користувача відкритої збірки — користувача немає, останній адміністратор», крок 2
- `1001` «Роль «Каса й зарплата» позначено на вилучення» — Сценарій «Ролі бази — системні й свої, копія, позначка, ролі користувача, захист від блокування», крок 19
- `1006` «Після цієї зміни в базі не лишиться жодного увімкненого користувача з правом «Користувачі й ролі». Спершу надайте це право іншому користувачеві (наприклад, роль «Адміністратор»)» — Сценарій «Ролі користувача відкритої збірки — користувача немає, останній адміністратор», крок 3

### analytics.derived.list

Похідна аналітика елемента з дати

> Значення видів аналітики, похідні від елемента довідника (об'єкта витрат, договору), кожне — з датою, з якої діє.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `sourceItem` | `Id` | так |  | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `org`, `sourceItem`, `records`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 15):

```json
{"org":"$org","sourceItem":"$alpha"}
→ {"org":"$org","sourceItem":"$alpha","records":[{"validFrom":"2026-01-01","analyticType":"user.t2","name":"Напрям","value":"$mobile"},{"validFrom":"2026-01-10","analyticType":"user.t2","name":"Напрям","value":"$web"}]}
```

### analytics.derived.set

Похідне значення виду аналітики від елемента з дати

> Значення виду, похідне від елемента довідника (проєкт «Альфа» → «Напрям» = «Мобільні») з дати; без значення — з дати елемент значення не дає. Документ бере значення від об'єкта витрат свого блоку «Аналітика» на свою дату, коли правило виду каже «похідний від об'єкта витрат».

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `sourceItem` | `Id` | так | Елемент-джерело | `["required","uuid"]` |
| `analyticType` | `AnalyticTypeCode` | так | Вид аналітики | `["required","analytic_type_code"]` |
| `value` | `Id` |  | Значення | `"uuid"` |

Результат: об'єкт.
 Поля: `org`, `sourceItem`, `records`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 8):

```json
{"org":"$org","validFrom":"2026-01-01","sourceItem":"$alpha","analyticType":"user.t2","value":"$mobile"}
→ {"org":"$org","sourceItem":"$alpha","records":[{"validFrom":"2026-01-01","analyticType":"user.t2","name":"Напрям","value":"$mobile"}]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id6 не знайдено» — Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 18
- `1002` «Період закрито: дата заборони змін 31.01.2026. Документи з датою 15.01.2026 змінювати не можна» — Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 35
- `1001` ««Напрям»: значення не з переліку цього виду аналітики» — Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 9

### analytics.field.list

Поля блоку «Аналітика» документів на дату

> З типом документа — де документ тримає блоки аналітики (шапка, рядки таблиці з «Розподілити рядок», адреса витрат); тип без блоку полів не має. Види, увімкнені правилами організації на дату: підписи однини й множини, звідки значення (власний список — об'єкти аналітики виду, чи довідник) з фільтром вибору модуля, рахунки з обов'язковістю і роллю (об'єкт витрат, вимір, похідна — за стелею рахунку), типове значення.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |
| `docType` | string |  |  | `"string"` |

Результат: об'єкт.
 Поля: `org`, `date`, `fields`, `blocks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Увімкнути аналітику організації — вид користувача, значення, правило з дати, поля блоку «Аналітика»», крок 6):

```json
{"org":"$org","date":"2026-02-28"}
→ {"org":"$org","date":"2026-02-28","fields":[]}
```

### analytics.price.list

Ціна об'єкта витрат з дати

> Ціна об'єкта витрат без ПДВ (загальний дохід за договором, ціна етапу), кожна — з датою, з якої діє; без ціни — з дати ціни немає.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `costObject` | `Id` | так |  | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `org`, `costObject`, `records`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Ціна об'єкта витрат з дати — запис, історія, додаткова угода, «без ціни», відмови», крок 14):

```json
{"org":"$org","costObject":"$stage2"}
→ {"org":"$org","costObject":"$stage2","records":[{"validFrom":"2026-03-01","price":"600000.00"},{"validFrom":"2026-05-01","price":"650000.00"}]}
```

### analytics.price.set

Ціна об'єкта витрат з дати

> Ціна об'єкта витрат без ПДВ з дати: загальний дохід за договором, для етапу — ціна етапу. Додаткова угода змінює ціну з її дати — минулі місяці не перераховуються. Без ціни — з дати ціни немає.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `costObject` | `Id` | так | Об'єкт витрат | `["required","uuid"]` |
| `price` | `Amount` |  | Ціна без ПДВ | `"amount"` |

Результат: об'єкт.
 Поля: `org`, `costObject`, `records`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Змінено лише напрям витрат закритого січня — «потребує перезакриття» через аналітику, звітність не застаріла, перезакриття переносить нову сторону», крок 7):

```json
{"org":"$org","validFrom":"2026-01-01","costObject":"$alpha","price":6000}
→ {"org":"$org","costObject":"$alpha","records":[{"validFrom":"2026-01-01","price":"6000.00"}]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id5 не знайдено» — Сценарій «Ціна об'єкта витрат з дати — запис, історія, додаткова угода, «без ціни», відмови», крок 13
- `1002` «Період закрито: дата заборони змін 31.03.2026. Документи з датою 15.03.2026 змінювати не можна» — Сценарій «Ціна об'єкта витрат з дати — запис, історія, додаткова угода, «без ціни», відмови», крок 17
- `1001` «Не заповнено поле «Діє з»; Не заповнено поле «Об'єкт витрат»» — Сценарій «Ціна об'єкта витрат з дати — запис, історія, додаткова угода, «без ціни», відмови», крок 12

### analytics.rule.list

Правила аналітики організації на дату

> Правило кожного виду, чинне на дату (без дати — робоча дата): чи ввімкнено вид, з якої дати, на яких рахунках він обов'язковий, дозволений чи заборонений, звідки типове значення.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `org`, `date`, `rules`, `ceiling`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Увімкнути аналітику організації — вид користувача, значення, правило з дати, поля блоку «Аналітика»», крок 7):

```json
{"org":"$org","date":"2026-03-31"}
→ {"org":"$org","date":"2026-03-31","rules":[{"analyticType":"user.t1","name":"Канал продажу","validFrom":"2026-03-01","enabled":true,"accounts":[{"mask":"702","presence":"ALLOWED"},{"mask":"93","presence":"ALLOWED"}],"default":{"kind":"VALUE","value":"$online"},"derivedFromCostObject":false}],"ceiling":[{"account":"23","account$":"Виробництво","ceiling":"COST_OBJECT","norm":"Об'єкт витрат і види аналітики: собівартість, незавершене виробництво й дохід за об'єктом витрат (НП(С)БО 16 п. 4, 7; НП(С)БО 9 п. 6; НП(С)БО 15 п. 10)"},{"account":"24","account$":"Брак у виробництві","ceiling":"COST_OBJEC…
```

### analytics.rule.set

Нова редакція правил аналітики з дати

> Правило кожного названого виду з дати: рахунки з обов'язковістю, типове значення; вид, увімкнений раніше й не названий, з цієї дати вимикається. Рахунки — у межах стелі програми, до 8 видів одночасно; проводки після дати, яких нове правило не дозволяє, — відмова з переліком документів.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `rules` | [об'єкт] | так | Правила | `["required",{"list_of_objects":{"analyticType":["required","analytic_type_code"]…` |

Результат: об'єкт.
 Поля: `org`, `date`, `rules`, `ceiling`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Введення залишків — НЗВ на 23 за об'єктами витрат на дату початку обліку», крок 4):

```json
{"org":"$org","validFrom":"2025-12-31","rules":[{"analyticType":"user.t1","enabled":true,"accounts":[{"mask":"23","presence":"ALLOWED"}]}]}
→ {"org":"$org","date":"2025-12-31","rules":[{"analyticType":"user.t1","name":"Проєкт","validFrom":"2025-12-31","enabled":true,"accounts":[{"mask":"23","presence":"ALLOWED"}],"default":{"kind":"NONE"},"derivedFromCostObject":false}],"ceiling":[{"account":"23","account$":"Виробництво","ceiling":"COST_OBJECT","norm":"Об'єкт витрат і види аналітики: собівартість, незавершене виробництво й дохід за об'єктом витрат (НП(С)БО 16 п. 4, 7; НП(С)БО 9 п. 6; НП(С)БО 15 п. 10)"},{"account":"24","account$":"Брак у виробництві","ceiling":"COST_OBJECT","norm":"Об'єкт витрат і види аналітики: собівартість, незав…
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Увімкнути аналітику організації — вид користувача, значення, правило з дати, поля блоку «Аналітика»», крок 8
- `1002` «Період закрито: дата заборони змін 28.02.2026. Документи з датою 01.02.2026 змінювати не можна» — Сценарій «Увімкнути аналітику організації — вид користувача, значення, правило з дати, поля блоку «Аналітика»», крок 10
- `1001` «Вид «Канал продажу» не ведеться на рахунку 39: аналітику ведуть лише на рахунках 23, 24, 701, 702, 703, 704, 901, 902, 903, 71, 72, 73, 74, 91, 92, 93, 94, 95, 96, 97 (стеля програми за Інструкцією № …» — Сценарій «Розкладання сторони — об'єкт витрат на 703 і 23, значення аналітики на 92, нічого на 361 і 631; обов'язковий «Проєкт» на 703», крок 16

### api.guide

Рецепти типових завдань: перелік або кроки з викликами й шаблонами параметрів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `topic` | string |  | Рецепт | `["trim","string",{"max_length":200}]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 7):

```json
{}
→ {"items":[{"topic":"getting_started","label":"Почати роботу з базою","module":"engine","steps":4,"readOnly":true},{"topic":"receivables_payables","label":"Хто нам винен і кому винні ми","module":"trade","steps":3,"readOnly":true},{"topic":"cash_position","label":"Гроші на рахунках і в касі","module":"cash","steps":3,"readOnly":true}],"next":"api.guide {topic} — що робить рецепт, кроки з викликами й шаблонами параметрів, норми, доказ; readOnly: true — рецепт лише читає (досить токена READ)"}
```

### api.method

Повний опис методу: параметри, результат, помилки з підказками, пов'язані методи

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `name` | string | так | Назва методу | `["trim","required","string",{"max_length":200}]` |
| `exampleFrom` | integer |  | Приклади з номера | `["integer",{"min_number":0},{"max_number":1000}]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 3):

```json
{"name":"doc.post"}
→ {"method":{"name":"doc.post","summary":"Проведення (перепроведення) документа","tags":["…","…"],"paramStructure":"by-name","params":["…"],"result":{"name":"result","schema":"…"},"errors":["…","…","…"],"x-module":"engine","x-namespace":"doc","x-kind":"COMMAND","x-effect":"LEDGER","x-dryRun":"READ","x-audit":{"policy":"AUTO","kind":"DOCUMENT"},"x-access":"document:{id}:POST","x-receipt":"RECORD","x-audience":"PUBLIC","x-stability":"STABLE","x-since":"0.6.0","x-workflow":{"requires":"…","next":"…","inverse":"doc.unpost"},"examples":["…"],"x-errorExamples":["…","…","…"],"x-examplesFile":"engine/do…
```

### api.module

Модуль, область або простір методів: методи одним рядком, простори, модель даних

> Модуль, область модуля або простір методів: методи одним рядком, простори й модель даних; detail: FULL — повні описи методів. Модель: типи документів і довідників, звіти, регістри, форми ДПС, обробки (method — метод, який вона виконує), розділи меню, де модуль бачить людина, і налаштування програми з описом і типовим значенням (чим керуються пошук і нагадування модуля; поточні значення — settings.list). Код модуля дає методи модуля (стільки, скільки в api.overview.modules[].methods); простір іншого власника з тим самим кодом — alsoNamespace; ns.<код> — завжди лише простір.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код модуля, області або простору (ns.<код> — лише простір) | `["trim","required","string",{"max_length":200}]` |
| `detail` | SUMMARY \| FULL |  | Докладність | `["trim",{"default":"SUMMARY"},{"one_of":["SUMMARY","FULL"]}]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 2):

```json
{"code":"payroll"}
→ {"code":"payroll","kind":"MODULE","label":"Зарплата і кадри","summary":"Нарахування, податки, ЄСВ, табель","methods":[{"name":"hr.disciplinaryAction.list","summary":"Чинні на дату дисциплінарні стягнення працівника (не зняті, строк дії не минув)","kind":"QUERY"},{"name":"hr.event.list","summary":"Кадрові події за період: документ, тип, дата дії, працівник, зміст змін","kind":"QUERY"},{"name":"hr.militaryReconciliation.fill","summary":"Рядки звіряння військового обліку з розбіжностей у картках осіб на обліку, без запису","kind":"QUERY"}],"model":{"documentTypes":["…","…","…"],"catalogTypes":["……
```

### api.overview

Огляд API: система, поняття, конвенції, помилки, модулі й рецепти — перший виклик

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 1):

```json
{}
→ {"system":{"name":"virno","summary":"Бухгалтерський і податковий облік за законодавством України (заміна BAS/1С): документи з проводками, ПДВ, зарплата, ОЗ, закриття періодів, звітність і XML для ДПС.","version":"0.24.1","openrpc":"1.4.1","transport":"…"},"concepts":["…","…","…"],"conventions":["…","…","…"],"errors":["…","…","…"],"modules":["…","…","…"],"namespaces":["…","…","…"],"start":["api.guide — усі рецепти типових завдань (readOnly — лише читає); api.guide {topic} — кроки","api.search {query} — методи, документи, довідники, звіти","api.module {code} — модуль; {code: \"ns.<простір>\"} — …
```

### api.prompt

Інструкція для ШІ-агента: знайомство з API, домовленості, безпека, спосіб виклику

> Текст українською, згенерований з опису API цієї збірки: система (як в api.overview), сходинки знайомства (api.overview → api.guide або api.search → api.method → api.schema, без повного rpc.discover), рецепти, що лише читають, домовленості та правила безпеки (агент діє від імені людини, токен «лише читання», x-irreversible, помилка 1007). `HTTP` — текст з підстановками `{{url}}` і `{{token}}`, які заповнює клієнт; інші значення `transport` (якщо вони є в цій збірці) — способи каналів агентів, без підстановок.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `transport` | HTTP | так | Спосіб підключення | `["required","string"]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 8):

```json
{"transport":"HTTP"}
→ {"text":"Ви — помічник бухгалтера в програмі virno. Бухгалтерський і податковий облік за законодавством України (заміна BAS/1С): документи з проводками, ПДВ, зарплата, ОЗ, закриття періодів, звітність і XML для ДПС.\n\nЗ обліком працюйте лише через API: кожне число — з відповіді сервера, не з пам'яті чи при…"}
```

Помилки з випадків:

- `1001` «Поле «Спосіб підключення»: недопустиме значення «SSE» (допустимі: HTTP)» — Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 9

### api.schema

Схема: тіло документа, елемент довідника, параметри звіту, форма ДПС, спільна схема або дані помилки

> Схема на вимогу: тіло документа doc:<type>, елемент довідника catalog:<type>, параметри звіту report:<code>, форма ДПС regform:<form>, рух регістра register:<code>, спільна схема schema:<Name>, дані помилки error:<KEY>, правило розрахунку calcRule:<code> (схема пояснення й правило в x-calcRule; які правила пояснюють документ — x-calcRules у doc:<type>); livr — правила LIVR параметрів.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ref` | string | так | Посилання на схему | `["trim","required","string",{"max_length":200}]` |
| `purpose` | SAVE \| POST \| ITEM \| GROUP |  | Призначення | `["trim",{"one_of":["SAVE","POST","ITEM","GROUP"]}]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 4):

```json
{"ref":"doc:trade.sales_invoice","purpose":"POST"}
→ {"ref":"doc:trade.sales_invoice","key":"doc:trade.sales_invoice","title":"Реалізація товарів і послуг","module":"trade","schema":{"type":"object","title":"Реалізація товарів і послуг","description":"Тіло документа «Реалізація товарів і послуг» для doc.save і doc.recalculate {doc}; обов'язкові для проведення поля — x-required: POST (api.schema з purpose: POST робить їх required)","required":["type","org","date"],"properties":{"type":"…","id":"…","org":"…","number":"…","date":"…","comment":"…","basedOn":"…","version":"…","header":"…","tables":"…"},"x-module":"trade","x-postable":true,"x-basedOn"…
```

### api.search

Пошук методів, типів документів, довідників, звітів, форм ДПС і рецептів за словами назв

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `query` | string | так | Запит | `["trim","required","string",{"max_length":200}]` |
| `limit` | integer |  | Скільки знайдених показати | `[{"default":10},"positive_integer",{"number_between":[1,50]}]` |
| `kinds` | [METHOD \| DOCUMENT_TYPE \| CATALOG_TYPE \| REPORT \| REGFORM \| CALC_RULE \| GUIDE \| SECTION, …] |  | Види | `{"list_of":["required",{"one_of":["METHOD","DOCUMENT_TYPE","CATALOG_TYPE","REPOR…` |
| `module` | string |  | Модуль | `["trim","string"]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 5):

```json
{"query":"податкова накладна","kinds":["DOCUMENT_TYPE"]}
→ {"words":["податкова","накладна"],"items":[{"kind":"DOCUMENT_TYPE","ref":"doc:vat.tax_invoice","label":"Податкова накладна","module":"vat","matched":2,"whole":true,"score":60,"target":{"kind":"DOCUMENT_JOURNAL","type":"vat.tax_invoice"}},{"kind":"DOCUMENT_TYPE","ref":"doc:vat.incoming_tax_invoice","label":"Вхідна податкова накладна","module":"vat","matched":2,"whole":true,"score":60,"target":{"kind":"DOCUMENT_JOURNAL","type":"vat.incoming_tax_invoice"}},{"kind":"DOCUMENT_TYPE","ref":"doc:trade.transport_note","label":"Товарно-транспортна накладна","module":"trade","matched":1,"whole":false,"sc…
```

### attachment.create

Прикріпити файли до документа чи елемента довідника

> Файли зберігаються в базі (і в кожній її резервній копії) разом з іменем, типом, розміром, SHA-256, автором і часом додавання. Файл не видаляється фізично, лише позначається на вилучення: документи зберігаються протягом встановленого строку, не менше трьох років (ч. 3 ст. 8 Закону № 996-XIV), електронні — не менше, ніж паперові (п. 6.4 Положення № 88). Дозволено PDF, зображення, документи Word / Excel / ODF / RTF, текст, CSV, XML і підписи КЕП (p7s, asice, asics); вміст має відповідати розширенню. Найбільший розмір одного файлу — налаштування програми `attachment.max_kb` (типово 20 МБ, не більше 23 МБ; settings.set). Файли можуть містити персональні дані: токен агента читає їх, як людина, що його видала.

вид `COMMAND`; ефект `DATA`; квитанція `LIST`; журнал `AUTO`/`FILES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `owner` | `Id` | так | Документ або елемент довідника | `["required","uuid"]` |
| `files` | [об'єкт] | так | Файли | `["required",{"list_of_objects":{"name":["required","string"],"content":["require…` |

Результат: об'єкт.
 Поля: `items`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Документ показує файли свого договору з позначкою «з договору» після власних», крок 4):

```json
{"owner":"$s1","files":[{"name":"Видаткова.png","content":"iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGOQi1pAEmIY1TCqYfhqAABaJBgQW+XgqwAAAABJRU5ErkJggg=="}]}
→ {"items":[{"id":"$id5","ownerKind":"DOCUMENT","ownerType":"trade.sales_invoice","ownerId":"$s1","org":"$org","name":"Видаткова.png","mime":"image/png","size":79,"sizeLabel":"79 Б","createdAt":"2026-11-12T10:00:00Z","createdBy":{"id":"$user:Система","name":"Система"},"deletionMark":false}]}
```

Помилки з випадків:

- `1001` «Не вибрано жодного файлу» — Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 7
- `1006` «Реалізація товарів і послуг РН-000001 від 10.11.2026 позначено на вилучення: файли до нього не прикріплюються. Зніміть позначку, щоб додати файл» — Сценарій «Файл проведеного документа — лише позначка на вилучення, вміст лишається, позначка знімається», крок 9
- `1004` «Документ або елемент довідника не знайдено» — Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 9

Усі приклади: `engine/docs/api/examples/attachment.create.json`.

### attachment.get

Файл, прикріплений до документа чи елемента довідника, з вмістом

> Файли зберігаються в базі (і в кожній її резервній копії) разом з іменем, типом, розміром, SHA-256, автором і часом додавання. Файл не видаляється фізично, лише позначається на вилучення: документи зберігаються протягом встановленого строку, не менше трьох років (ч. 3 ст. 8 Закону № 996-XIV), електронні — не менше, ніж паперові (п. 6.4 Положення № 88). Дозволено PDF, зображення, документи Word / Excel / ODF / RTF, текст, CSV, XML і підписи КЕП (p7s, asice, asics); вміст має відповідати розширенню. Найбільший розмір одного файлу — налаштування програми `attachment.max_kb` (типово 20 МБ, не більше 23 МБ; settings.set). Файли можуть містити персональні дані: токен агента читає їх, як людина, що його видала.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Файл | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `ownerKind`, `ownerType`, `ownerId`, `org`, `name`, `mime`, `size`, `sizeLabel`, `sha256`, `createdAt`, `createdBy`, `deletionMark`, `markedAt`, `markedBy`, `source`, `content`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Файл проведеного документа — лише позначка на вилучення, вміст лишається, позначка знімається», крок 5):

```json
{"id":"$id4"}
→ {"id":"$id4","ownerKind":"DOCUMENT","ownerType":"trade.sales_invoice","ownerId":"$s1","org":"$org","name":"Видаткова.png","mime":"image/png","size":79,"sizeLabel":"79 Б","createdAt":"2026-11-12T10:00:00Z","createdBy":{"id":"$user:Система","name":"Система"},"deletionMark":true,"markedAt":"2026-11-12T10:00:00Z","markedBy":{"id":"$user:Система","name":"Система"},"content":"iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAIAAACQkWg2AAAAFklEQVR4nGOQi1pAEmIY1TCqYfhqAABaJBgQW+XgqwAAAABJRU5ErkJggg=="}
```

Помилки з випадків:

- `1004` «Файл не знайдено» — Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 10

### attachment.list

Файли документа чи елемента довідника (для документа — і файли його договору)

> Файли зберігаються в базі (і в кожній її резервній копії) разом з іменем, типом, розміром, SHA-256, автором і часом додавання. Файл не видаляється фізично, лише позначається на вилучення: документи зберігаються протягом встановленого строку, не менше трьох років (ч. 3 ст. 8 Закону № 996-XIV), електронні — не менше, ніж паперові (п. 6.4 Положення № 88). Дозволено PDF, зображення, документи Word / Excel / ODF / RTF, текст, CSV, XML і підписи КЕП (p7s, asice, asics); вміст має відповідати розширенню. Найбільший розмір одного файлу — налаштування програми `attachment.max_kb` (типово 20 МБ, не більше 23 МБ; settings.set). Файли можуть містити персональні дані: токен агента читає їх, як людина, що його видала.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `owner` | `Id` | так | Документ або елемент довідника | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `owner`, `items`, `limits`, `addable`, `addHint`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 3):

```json
{"owner":"$c15"}
→ {"owner":{"kind":"CATALOG_ITEM","type":"contract","id":"$c15","label":"Договір: Договір № 15","org":"$org","posted":false,"deletionMark":false},"items":[],"limits":{"maxBytes":2048,"maxLabel":"2 КБ","extensions":["pdf","png","jpg"],"maxFiles":10},"addable":true}
```

Помилки з випадків:

- `1004` «Документ або елемент довідника не знайдено» — Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 8
- `1006` «До документів виду «Ручна операція» файли не прикріплюються» — Сценарій «Документ показує файли свого договору з позначкою «з договору» після власних», крок 10

### attachment.markDeleted

Позначка на вилучення файлу (файл лишається в базі)

> Файли зберігаються в базі (і в кожній її резервній копії) разом з іменем, типом, розміром, SHA-256, автором і часом додавання. Файл не видаляється фізично, лише позначається на вилучення: документи зберігаються протягом встановленого строку, не менше трьох років (ч. 3 ст. 8 Закону № 996-XIV), електронні — не менше, ніж паперові (п. 6.4 Положення № 88). Дозволено PDF, зображення, документи Word / Excel / ODF / RTF, текст, CSV, XML і підписи КЕП (p7s, asice, asics); вміст має відповідати розширенню. Найбільший розмір одного файлу — налаштування програми `attachment.max_kb` (типово 20 МБ, не більше 23 МБ; settings.set). Файли можуть містити персональні дані: токен агента читає їх, як людина, що його видала.

вид `COMMAND`; ефект `DATA`; квитанція `ID`; **спитайте людину**: Позначити файл на вилучення; журнал `AUTO`/`FILES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Файл | `["required","uuid"]` |
| `mark` | boolean | так | Позначка на вилучення | `["required","boolean"]` |

Результат: об'єкт.
 Поля: `id`, `ownerKind`, `ownerType`, `ownerId`, `org`, `name`, `mime`, `size`, `sizeLabel`, `sha256`, `createdAt`, `createdBy`, `deletionMark`, `markedAt`, `markedBy`, `source`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Файл проведеного документа — лише позначка на вилучення, вміст лишається, позначка знімається», крок 3):

```json
{"id":"$id4","mark":true}
→ {"id":"$id4","ownerKind":"DOCUMENT","ownerType":"trade.sales_invoice","ownerId":"$s1","org":"$org","name":"Видаткова.png","mime":"image/png","size":79,"sizeLabel":"79 Б","createdAt":"2026-11-12T10:00:00Z","createdBy":{"id":"$user:Система","name":"Система"},"deletionMark":true,"markedAt":"2026-11-12T10:00:00Z","markedBy":{"id":"$user:Система","name":"Система"}}
```

Помилки з випадків:

- `1004` «Файл не знайдено» — Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 11

### audit.chain.check

Перевірка цілісності журналу змін (ланцюжок SHA-256) порціями

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `fromId` | integer |  | Перша операція | `"positive_integer"` |
| `limit` | integer |  | Кількість | `["positive_integer",{"max_number":200000}]` |

Результат: об'єкт.
 Поля: `ok`, `checked`, `nextFromId`, `headId`, `headHash`, `broken`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Цілісність журналу змін — перевірка ланцюжка порціями, строк зберігання», крок 4):

```json
{"limit":2}
→ {"ok":true,"checked":2,"nextFromId":3,"headId":6,"broken":null}
```

### audit.entry.list

Історія змін одного об'єкта з журналу, від новіших

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `entity` | string | так | Вид об'єкта | `["trim","required","string"]` |
| `entityId` | string | так | Об'єкт | `["trim","required","string"]` |
| `cursor` | integer |  | Курсор | `"positive_integer"` |
| `limit` | integer |  | Кількість | `["positive_integer",{"max_number":500}]` |

Результат: об'єкт.
 Поля: `items`, `nextCursor`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Журнал змін — зміна одного об'єкта показує один об'єкт», крок 25):

```json
{"entity":"PERIOD","entityId":"$org"}
→ {"items":[],"nextCursor":null}
```

### audit.kind.list

Групи операцій, види об'єктів і дії журналу змін з назвами

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `kinds`, `entities`, `actions`.

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 10):

```json
{}
→ {"kinds":[{"code":"DOCUMENT","label":"Документи"},{"code":"CATALOG","label":"Довідники"},{"code":"CLOSING","label":"Закриття періоду"}],"entities":[{"code":"DOCUMENT","label":"Документ"},{"code":"CATALOG","label":"Елемент довідника"},{"code":"ORGANIZATION","label":"Організація"}],"actions":[{"entity":"DOCUMENT","action":"CREATE","label":"Створено"},{"entity":"DOCUMENT","action":"SAVE","label":"Змінено"},{"entity":"DOCUMENT","action":"POST","label":"Проведено"}]}
```

### audit.operation.get

Операція журналу змін з усіма записами об'єктів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | integer | так | Операція | `["required","positive_integer"]` |

Результат: об'єкт.
 Поля: `id`, `at`, `user`, `kind`, `kindLabel`, `method`, `title`, `org`, `client`, `objects`, `entries`, `moreEntries`, `params`, `sessionId`, `requestId`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-дані в журналі змін — кроки однієї задачі «Заповнено демо-даними» від «Система»», крок 2):

```json
{"id":84}
→ {"id":84,"at":"2026-03-31T10:00:00Z","user":{"id":"$user:Система","name":"Система","kind":"SYSTEM"},"kind":"BASE","kindLabel":"База","method":"demo.seed","title":"Заповнено демо-даними","org":{"id":"$org","name":"ТОВ «Приклад Трейд»"},"client":"","objects":5,"entries":[{"id":1125,"action":"POST","actionLabel":"Проведено","entity":"DOCUMENT","entityLabel":"Документ","entityId":"$month_closing:ЗМ-000012:2025-12-31","objectType":"month_closing","objectTypeLabel":"Закриття місяця","label":"Закриття місяця ЗМ-000012 від 31.12.2025","version":1,"details":{"type":"month_closing","number":"ЗМ-000012",…
```

### audit.operation.list

Журнал змін: операції з фільтрами, від новіших

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `from` | `Date` |  | Початок періоду | `"date"` |
| `to` | `Date` |  | Кінець періоду | `"date"` |
| `users` | [`Id`] |  | Користувачі | `{"list_of":"uuid"}` |
| `kinds` | [DOCUMENT \| CATALOG \| CLOSING \| PERIOD \| SETTINGS \| REPORTING \| IMPORT \| USERS, …] |  | Що змінювали | `{"list_of":{"one_of":["DOCUMENT","CATALOG","CLOSING","PERIOD","SETTINGS","REPORT…` |
| `entity` | string |  | Вид об'єкта | `["trim","string"]` |
| `objectType` | string |  | Тип об'єкта | `["trim","string"]` |
| `entityId` | string |  | Об'єкт | `["trim","string"]` |
| `org` | `Id` |  | Організація | `"uuid"` |
| `actorKind` | SYSTEM \| PERSON \| AGENT |  | Хто виконав | `{"one_of":["SYSTEM","PERSON","AGENT"]}` |
| `search` | string |  | Пошук | `["trim","string",{"max_length":100}]` |
| `cursor` | integer |  | Курсор | `"positive_integer"` |
| `limit` | integer |  | Кількість | `["positive_integer",{"max_number":500}]` |

Результат: об'єкт.
 Поля: `items`, `nextCursor`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Пробний запуск запису й проведення документа токеном лише для читання — дозволено, нічого не записано; без dryRun — відмова», крок 12):

```json
{"actorKind":"AGENT"}
→ {"items":[],"nextCursor":null}
```

### audit.stats.get

Обсяг журналу змін та історії версій, мінімальний строк зберігання

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `ops`, `entries`, `docVersions`, `catalogVersions`, `oldestAt`, `retentionDays`, `dbBytes`.

Приклад (Сценарій «Цілісність журналу змін — перевірка ланцюжка порціями, строк зберігання», крок 7):

```json
{}
→ {"ops":6,"entries":339,"docVersions":1,"catalogVersions":332,"oldestAt":"2026-03-31T10:00:00Z","retentionDays":1825,"dbBytes":5038080}
```

### catalog.get

Елемент довідника

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `type` | string | так | Тип довідника | `["required","string"]` |
| `id` | `Id` | так | Ідентифікатор | `["required","uuid"]` |

Результат: `CatalogItem`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Одиниця «послуга» без коду КСПОВО; штучний або фасований товар», крок 1):

```json
{"type":"unit","id":"$unit:service"}
→ {"id":"$unit:service","type":"unit","code":"service","name":"послуга","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":false,"data":{"fullName":"послуга"},"createdAt":"2026-03-15T10:00:00Z","updatedAt":"2026-03-15T10:00:00Z","version":1,"createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Система","name":"Система"},"internalCode":true,"availableActions":[{"id":"create","enabled":true},{"id":"edit","enabled":true},{"id":"markDeletion","enabled":true}],"fieldStates":{}}
```

Помилки з випадків:

- `1001` «Поле «Ідентифікатор»: некоректний ідентифікатор» — Сценарій «Довідник — правила реквізитів з метаданих разом з помилками рушія», крок 6

### catalog.list

Список елементів довідника

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `type` | string | так | Тип довідника | `["required","string"]` |
| `org` | `Id` |  | Організація | `"uuid"` |
| `search` | string |  | Рядок пошуку | `["string",{"max_length":200}]` |
| `parent` | `Id` |  | Група | `"uuid"` |
| `includeDeleted` | boolean |  | Показувати позначені на вилучення | `"boolean"` |
| `groupsOnly` | boolean |  | Лише групи | `"boolean"` |
| `choice` | `ChoiceContext` |  | Параметри вибору | `"object"` |
| `choiceAll` | boolean |  | Показати всі | `"boolean"` |
| `dataIn` | `ValuesIn` |  | Відбір за реквізитами | `"object"` |
| `orderBy` | string |  | Сортування | `"string"` |
| `ascending` | boolean |  | За зростанням | `"boolean"` |
| `limit` | integer |  | Кількість рядків | `"integer"` |
| `offset` | integer |  | Зсув | `"integer"` |
| `around` | `Id` |  |  | `"uuid"` |
| `subtype` | string |  | Вид аналітики | `["trim","string"]` |

Результат: об'єкт.
 Поля: `items`, `total`, `totalExact`, `applied`, `relaxed`, `availableActions`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», крок 3):

```json
{"type":"counterparty","org":"$org","search":"Альфа"}
→ {"items":[{"id":"$counterparty:00001","type":"counterparty","code":"00001","name":"ТОВ «Альфа-Маркет»","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":false,"data":{"kind":"LEGAL","edrpou":"41111115","ipn":"411111126591","vatPayer":true,"iban":"UA913052990000026006000000011","address":{"text":"02094, м. Київ, вул. Торгова, 10","presentation":"02094, м. Київ, вул. Торгова, 10"},"taxSystem":"UNKNOWN","risky":false,"derivedValues":{"vatPayer":true},"kind$":"Юридична особа","taxSystem$":"Не відомо"},"createdAt":"2027-01-15T10:00:00Z","updatedAt":"2027-01-15T10:00:00Z","versi…
```

Помилки з випадків:

- `1001` «Не заповнено поле «Тип довідника»» — Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 11

### catalog.markDeleted

Позначка на вилучення елемента довідника

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; **спитайте людину**: Позначити елемент довідника на вилучення; журнал `AUTO`/`CATALOG`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Ідентифікатор | `["required","uuid"]` |
| `mark` | boolean | так | Позначка на вилучення | `["required","boolean"]` |
| `type` | string |  | Тип довідника | `"string"` |

Результат: `CatalogItem`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Перша зміна вбудованого елемента довідника — спершу версія «Початковий стан»», крок 4):

```json
{"type":"tax_office","id":"$office","mark":true}
→ {"id":"$office","type":"tax_office","code":"1036","name":"ГОЛОВНЕ УПРАВЛІННЯ ДПС У КИЇВСЬКІЙ ОБЛАСТІ","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":true,"data":{"cReg":10,"cRaj":36,"tSti":1,"regionName":"КИЇВСЬКА","districtName":"КИЇВСЬКА ОБЛАСТЬ"},"createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","version":2,"createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$oleg","name":"Олег Петренко"},"availableActions":[{"id":"create","enabled":true},{"id":"edit","enabled":true},{"id":"markDeletion","enabled":true}],"fieldStates":{}}
```

### catalog.new

Шаблон нового елемента довідника для створення з поля вибору

> Шаблон нового елемента довідника для створення з поля вибору (типові значення, організація, строгі умови вибору: одне значення заповнює поле, кілька значень переліку звужують його варіанти й заповнюють перше; похідні поля за обраним значенням; fieldStates — варіанти полів для організації); нічого не записує.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `type` | string | так | Тип довідника | `["required","string"]` |
| `org` | `Id` |  | Організація | `"uuid"` |
| `choice` | `ChoiceContext` |  | Параметри вибору | `"object"` |
| `name` | string |  | Назва | `["trim","string"]` |
| `parent` | `Id` |  | Група | `"uuid"` |
| `isGroup` | boolean |  | Група | `"boolean"` |
| `subtype` | string |  | Вид аналітики | `["trim","string"]` |

Результат: об'єкт.
 Поля: `item`, `repr`, `fieldStates`, `availableActions`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Шаблон нового елемента — помилки параметрів і довідники, які не створюються з вибору», крок 4):

```json
{"type":"counterparty","isGroup":true,"name":"Покупці"}
→ {"item":{"name":"Покупці","parent":null,"isGroup":true,"data":{}},"repr":{},"fieldStates":{},"availableActions":[{"id":"create","enabled":true},{"id":"edit","enabled":true},{"id":"markDeletion","enabled":false,"reason":"Елемент ще не записано"}]}
```

Помилки з випадків:

- `1001` «Довідник «Договори» не має груп» — Сценарій «Шаблон нового елемента — помилки параметрів і довідники, які не створюються з вибору», крок 3

### catalog.save

Створення або зміна елемента довідника

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`CATALOG`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `type` | string | так | Тип довідника | `["required","string"]` |
| `item` | `CatalogItemInput` | так | Елемент довідника | `["required",{"nested_object":{"id":"uuid","code":["trim","string"],"name":["trim…` |
| `version` | integer |  | Версія | `"positive_integer"` |

Результат: `CatalogItem`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Довідник валют — літерний і цифровий коди за ISO 4217», крок 7):

```json
{"type":"currency","item":{"name":"Єна","data":{},"code":"JPY"}}
→ {"id":"$currency:JPY","type":"currency","code":"JPY","name":"Єна","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":false,"data":{},"createdAt":"2026-11-20T10:00:00Z","updatedAt":"2026-11-20T10:00:00Z","version":1,"createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Система","name":"Система"},"availableActions":[{"id":"create","enabled":true},{"id":"edit","enabled":true},{"id":"markDeletion","enabled":true}],"fieldStates":{}}
```

Помилки з випадків:

- `1004` «Невідомий тип довідника «nope»» — Сценарій «Довідник — правила реквізитів з метаданих разом з помилками рушія», крок 4
- `1001` «Невідоме поле «edrpu»» — Сценарій «Невідоме поле — 1001 у шапці, рядку, таблиці й картці, усі помилки разом», крок 7
- `1007` «Токен агента дає лише читання (READ), а метод «catalog.save» записує (x-effect DATA). Попросіть людину видати токен з доступом WRITE» — Сценарій «Вузька роль — чужий документ і методи ролей недоступні (1007), «Адміністратор» і своє — доступні», крок 20

Усі приклади: `engine/docs/api/examples/catalog.save.json`.

### catalog.version.diff

Порівняння двох версій елемента довідника або версії з незаписаною карткою

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Елемент довідника | `["required","uuid"]` |
| `from` | integer | так | Версія «було» | `["required","positive_integer"]` |
| `to` | integer |  | Версія «стало» | `"positive_integer"` |
| `item` | `CatalogItemDraft` |  | Незаписана картка | `"object"` |

Результат: об'єкт.
 Поля: `entity`, `id`, `type`, `from`, `to`, `deletionMark`, `fields`, `tables`, `unchanged`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Історія елемента довідника — версії, порівняння, конфлікт, позначка, відновлення», крок 4):

```json
{"id":"$alpha","from":1,"to":2}
→ {"entity":"CATALOG","id":"$alpha","type":"counterparty","from":{"version":1,"user":{"id":"$anna","name":"Анна Коваль"},"changedAt":"2026-03-31T10:00:00Z","action":"CREATE"},"to":{"version":2,"user":{"id":"$oleg","name":"Олег Петренко"},"changedAt":"2026-03-31T10:00:00Z","action":"SAVE"},"deletionMark":null,"fields":[{"path":"data.edrpou","label":"ЄДРПОУ / РНОКПП","before":"42000015","after":"42000021","beforeText":"42000015","afterText":"42000021"}],"tables":[],"unchanged":false}
```

### catalog.version.get

Елемент довідника певної версії з автором

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Елемент довідника | `["required","uuid"]` |
| `version` | integer | так | Версія | `["required","positive_integer"]` |

Результат: `CatalogItem`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Перша зміна вбудованого елемента довідника — спершу версія «Початковий стан»», крок 6):

```json
{"id":"$office","version":1}
→ {"id":"$office","type":"tax_office","code":"1036","name":"ГОЛОВНЕ УПРАВЛІННЯ ДПС У КИЇВСЬКІЙ ОБЛАСТІ","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":false,"data":{"cReg":10,"cRaj":36,"tSti":1,"regionName":"КИЇВСЬКА","districtName":"КИЇВСЬКА ОБЛАСТЬ"},"createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","version":1,"createdBy":null,"updatedBy":null,"versionInfo":{"version":1,"user":{"id":"$user:Система","name":"Система"},"changedAt":"2026-03-31T10:00:00Z","action":"INITIAL","actionLabel":"Початковий стан"}}
```

### catalog.version.list

Історія версій елемента довідника: автор, час, дія і що змінилося

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Елемент довідника | `["required","uuid"]` |

Результат: [`VersionRow`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Скан договору — прикріплюється до договору, читається байт у байт, запис у журналі змін», крок 6):

```json
{"id":"$c15"}
→ [{"version":1,"action":"CREATE","actionLabel":"Створено","user":{"id":"$user:Система","name":"Система"},"changedAt":"2026-11-12T10:00:00Z"}]
```

### catalog.version.restore

Відновлення попередньої версії елемента довідника як нової версії

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`CATALOG`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Елемент довідника | `["required","uuid"]` |
| `version` | integer | так | Версія | `["required","positive_integer"]` |
| `expectedVersion` | integer | так | Версія у формі | `["required","positive_integer"]` |

Результат: `CatalogItem`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Історія елемента довідника — версії, порівняння, конфлікт, позначка, відновлення», крок 7):

```json
{"id":"$alpha","version":1,"expectedVersion":3}
→ {"id":"$alpha","type":"counterparty","code":"00001","name":"ТОВ «Альфа»","parent":null,"parent$":null,"isGroup":false,"org":null,"deletionMark":true,"data":{"kind":"LEGAL","edrpou":"42000015","taxSystem":"UNKNOWN","risky":false,"derivedValues":{"vatPayer":false},"vatPayer":false,"kind$":"Юридична особа","taxSystem$":"Не відомо"},"createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","version":4,"createdBy":{"id":"$anna","name":"Анна Коваль"},"updatedBy":{"id":"$anna","name":"Анна Коваль"},"warnings":[{"field":"data.edrpou","message":"Код ЄДРПОУ 42000015: контрольний розряд не зб…
```

Помилки з випадків:

- `1001` «Версію 1 не можна відновити: Режим «Ціни» договору «Контракт E-2» не можна змінити на «Експорт»: за договором уже проведено документи (оплати, відвантаження чи повернення), і їхню першу подію ПДВ визн…» — Сценарій «Договір з проведеними документами: режим «Експорт» не змінюється на інший і навпаки (1001); договір без проведених документів змінює режим», крок 11

### changes.since

Зміни бази після курсора, збірка, присутність

> reset: true — почати спочатку (інша база, чистка, понад 500 змін); build — збірка сервера; metaHash — відбиток метаданих (інший — перечитати їх з ifNoneMatch); watch — до 20 об'єктів.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `generation` | string |  | Покоління бази | `["trim","string",{"max_length":64}]` |
| `cursor` | integer |  | Курсор змін | `["integer",{"min_number":0}]` |
| `watch` | [string] |  | Об'єкти для присутності | `{"list_of":["required","string",{"max_length":80}]}` |

Результат: об'єкт.
 Поля: `build`, `metaHash`, `generation`, `cursor`, `reset`, `changes`, `presence`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 10):

```json
{"watch":["catalog:$user:accountant"]}
→ {"generation":"$generation","cursor":3,"reset":false,"changes":[],"presence":[{"object":"catalog:$user:accountant","users":[{"userId":"$user:accountant","name":"Ірина Бухгалтер","sessionId":"$id1","mode":"view"}]}]}
```

### choice.links.calculate

Зв'язки полів форми довідника чи параметрів звіту після зміни поля

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `form` | string | так | Форма | `["required","string"]` |
| `values` | `FormValues` | так | Значення форми | `["required","object"]` |
| `changed` | [string] | так | Змінені поля | `["required",{"list_of":["required","string"]}]` |
| `id` | `Id` |  | Елемент довідника | `"uuid"` |
| `org` | `Id` |  | Організація | `"uuid"` |
| `date` | `Date` |  | Дата | `"date"` |
| `previous` | `FormValues` |  | Значення змінених полів до зміни | `"object"` |

Результат: об'єкт.
 Поля: `changes`, `notices`, `fieldStates`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Картка ОЗ — рахунок зносу видно одразу після вибору рахунку обліку, до запису», крок 6):

```json
{"values":{"org":"$org","name":"Принтер","account":"104","depreciationAccount":"131"},"form":"catalog:fixed_asset","org":"$org","changed":["account"]}
→ {"changes":[],"notices":[],"fieldStates":{"expense":{},"taxMethod":{},"taxUsefulLife":{},"taxResidualValue":{}}}
```

### closing.afterUpdate.step

Крок перезакриття місяців після оновлення програми

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_MONTH_CLOSING` (`x-hold`); журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `all` | boolean |  | Також місяці, змінені бухгалтером | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `org`, `did`, `period`, `reason`, `months`, `done`, `more`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Перезакриття після оновлення лишає місяць з власною версією норми бухгалтера; дозаповнення демо перезакриває», крок 3):

```json
{"org":"$org"}
→ {"org":"$org","did":"NOTHING","period":null,"reason":null,"months":0,"done":0,"more":false}
```

Помилки з випадків:

- `1004` «Організацію не знайдено» — Сценарій «Перезакриття після оновлення лишає місяць з власною версією норми бухгалтера; дозаповнення демо перезакриває», крок 11

### closing.impact.start

Звіт впливу перезакриття: зміни проводок закриття, ОСВ і декларації ПДВ

> Звіт рахується у фоні місяць за місяцем: кожен закритий місяць пробно перезакривається з урахуванням пробно перезакритих попередніх і нічого не зберігає. Хід і результат — job.get, скасувати — job.cancel. Поки триває місяць, записи колег мають перевагу: місяць повторюється, коли база вільна; якщо між місяцями дані закритих місяців змінилися, звіт зупиняється з причиною.

вид `JOB`; ефект `NONE`; квитанція `RECORD`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`); журнал `SKIP`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Period` |  | Перший місяць | `"period"` |
| `months` | integer |  | Скільки місяців | `["integer",{"min_number":0}]` |
| `progress` | `Id` |  | Ключ поступу | `"uuid"` |

Результат: об'єкт.
 Поля: `org`, `from`, `to`, `upToDate`, `months`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Документ заднім числом у закритому кварталі — статус «потребує перезакриття» і звіт впливу», крок 21):

```json
{"org":"$org","from":"2026-01","months":0}
→ {"org":"$org","from":null,"to":null,"upToDate":true,"months":[]}
```

Помилки з випадків:

- `1001` «Травень 2026 не закрито: звіт впливу будується для закритих місяців» — Сценарій «Документ заднім числом у закритому кварталі — статус «потребує перезакриття» і звіт впливу», крок 14

### closing.impactProgress.get

Поступ звіту впливу: місяць і крок закриття

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `progress` | `Id` | так | Ключ поступу | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `progress`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Документ заднім числом у закритому кварталі — статус «потребує перезакриття» і звіт впливу», крок 12):

```json
{"progress":"$id4"}
→ {"progress":null}
```

### closing.month.close

Закриття місяця з установленням дати заборони

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Закрити місяць: буде проведено закриття і встановлено дату заборони змін; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_MONTH_CLOSING` (`x-hold`); журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `lock` | boolean |  | Встановити дату заборони змін | `[{"default":true},"boolean"]` |

Результат: об'єкт.
 Поля: `org`, `period`, `label`, `closed`, `status`, `docId`, `lockDate`, `error`, `notices`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Виправлення ціни надходження в закритому місяці — перерахунок ФІФО і перезакриття», крок 5):

```json
{"org":"$org","period":"2026-02"}
→ {"org":"$org","period":"2026-02","label":"Лютий 2026","closed":true,"status":"CLOSED","docId":"$month_closing:ЗМ-000002:2026-02-28","lockDate":"2026-02-28","error":null,"notices":[]}
```

Помилки з випадків:

- `1004` «Організацію не знайдено» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 13
- `1006` «Дані за лютий 2026 змінено після закриття: спершу перезакрийте лютий 2026» — Сценарій «Змінений після закриття січень — березень не закривається, звітність за I квартал не затверджується», крок 10
- `1001` «Поле «Місяць»: некоректний місяць (очікується РРРР-ММ)» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 9

### closing.month.get

Стан закриття місяця з кроками: результат, проводки й діагностики кожного кроку

вид `QUERY`; ефект `NONE`; швидкість `FAST_OR_COMPUTES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `diagnosticsOnly` | boolean |  | Лише кроки з діагностиками | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `period`, `label`, `status`, `lockDate`, `docId`, `closedAt`, `failed`, `canClose`, `canReopen`, `availableActions`, `closeNotice`, `note`, `diagnosed`, `diagnosedAt`, `summary`, `steps`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Зарплата за місяць — нарахування, утримання, ЄСВ, виплата, сплата податків, закриття», крок 8):

```json
{"org":"$org","period":"2026-04"}
→ {"period":"2026-04","label":"Квітень 2026","status":"OPEN","lockDate":"2026-03-31","docId":null,"closedAt":null,"failed":true,"canClose":true,"canReopen":false,"availableActions":[{"id":"preview","enabled":true},{"id":"close","enabled":true},{"id":"reopen","enabled":false,"reason":"Квітень 2026 не закрито: відкривати нічого"}],"diagnosed":true,"diagnosedAt":"2026-04-30T10:00:00Z","summary":{"steps":43,"done":2,"skipped":36,"failed":1,"pending":4,"errors":1,"warnings":3,"infos":1},"steps":[{"code":"cash.control","label":"Контроль банку і каси","order":5,"scope":"EVERY_MONTH","status":"SKIPPED",…
```

### closing.month.list

Стан закриття місяців року (місяці до початку обліку — before_start)

вид `QUERY`; ефект `NONE`; швидкість `FAST_OR_COMPUTES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |
| `steps` | boolean |  | З кроками | `[{"default":false},"boolean"]` |
| `actions` | boolean |  | З командами місяців | `[{"default":true},"boolean"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `lockDate`, `accountingStart`, `lastClosed`, `months`, `counts`, `availableActions`, `processors`.

Таблиця «Місяці року» (`/months`): `period`, `label`, `status`, `lockDate`, `docId`, `closedAt`, `failed`, `canClose`, `canReopen`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», крок 5):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"lockDate":"2026-12-31","accountingStart":"2026-01-01","lastClosed":"2026-12","months":[{"period":"2026-01","label":"Січень 2026","status":"CLOSED","lockDate":"2026-12-31","docId":"$month_closing:ЗМ-000001:2026-01-31","closedAt":"2027-01-15T10:00:00Z","failed":false,"canClose":false,"canReopen":true,"availableActions":["…","…","…"],"diagnosed":true,"diagnosedAt":"2027-01-15T10:00:00Z","summary":{"steps":43,"done":6,"skipped":37,"failed":0,"pending":0,"errors":0,"warnings":0,"infos":6}},{"period":"2026-02","label":"Лютий 2026","status":"CLOSED","lockDate":"2026-12-31",…
```

Помилки з випадків:

- `1001` «Не заповнено поле «Рік»» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 4
- `1004` «Організацію не знайдено» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 14

### closing.month.preview

Попередній перегляд закриття місяця без збереження

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: INTERACTIVE`).

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `diagnosticsOnly` | boolean |  | Лише кроки з діагностиками | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `org`, `period`, `label`, `closed`, `preview`, `status`, `docId`, `lockDate`, `error`, `steps`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Стан місяців: лютий не перевіряли — «Можна закрити» і нулі в підсумку не означають «помилок немає»; після невдалої спроби закриття — місяць перевірений, з помилкою «зарплату не нараховано», і підсумок лишається станом на час спроби й після виправлення», крок 4):

```json
{"org":"$org","period":"2026-02","diagnosticsOnly":true}
→ {"org":"$org","period":"2026-02","label":"Лютий 2026","closed":false,"preview":true,"status":"OPEN","docId":null,"lockDate":"2026-01-31","error":"Лютий 2026 не закрито: помилка на кроці «Перевірка зарплати» — Зарплату за лютий 2026 не нараховано. Виправте причини й повторіть закриття.","steps":[{"code":"inventory.costing_check","label":"Собівартість і перевірка залишків","order":30,"scope":"EVERY_MONTH","status":"DONE","movements":0,"diagnostics":[{"severity":"INFO","code":"inventory.costing_ok","message":"Собівартість актуальна, від'ємних залишків немає"}],"check":true,"ranAt":"2026-03-15T10:…
```

Помилки з випадків:

- `1006` «Вересень 2026 — до початку обліку (01.10.2026): закривати його не потрібно, залишки на початок обліку введено документом «Введення залишків». Перший місяць для закриття — жовтень 2026» — Сценарій «Закриття — облік з жовтня, місяці до початку обліку не закриваються», крок 5
- `1001` «Не заповнено поле «Організація»; Не заповнено поле «Місяць»» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 10

### closing.month.reopen

Відкриття місяця: скасовує закриття цього і всіх пізніших місяців

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Відкрити закритий місяць: закриття цього і всіх пізніших місяців буде скасовано; журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `reason` | string |  | Причина відкриття місяця року з поданою фінзвітністю | `["trim","string",{"max_length":1000}]` |

Результат: об'єкт.
 Поля: `reopened`, `lockDate`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Виправлення ціни надходження в закритому місяці — перерахунок ФІФО і перезакриття», крок 7):

```json
{"org":"$org","period":"2026-01"}
→ {"reopened":["2026-01","2026-02"],"lockDate":"2025-12-31"}
```

Помилки з випадків:

- `1006` «Березень 2026 не закрито: відкривати нічого» — Сценарій «Послідовне закриття місяців, дата заборони змін, відкриття і перезакриття», крок 12
- `1001` «Фінансову звітність за 2025 рік подано: рік умовно закрито. Помилку минулого року виправте в поточному періоді — бухгалтерською довідкою («Ручна операція») через рахунок 44 «Нерозподілені прибутки (не…» — Сценарій «Рік з поданою фінзвітністю — виправлення поточним періодом через 44; відкрити місяць чи перенести дату заборони в той рік — лише з причиною в журналі», крок 17

### closing.plan.get

План закриття

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `goal` | CLOSE \| REOPEN |  | Мета плану | `[{"default":"CLOSE"},{"one_of":["CLOSE","REOPEN"]}]` |

Результат: об'єкт.
 Поля: `org`, `period`, `goal`, `steps`, `feasible`, `blocked`, `label`, `text`, `code`, `progress`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «План закриття через межу року; «Закрити рік» вимкнено, поки останній закритий місяць потребує перезакриття», крок 2):

```json
{"org":"$org","period":"2026-02"}
→ {"org":"$org","period":"2026-02","goal":"CLOSE","steps":[{"kind":"CLOSE","period":"2025-12","label":"Закрити грудень 2025"},{"kind":"CLOSE","period":"2026-01","label":"Закрити січень 2026"},{"kind":"CLOSE","period":"2026-02","label":"Закрити лютий 2026"}],"feasible":true,"label":"Закрити 3 місяці","text":"Місяці закриваються послідовно, по одному: грудень 2025 – лютий 2026. Якщо закрити якийсь місяць не вдасться, план зупиниться на ньому. Зупинити план можна й після будь-якого місяця: закриті місяці лишаться закритими.","code":"CLOSE:2026-02;C2025-12;C2026-01;C2026-02"}
```

### closing.plan.step

Наступний крок плану закриття місяця

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Виконати крок плану закриття: відкриття чи закриття місяця з датою заборони змін; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_MONTH_CLOSING` (`x-hold`); журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `code` | string | так | План | `["required","trim","string",{"max_length":4000}]` |
| `goal` | CLOSE \| REOPEN |  | Мета плану | `[{"default":"CLOSE"},{"one_of":["CLOSE","REOPEN"]}]` |
| `lock` | boolean |  | Встановити дату заборони змін | `[{"default":true},"boolean"]` |
| `reason` | string |  | Причина відкриття місяця року з поданою фінзвітністю | `["trim","string",{"max_length":1000}]` |

Результат: об'єкт.
 Поля: `org`, `period`, `step`, `month`, `reopened`, `done`, `total`, `next`, `code`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «План закриття грудня — січень–листопад потребують перезакриття, сервер відкриває лютий, перезакриває січень і закриває 11 місяців», крок 31):

```json
{"org":"$org","period":"2026-12","code":"CLOSE:2026-12;C2026-12"}
→ {"org":"$org","period":"2026-12","step":{"kind":"CLOSE","period":"2026-12","label":"Закрити грудень 2026"},"month":{"org":"$org","period":"2026-12","label":"Грудень 2026","closed":true,"status":"CLOSED","docId":"$month_closing:ЗМ-000012:2026-12-31","lockDate":"2026-12-31","error":null,"notices":[]},"done":13,"total":13}
```

Помилки з випадків:

- `1006` «План змінився, поки його показували: тепер — «Перезакрити січень і закрити 11 місяців». Перегляньте план ще раз» — Сценарій «План закриття грудня — січень–листопад потребують перезакриття, сервер відкриває лютий, перезакриває січень і закриває 11 місяців», крок 18
- `1001` «Фінансову звітність за 2025 рік подано: рік умовно закрито. Помилку минулого року виправте в поточному періоді — бухгалтерською довідкою («Ручна операція») через рахунок 44 «Нерозподілені прибутки (не…» — Сценарій «План відкриття місяця року з поданою фінзвітністю — причина бухгалтера обов'язкова, план її не підставляє», крок 18

### closing.trial.step

Пробне перезакриття закритого місяця

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `org`, `did`, `period`, `causes`, `program`, `more`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Картка організації — найменування англійською й кількість працівників 5 → 40 не змінюють закритих місяців, «Є наймані працівники» — змінює», крок 8):

```json
{"org":"$org"}
→ {"org":"$org","did":"KEPT","period":"2026-01","causes":[],"program":false,"more":true}
```

### closing.year.close

Закриття року: незакриті місяці й контрольні перевірки

> Довга операція: місяць за кроком, кожен — окрема транзакція, потім перевірки року. Поки вона йде, місяці року зарезервовано: закрити чи відкрити їх або змінити дату заборони іншим не можна; проведення документів не блокується. Перед кожним кроком програма наново перевіряє права й порядок місяців: якщо його порушено (документ заднім числом, відкритий місяць), задача зупиняється з причиною, а вже закриті місяці лишаються закритими. Стан — job.get.

вид `JOB`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Закрити рік: списання сальдо рахунку 79 на рахунок 44 і дата заборони змін на кінець року; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_MONTH_CLOSING` (`x-hold`); журнал `AUTO`/`CLOSING`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","integer"]` |
| `lock` | boolean |  | Встановити дату заборони змін | `[{"default":true},"boolean"]` |

Результат: об'єкт.
 Поля: `org`, `year`, `closed`, `months`, `checks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Закриття року — реформація балансу, баланс 1-м і звіт 2-м», крок 21):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"closed":true,"months":[{"org":"$org","period":"2026-01","label":"Січень 2026","closed":true,"status":"CLOSED","docId":"$month_closing:ЗМ-000001:2026-01-31","lockDate":"2026-01-31","error":null,"notices":[]},{"org":"$org","period":"2026-02","label":"Лютий 2026","closed":true,"status":"CLOSED","docId":"$month_closing:ЗМ-000002:2026-02-28","lockDate":"2026-02-28","error":null,"notices":[]},{"org":"$org","period":"2026-03","label":"Березень 2026","closed":true,"status":"CLOSED","docId":"$month_closing:ЗМ-000003:2026-03-31","lockDate":"2026-03-31","error":null,"notices":[…
```

Помилки з випадків:

- `1006` «Місяці закриваються послідовно: спершу закрийте січень 2027» — Сценарій «Закриття року — з місяця після останнього закритого, облік не з січня, наступний рік лише після попереднього», крок 5
- `1001` «Рік 1990 поза допустимим діапазоном 2000–2100» — Сценарій «Закриття двох організацій незалежне; помилки параметрів методів закриття», крок 11

### costs.mapping.list

Відповідність витрат класу 8: рядки на дату чи всі зміни

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `org`, `date`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 1):

```json
{"org":"$org","date":"2026-02-15"}
→ {"org":"$org","date":"2026-02-15","rows":[]}
```

### costs.mapping.set

Рядок відповідності витрат класу 8 з дати

> Ключ рядка — стаття витрат (або її група) і підрозділ; хоча б одне з двох обов'язкове. Значення — адреса витрат: рахунок без субрахунків під 23 або 91–94 (Інструкція № 291, клас 8) і аналітика, яку організація веде на ньому на дату (закриття ставить її на сторону рахунку витрат). Запис того самого ключа й дати замінює попередній, запис з пізнішої дати — зміна з дати; запис без адреси завершує рядок з його дати. Місяці до дати лишаються закритими зі своїми рядками; дата в закритому періоді — 1002.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `expenseItem` | `Id` |  | Стаття витрат | `"uuid"` |
| `division` | `Id` |  | Підрозділ (центр витрат) | `"uuid"` |
| `expense` | об'єкт |  | Адреса витрат | `{"nested_object":{"account":["required","account"],"analytics":"analytics"}}` |

Результат: об'єкт.
 Поля: `expenseItem`, `division`, `expense`, `validFrom`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 6):

```json
{"org":"$org","validFrom":"2026-04-01","division":"$shop"}
→ {"division":"$shop","validFrom":"2026-04-01"}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 13
- `1002` «Період закрито: дата заборони змін 31.01.2026. Документи з датою 15.01.2026 змінювати не можна» — Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 15
- `1001` «Рахунок 94 має субрахунки: укажіть субрахунок» — Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 12

### doc.basedOnOption.list

Пункти «Ввести на підставі» документа з доступністю і причиною

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: [`BasedOnOption`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Права в документах і довідниках — меню, журнал, дії з причиною, «на підставі», пов'язані, вибір у полі», крок 20):

```json
{"id":"$march"}
→ []
```

### doc.copy

Копія документа (незбережена чернетка)

> Документ не зберігається: записати — doc.save {doc}, записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Стан екземпляра (fieldStates, availableActions) у кожній відповіді з документом чи елементом довідника», крок 7):

```json
{"id":"$op","date":"2026-03-12"}
→ {"id":"$id5","type":"manual_operation","org":"$org","number":"","date":"2026-03-12","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"Оренда за березень","header":{},"tables":{"entries":[{"dr":"92","cr":"685","crSub1":"$landlord","amount":"1000.00","dr$":"Адміністративні витрати","cr$":"Розрахунки з іншими кредиторами","crSub1$":"ТОВ «Орендодавець»"}]},"totals":{"amount":"1000.00","total":"1000.00"},"parties":[],"typeLabel":"Ручна операція","org$":"ТОВ «Тестова організація»","availableActions":[{"id":"create","enabled":true},{"id":"copy","enabled":false,"reaso…
```

Помилки з випадків:

- `1006` «Документ «Закриття місяця» є службовим і змінюється лише своїм модулем» — Сценарій «Доступні дії — службовий документ, команда форми, довідник, інший користувач», крок 3
- `1001` «Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)» — Сценарій «Копія документа датується робочою датою, а без неї — як новий документ», крок 6

### doc.get

Документ

вид `QUERY`; ефект `NONE`; швидкість `FAST_OR_COMPUTES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 4):

```json
{"id":"$draft"}
→ {"id":"$draft","type":"trade.sales_invoice","org":"$org","number":"РН-000001","date":"2026-03-10","seq":1,"status":"DRAFT","deletionMark":false,"version":1,"basedOn":null,"comment":"","header":{"derivedValues":{"warehouse":"$wh","vatMode":"INCLUDED"},"warehouse":"$wh","vatMode":"INCLUDED","orgVatPayer":true,"exportSale":false,"warehouse$":"Основний склад","vatMode$":"Ціни включають ПДВ","counterparty$role":"BUYER","counterparty$role$":"Покупець"},"tables":{"goods":[{"item":"$sugar","qty":"1.000","price":"120.0000","derivedValues":{"vatRate":"20"},"vatRate":"20","amount":"120.00","vat":"20.00",…
```

Помилки з випадків:

- `-32602` «Некоректні параметри: параметри мають бути об'єктом з іменованими полями» — Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 10
- `1001` «Поле «Документ»: некоректний ідентифікатор» — Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 20

### doc.list

Журнал документів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` |  | Організація | `"uuid"` |
| `types` | [string] |  | Типи документів | `{"list_of":["required","string"]}` |
| `ids` | [`Id`] |  |  | `{"list_of":["required","uuid"]}` |
| `from` | `Date` |  | Початок періоду | `"date"` |
| `to` | `Date` |  | Кінець періоду | `"date"` |
| `status` | DRAFT \| POSTED |  | Стан | `{"one_of":["DRAFT","POSTED"]}` |
| `search` | string |  | Рядок пошуку | `["string",{"max_length":200}]` |
| `counterparty` | `Id` |  | Контрагент | `"uuid"` |
| `party` | `Id` |  | Сторона документа | `"uuid"` |
| `partyRole` | string |  | Роль сторони | `"string"` |
| `where` | `KeyConditions` |  | Відбір за ключами пошуку | `"object"` |
| `choice` | `ChoiceContext` |  | Параметри вибору | `"object"` |
| `choiceAll` | boolean |  | Показати всі | `"boolean"` |
| `orderBy` | DATE \| NUMBER \| TYPE \| COUNTERPARTY \| TOTAL \| STATUS \| COMMENT \| AUTHOR, … |  | Сортування | `{"one_of":["DATE","NUMBER","TYPE","COUNTERPARTY","TOTAL","STATUS","COMMENT","AUT…` |
| `ascending` | boolean |  | За зростанням дати | `"boolean"` |
| `includeDeleted` | boolean |  | Показувати позначені на вилучення | `"boolean"` |
| `actions` | boolean |  | Команди рядків журналу | `"boolean"` |
| `sums` | boolean |  | Підсумки за видом, станом і валютою | `"boolean"` |
| `limit` | integer |  | Кількість рядків | `"integer"` |
| `offset` | integer |  | Зсув | `"integer"` |
| `after` | string |  |  | `["string",{"max_length":40}]` |

Результат: об'єкт.
 Поля: `items`, `total`, `totalExact`, `next`, `sums`, `damagedSkipped`, `applied`, `relaxed`, `availableActions`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 22):

```json
{"org":"$org","types":["trade.sales_invoice"],"from":"2026-01-01","to":"2026-01-31","limit":1}
→ {"items":[{"id":"$trade.sales_invoice:РН-000002:2026-01-20","type":"trade.sales_invoice","typeLabel":"Реалізація товарів і послуг","org":"$org","number":"РН-000002","date":"2026-01-20","status":"POSTED","deletionMark":false,"total":"6000.00","comment":"","basedOn":null,"counterparty":"$counterparty:00002","counterparty$":"ФОП Коваленко Ірина Василівна","counterparty$role":"BUYER","counterparty$role$":"Покупець","createdBy":{"id":"$user:Система","name":"Система"},"createdAt":"2027-01-15T10:00:00Z","updatedBy":{"id":"$user:Система","name":"Система"},"updatedAt":"2027-01-15T10:00:00Z","availableA…
```

Помилки з випадків:

- `-32602` «Некоректні параметри: параметри мають бути об'єктом з іменованими полями» — Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 22
- `1007` «Користувача «Олег Петренко» вимкнено. Зверніться до колеги, щоб увімкнути його» — Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 6
- `1001` «За полем «counterparty) OR (1» відбір недоступний: поле не індексоване» — Сценарій «Вибір договору в надходженні — лише договори закупівлі обраного постачальника», крок 11

### doc.markDeleted

Позначка на вилучення документа

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Позначити документ на вилучення (у проведеного документа спершу скасовується проведення); журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `mark` | boolean | так | Позначка на вилучення | `["required","boolean"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `INSUFFICIENT_STOCK` | 1003 | Бракує залишку (data.shortages): перевірте надходження й дати |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Переміщення — чернетка без складів, друк оцінки і друк після зміни собівартості заднім числом», крок 8):

```json
{"id":"$empty","mark":true}
→ {"id":"$empty","type":"inventory.stock_transfer","org":"$org","number":"ПМ-000001","date":"2026-03-10","seq":3,"status":"DRAFT","deletionMark":true,"version":2,"basedOn":null,"comment":"","header":{"warehouseFrom":null,"warehouseTo":null},"tables":{"goods":[{"item":"$sugar","qty":"1.000","item$":"Цукор білий"}]},"totals":{"total":"0.00"},"parties":[],"typeLabel":"Переміщення товарів","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Система","name":"Система"},"availableActions":[{"id":"create","enabled":true},{"id":"copy","enabled":…
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 28.02.2026. Документи з датою 10.02.2026 змінювати не можна» — Сценарій «Дата заборони змін — проведення, скасування, вилучення, зміна, перенесення, перепроведення», крок 7
- `1006` «Уточнюючий розрахунок УР-000001 уже вивантажено у файл 26500012345678J0217026300000000111120262650.xml: для нового виправлення складіть новий уточнюючий розрахунок» — Сценарій «Вивантажений уточнюючий розрахунок не позначається на вилучення і не скасовується; невивантажений — можна», крок 9
- `1001` «Поле «Позначка на вилучення»: очікується так/ні (true або false)» — Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 21

Усі приклади: `engine/docs/api/examples/doc.markDeleted.json`.

### doc.movements.get

Проводки й рухи регістрів документа

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `gl`, `glTotal`, `registers`, `authors`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Проводки документа — підсумок суми, кількості й валютної суми від сервера», крок 4):

```json
{"id":"$rent"}
→ {"gl":[{"lineNo":1,"source":"primary","sourceLabel":"Документ","date":"2026-03-31","dr":"92","dr$":"Адміністративні витрати","drSub":[],"drSub$":[],"cr":"685","cr$":"Розрахунки з іншими кредиторами","crSub":["$landlord"],"crSub$":["ТОВ «Орендодавець»"],"amount":"300.00","content":""}],"glTotal":{"amount":"300.00"},"registers":[],"authors":[{"code":"engine","label":"Ядро","version":"0.24.1"}]}
```

### doc.new

Нова незбережена чернетка (типова або на підставі)

> Документ не зберігається: записати — doc.save {doc}, записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `type` | string | так | Вид документа | `["required","string"]` |
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `basedOn` | `Id` |  | Документ-підстава | `"uuid"` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Демо-шаблон 2026 — фінзвітність малого підприємства за еталоном», крок 3):

```json
{"type":"manual_operation","org":"$org","date":"2026-12-31"}
→ {"id":"$id4","type":"manual_operation","org":"$org","number":"","date":"2026-12-31","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{},"tables":{"entries":[]},"totals":{"amount":"0.00","total":"0.00"},"parties":[],"typeLabel":"Ручна операція","org$":"ТОВ «Приклад Трейд»","availableActions":[{"id":"create","enabled":true},{"id":"copy","enabled":false,"reason":"Документ ще не записано"},{"id":"edit","enabled":false,"reason":"Період закрито: дата заборони змін 31.12.2026. Документи з датою 31.12.2026 змінювати не можна"}],"fieldStates":{"number":{"re…
```

Помилки з випадків:

- `1006` «Документ «Реалізація товарів і послуг РН-000001 від 10.02.2026» не збільшує першу подію з ПДВ за договором «Договір продажу №1»: її вже покрито попередніми відвантаженнями або оплатами, податкова накл…» — Сценарій «Реалізація з передоплатою — перша подія, ПН, ЄРПН і декларація з ПДВ», крок 6
- `1001` «Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)» — Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 9
- `1010` «Збережене значення пошкоджено — виправте поле й запишіть. Поле «Договір»: некоректний ідентифікатор «ЗЛАМАНО»; Товари, рядок 1: поле «contract»: Некоректний ідентифікатор «ЗЛАМАНО»; Товари, рядок 1: п…» — Сценарій «Пошкоджений «Договір» у збереженій реалізації — журнал показує рядок з позначкою, форма відкривається, проведення, друк і «на підставі» відмовляють з назвою поля», крок 10

Усі приклади: `engine/docs/api/examples/doc.new.json`.

### doc.number.set

Новий внутрішній № документа

> Номер унікальний у межах виду документа, організації й року. Проведений документ перепроводиться; зміну записує журнал змін як нову версію.

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Змінити внутрішній № документа (зміну буде записано в журнал змін); журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `number` | string | так | Внутрішній № | `["trim","required","string",{"max_length":40}]` |
| `expectedVersion` | integer | так | Версія у формі | `["required","positive_integer"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `INSUFFICIENT_STOCK` | 1003 | Бракує залишку (data.shortages): перевірте надходження й дати |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Змінити номер — касові ордери за номерами журналу КО-3, перевірка унікальності, запис у журнал змін», крок 9):

```json
{"id":"$late","number":"ПКО-000003","expectedVersion":1}
→ {"id":"$late","type":"cash.receipt","org":"$org","number":"ПКО-000003","date":"2026-03-04","seq":3,"status":"POSTED","deletionMark":false,"version":2,"basedOn":null,"comment":"","header":{"operation":"OTHER","cashDesk":"$desk","vatRate":"20","derivedValues":{"vatRate":"20"},"foreignHolder":false,"amountUah":"500.00","amount":"500.00","corrAccount":"719","cashDesk$":"Основна каса","operation$":"Інше надходження","vatRate$":"20%","corrAccount$":"Інші доходи від операційної діяльності","counterparty$role":null,"counterparty$role$":null,"employee$role":null,"employee$role$":null},"tables":{},"tota…
```

Помилки з випадків:

- `1004` «Документ $id4 не знайдено» — Сценарій «Змінити номер — касові ордери за номерами журналу КО-3, перевірка унікальності, запис у журнал змін», крок 7
- `1002` «Період закрито: дата заборони змін 31.03.2026. Документи з датою 04.03.2026 змінювати не можна» — Сценарій «Змінити номер — касові ордери за номерами журналу КО-3, перевірка унікальності, запис у журнал змін», крок 16
- `1001` «Документ уже має номер «ПКО-000002»» — Сценарій «Змінити номер — касові ордери за номерами журналу КО-3, перевірка унікальності, запис у журнал змін», крок 5

Усі приклади: `engine/docs/api/examples/doc.number.set.json`.

### doc.post

Проведення (перепроведення) документа

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; пробний запуск (`dryRun: true`) — і токену агента лише для читання (`x-dryRun: READ`); журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `INSUFFICIENT_STOCK` | 1003 | Бракує залишку (data.shortages): перевірте надходження й дати |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Переміщення — чернетка без складів, друк оцінки і друк після зміни собівартості заднім числом», крок 6):

```json
{"id":"$t"}
→ {"id":"$t","type":"inventory.stock_transfer","org":"$org","number":"ПМ-000002","date":"2026-03-10","seq":4,"status":"POSTED","deletionMark":false,"version":2,"basedOn":null,"comment":"","header":{"warehouseFrom":"$wh","warehouseTo":"$wh2","warehouseFrom$":"Основний склад","warehouseTo$":"Склад №2"},"tables":{"goods":[{"item":"$sugar","qty":"120.000","amount":"4900.00","item$":"Цукор білий"}]},"totals":{"total":"4900.00"},"parties":[],"typeLabel":"Переміщення товарів","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Система","name":…
```

Помилки з випадків:

- `1004` «Документ $id6 не знайдено» — Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 7
- `1006` «Курс валюти USD на 12.01.2026 не встановлено» — Сценарій «МД без курсу на дату — без тихого нуля; застарілий курс — останній відомий з попередженням», крок 2
- `1002` «Період закрито: дата заборони змін 28.02.2026. Документи з датою 10.02.2026 змінювати не можна» — Сценарій «Дата заборони змін — проведення, скасування, вилучення, зміна, перенесення, перепроведення», крок 6

Усі приклади: `engine/docs/api/examples/doc.post.json`.

### doc.recalculate

Перерахунок сум документа без збереження (зі зв'язками змінених полів)

> Документ не зберігається: записати — doc.save {doc}, записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `changed` | [string] |  | Змінені поля | `{"list_of":"string"}` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Переведення: «Діє з» іде за датою наказу (17.11.2026), вибір працівника підставляє чинні умови (Менеджер, 18 000,00, 1 ставка); набране не замінюється», крок 11):

```json
{"changed":["date"],"doc":{"type":"hr.salary_change","org":"$org","date":"2026-11-25","header":{"effectiveDate":"2026-11-14","derivedValues":{"effectiveDate":"2026-11-14"}}}}
→ {"id":"$id10","type":"hr.salary_change","org":"$org","number":"","date":"2026-11-25","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"effectiveDate":"2026-11-25","derivedValues":{"effectiveDate":"2026-11-25"},"indexationRaise":false},"tables":{"rows":[]},"totals":{"total":"0.00"},"parties":[],"typeLabel":"Зміна окладів","org$":"ТОВ «Тестова організація»","availableActions":[{"id":"create","enabled":true},{"id":"copy","enabled":false,"reason":"Документ ще не записано"},{"id":"edit","enabled":true}],"fieldStates":{"number":{"readOnly":true}}}
```

Помилки з випадків:

- `1001` «Товари, рядок 2: поле «Номенклатура»: некоректне посилання» — Сценарій «Документ — правила полів з метаданих разом з помилками рушія», крок 3

### doc.repost

Перепроведення документів за період

> Довга операція: документи перепроводяться частинами в хронологічному порядку, кожна частина — окрема транзакція в межах бюджету кроку; між частинами інші люди бази працюють. Місяці періоду на час перепроведення зарезервовано: закрити чи відкрити їх іншим не можна. Стан — job.get.

вид `JOB`; ефект `LEDGER`; квитанція `RECORD`; тримає записувача бази за класом `STEP` (`x-hold`); журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |

Результат: об'єкт.
 Поля: `reposted`, `errors`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Похідний від об'єкта витрат «Напрям» — з відомості на дату документа, зберігається в документі», крок 19):

```json
{"org":"$org","from":"2026-01-01","to":"2026-01-31"}
→ {"reposted":2,"errors":[]}
```

### doc.save

Запис документа

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; пробний запуск (`dryRun: true`) — і токену агента лише для читання (`x-dryRun: READ`); журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `post` | boolean |  | Провести | `"boolean"` |
| `timeSeq` | integer |  | Позиція в хронології | `"integer"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `INSUFFICIENT_STOCK` | 1003 | Бракує залишку (data.shortages): перевірте надходження й дати |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Основний засіб — введення в експлуатацію і щомісячна амортизація при закритті», крок 2):

```json
{"doc":{"id":"$commissioning","type":"assets.commissioning","org":"$org","number":"","date":"2026-01-20","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"responsible$role":"MATERIALLY_RESPONSIBLE","responsible$role$":"Матеріально відповідальна особа"},"tables":{"assets":[{"asset":"$laptop"}]},"totals":{"total":"0.00"},"parties":[],"typeLabel":"Введен…
→ {"id":"$commissioning","type":"assets.commissioning","org":"$org","number":"ВЕ-000001","date":"2026-01-20","seq":3,"status":"POSTED","deletionMark":false,"version":1,"basedOn":null,"comment":"","header":{"responsible$role":"MATERIALLY_RESPONSIBLE","responsible$role$":"Матеріально відповідальна особа"},"tables":{"assets":[{"asset":"$laptop","cost":"36000.00","asset$":"Ноутбук бухгалтера"}]},"totals":{"total":"36000.00"},"parties":[],"typeLabel":"Введення в експлуатацію необоротних активів","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"…
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.12.2026. Документи з датою 31.12.2026 змінювати не можна» — Сценарій «Демо-шаблон 2026 — фінзвітність малого підприємства за еталоном», крок 3
- `1003` «Недостатньо залишку (Товари на складах): Склад: Основний склад; Номенклатура: Цукор — Кількість після документа: -1» — Сценарій «Закупівля двох партій і реалізація із собівартістю за ФІФО», крок 5
- `1001` «Не заповнено поле «Покупець»; Товари, рядок 1: кількість має бути більшою за нуль» — Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 1

Усі приклади: `engine/docs/api/examples/doc.save.json`.

### doc.unpost

Скасування проведення

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; **спитайте людину**: Скасувати проведення документа: його проводки й рухи регістрів буде видалено; журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `INSUFFICIENT_STOCK` | 1003 | Бракує залишку (data.shortages): перевірте надходження й дати |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Скасування переміщення після списання на складі-отримувачі», крок 8):

```json
{"id":"$t"}
→ {"id":"$t","type":"inventory.stock_transfer","org":"$org","number":"ПМ-000001","date":"2026-01-10","seq":2,"status":"DRAFT","deletionMark":false,"version":2,"basedOn":null,"comment":"","header":{"warehouseFrom":"$wh","warehouseTo":"$wh2","warehouseFrom$":"Основний склад","warehouseTo$":"Склад №2"},"tables":{"goods":[{"item":"$oil","qty":"6.000","amount":"60.00","item$":"Олія соняшникова"}]},"totals":{"total":"60.00"},"parties":[],"typeLabel":"Переміщення товарів","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Система","name":"Сис…
```

Помилки з випадків:

- `1006` «Податкову накладну ПН-000001 зареєстровано в ЄРПН 05.02.2026: скасувати проведення або позначити документ на вилучення не можна. Для виправлення складіть розрахунок коригування.» — Сценарій «Реалізація з передоплатою — перша подія, ПН, ЄРПН і декларація з ПДВ», крок 10
- `1002` «Період закрито: дата заборони змін 28.02.2026. Документи з датою 15.01.2026 змінювати не можна» — Сценарій «Скасування проведення переведення і ліквідації — об'єкт знову в експлуатації і амортизується кроком закриття», крок 5
- `1001` «Дію трудового договору за цим наказом достроково відновлено наказом ВТ-000001 від 03.11.2026: спершу скасуйте проведення наказу про відновлення» — Сценарій «Дострокове відновлення дії трудового договору: призупинення 01.10–29.12.2026, повідомлення 03.11, вихід 17.11 — листопад 7 142,86 (10 з 21 дня), ЄСВ 1 902,34; повідомлення пізніше ніж за 14 днів — помилка; у відомостях для ПФУ «Поновлення» 17.11.2026», крок 7

Усі приклади: `engine/docs/api/examples/doc.unpost.json`.

### doc.version.diff

Порівняння двох версій документа або версії з незаписаною формою

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `from` | integer | так | Версія «було» | `["required","positive_integer"]` |
| `to` | integer |  | Версія «стало» | `"positive_integer"` |
| `doc` | `DocumentDraft` |  | Незаписана форма | `"object"` |

Результат: об'єкт.
 Поля: `entity`, `id`, `type`, `from`, `to`, `status`, `deletionMark`, `fields`, `tables`, `totals`, `unchanged`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Перепроведення без змін — версія з позначкою «вміст не змінено»», крок 4):

```json
{"id":"$op","from":1,"to":2}
→ {"entity":"DOCUMENT","id":"$op","type":"manual_operation","from":{"version":1,"user":{"id":"$user:Система","name":"Система"},"changedAt":"2026-03-31T10:00:00Z","action":"POST"},"to":{"version":2,"user":{"id":"$user:Система","name":"Система"},"changedAt":"2026-03-31T10:00:00Z","action":"POST"},"status":null,"deletionMark":null,"fields":[],"tables":[],"totals":[],"unchanged":true}
```

### doc.version.get

Знімок документа певної версії з автором

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `version` | integer | так | Версія | `["required","integer"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Друку старої версії документа немає — друк з номером версії відхилено, хоча знімок старої версії є», крок 3):

```json
{"id":"$op","version":1}
→ {"id":"$op","type":"manual_operation","org":"$org","number":"РО-000001","date":"2026-03-10","seq":1,"status":"POSTED","deletionMark":false,"version":1,"basedOn":null,"comment":"Оренда березня","header":{},"tables":{"entries":[{"dr":"92","cr":"685","crSub1":"$landlord","amount":"1000.00","dr$":"Адміністративні витрати","cr$":"Розрахунки з іншими кредиторами","crSub1$":"ТОВ «Орендодавець»"}]},"totals":{"amount":"1000.00","total":"1000.00"},"parties":[],"typeLabel":"Ручна операція","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:Сист…
```

### doc.version.list

Історія версій документа: автор, час, дія і що змінилося

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: [`DocVersionRow`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Перенесення з BAS — повторний імпорт тих самих файлів без змін», крок 6):

```json
{"id":"$opening_balance:ВЗ-000001:2025-12-31"}
→ [{"version":1,"action":"POST","actionLabel":"Проведено","status":"POSTED","changedAt":"2026-01-15T10:00:00Z","user":{"id":"$user:Система","name":"Система"},"contentChanged":true,"module":{"code":"engine","label":"Ядро","version":"0.24.1"}}]
```

### doc.version.restore

Відновлення вмісту попередньої версії документа як нової версії

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`DOCUMENT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `version` | integer | так | Версія | `["required","positive_integer"]` |
| `expectedVersion` | integer | так | Версія у формі | `["required","positive_integer"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Стан екземпляра (fieldStates, availableActions) у кожній відповіді з документом чи елементом довідника», крок 8):

```json
{"id":"$op","version":1,"expectedVersion":5}
→ {"id":"$op","type":"manual_operation","org":"$org","number":"РО-000001","date":"2026-03-10","seq":1,"status":"DRAFT","deletionMark":false,"version":6,"basedOn":null,"comment":"Оренда за березень","header":{},"tables":{"entries":[{"dr":"92","cr":"685","crSub1":"$landlord","amount":"1000.00","dr$":"Адміністративні витрати","cr$":"Розрахунки з іншими кредиторами","crSub1$":"ТОВ «Орендодавець»"}]},"totals":{"amount":"1000.00","total":"1000.00"},"parties":[],"typeLabel":"Ручна операція","org$":"ТОВ «Тестова організація»","createdBy":{"id":"$user:Система","name":"Система"},"updatedBy":{"id":"$user:С…
```

Помилки з випадків:

- `1006` «Ця версія вже поточна» — Сценарій «Відновлення версії — поточна версія, позначений документ, застаріла форма, немає версії», крок 3
- `1004` «Версію 9 не знайдено» — Сценарій «Відновлення версії — поточна версія, позначений документ, застаріла форма, немає версії», крок 5
- `1002` «Період закрито: дата заборони змін 31.03.2026. Документи з датою 15.03.2026 змінювати не можна» — Сценарій «Відновлення попередньої версії проведеної реалізації», крок 7

Усі приклади: `engine/docs/api/examples/doc.version.restore.json`.

### integrity.reconciliation.get

Звірка на дату: регістри-дзеркала проти сальдо рахунків

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` | так | На дату | `["required","date"]` |
| `differencesOnly` | boolean |  | Лише розбіжності | `"boolean"` |

Результат: об'єкт.
 Поля: `date`, `registers`, `rows`, `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Звірка регістрів з рахунками на 31.03 — 361 / 631 / 311 / 281 за ключами збігаються з регістрами, різниць немає», крок 3):

```json
{"org":"$org","date":"2026-03-31","differencesOnly":true}
→ {"date":"2026-03-31","registers":["settlements","cash","stock"],"rows":[],"ok":true}
```

Помилки з випадків:

- `1001` «Не заповнено поле «На дату»» — Сценарій «Звірка регістрів з рахунками на 31.03 — 361 / 631 / 311 / 281 за ключами збігаються з регістрами, різниць немає», крок 4

### integrity.repost.start

Пробне перепроведення документів періоду з порівнянням рухів

> Перевірка йде у фоні за місяцями: кожен місяць перепроводиться пробно на збережених даних обліку і нічого не зберігає. Хід і результат — job.get, скасувати — job.cancel. Поки триває місяць, записи колег мають перевагу: місяць повторюється, коли база вільна.

вид `JOB`; ефект `NONE`; квитанція `RECORD`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`); журнал `SKIP`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |

Результат: об'єкт.
 Поля: `ok`, `reposted`, `recorders`, `differences`, `errors`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Журнал рухів, підсумки й чистота проведення — облік торгівлі за березень і квітень узгоджений», крок 11):

```json
{"org":"$org","from":"2026-03-01","to":"2026-03-31"}
→ {"ok":true,"reposted":7,"recorders":8,"differences":[],"errors":[]}
```

Помилки з випадків:

- `1001` «Кінець періоду не може бути раніше за початок» — Сценарій «Журнал рухів, підсумки й чистота проведення — облік торгівлі за березень і квітень узгоджений», крок 13

### integrity.start

Перевірка цілісності обліку: регістри й проводки, сальдо після закриття

> Перевірка цілісності обліку: регістри відповідають проводкам, сальдо після закриття; повторне закриття — без періоду останнього закритого місяця, з періодом кожного закритого місяця періоду. Перевірка йде у фоні частинами: документи — по місяцю кожної організації, останньою частиною — правила стану організацій. Хід і результат — job.get, скасувати — job.cancel. Поки триває частина, записи колег мають перевагу: частина повторюється, коли база вільна.

вид `JOB`; ефект `NONE`; квитанція `RECORD`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`); журнал `SKIP`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` |  | Організація | `"uuid"` |
| `from` | `Date` |  | Початок періоду | `"date"` |
| `to` | `Date` |  | Кінець періоду | `"date"` |

Результат: об'єкт.
 Поля: `ok`, `violations`, `findings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Податковий строк і вартісна межа ОЗ на дату введення: умовні параметри заднім числом — ноутбук 24 < 36 міс., крісла 15 000 > 14 000, принтер 21 000 ≤ 22 000, мінімум групи 4 на 10.02.2026 не задано», крок 3):

```json
{}
→ {"ok":true,"violations":[]}
```

Помилки з випадків:

- `1001` «Кінець періоду не може бути раніше за початок» — Сценарій «Перевірка цілісності обліку — база з документами кількох модулів узгоджена», крок 11

### job.cancel

Скасувати задачу

> Скасувати може той, хто почав задачу, або адміністратор бази (право «Ця база»); агент — лише задачу свого користувача. Виконані кроки лишаються: кожен крок залишає базу коректною (закриті місяці лишаються закритими).

вид `COMMAND`; ефект `DATA`; квитанція `ID`; **спитайте людину**: Скасувати задачу: виконані кроки лишаться, решту не буде виконано; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Задача | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `method`, `title`, `state`, `stateLabel`, `done`, `total`, `reason`, `progress`, `startedBy`, `createdAt`, `updatedAt`, `result`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 6):

```json
{"id":"$id4"}
→ {"id":"$id4","method":"doc.repost","title":"Перепроведення документів за 01.03.2026 – 31.03.2026","state":"DONE","stateLabel":"Завершено","done":1,"total":1,"reason":null,"progress":null,"startedBy":"$user:Система","createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","result":{"reposted":1,"errors":[]}}
```

Помилки з випадків:

- `1004` «Задачу $id4 не знайдено» — Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 7

### job.get

Стан задачі

> Задачу бачить той, хто її почав; задачі інших — лише адміністратор бази (право «Ця база»), для решти чужа задача не знайдена.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Задача | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `method`, `title`, `state`, `stateLabel`, `done`, `total`, `reason`, `progress`, `startedBy`, `createdAt`, `updatedAt`, `result`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 4):

```json
{"id":"$id4"}
→ {"id":"$id4","method":"doc.repost","title":"Перепроведення документів за 01.03.2026 – 31.03.2026","state":"DONE","stateLabel":"Завершено","done":1,"total":1,"reason":null,"progress":null,"startedBy":"$user:Система","createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","result":{"reposted":1,"errors":[]}}
```

Помилки з випадків:

- `1004` «Задачу $id4 не знайдено» — Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 9

### job.list

Довгі операції бази

> Ті, що виконуються, і останні завершені, з поступом: задачі, які почав той, хто питає; адміністратор бази (право «Ця база») бачить задачі всіх.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: [`JobView`].

Приклад (Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 3):

```json
{}
→ [{"id":"$id4","method":"doc.repost","title":"Перепроведення документів за 01.03.2026 – 31.03.2026","state":"DONE","stateLabel":"Завершено","done":1,"total":1,"reason":null,"progress":null,"startedBy":"$user:Система","createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","result":{"reposted":1,"errors":[]}}]
```

### job.step

Наступний крок довгої операції

> Крок виконується від імені того, хто почав задачу: перед ним програма наново перевіряє його право, збірку й умови кроку; курсор і стан записуються в тій самій транзакції. Задача, що не виконується, повертається як є.

вид `COMMAND`; ефект `LEDGER`; квитанція `ID`; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_MONTH_CLOSING` (`x-hold`); журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Задача | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `method`, `title`, `state`, `stateLabel`, `done`, `total`, `reason`, `progress`, `startedBy`, `createdAt`, `updatedAt`, `result`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 5):

```json
{"id":"$id4"}
→ {"id":"$id4","method":"doc.repost","title":"Перепроведення документів за 01.03.2026 – 31.03.2026","state":"DONE","stateLabel":"Завершено","done":1,"total":1,"reason":null,"progress":null,"startedBy":"$user:Система","createdAt":"2026-03-31T10:00:00Z","updatedAt":"2026-03-31T10:00:00Z","result":{"reposted":1,"errors":[]}}
```

Помилки з випадків:

- `1004` «Задачу $id4 не знайдено» — Сценарій «Довга операція — задача перепроведення, її стан, крок і скасування», крок 8

### ledger.query.run

Читання книги за планом запиту

> Проводки (ENTRIES) або сторони проводок (SIDES: acc, corr, s1–s3, c1–c3, co — об'єкт витрат сторони, cco — кореспондентної, kind — вид проводки, dr, cr, qdr, qcr, cdr, ccr) організації за період: відбір, групування й суми — той самий план і той самий виконавець, що в конструктора звітів. Аналітика — за кодом виду ({"analytic": "division"}): аналітика рахунку, об'єкт витрат або значення аналітики проводки; на рахунках розрахунків і запасів — похідне значення на кінець періоду. Значення аналітики й об'єкта витрат — {id, name}; назва — лише з правом читання довідника значення. Внутрішні обороти розподілу — kind = ALLOCATION.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `relation` | SIDES \| ENTRIES | так | Що читати | `["required",{"one_of":["SIDES","ENTRIES"]}]` |
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |
| `measures` | [об'єкт] | так | Показники | `["required",{"list_of_objects":{"sum":"string","count":"boolean"}}]` |
| `filter` | [об'єкт] |  | Відбір | `{"list_of_objects":{"col":"string","analytic":"analytic_type_code","side":{"one_…` |
| `groupBy` | [об'єкт] |  | Групування | `{"list_of_objects":{"col":"string","analytic":"analytic_type_code","side":{"one_…` |
| `limit` | integer |  | Найбільше рядків | `["positive_integer",{"max_number":10000}]` |

Результат: об'єкт.
 Поля: `columns`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Похідна аналітика у звітах — від об'єкта витрат з проводки, від договору — з відомості на кінцеву дату звіту», крок 28):

```json
{"relation":"SIDES","org":"$org","from":"2026-01-01","to":"2026-02-28","filter":[{"col":"acc","op":"EQ","values":["361"]}],"groupBy":[{"analytic":"user.t3"}],"measures":[{"sum":"dr"}]}
→ {"columns":["user.t3","dr"],"rows":[[null,"10000.00"]]}
```

Помилки з випадків:

- `1006` «Понад 1 рядків: звузьте відбір або групування» — Сценарій «Похідна аналітика у звітах — від об'єкта витрат з проводки, від договору — з відомості на кінцеву дату звіту», крок 23

### links.get

Дерево

> roots — предки з деревами; more — решта групи (links.group.list).

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `roots`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 23):

```json
{"id":"$trade.sales_invoice:РН-000002:2026-01-20"}
→ {"roots":[{"id":"$trade.sales_invoice:РН-000002:2026-01-20","type":"trade.sales_invoice","typeLabel":"Реалізація товарів і послуг","number":"РН-000002","date":"2026-01-20","status":"POSTED","deletionMark":false,"total":"6000.00","counterparty":"$counterparty:00002","counterparty$":"ФОП Коваленко Ірина Василівна","current":true,"link":null,"children":[{"id":"$vat.tax_invoice:ПН-000002:2026-01-20","type":"vat.tax_invoice","typeLabel":"Податкова накладна","number":"ПН-000002","date":"2026-01-20","status":"POSTED","deletionMark":false,"total":"6000.00","counterparty":"$counterparty:00002","counter…
```

### links.group.list

Решта

> До 20 наступних документів групи.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Документ | `["required","uuid"]` |
| `node` | `Id` | так | Вузол | `["required","uuid"]` |
| `offset` | integer | так | Зсув | `["required","integer",{"min_number":0}]` |
| `kind` | CORRECTS \| RETURNS \| PAYS \| CONSOLIDATES \| TAX_DOCUMENT \| EXECUTES \| CONTINUES \| SOURCE, … |  | Вид зв'язку | `["trim",{"one_of":["CORRECTS","RETURNS","PAYS","CONSOLIDATES","TAX_DOCUMENT","EX…` |
| `settlement` | boolean |  | За розрахунками | `"boolean"` |

Результат: об'єкт.
 Поля: `children`, `more`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Пов'язані документи — 25 оплат рахунку: 20 у групі й «ще 5», догрузка решти», крок 28):

```json
{"id":"$inv","node":"$inv","kind":"PAYS","offset":20}
→ {"children":[{"id":"$p21","type":"cash.bank_receipt","typeLabel":"Надходження на банківський рахунок","number":"НР-000021","date":"2026-03-21","status":"POSTED","deletionMark":false,"total":"10.00","counterparty":"$buyer","counterparty$":"ТОВ «Альфа-Маркет»","current":false,"link":{"kind":"PAYS","field":"invoice","fieldLabel":"Рахунок на оплату","also":[]},"children":[]},{"id":"$cash.bank_receipt:НР-000022:2026-03-22","type":"cash.bank_receipt","typeLabel":"Надходження на банківський рахунок","number":"НР-000022","date":"2026-03-22","status":"POSTED","deletionMark":false,"total":"10.00","count…
```

Помилки з випадків:

- `1001` «Вкажіть рівно одне: вид зв'язку або «За розрахунками»» — Сценарій «Пов'язані документи — 25 оплат рахунку: 20 у групі й «ще 5», догрузка решти», крок 29

### meta.accounts

План рахунків

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `search` | string |  | Рядок пошуку | `["trim","string","to_lc",{"max_length":200}]` |
| `choice` | `ChoiceContext` |  | Контекст вибору | `"object"` |
| `choiceAll` | boolean |  | Показати всі | `"boolean"` |
| `prefixes` | [string] |  | Рахунки | `{"list_of":["required","string"]}` |
| `leafOnly` | boolean |  | Лише субрахунки | `"boolean"` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`AccountRow`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Документи ОЗ — договір лише цього постачальника / покупця, рахунки за переліком», крок 11):

```json
{"search":"201","choice":{"form":"document:assets.disposal","field":"expense.account","org":"$org","date":"2026-03-10","values":{"kind":"LIQUIDATION"},"row":{}}}
→ []
```

### meta.catalogTypes

Типи довідників з правилами LIVR (livr.item, livr.group)

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`CatalogTypeInfo`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Адреса витрат зарплати — «Підрозділ» з кадрових даних, окремого поля в адресі немає», крок 1):

```json
{}
→ [{"code":"organization","label":"Організація","labelPlural":"Організації","hierarchical":false,"orgScoped":false,"fields":["…","…","…"],"module":"engine","placements":["…"],"tables":["…"],"creatable":false,"searchBy":["code","name","fullName"],"quick":["code","name","kind"],"presentation":"{name}","related":["…","…","…"],"actions":["…","…","…"],"livr":{"item":"…","group":"…"}},{"code":"counterparty","label":"Контрагент","labelPlural":"Контрагенти","hierarchical":true,"orgScoped":false,"fields":["…","…","…"],"module":"engine","placements":["…","…"],"creatable":true,"searchBy":["code","name","fu…
```

### meta.closingSteps

Кроки закриття місяця: модуль і рахунки

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`ClosingStepInfo`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 11):

```json
{}
→ [{"code":"cash.control","label":"Контроль банку і каси","order":5,"scope":"EVERY_MONTH","module":"cash","postsTo":[]},{"code":"period_checks","label":"Перевірка передумов закриття","order":6,"scope":"EVERY_MONTH","module":"engine","postsTo":[]},{"code":"class8_writeoff","label":"Списання рахунків класу 8","order":8,"scope":"EVERY_MONTH","module":"engine","postsTo":["80","81","82"]}]
```

### meta.documentTypes

Типи документів з правилами LIVR (livr.save, livr.post)

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string |  | Код типу документа | `["string",{"max_length":100},{"like":"^[A-Za-z][A-Za-z0-9_.]*$"}]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`DocumentTypeInfo`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій ««Розподілити рядок» — частини з «Адресою витрат» за ситуаціями А, Б, В, Г; ПДВ і розрахунки не діляться», крок 9):

```json
{}
→ [{"code":"tax_status","label":"Податковий статус","labelPlural":"Податкові статуси","module":"engine","fields":["…","…","…"],"tables":["…"],"basedOn":[],"capabilities":["TAX_STATUS"],"postable":true,"movements":"RECORDS","printable":true,"printForms":["…"],"numberPrefix":"ПС-","system":false,"commands":[],"placements":["…"],"standardFields":["…","…","…"],"related":["…","…","…"],"actions":["…","…","…"],"livr":{"save":"…","post":"…"}},{"code":"opening_balance","label":"Введення залишків","labelPlural":"Введення залишків","module":"engine","fields":[],"tables":["…","…","…"],"basedOn":[],"postable…
```

### meta.infoRegisters

Регістри відомостей

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`InfoRegisterDef`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Відповідність витрат класу 8 — рядки з датою, заміна запису, кінець дії, перевірки запису», крок 23):

```json
{}
→ [{"code":"exchange_rate","label":"Курси валют","orgScoped":false,"dims":[{"name":"currency","label":"Валюта (код)","refType":null,"format":"CURRENCY"}],"values":[{"name":"rate","label":"Курс","kind":"RATE","required":false,"readOnly":false}],"overlap":"EXCLUSIVE"},{"code":"analytics_rules","label":"Правила аналітики","orgScoped":true,"dims":[{"name":"analyticType","label":"Вид аналітики","refType":null,"format":"TEXT"}],"values":[],"overlap":"EXCLUSIVE"},{"code":"analytics_derived","label":"Похідна аналітика з дати","orgScoped":true,"dims":[{"name":"sourceItem","label":"Елемент-джерело","refTy…
```

### meta.invariants

Правила цілісності обліку з нормами й випадками-доказами

> Норма, рівень, де діє, період дії, власник, документи законних операцій, випадки-докази.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `module` | string |  | Модуль | `"string"` |
| `gate` | COMMIT \| CLOSE \| APPROVE \| INTEGRITY |  | Де діє правило | `{"one_of":["COMMIT","CLOSE","APPROVE","INTEGRITY"]}` |
| `level` | L0 \| L1 \| L2 \| L3 \| L4 |  | Рівень правила | `{"one_of":["L0","L1","L2","L3","L4"]}` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`RuleMeta`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Каталог правил цілісності — правила з нормою, рівнем, жорсткістю і документами законних операцій», крок 4):

```json
{"gate":"CLOSE","level":"L3"}
→ [{"code":"engine.balance_side_by_kind","label":"Сальдо рахунку з боку, що відповідає його виду","kind":"STATE","citation":"Інструкція № 291 (вид рахунку — активний, пасивний, активно-пасивний; субрах. 372 — розгорнуте сальдо) (норму ще звіряємо); НП(С)БО 1 розд. IV п. 3 абз. 2 (згортання статей неприпустиме)","norm":{"act":"НП(С)БО 1 «Загальні вимоги до фінансової звітності»","article":"розд. IV п. 3 абз. 2","redaction":"2025-12-23"},"moreNorms":[{"act":"Інструкція № 291","article":"вид рахунку, субрах. 372"}],"area":"balance","level":"L3","gate":"CLOSE","outcome":"WARN","legalEffective":{"fro…
```

Помилки з випадків:

- `1001` «Поле «Рівень правила»: недопустиме значення «L9» (допустимі: L0, L1, L2, L3, L4)» — Сценарій «Каталог правил цілісності — правила з нормою, рівнем, жорсткістю і документами законних операцій», крок 5

### meta.model

Уся модель одним викликом

> Типи документів і довідників, звіти, регістри, обробки, команди, зв'язки; livrVersion і livrRules.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Модель і деталі помилок — 1001 з code/rule/params/pointer, output, meta.model», крок 8):

```json
{}
→ {"documentTypes":["…","…","…"],"catalogTypes":["…","…","…"],"reports":["…","…","…"],"registers":["…","…","…"],"infoRegisters":["…","…","…"],"subcontoKinds":["…","…","…"],"closingSteps":["…","…","…"],"policyOptions":["…","…","…"],"processors":["…","…","…"],"choicePredicates":["…","…","…"],"livrVersion":"2.5","livrRules":["required","not_empty","not_empty_list"],"nationalCurrency":"UAH"}
```

### meta.policyOptions

Опції облікової політики

> [{module, moduleLabel, field, clause?}], значення — policy.<module>.<field>; опції ядра (flat: true) — policy.<field>; core: false — лише модулі. clause.number — сталий номер пункту наказу; clause.valueNotes [{value — JSON-текст значення, note, tone: WARNING?}]. Реквізити наказу — опції engine без clause.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `core` | boolean |  | З опціями ядра обліку | `[{"default":true},"boolean"]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`PolicyOption`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Наказ про облікову політику — розділи невикористаних модулів друкуються як «не застосовується»», крок 2):

```json
{"core":false}
→ [{"module":"engine","moduleLabel":"Реквізити наказу","field":{"name":"orderNumber","label":"Наказ про облікову політику: номер","kind":"STRING","required":false,"readOnly":false,"hint":"Порожньо — політика типова, не затверджена наказом (Закон № 996-XIV ст. 8 ч. 5; МР № 635 п. 1.3)"},"class":"ORG_SETTING"},{"module":"engine","moduleLabel":"Реквізити наказу","field":{"name":"orderDate","label":"Наказ про облікову політику: дата","kind":"DATE","required":false,"readOnly":false},"class":"ORG_SETTING"},{"module":"engine","moduleLabel":"Реквізити наказу","field":{"name":"orderPlace","label":"Наказ …
```

### meta.registers

Регістри накопичення

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`RegisterInfo`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 12):

```json
{}
→ [{"code":"stock","label":"Товари на складах","kind":"BALANCE","dims":[{"name":"warehouse","label":"Склад","refType":"warehouse"},{"name":"item","label":"Номенклатура","refType":"item"},{"name":"batch","label":"Партія","refType":"document"}],"resources":[{"name":"qty","label":"Кількість","kind":"QTY"},{"name":"amount","label":"Сума","kind":"AMOUNT"}],"controlNegative":true,"controlDims":["warehouse","item"],"controlResources":["qty"],"negativePolicyFlag":"allowNegativeStock","keyedAttr":"coverOf","module":"engine"},{"code":"settlements","label":"Розрахунки з контрагентами","kind":"BALANCE","dim…
```

### meta.reports

Перелік звітів з параметрами

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`ReportMeta`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 13):

```json
{}
→ [{"code":"trial_balance","label":"Оборотно-сальдова відомість","module":"engine","params":[{"name":"org","label":"Організація","kind":"REF","required":true,"readOnly":false,"refType":"organization"},{"name":"from","label":"Початок періоду","kind":"DATE","required":true,"readOnly":false},{"name":"to","label":"Кінець періоду","kind":"DATE","required":true,"readOnly":false}],"printForms":[{"code":"generic_report","label":"Звіт (загальна форма)","default":true}],"placements":[{"section":"reporting","group":"reports","order":10,"visible":{"op":"NOT","of":{"op":"FLAG","name":"entrepreneur"}}}]},{"co…
```

### meta.sections

Розділи інтерфейсу з вмістом для організації

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` |  | Організація | `"uuid"` |
| `all` | boolean |  | Показати приховане | `[{"default":false},"boolean"]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`MenuSection`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «План рахунків у «Довідниках» — і в адміністратора системи, і в користувача без ролей», крок 3):

```json
{"org":"$fop"}
→ [{"code":"main","label":"Головне","icon":"home","accent":"GENERAL","order":10,"help":"main","visible":true,"groups":[{"code":"catalogs","label":"Довідники","items":[{"kind":"CATALOG","code":"organization","label":"Організації","order":10,"module":"engine"}]},{"code":"processors","label":"Обробки","items":[{"kind":"PROCESSOR","code":"main.dashboard","label":"Робочий стіл","order":10,"module":"engine","route":"/"},{"kind":"PROCESSOR","code":"main.journal","label":"Журнал операцій","order":20,"module":"engine","route":"/documents","hint":"Усі документи організації"}]}],"hotkey":1,"workspace":{"su…
```

Помилки з випадків:

- `1001` «Організацію не знайдено» — Сценарій «Розділи — видимість для торгівлі, виробництва і ФОП (UX-П5, C-23)», крок 5

### meta.subcontoKinds

Види аналітики

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: [`SubcontoKind`] або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 14):

```json
{}
→ [{"code":"counterparty","label":"Контрагенти","refType":"counterparty"},{"code":"contract","label":"Договори","refType":"contract"},{"code":"settlement_document","label":"Документи розрахунків","refType":null}]
```

### norms.effective.get

Чинна версія норми на дату

> Версія бухгалтера перекриває вбудовану тієї самої дати; вилучених і проєктів актів розрахунки не беруть; без версії — state UNSET чи NOT_IN_FORCE.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `code`, `date`, `state`, `label`, `valueLabel`, `overrides`, `validFrom`, `validTo`, `value`, `status`, `legalRef`, `act`, `actDate`, `redaction`, `note`, `verifiedOn`, `origin`, `withdrawn`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Норми зарплати з версіями: день до і день «діє з» кожної нової версії — значення, підстава або «не задано» / «не діє»», крок 35):

```json
{"code":"payroll.indexation_threshold","date":"2002-06-30"}
→ {"code":"payroll.indexation_threshold","date":"2002-06-30","state":"UNSET","label":"Норму «Поріг індексації, %» на 30.06.2002 не задано"}
```

Помилки з випадків:

- `1001` «Норму законодавства «no_such_norm» не оголошує жоден модуль програми: версію не записано» — Сценарій «Норма законодавства на дату — чинна версія, шар і підстава або «не задано» / «не діє»», крок 7

### norms.list

Норми законодавства і їхній стан на дату

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `date` | `Date` |  | На дату | `"date"` |

Результат: [`NormListItem`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дії норм за правами — «Нова версія», «Вилучити свою», «Прийняти вбудовану» вимкнені з причиною без права», крок 2):

```json
{}
→ [{"code":"min_wage","label":"Мінімальна заробітна плата (місячна)","kind":"AMOUNT","scale":2,"form":"VALUE","unit":"UAH","group":"PAYROLL","withoutVersion":"UNSET","groupLabel":"Зарплата і кадри","unitLabel":"грн","owner":"engine","readBy":"…","effective":"…","hasOwnVersion":true,"availableActions":"…"},{"code":"subsistence_min_able","label":"Прожитковий мінімум для працездатних осіб","kind":"AMOUNT","scale":2,"form":"VALUE","unit":"UAH","group":"PAYROLL","withoutVersion":"UNSET","groupLabel":"Зарплата і кадри","unitLabel":"грн","owner":"engine","readBy":"…","effective":"…","hasOwnVersion":fal…
```

### norms.series.get

Помісячний ряд норми (ІСЦ)

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `from` | `Period` | так | Перший місяць | `["required","period"]` |
| `to` | `Period` | так | Останній місяць | `["required","period"]` |
| `withProposed` | boolean |  | З проєктними значеннями | `[{"default":false},"boolean"]` |

Результат: [`SeriesPoint`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 16):

```json
{"code":"payroll.cpi_monthly","from":"2026-02","to":"2026-04"}
→ [{"period":"2026-02","value":"101.0","status":"ENACTED","legalRef":"Держстат, індекс споживчих цін до попереднього місяця, Україна, усі товари й послуги (stat.gov.ua, відкриті дані Держстату про зміну цін на споживчі товари й послуги)"},{"period":"2026-03","value":"101.7","status":"ENACTED","legalRef":"Держстат, індекс споживчих цін до попереднього місяця, Україна, усі товари й послуги (stat.gov.ua, відкриті дані Держстату про зміну цін на споживчі товари й послуги)"},{"period":"2026-04","value":"101.4","status":"ENACTED","legalRef":"Держстат, індекс споживчих цін до попереднього місяця, Украї…
```

### norms.series.import

Імпорт ряду норми з CSV

> Ряд, що зачіпає закриті місяці, потребує права «Версія норми в закритому періоді» і confirmClosedMonths.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `csv` | string | так | Файл CSV | `["required","string"]` |
| `status` | ENACTED \| PROPOSED |  | Стан | `{"one_of":["ENACTED","PROPOSED"]}` |
| `legalRef` | string |  | Підстава (норма) | `["trim","string"]` |
| `confirmClosedMonths` | boolean |  |  | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `code`, `added`, `replaced`, `unchanged`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 18):

```json
{"code":"payroll.cpi_monthly","csv":"місяць;значення\n2027-12;100.5\n","status":"PROPOSED"}
→ {"code":"payroll.cpi_monthly","added":["2027-12"],"replaced":[],"unchanged":[]}
```

### norms.versions.acceptBuiltin

Прийняти вбудовану версію норми

> Ваша версія лишається в історії вилученою. Зміна, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді»; trial — лише перелік місяців.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `trial` | boolean |  | Пробний запис | `[{"default":false},"boolean"]` |
| `confirmClosedMonths` | boolean |  | Підтвердження закритих місяців | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `ok`, `trial`, `closedMonths`, `notices`, `mayTouchClosed`, `reason`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Своя версія норми — вилучення, «Прийняти вбудовану» і відмови для вбудованої», крок 4):

```json
{"code":"min_wage","validFrom":"2026-01-01"}
→ {"ok":true,"mayTouchClosed":true}
```

Помилки з випадків:

- `1006` «Вашої версії норми «Мінімальна заробітна плата (місячна)» з 01.01.2026 немає: вбудована вже діє» — Сценарій «Своя версія норми — вилучення, «Прийняти вбудовану» і відмови для вбудованої», крок 7
- `1006` «Зміна повертає норму до стану, з яким закрито місяці: ТОВ «Тестова організація» — березень 2026 — вони знову стануть закритими без перезакриття. Підтвердьте запис, щоб зберегти зміну» — Сценарій «Пробний запис версії норми — перелік закритих місяців, відмова без підтвердження, запис з підтвердженням», крок 17

### norms.versions.diff

Порівняння двох редакцій норми

> Без withFrom — з попередньою редакцією, яку бачать розрахунки. Рядок упізнається за першим стовпцем.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `validFrom` | `Date` | так | Редакція з | `["required","date"]` |
| `origin` | BUILTIN \| USER |  |  | `{"one_of":["BUILTIN","USER"]}` |
| `withFrom` | `Date` |  | Порівняти з редакцією з | `"date"` |
| `withOrigin` | BUILTIN \| USER |  | Шар редакції для порівняння | `{"one_of":["BUILTIN","USER"]}` |

Результат: об'єкт.
 Поля: `code`, `columns`, `before`, `after`, `added`, `removed`, `changed`, `unchanged`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Порівняння редакцій норми-переліку — додані, прибрані й змінені рядки», крок 3):

```json
{"code":"vat_nonresident_reduced_services","validFrom":"2021-01-01"}
→ {"code":"vat_nonresident_reduced_services","columns":[{"name":"kind","label":"Вид послуги","unit":"CODE"},{"name":"disputed","label":"Спірне прочитання норми (документ попереджає)","unit":"FLAG"}],"after":{"code":"vat_nonresident_reduced_services","validFrom":"2021-01-01","validTo":null,"value":"[{\"kind\": \"PERFORMANCE\", \"disputed\": false}, {\"kind\": \"MUSEUM\", \"disputed\": false}, {\"kind\": \"ADAPTED_FILM\", \"disputed\": false}]","status":"ENACTED","legalRef":"абз. 4–6 пп. «в» п. 193.1 ПКУ","act":"Закон № 962-IX","actDate":"2020-11-04","redaction":"2021-01-01","note":"Абз. 4 — виста…
```

Помилки з випадків:

- `1001` «Норма «Мінімальна заробітна плата (місячна)» — не перелік: редакції порівнюють лише для норм-переліків» — Сценарій «Порівняння редакцій норми-переліку — додані, прибрані й змінені рядки», крок 8

### norms.versions.list

Версії норм законодавства

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string |  | Код норми | `["trim","string"]` |
| `date` | `Date` |  | Дата | `"date"` |
| `asOf` | `Date` |  | Стан на дату | `"date"` |

Результат: [`NormVersionRow`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Норми законодавства Дія Сіті — значення на дату, вид і посилання на норму», крок 4):

```json
{"code":"payroll.diia_pdfo_rate","date":"2021-12-31"}
→ []
```

### norms.versions.set

Запис версії норми

> Версія бухгалтера на дату вбудованої перекриває її; синхронізація релізу її не чіпає. trial — пробний запис: перелік закритих місяців, нічого не записано. Версія, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді».

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `validFrom` | `Date` | так | Дата початку дії | `["required","date"]` |
| `value` | string | так | Значення | `["trim","required","string"]` |
| `validTo` | `Date` |  | Дата закінчення дії | `"date"` |
| `status` | ENACTED \| PROPOSED \| CLARIFICATION |  | Стан | `{"one_of":["ENACTED","PROPOSED","CLARIFICATION"]}` |
| `legalRef` | string |  | Підстава (норма) | `["trim","string"]` |
| `act` | string |  |  | `["trim","string"]` |
| `actDate` | `Date` |  |  | `"date"` |
| `redaction` | `Date` |  |  | `"date"` |
| `note` | string |  |  | `["trim","string"]` |
| `trial` | boolean |  | Пробний запис | `[{"default":false},"boolean"]` |
| `confirmClosedMonths` | boolean |  | Підтвердження закритих місяців | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `ok`, `trial`, `closedMonths`, `notices`, `mayTouchClosed`, `reason`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Дії норм за правами — «Нова версія», «Вилучити свою», «Прийняти вбудовану» вимкнені з причиною без права», крок 1):

```json
{"code":"min_wage","validFrom":"2026-01-01","value":"9000.00","legalRef":"Перевірка випадку"}
→ {"ok":true,"mayTouchClosed":true}
```

Помилки з випадків:

- `1006` «Версія зачіпає закриті місяці, які потребуватимуть перезакриття: ТОВ «Тестова організація» — березень 2026. Підтвердьте запис, щоб зберегти зміну» — Сценарій «Пробний запис версії норми — перелік закритих місяців, відмова без підтвердження, запис з підтвердженням», крок 8
- `1001` «Норма «Мінімальна заробітна плата (місячна)»: значення має бути числом» — Сценарій «Норми законодавства — історія, значення 2027 року за законом про бюджет, вид значення, помісячний ряд ІСЦ», крок 8

### norms.versions.withdraw

Вилучення своєї версії норми

> Вбудовану версію вилучити не можна. Вилучення, що зачіпає закриті місяці, потребує confirmClosedMonths і права «Версія норми в закритому періоді»; trial — лише перелік місяців.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код норми | `["trim","required","string"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `status` | ENACTED \| PROPOSED \| CLARIFICATION |  | Стан | `{"one_of":["ENACTED","PROPOSED","CLARIFICATION"]}` |
| `trial` | boolean |  | Пробний запис | `[{"default":false},"boolean"]` |
| `confirmClosedMonths` | boolean |  | Підтвердження закритих місяців | `[{"default":false},"boolean"]` |

Результат: об'єкт.
 Поля: `ok`, `trial`, `closedMonths`, `notices`, `mayTouchClosed`, `reason`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Журнал змін — зміна одного об'єкта показує один об'єкт», крок 5):

```json
{"code":"min_wage","validFrom":"2026-07-01"}
→ {"ok":true,"mayTouchClosed":true}
```

Помилки з випадків:

- `1004` «Версії норми «Мінімальна заробітна плата (місячна)» з 01.02.2026 (нормативний акт) немає» — Сценарій «Своя версія норми — вилучення, «Прийняти вбудовану» і відмови для вбудованої», крок 14
- `1006` «Вашу версію норми «Мінімальна заробітна плата (місячна)» з 01.01.2026 уже вилучено: вона лишається в історії, розрахунки її не беруть» — Сценарій «Своя версія норми — вилучення, «Прийняти вбудовану» і відмови для вбудованої», крок 12
- `1006` «Зміна повертає норму до стану, з яким закрито місяці: ТОВ «Тестова організація» — березень 2026 — вони знову стануть закритими без перезакриття. Підтвердьте запис, щоб зберегти зміну» — Сценарій «Пробний запис версії норми — перелік закритих місяців, відмова без підтвердження, запис з підтвердженням», крок 13

### notices.list

Каталог попереджень

> Каталог попереджень: код, назва, що попередження робить з дією (інформує, попереджає, забороняє, потребує підтвердження — і як підтвердити), коли спрацьовує, норма, дія, що його усуває, модуль-власник і YAML-випадки, де воно спрацьовує і де ні.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `module` | string |  | Модуль | `"string"` |
| `kind` | INFO \| WARNING \| ERROR \| CONFIRM |  | Вид попередження | `{"one_of":["INFO","WARNING","ERROR","CONFIRM"]}` |

Результат: [`NoticeInfo`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Каталог попереджень — умова, норма, дія і підтвердження кожного попередження», крок 1):

```json
{}
→ [{"code":"engine.org_katottg_whole_city","owner":"engine","severity":"WARNING","citation":"Кодифікатор адміністративно-територіальних одиниць, наказ Мінрегіону від 26.11.2020 № 290 рівень району в місті","label":"Код за КАТОТТГ — місто без району","kind":"WARNING","condition":"У картці організації код за КАТОТТГ міста Києва чи Севастополя в цілому (цифри району міста — 00), а не району міста","norm":{"kind":"LAW","act":"Кодифікатор адміністративно-територіальних одиниць, наказ Мінрегіону від 26.11.2020 № 290","article":"рівень району в місті"},"fix":{"kind":"ACTION","target":"FIELD","object":"…
```

Помилки з випадків:

- `1001` «Поле «Вид попередження»: недопустиме значення «NOTICE» (допустимі: INFO, WARNING, ERROR, CONFIRM)» — Сценарій «Каталог попереджень — умова, норма, дія і підтвердження кожного попередження», крок 4

### numbering.list

Нумерація документів за рік

> Для кожного виду документа, який меню показує організації: останній номер, який дала програма, початковий номер (numbering.start.set) і номер наступного нового документа.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `year` | integer | так | Рік | `["required","positive_integer",{"min_number":2000},{"max_number":2100}]` |

Результат: об'єкт.
 Поля: `org`, `year`, `rows`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Початковий номер після власних ордерів — останній номер ПКО-000002, наступний ПКО-000010», крок 4):

```json
{"org":"$org","year":2026}
→ {"org":"$org","year":2026,"rows":[{"type":"cash.advance_report","label":"Авансові звіти","prefix":"АЗ-","last":null,"start":null,"next":"АЗ-000001"},{"type":"payroll.gph_act","label":"Акти виконаних робіт (ЦПД, гіг-контракт)","prefix":"АЦ-","last":null,"start":null,"next":"АЦ-000001"},{"type":"fuel.writeoff_act","label":"Акти списання ПММ","prefix":"АСП-","last":null,"start":null,"next":"АСП-000001"}]}
```

### numbering.start.set

Початковий номер нумерації

> Наступний новий документ виду отримає номер start; перевірка пропусків у нумерації рахує від нього. start — більший за кожен номер послідовності, який уже має документ цього року; 1 — нумерація з початку.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `type` | string | так | Вид документа | `["trim","required","string"]` |
| `year` | integer | так | Рік | `["required","positive_integer",{"min_number":2000},{"max_number":2100}]` |
| `start` | integer | так | Початковий номер | `["required","positive_integer",{"max_number":999999}]` |

Результат: об'єкт.
 Поля: `type`, `label`, `prefix`, `last`, `start`, `next`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Початковий номер після власних ордерів — останній номер ПКО-000002, наступний ПКО-000010», крок 3):

```json
{"org":"$org","type":"cash.receipt","year":2026,"start":10}
→ {"type":"cash.receipt","label":"Прибуткові касові ордери","prefix":"ПКО-","last":2,"start":10,"next":"ПКО-000010"}
```

Помилки з випадків:

- `1001` «Вид документа «no_such_type» не має нумерації, яку веде програма» — Сценарій «Перенесення з BAS посеред року — нумерація ПКО продовжується з 458, пропусків 1…457 немає», крок 9

### org.create

Організація з політикою, рахунками, касою, складом і залишками

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; інші записи чекають, поки виклик триває (`x-blocksOthers`); тримає записувача бази за класом `LONG_ORG_SETUP` (`x-hold`); журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `draft` | `OrgSetupDraft` | так | Чернетка майстра | `["required","object"]` |
| `draftKey` | string |  | Ключ чернетки | `["trim","string"]` |

Результат: об'єкт.
 Поля: `org`, `documents`, `created`, `warnings`, `balance`, `balanceClosedTo`, `postings`, `derived`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Майстер «Нова організація» створює податковий статус ФОП і платника ЄП», крок 17):

```json
{"draft":{"kind":"FOP","organization":{"name":"ФОП Оптова","edrpou":"3224412340","vatPayer":false,"taxSystem":"SINGLE_3","activities":[{"kved":"46.37","main":true}]},"accountingStartDate":"2026-01-01","modules":{"fop":{"taxSystem":"SINGLE_3","singleTaxRate":"5"}}}}
→ {"org":"$organization:00006","documents":["$tax_status:ПС-000001:2026-01-01#3"],"created":[{"kind":"catalog","type":"organization","id":"$organization:00006","name":"ФОП Оптова"},{"kind":"catalog","type":"cash_desk","id":"$cash_desk:00005","name":"Основна каса"},{"kind":"document","type":"tax_status","id":"$tax_status:ПС-000001:2026-01-01#3","name":"ПС-000001"}],"warnings":[],"balance":null,"balanceClosedTo":"401","postings":[],"derived":[]}
```

Помилки з випадків:

- `1001` «Невідома валюта «XYZ»» — Сценарій «Майстер: помилки чернетки — реквізити, гроші, розрахунки, запаси, рахунки, курс валюти», крок 3

### org.diiaCityStatus.get

Статус Дія Сіті на дату

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: об'єкт.
 Поля: `resident`, `statusDate`, `profitRegime`, `qualifiedIncomeOk`, `startup`, `defenceCity`, `validFrom`, `org`, `isResident`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Статус резидента Дія Сіті — запис з датою дії, режим податку на прибуток, перевірки», крок 1):

```json
{"org":"$org","date":"2026-10-01"}
→ {"resident":false,"statusDate":null,"profitRegime":"GENERAL","qualifiedIncomeOk":false,"startup":false,"defenceCity":false,"validFrom":null,"org":"$org","isResident":false}
```

### org.diiaCityStatus.list

Історія статусу Дія Сіті

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |

Результат: [`DiiaCityStatusRecord`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Майстер — резидент Дія Сіті на особливих умовах, статус і пункти меню», крок 9):

```json
{"org":"$organization:00003"}
→ []
```

### org.diiaCityStatus.set

Встановлення статусу резидента Дія Сіті з дати

> Запис на дату замінюється цілком. Поле, якого немає в запиті, лишається, як у записі, чинному на дату «Діє з»: ознаки визначають ставки ПДФО і ЄСВ, тож мовчки не знімаються. Ознаку знімає явне false; втрата статусу (resident: false) знімає режим і всі ознаки.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Діє з | `["required","date"]` |
| `resident` | boolean | так |  | `["required","boolean"]` |
| `statusDate` | `Date` |  | Дата внесення до реєстру | `"date"` |
| `profitRegime` | GENERAL \| SPECIAL |  | Режим оподаткування прибутку | `{"one_of":["GENERAL","SPECIAL"]}` |
| `qualifiedIncomeOk` | boolean |  | Частку кваліфікованих доходів дотримано | `"boolean"` |
| `startup` | boolean |  | Статус набуто за ч. 3 ст. 5 | `"boolean"` |
| `defenceCity` | boolean |  | Одночасно резидент Дефенс Сіті | `"boolean"` |

Результат: об'єкт.
 Поля: `resident`, `statusDate`, `profitRegime`, `qualifiedIncomeOk`, `startup`, `defenceCity`, `validFrom`, `org`, `isResident`, `warnings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Хвіст кварталу після втрати статусу Дія Сіті — мінімальний податковий строк ОЗ, введеного в експлуатацію в хвості, перевіряється», крок 7):

```json
{"org":"$org","validFrom":"2026-08-15","resident":false,"profitRegime":"GENERAL"}
→ {"resident":false,"statusDate":null,"profitRegime":"GENERAL","qualifiedIncomeOk":false,"startup":false,"defenceCity":false,"validFrom":"2026-08-15","org":"$org","warnings":[]}
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 30.06.2026. Документи з датою 01.01.2026 змінювати не можна» — Сценарій «Статус резидента Дія Сіті — запис з датою дії, режим податку на прибуток, перевірки», крок 20
- `1001` «Вкажіть дату внесення організації до реєстру резидентів Дія Сіті» — Сценарій «Статус резидента Дія Сіті — запис з датою дії, режим податку на прибуток, перевірки», крок 2

### org.requisites.validate

Перевірка кодів реквізитів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `edrpou` | string |  | ЄДРПОУ | `"string"` |
| `rnokpp` | string |  | РНОКПП | `"string"` |
| `ipn` | string |  | ІПН | `"string"` |
| `iban` | string |  | IBAN | `"string"` |

Результат: об'єкт.
 Поля: `warnings`, `bank`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Реквізити — контрольні розряди ЄДРПОУ, РНОКПП і IBAN (попередження)», крок 1):

```json
{"edrpou":"14360570"}
→ {"warnings":[]}
```

### period.lock.get

Дата заборони змін

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `org`, `lockDate`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», крок 4):

```json
{"org":"$org"}
→ {"org":"$org","lockDate":"2026-12-31"}
```

### period.lock.set

Встановлення або зняття дати заборони змін

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; **спитайте людину**: Змінити дату заборони змін: закриті місяці стануть доступні для змін (або навпаки); журнал `AUTO`/`PERIOD`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата заборони змін | `"date"` |
| `reason` | string |  | Причина перенесення дати в рік з поданою фінзвітністю | `["trim","string",{"max_length":1000}]` |

Результат: об'єкт.
 Поля: `org`, `lockDate`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 5):

```json
{"org":"$org","date":null}
→ {"org":"$org","lockDate":null}
```

Помилки з випадків:

- `1001` «Організацію не знайдено» — Сценарій «Дата заборони змін — проведення, скасування, вилучення, зміна, перенесення, перепроведення», крок 18

### policy.get

Облікова політика організації на дату

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |

Результат: `Policy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Метод середньозваженої собівартості за обліковою політикою і зміна методу», крок 1):

```json
{"org":"$org","date":"2026-01-15"}
→ {"inventoryMethod":"AVERAGE","allowNegativeStock":false,"close79Monthly":false,"validFrom":"2026-01-01","org":"$org"}
```

### policy.set

Встановлення облікової політики з дати

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `validFrom` | `Date` | так | Дата початку дії | `["required","date"]` |
| `policy` | `Policy` | так | Облікова політика | `["required","object"]` |

Результат: `Policy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Метод середньозваженої собівартості за обліковою політикою і зміна методу», крок 5):

```json
{"org":"$org","validFrom":"2026-01-01","policy":{"inventoryMethod":"FIFO","allowNegativeStock":false,"close79Monthly":false}}
→ {"inventoryMethod":"FIFO","allowNegativeStock":false,"close79Monthly":false,"validFrom":"2026-01-01","org":"$org"}
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 31.03.2026. Документи з датою 01.03.2026 змінювати не можна» — Сценарій «Документ заднім числом у закритому кварталі — статус «потребує перезакриття» і звіт впливу», крок 22
- `1001` «Поле «Профспілкові внески, %»: від 0 до 15» — Сценарій «Налаштування — найбільший відсоток профспілкових внесків змінює перевірку політики», крок 5

### presence.set

Що відкрито в цьому вікні: документ або елемент довідника, перегляд чи редагування

> Кожні 10 с з видимого вікна; позначка живе 30 с, без object знімається. Інші бачать її в changes.since {watch}.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `object` | string |  | Відкритий об'єкт | `["trim","string",{"max_length":80}]` |
| `mode` | view \| edit |  | Режим | `{"one_of":["view","edit"]}` |

Результат: об'єкт.
 Поля: `ok`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 9):

```json
{"object":"catalog:$user:accountant","mode":"view"}
→ {"ok":true}
```

### rates.check

Що змінить новий курс з дати: курс, який він замінить, і закриті періоди

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `currency` | string | так | Валюта (код) | `["trim","required","string"]` |
| `date` | `Date` | так | Дата курсу | `["required","date"]` |
| `rate` | `Rate` |  | Курс | `"rate"` |

Результат: об'єкт.
 Поля: `currency`, `date`, `before`, `warnings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Курси НБУ з файлу: два різні курси однієї валюти на одну дату — помилка запису, однакові — один курс», крок 2):

```json
{"currency":"USD","date":"2026-12-05"}
→ {"currency":"USD","date":"2026-12-05","before":null,"warnings":[]}
```

### rates.get

Курс валюти на дату

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `currency` | string | так | Валюта (код) | `["trim","required","string"]` |
| `date` | `Date` | так | Дата курсу | `["required","date"]` |

Результат: об'єкт.
 Поля: `currency`, `date`, `rate`, `validFrom`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Курс НБУ понад 4 знаки зберігається точно, і гривнева оцінка надходження рахується за ним», крок 2):

```json
{"currency":"VND","date":"2026-03-02"}
→ {"currency":"VND","date":"2026-03-02","rate":"0.0017576","validFrom":"2026-03-02"}
```

### rates.import

Курси НБУ з файлу bank.gov.ua

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `base64` | string | так | Вміст файлу (Base64) | `["required","string",{"max_length":22369624}]` |
| `fileName` | string |  | Ім'я файлу | `["trim","string",{"max_length":255}]` |
| `currencies` | [string] |  | Валюти (коди); порожньо — усі валюти довідника | `{"list_of":["required","trim","string"]}` |

Результат: об'єкт.
 Поля: `currencies`, `added`, `replaced`, `unchanged`, `skipped`, `warnings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Курси НБУ з файлу bank.gov.ua: JSON періоду EUR — додано 2, замінено 1, без змін 1, попередження про закритий період; XML дня — USD, DZD пропущено; CSV — JPY за 100 одиниць = 0,275», крок 9):

```json
{"fileName":"jpy.csv","base64":"ZXhjaGFuZ2VkYXRlO2NjO3JhdGU7dW5pdHMNCjA0LjEyLjIwMjY7SlBZOzI3LDUwMDA7MTAwDQo="}
→ {"currencies":[{"currency":"JPY","from":"2026-12-04","to":"2026-12-04","added":1,"replaced":0,"unchanged":0}],"added":1,"replaced":0,"unchanged":0,"skipped":[],"warnings":[]}
```

Помилки з випадків:

- `1001` «Файл не схожий на курси НБУ: потрібен JSON, XML або CSV сервісу «Офіційний курс гривні щодо іноземних валют» bank.gov.ua (поля exchangedate, cc, rate)» — Сценарій «Курси НБУ з файлу bank.gov.ua: JSON періоду EUR — додано 2, замінено 1, без змін 1, попередження про закритий період; XML дня — USD, DZD пропущено; CSV — JPY за 100 одиниць = 0,275», крок 12

### rates.list

Історія курсів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `currency` | string |  | Валюта (код) | `["trim","string"]` |

Результат: [`RateRow`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 15):

```json
{"currency":"USD"}
→ [{"currency":"USD","date":"2026-01-01","rate":"41.0000"},{"currency":"USD","date":"2026-01-02","rate":"41.0000"},{"currency":"USD","date":"2026-01-05","rate":"41.0000"}]
```

### rates.set

Встановлення курсу валюти; наявний курс на ту саму дату замінюється

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `currency` | string | так | Валюта (код) | `["trim","required","string"]` |
| `date` | `Date` | так | Дата курсу | `["required","date"]` |
| `rate` | `Rate` | так | Курс | `["required","rate"]` |

Результат: об'єкт.
 Поля: `currency`, `date`, `rate`, `before`, `warnings`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Параметри методів — усі помилки полів одразу (1001) зі шляхами й назвами», крок 14):

```json
{"currency":"USD","date":"2026-03-01","rate":"41,25"}
→ {"currency":"USD","date":"2026-03-01","rate":"41.2500"}
```

Помилки з випадків:

- `1001` «Поле «Курс»: некоректний курс» — Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 9

### referenceData.apply

Застосувати довідкові дані

> Застосовує до поточної бази набори зі сховища, новіші за базу (або лише sets): довідники доповнюються й оновлюються за кодом, картки бухгалтера лишаються без змін, таблиці замінюються. Коли рахунки Казначейства з'являються в базі вперше, порожні реквізити отримувачів у картках податків заповнюються. Одна операція журналу змін.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `sets` | [string] |  | Набори | `{"list_of":["required","string",{"max_length":100}]}` |

Результат: об'єкт.
 Поля: `sets`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 17):

```json
{}
→ {"sets":[{"code":"cash.kyiv_payees","label":"Отримувачі податків районів м. Києва (демо)","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]},{"code":"engine.banks","label":"Банки за МФО","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]},{"code":"engine.countries","label":"Країни світу","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]}]}
```

### referenceData.diff

Довідкові дані: що зміниться під час застосування

> Для кожного набору, новішого за базу (або лише sets): скільки кодів додасться, зміниться, закриється, скільки карток бухгалтера лишиться без змін, і перелік кодів (до 500, далі truncated). Нічого не записує.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `sets` | [string] |  | Набори | `{"list_of":["required","string",{"max_length":100}]}` |

Результат: об'єкт.
 Поля: `sets`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 16):

```json
{}
→ {"sets":[{"code":"cash.kyiv_payees","label":"Отримувачі податків районів м. Києва (демо)","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]},{"code":"engine.banks","label":"Банки за МФО","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]},{"code":"engine.countries","label":"Країни світу","from":"2026.12.1","to":"2026.12.2","added":0,"changed":0,"closed":0,"kept":0,"codes":[],"truncated":false,"warnings":[]}]}
```

### referenceData.list

Довідкові дані: пакети й набори

> Пакети довідкових даних інсталяції (версія, перевірено станом на, підпис, стан) і для кожного набору програми — версія в базі й у сховищі, чи потребує застосування, кількість рядків.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `packs`, `sets`.

Приклад (Сценарій «Рівень сервера: бази, вхід, сеанси, мережа», крок 15):

```json
{}
→ {"packs":[{"file":"ua-classifiers-test-2026.12.2.oblikdata","state":"READY","pack":"ua-classifiers-test","title":"Довідкові дані для тестів (підмножина, тестовий ключ)","version":"2026.12.2","checkedThrough":"2026-12-15","signedBy":"test-2026"}],"sets":[{"code":"engine.kved","label":"КВЕД","module":"engine","catalog":"kved","baseVersion":"2026.12.1","baseRows":102,"appliedAt":"2026-11-02T10:00:00Z","storeVersion":"2026.12.2","storeRows":102,"pending":true},{"code":"engine.countries","label":"Країни світу","module":"engine","catalog":"country","baseVersion":"2026.12.1","baseRows":17,"appliedAt"…
```

### report.keyBalance.list

Ключові залишки на кінець дня

> Сальдо 30, 31, 36, 63, 681, 371 на кінець date, розгорнуто за аналітикою, що тримає сальдо (debit і credit окремо), money — 30 + 31, opening — сальдо 00.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Ключові залишки головної — сервер рахує сальдо 30, 31, 36, 63, 681, 371 розгорнуто за контрагентами», крок 6):

```json
{"org":"$org","date":"2026-09-30","ifNoneMatch":"e1:6186a4a3de159cf5de101edf5ae0bba9"}
→ {"notModified":true,"etag":"e1:6186a4a3de159cf5de101edf5ae0bba9"}
```

### report.run

Формування звіту

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код звіту | `["required","string"]` |
| `params` | `ReportParams` |  | Параметри звіту | `"object"` |
| `drill` | boolean |  | З посиланнями розшифровки | `[{"default":true},"boolean"]` |

Результат: об'єкт.
 Поля: `title`, `subtitle`, `columns`, `rows`, `totals`, `notices`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Зарплата за місяць — нарахування, утримання, ЄСВ, виплата, сплата податків, закриття», крок 6):

```json
{"code":"payroll.tax_report","params":{"from":"2026-03-01","to":"2026-03-31","org":"$org"}}
→ {"title":"Зведення ПДФО, військового збору і ЄСВ (J0500111)","subtitle":"01.03.2026–31.03.2026","columns":[{"key":"name","label":"ПІБ","type":"STRING"},{"key":"rnokpp","label":"РНОКПП","type":"STRING"},{"key":"incomeCode","label":"Ознака доходу","type":"STRING"}],"rows":[{"level":0,"cells":{"name":"Додаток 4ДФ: доходи, ПДФО і військовий збір","income":"20000.00","pdfo":"3600.00","militaryLevy":"1000.00","paid":"20000.00","pdfoPaid":"3600.00","militaryLevyPaid":"1000.00"},"style":"GROUP","children":[{"level":1,"cells":{"rnokpp":"3000000102","name":"Іваненко Іван Іванович","incomeCode":"101","in…
```

Помилки з випадків:

- `1001` «Поле «Початок періоду»: некоректна дата «2026-13-01», очікується формат РРРР-ММ-ДД» — Сценарій «Помилки — перевірка полів, дата заборони змін, відсутній документ, параметри», крок 8
- `1006` «Автомобіль без об'єму двигуна: для транспортного податку за 2015 рік потрібен об'єм двигуна (пп. 267.2.1 ПКУ в ред. до 01.01.2016 — об'єкт за об'ємом понад 3000 куб. см)» — Сценарій «Транспортний податок за 2015 рік — за об'ємом двигуна: Toyota LC200 4 608 см³ — 25 000,00; Mercedes E 200 1 991 см³ з позначкою «у переліку» — 0,00», крок 8

### report.variant.get

Варіант звіту з налаштуваннями й параметрами форми

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Ідентифікатор | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `kind`, `report`, `name`, `description`, `folder`, `section`, `template`, `version`, `deletionMark`, `isDefault`, `createdAt`, `updatedAt`, `updatedByName`, `spec`, `params`, `problems`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 2):

```json
{"id":"$v1"}
→ {"id":"$v1","kind":"PARAMS","report":"trial_balance","name":"Рахунок 361 з субконто","description":"","folder":"","section":null,"template":null,"version":1,"deletionMark":false,"isDefault":false,"createdAt":"2026-03-15T10:00:00Z","updatedAt":"2026-03-15T10:00:00Z","updatedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}},"params":[{"name":"org","label":"Організація","kind":"REF","required":true,"readOnly":false,"refType":"organization"},{"name":"from","label":"Початок періоду","kind":"DATE","required":true,"readOnly":false},{"name":"to","label":"Кінець періоду","kind":"DATE…
```

### report.variant.import

Перенесення локальних варіантів параметрів звітів у базу

вид `COMMAND`; ефект `DATA`; квитанція `LIST`; журнал `AUTO`/`REPORT_VARIANTS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `items` | [об'єкт] | так | Варіанти | `["required",{"list_of_objects":{"report":["required","string",{"max_length":64}]…` |

Результат: [`ReportImportedVariant`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 10):

```json
{"items":[{"report":"trial_balance","name":"Місяць","params":{"bySubconto":1}},{"report":"trial_balance","name":"Місяць","params":{"bySubconto":2},"withInterval":true}]}
→ [{"name":"Місяць","id":"$id4"},{"name":"Місяць","id":"$id5","renamedTo":"Місяць (2)"}]
```

### report.variant.list

Збережені варіанти звітів

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `report` | string |  | Звіт | `["string",{"max_length":64}]` |
| `kind` | BUILDER \| PARAMS |  | Вид варіанта | `{"one_of":["BUILDER","PARAMS"]}` |
| `search` | string |  | Пошук | `["trim","string",{"max_length":100}]` |
| `includeDeleted` | boolean |  | Показати вилучені | `[{"default":false},"boolean"]` |

Результат: [`ReportVariant`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 8):

```json
{"kind":"PARAMS"}
→ []
```

### report.variant.listVersions

Історія змін варіанта звіту

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Ідентифікатор | `["required","uuid"]` |

Результат: [`ReportVariantVersion`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 9):

```json
{"id":"$v1"}
→ [{"version":3,"action":"MARK_DELETED","name":"Покупці (361) з субконто","changedAt":"2026-03-15T10:00:00Z","changedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}}},{"version":2,"action":"SAVE","name":"Покупці (361) з субконто","changedAt":"2026-03-15T10:00:00Z","changedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}}},{"version":1,"action":"SAVE","name":"Рахунок 361 з субконто","changedAt":"2026-03-15T10:00:00Z","changedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}}}]
```

### report.variant.markDeleted

Позначка на вилучення варіанта звіту

вид `COMMAND`; ефект `DATA`; квитанція `ID`; журнал `AUTO`/`REPORT_VARIANTS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Ідентифікатор | `["required","uuid"]` |
| `mark` | boolean | так | Позначка на вилучення | `["required","boolean"]` |
| `version` | integer | так | Версія | `["required","positive_integer"]` |

Результат: об'єкт.
 Поля: `id`, `kind`, `report`, `name`, `description`, `folder`, `section`, `template`, `version`, `deletionMark`, `isDefault`, `createdAt`, `updatedAt`, `updatedByName`, `spec`, `params`, `problems`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 7):

```json
{"id":"$v1","mark":true,"version":2}
→ {"id":"$v1","kind":"PARAMS","report":"trial_balance","name":"Покупці (361) з субконто","description":"","folder":"","section":null,"template":null,"version":3,"deletionMark":true,"isDefault":false,"createdAt":"2026-03-15T10:00:00Z","updatedAt":"2026-03-15T10:00:00Z","updatedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}},"params":[{"name":"org","label":"Організація","kind":"REF","required":true,"readOnly":false,"refType":"organization"},{"name":"from","label":"Початок періоду","kind":"DATE","required":true,"readOnly":false},{"name":"to","label":"Кінець періоду","kind":"DAT…
```

### report.variant.save

Збереження варіанта звіту (спільного для бази)

вид `COMMAND`; ефект `DATA`; квитанція `ID`; журнал `AUTO`/`REPORT_VARIANTS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `kind` | BUILDER \| PARAMS | так | Вид варіанта | `["required",{"one_of":["BUILDER","PARAMS"]}]` |
| `report` | string | так | Звіт | `["required","string",{"max_length":64}]` |
| `name` | string | так | Назва | `["required","trim","string",{"max_length":120}]` |
| `spec` | `VariantSpec` | так | Налаштування звіту | `["required","object"]` |
| `id` | `Id` |  | Ідентифікатор | `"uuid"` |
| `version` | integer |  | Версія | `"positive_integer"` |
| `description` | string |  | Опис | `["trim","string",{"max_length":1000}]` |
| `folder` | string |  | Тека | `["trim","string",{"max_length":80}]` |
| `section` | string |  | Розділ | `["string",{"max_length":32}]` |
| `template` | string |  | Шаблон | `["string",{"max_length":64}]` |

Результат: об'єкт.
 Поля: `id`, `kind`, `report`, `name`, `description`, `folder`, `section`, `template`, `version`, `deletionMark`, `isDefault`, `createdAt`, `updatedAt`, `updatedByName`, `spec`, `params`, `problems`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 1):

```json
{"kind":"PARAMS","report":"trial_balance","name":"Рахунок 361 з субконто","spec":{"params":{"account":"361","bySubconto":1}}}
→ {"id":"$v1","kind":"PARAMS","report":"trial_balance","name":"Рахунок 361 з субконто","description":"","folder":"","section":null,"template":null,"version":1,"deletionMark":false,"isDefault":false,"createdAt":"2026-03-15T10:00:00Z","updatedAt":"2026-03-15T10:00:00Z","updatedByName":"Система","spec":{"params":{"account":"361","bySubconto":1}},"params":[{"name":"org","label":"Організація","kind":"REF","required":true,"readOnly":false,"refType":"organization"},{"name":"from","label":"Початок періоду","kind":"DATE","required":true,"readOnly":false},{"name":"to","label":"Кінець періоду","kind":"DATE…
```

Помилки з випадків:

- `1005` «Поки ви редагували варіант «Покупці (361) з субконто», його змінено: Система, 10:00 (версія 2, у вашій формі — 1). Ваші зміни ще не записано: перечитайте варіант і повторіть зміни» — Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 4

### report.variant.setDefault

Типовий варіант звіту для користувача

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`REPORT_VARIANTS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `report` | string | так | Звіт | `["required","string",{"max_length":64}]` |
| `variant` | `Id` |  | Варіант | `"uuid"` |

Результат: об'єкт.
 Поля: `report`, `variant`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Варіанти параметрів ОСВ — збереження, конфлікт версій, типовий варіант, вилучення, історія, перенесення», крок 5):

```json
{"report":"trial_balance","variant":"$v1"}
→ {"report":"trial_balance","variant":"$v1"}
```

### review.attention.list

Панель «Потребує уваги»

> Строки подання, сплати й реєстрації (прострочені — завжди, майбутні — за налаштуванням «Строки панелі, днів наперед») і помилки та попередження відкритих місяців, за терміновістю. Без організації — усі організації.

вид `QUERY`; ефект `NONE`; швидкість `FAST_OR_COMPUTES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `today`, `horizonDays`, `items`, `failed`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перевірка обліку — ЄСВ ФОП за квартал на панелі «Потребує уваги» — строк 19 числа, з вихідного — наступний робочий день, у горизонті і прострочений», крок 5):

```json
{}
→ {"today":"2026-04-10","horizonDays":7,"items":[]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 12

### review.check

Перевірка за період

> Легкий огляд без блокування запису бази: зведення за перевірками й зауваження сторінками (що не так, чому, як виправити, куди перейти, важливість, строк). Без переліку перевірок — типовий набір; перевірки з перерахунком — окремим методом «Перевірка з перерахунком».

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |
| `checks` | [string] |  | Перевірки | `{"list_of":["required","string"]}` |
| `includeMarked` | boolean |  | Показати позначені | `"boolean"` |
| `cursor` | string |  | Курсор | `"string"` |
| `limit` | integer |  | Зауважень на сторінку | `"integer"` |

Результат: об'єкт.
 Поля: `org`, `from`, `to`, `checkedAt`, `seq`, `summary`, `remarks`, `next`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перевірка обліку — контролі фінзвітності й закриття року — помилки блокують затвердження, попередження позначається», крок 4):

```json
{"org":"$org","from":"2026-10-01","to":"2026-12-31","checks":["engine.year_checks"]}
→ {"org":"$org","from":"2026-10-01","to":"2026-12-31","checkedAt":"2027-02-20T10:00:00Z","seq":8,"summary":[],"remarks":[]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 6
- `1001` «Перевірка обліку — не більше ніж за 12 місяців: оберіть коротший період» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 5

### review.check.list

Перелік перевірок

> Кожна перевірка й джерело строків панелі: власник, що шукає, легка вона чи з перерахунком, права, пороги з історією версій, норми, типовий набір. З організацією — чи застосовна до неї сьогодні й чому ні.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `checks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перевірка обліку — попередження кроку закриття закритого місяця і пробне закриття відкритого», крок 3):

```json
{}
→ {"checks":[{"code":"engine.rules","label":"Правила цілісності обліку","kind":"REVIEW","owner":"engine","looksFor":"Порушення й знахідки правил цілісності обліку за період: регістри проти проводок, нетипове сальдо рахунків, розрахунки й каса в мінусі, записані знахідки закриття","area":"Цілісність обліку","method":"LIGHT","subjects":["special:audit"],"visible":true,"defaultOn":true,"onPanel":false,"mark":"SAME","identity":"PER_PERIOD","cost":"PER_RECORDER","since":"0.18.0","norm":{"act":"Закон № 996-XIV","article":"ст. 9 ч. 3"}},{"code":"engine.closing","label":"Діагностики закриття місяця","ki…
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 11

### review.recalculation.start

Перевірка з перерахунком

> Перерахунок без запису йде у фоні частинами: калькулятори й закриті місяці — першою частиною, далі по частині на місяць — пробне закриття відкритого місяця й перепроведення. Хід і результат — job.get, скасувати — job.cancel. Поки триває частина, записи колег мають перевагу: частина повторюється, коли база вільна. Перша частина перераховує всю історію бази, і її час залежить від її обсягу. Повну перевірку запускає людина з панелі «Потребує уваги»: агентам метод недоступний.

вид `JOB`; ефект `NONE`; квитанція `RECORD`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: COMPUTATION`); журнал `SKIP`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |
| `checks` | [string] |  | Перевірки | `{"list_of":["required","string"]}` |

Результат: об'єкт.
 Поля: `org`, `checkedAt`, `summary`, `remarks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», підсумкові перевірки):

```json
{"org":"$org","from":"2026-01-01","to":"2026-01-31"}
→ {"org":"$org","checkedAt":"2026-02-10T10:00:00Z","summary":[{"check":"engine.rules_recalculated","label":"Правила цілісності з перерахунком","total":0,"marked":0,"bySeverity":{}},{"check":"engine.closing_preview","label":"Перевірка закриття відкритого місяця","total":0,"marked":0,"bySeverity":{}},{"check":"engine.repost","label":"Чистота проведення","total":0,"marked":0,"bySeverity":{}}],"remarks":[]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id4 не знайдено» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 7
- `1001` «Перевірка обліку — не більше ніж за 12 місяців: оберіть коротший період» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 9

### review.remark.get

Зауваження перевірки

> Перераховує лише перевірку check (для правил — лише правило code) за період і дає зауваження id: таблицю розрахунку, деталі, історію позначок. Немає — 1004: дані змінились, оновіть перевірку.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `check` | string | так | Перевірка | `["required","string"]` |
| `code` | string | так | Код зауваження | `["required","string"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |
| `id` | string | так | Зауваження | `["required","string"]` |

Результат: об'єкт.
 Поля: `remark`, `marks`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Перевірка обліку — дебетове сальдо пасивного 671 у відкритому місяці — попередження правила», крок 6):

```json
{"org":"$org","from":"2026-01-01","to":"2026-01-31","check":"engine.rules","code":"engine.balance_side_by_kind","id":"$id4"}
→ {"remark":{"id":"$id4","check":"engine.rules","code":"engine.balance_side_by_kind","label":"Сальдо рахунку з боку, що відповідає його виду","owner":"engine","key":{"key":{"account":"671","key":["$member"]},"period":"2026-01"},"org":"$org","at":"2026-01-31","period":"2026-01","what":"Дебетове сальдо 3 000,00 грн на пасивному рахунку 671 «Розрахунки за нарахованими дивідендами» (Контрагенти: ТОВ «Учасник»)","why":"Пасивний рахунок не може мати дебетового залишку: імовірно, це переплата чи аванс, які слід показати як дебіторську заборгованість","fix":"Перевірте операції за карткою рахунку; перепл…
```

Помилки з випадків:

- `1004` «Зауваження вже немає: дані змінились, оновіть перевірку» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 10
- `1001` «Ідентифікатор зауваження — rk_ і 26 знаків (строк панелі не є зауваженням)» — Сценарій «Перевірка обліку — законні операції місяця — зауважень немає ні в легкому огляді, ні з перерахунком», крок 8

### review.signal.list

Що потребує уваги в розділі чи в усіх розділах разом

> Для кожного показника розділу, який бачить викликач (workspace.signals у meta.sections): скільки, сума, дата, тон, що зробити (task), пояснення й ціль target. Без розділу — показники всіх розділів меню, кожен один раз: список «Що зробити» робочого столу. Непроведені документи — за робочий період; строки — на сьогодні з горизонтом «Строки панелі, днів наперед». Невдалий показник — у failed, решта на місці.

вид `QUERY`; ефект `NONE`; швидкість `FAST_OR_COMPUTES`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `section` | string |  | Розділ | `["string",{"max_length":64}]` |
| `period` | `Period` |  | Місяць | `"period"` |
| `signals` | [string] |  | Показники | `{"list_of":["required","string",{"max_length":100}]}` |
| `cost` | LIGHT \| ALL |  | Які показники рахувати | `{"one_of":["LIGHT","ALL"]}` |

Результат: об'єкт.
 Поля: `org`, `section`, `period`, `today`, `horizonDays`, `signals`, `failed`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Робоче місце «ПДВ» — ПН і РК не зареєстровано, реєстрацію зупинено», крок 16):

```json
{"org":"$org","section":"vat"}
→ {"org":"$org","section":"vat","period":"2026-12","today":"2026-12-02","horizonDays":7,"signals":[],"failed":[]}
```

Помилки з випадків:

- `1004` «Елемент довідника «Організація» $id5 не знайдено» — Сценарій «Робоче місце розділу — непроведені документи за робочий період», крок 15
- `1001` «Показник «trade.overdue_payables» не належить розділу «sales»» — Сценарій «Робоче місце «Закупівля» — прострочена заборгованість постачальникам понад перший інтервал», крок 8

### rpc.discover

Документ OpenRPC 1.4 збірки; чого в ньому немає — x-unpublished

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Агент зарплатника бачить, що йому доступно — без банку й каси, недоступне позначено причиною», крок 4):

```json
{}
→ {"openrpc":"1.4.1","info":{"title":"virno — JSON-RPC API","version":"0.24.1","description":"Бухгалтерський і податковий облік за законодавством України (заміна BAS/1С): документи з проводками, ПДВ, зарплата, ОЗ, закриття періодів, звітність і XML для ДПС.\n\nЗ чого почати: api.overview — поняття, конвенції, модулі й рецепти (кілька КБ); далі api.module {code}, api.method {name}, api.schema {ref}, api.search {query}, api.guide {topic}. Параметри — завжди об'єкт з іменованими полями; суми — рядки «1200.50»; дати — «РРРР-ММ-ДД»; тексти — українською."},"servers":["…"],"methods":["…","…","…"],"com…
```

### settings.list

Налаштування програми: типове й поточне значення

> Звичка програми без закону за нею; проводок і податків не змінює. org — значення організації для рівня ORGANIZATION.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `module` | string |  | Модуль | `["trim","string"]` |
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: [`SettingRow`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування програми — перелік налаштувань модуля, відмова на неоголошений код», крок 1):

```json
{"module":"regforms","org":"$org"}
→ []
```

### settings.reset

Повернення налаштуванню програми типового значення

> Записане значення зникає; org — значення організації (тоді діє значення бази).

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код налаштування | `["trim","required","string"]` |
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `code`, `label`, `description`, `group`, `unit`, `default`, `min`, `max`, `choices`, `level`, `groupLabel`, `unitLabel`, `module`, `value`, `changed`, `origin`, `updatedAt`, `updatedBy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування — горизонт нагадування про кінець випробування змінює кадрову перевірку закриття», крок 7):

```json
{"code":"hr.diagnostics_horizon_days"}
→ {"code":"hr.diagnostics_horizon_days","label":"Нагадувати про кінець випробування, днів наперед","description":"За скільки днів до кінця випробування кадрова перевірка (крок закриття «Перевірка зарплати») показує нагадування","group":"PAYROLL","unit":"DAYS","default":7,"min":0,"max":90,"level":"BASE","groupLabel":"Зарплата і кадри","unitLabel":"днів","module":"payroll","value":7,"changed":false,"origin":"DEFAULT"}
```

Помилки з випадків:

- `1001` «Налаштування «trade.unknown_setting» не оголошено: перелік — settings.list» — Сценарій «Налаштування програми — перелік налаштувань модуля, відмова на неоголошений код», крок 3

### settings.set

Зміна налаштування програми

> value — у одиниці налаштування, у межах min…max; org — лише для рівня ORGANIZATION.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`SETTINGS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `code` | string | так | Код налаштування | `["trim","required","string"]` |
| `value` | будь-що | так | Значення | `"required"` |
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `code`, `label`, `description`, `group`, `unit`, `default`, `min`, `max`, `choices`, `level`, `groupLabel`, `unitLabel`, `module`, `value`, `changed`, `origin`, `updatedAt`, `updatedBy`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Файли — ліміт розміру з налаштування, лише дозволені типи, вміст відповідає розширенню», крок 2):

```json
{"code":"attachment.max_kb","value":2}
→ {"code":"attachment.max_kb","label":"Найбільший розмір файлу, КБ","description":"Найбільший розмір одного файлу, що прикріплюється до документа чи елемента довідника, у кілобайтах: 20480 — 20 МБ; більший файл не приймається","group":"GENERAL","unit":"KILOBYTES","default":20480,"min":1,"max":23552,"level":"BASE","groupLabel":"Загальні","unitLabel":"КБ","module":"engine","value":2,"changed":true,"origin":"BASE","updatedAt":"2026-11-12T10:00:00Z","updatedBy":"Система"}
```

Помилки з випадків:

- `1001` «Налаштування «trade.unknown_setting» не оголошено: перелік — settings.list» — Сценарій «Налаштування програми — перелік налаштувань модуля, відмова на неоголошений код», крок 2

### settlements.balance.list

Залишки розрахунків з контрагентами за договорами

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата | `"date"` |
| `counterparty` | `Id` |  | Контрагент | `"uuid"` |
| `contract` | `Id` |  | Договір | `"uuid"` |
| `side` | CUSTOMER \| SUPPLIER |  | Сторона розрахунків | `{"one_of":["CUSTOMER","SUPPLIER"]}` |

Результат: об'єкт.
 Поля: `date`, `items`, `receivable`, `advancesReceived`, `payable`, `advancesIssued`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |

Приклад (Сценарій «Вступний борг постачальнику, статус платника ПДВ поставлено в картці пізніше: після повної оплати ПДВ у розрахунках 0, «ПК під ризиком» немає», крок 7):

```json
{"org":"$organization:00002","date":"2026-10-31","side":"SUPPLIER"}
→ {"date":"2026-10-31","items":[],"receivable":"0.00","advancesReceived":"0.00","payable":"0.00","advancesIssued":"0.00"}
```

Помилки з випадків:

- `1001` «Поле «Сторона розрахунків»: недопустиме значення «buyer» (допустимі: CUSTOMER, SUPPLIER)» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 7

### setup.balanceTables.get

Таблиці «Інших залишків» майстра: рахунки «Капітал і інше», рахунки податків, рахунок і сторона нового рядка

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

Параметрів немає (`{}`).

Результат: об'єкт.
 Поля: `equity`, `taxes`.

Приклад (Сценарій «Майстер — таблиці «Інших залишків» від сервера — рахунки капіталу, 471 з «у т. ч. ЄСВ», рахунки податків», крок 1):

```json
{}
→ {"equity":{"accounts":[{"account":"401","account$":"Статутний капітал","side":"CREDIT"},{"account":"402","account$":"Пайовий капітал","side":"CREDIT"},{"account":"403","account$":"Інший зареєстрований капітал","side":"CREDIT"}],"newRow":{"account":"401","account$":"Статутний капітал","side":"CREDIT"}},"taxes":{"taxes":[{"tax":"military_levy","name":"Військовий збір з доходів фізичних осіб","account":"642"},{"tax":"military_levy_fop_general","name":"Військовий збір ФОП на загальній системі","account":"642"},{"tax":"military_levy_fop","name":"Військовий збір ФОП — платника єдиного податку","acco…
```

### setup.draft.get

Чернетка майстра

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `key` | string |  | Ключ чернетки | `["trim","string"]` |

Результат: об'єкт.
 Поля: `key`, `draft`, `updatedAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування користувача і чернетка майстра зберігаються в базі», крок 9):

```json
{}
→ {"key":"new_org","draft":null,"updatedAt":null}
```

### setup.draft.set

Збереження чернетки майстра

вид `COMMAND`; ефект `PREFERENCES`; квитанція `RECORD`; журнал `SKIP`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `key` | string |  | Ключ чернетки | `["trim","string"]` |
| `draft` | `OrgSetupDraftPart` |  | Чернетка майстра | `"object"` |

Результат: об'єкт.
 Поля: `key`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування користувача і чернетка майстра зберігаються в базі», крок 11):

```json
{"draft":{"step":4,"kind":"LEGAL","organization":{"name":"ТОВ «Чернетка»"}}}
→ {"key":"new_org"}
```

Помилки з випадків:

- `1001` «Поле «draft.balances.cash»: очікується список або null» — Сценарій «Налаштування користувача і чернетка майстра зберігаються в базі», крок 10

### setup.preview

Перегляд створення

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: INTERACTIVE`).

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `draft` | `OrgSetupDraft` | так | Чернетка майстра | `["required","object"]` |

Результат: об'єкт.
 Поля: `org`, `documents`, `created`, `warnings`, `balance`, `balanceClosedTo`, `postings`, `derived`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Майстер: залишок 471 з «у т. ч. ЄСВ» — сервер ділить на оплату відпусток і ЄСВ (20 000,00 + 4 400,00); ЄСВ 0 — один рядок; порожнє чи більше суми — помилка поля», крок 3):

```json
{"draft":{"organization":{"name":"ТОВ «Відпустка Нуль»","edrpou":"40000006","koatuu":"8036100000","vatPayer":false,"taxSystem":"GENERAL"},"balances":{"cash":[{"kind":"CASH","amount":"24400"}],"accounts":[{"account":"471","cr":"24400","esv":"0"}]},"kind":"LEGAL","profile":{"hasInventory":false,"hasEmployees":true},"accountingStartDate":"2026-12-01"}}
→ {"org":"$id8","documents":["$id9","$id10"],"created":[{"kind":"catalog","type":"organization","id":"$id8","name":"ТОВ «Відпустка Нуль»"},{"kind":"catalog","type":"cash_desk","id":"$id11","name":"Основна каса"},{"kind":"document","type":"opening_balance","id":"$id9","name":"ВЗ-000001"}],"warnings":[{"field":"draft.balances.preStart","message":"Облік у програмі ведеться з 01.12.2026: без оборотів доходів і витрат з 01.01.2026 фінансова звітність і декларація з податку на прибуток за 2026 рік охоплять лише місяці обліку в програмі. Якщо підприємство працювало до 01.12.2026, внесіть їх на вкладці …
```

Помилки з випадків:

- `1001` «ЄСВ 30 000,00 більший за залишок 24 400,00» — Сценарій «Майстер: залишок 471 з «у т. ч. ЄСВ» — сервер ділить на оплату відпусток і ЄСВ (20 000,00 + 4 400,00); ЄСВ 0 — один рядок; порожнє чи більше суми — помилка поля», крок 5

### setup.profileDefault.get

Типові опції облікової політики й ознаки профілю нової організації за профілем; ознаки, які для профілю щось вмикають

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `kind` | LEGAL \| FOP | так | Вид суб'єкта | `["required",{"one_of":["LEGAL","FOP"]}]` |
| `taxSystem` | GENERAL \| SINGLE_1 \| SINGLE_2 \| SINGLE_3 |  | Система оподаткування | `{"one_of":["GENERAL","SINGLE_1","SINGLE_2","SINGLE_3"]}` |
| `singleTaxRate` | WITH_VAT \| WITHOUT_VAT |  | Ставка єдиного податку | `{"one_of":["WITH_VAT","WITHOUT_VAT"]}` |
| `vatPayer` | boolean |  | Платник ПДВ | `"boolean"` |
| `diiaCityResident` | boolean |  | Резидент Дія Сіті | `"boolean"` |
| `reportingFramework` | string |  | Склад фінансової звітності | `"string"` |
| `enterpriseCategory` | string |  | Категорія підприємства | `"string"` |
| `profile` | `ProfileFlags` |  | Ознаки профілю | `"object"` |
| `date` | `Date` |  | Дата початку обліку | `"date"` |

Результат: об'єкт.
 Поля: `policy`, `profile`, `switchingFlags`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Типові значення нової організації — з одного оголошення: виробництво → середньозважена, юрособа → класи 8 і 9, ФОП — без працівників», крок 7):

```json
{"kind":"FOP","taxSystem":"SINGLE_3","singleTaxRate":"WITHOUT_VAT"}
→ {"policy":{},"profile":{"hasConsignment":false,"hasEmployees":false,"hasFixedAssets":false,"hasForeignCurrency":false,"hasInventory":true,"hasProduction":false,"hasRetail":false,"hasTransport":false},"switchingFlags":["hasInventory","hasProduction","hasRetail"]}
```

### setup.taxOption.list

Системи оподаткування для виду суб'єкта

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `kind` | LEGAL \| FOP | так | Вид суб'єкта | `["required",{"one_of":["LEGAL","FOP"]}]` |
| `date` | `Date` |  | Дата початку обліку | `"date"` |
| `registrationDate` | `Date` |  | Дата державної реєстрації | `"date"` |

Результат: об'єкт.
 Поля: `systems`, `diiaCityRefusal`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Типові значення нової організації — з одного оголошення: виробництво → середньозважена, юрособа → класи 8 і 9, ФОП — без працівників», крок 9):

```json
{"kind":"LEGAL","date":"2026-01-01"}
→ {"systems":[{"code":"GENERAL","label":"Загальна","rates":[],"ratesRefusal":null,"vatChoice":true,"employeesRefusal":null,"diiaCity":true},{"code":"SINGLE_3","label":"Єдиний податок, група 3","rates":[{"code":"WITHOUT_VAT","label":"5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)","vatPayer":false},{"code":"WITH_VAT","label":"3 % доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)","vatPayer":true}],"ratesRefusal":null,"vatChoice":false,"employeesRefusal":null,"diiaCity":true}],"diiaCityRefusal":null}
```

### system.info.get

Версія, шлях до бази, модулі, поточна дата

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `ifNoneMatch` | string |  | Відбиток (etag) | `["trim","string",{"max_length":200}]` |

Результат: об'єкт або `ArtifactAnswer`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», крок 1):

```json
{}
→ {"version":"0.24.1","dbPath":":memory:","modules":[{"code":"engine","label":"Ядро","reportGroup":"Бухгалтерський облік"},{"code":"print","label":"Друковані форми","reportGroup":"Друковані форми"},{"code":"regforms","label":"Регламентована звітність","reportGroup":"Регламентована звітність"}],"today":"2027-01-15"}
```

### system.reset

Перестворює базу (лише для демо)

вид `ADMIN`; ефект `ADMIN`; квитанція `NONE`; **спитайте людину**: Скинути базу до початкового стану: усі облікові дані буде видалено; **звичайним шляхом не відкотити** (`WIPES_BASE`); журнал `AUTO`/`BASE`; лише в режимі SERVE.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `seedDemo` | boolean |  | Демо-дані | `"boolean"` |
| `template` | string |  |  | `"string"` |
| `year` | integer |  | Рік | `"integer"` |
| `volume` | OFF \| SMOKE \| FULL |  |  | `["trim",{"one_of":["OFF","SMOKE","FULL"]}]` |
| `through` | string |  |  | `["trim","string"]` |
| `months` | integer |  |  | `["integer",{"min_number":0}]` |

Результат: об'єкт.
 Поля: `ok`, `demo`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Скидання бази з шаблоном «Приклад Виробництво» за 2025 рік», крок 2):

```json
{"seedDemo":true,"template":"demo_production","year":2025}
→ {"ok":true}
```

Помилки з випадків:

- `1006` «Шаблон демо-даних «demo_bakery» недоступний: модуль демо-даних його не пропонує» — Сценарій «Скидання бази з шаблоном «Приклад Виробництво» за 2025 рік», крок 1

### ui.prefs.get

Налаштування користувача в базі

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `keys` | [string] |  | Ключі налаштувань | `{"list_of":["required","string"]}` |

Результат: об'єкт.
 Поля: `values`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Налаштування користувача і чернетка майстра зберігаються в базі», крок 1):

```json
{}
→ {"values":{}}
```

### ui.prefs.set

Зміна налаштувань користувача (null — видалити)

вид `COMMAND`; ефект `PREFERENCES`; квитанція `NONE`; журнал `SKIP`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `values` | `UiPrefValues` | так | Налаштування | `["required","object"]` |

Результат: об'єкт.
 Поля: `values`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Журнал документів — автор і час останньої зміни документа», крок 7):

```json
{"values":{"notifyOthers":false}}
→ {"values":{"notifyOthers":false}}
```

Помилки з випадків:

- `1001` «Організацію не знайдено в цій базі» — Сценарій «Налаштування користувача і чернетка майстра зберігаються в базі», крок 4
- `1007` «Токен агента дає лише читання (READ), а метод «ui.prefs.set» записує (x-effect PREFERENCES). Попросіть людину видати токен з доступом WRITE» — Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 13

### ui.target.resolve

Посилання на екрани

> Ціль — екран як дані {kind, …} (схема Target), до 50. Для кожної: exists, available (права, як у меню), label, link (/#/open?t=…, адресу сервера додає викликач); недоступна — reason і need {permission, grantedBy}, як api.method. З org — shown і hiddenHint: чи є екран у меню цієї організації (прихований профілем — не відмова). Посилань не складайте самі.

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `targets` | [`Target`] | так | Цілі | `["required","not_empty_list"]` |
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `items`, `org`, `notes`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Цілі інтерфейсу — екран як дані, посилання на нього й права людини», крок 12):

```json
{"targets":[{"kind":"SECTION","code":"production"}]}
→ {"items":[{"target":{"kind":"SECTION","code":"production"},"exists":true,"available":true,"label":"Розділ: Виробництво","link":"/#/open?t=eyJraW5kIjoiU0VDVElPTiIsImNvZGUiOiJwcm9kdWN0aW9uIn0"}],"notes":["link — шлях від адреси сервера (тієї, де /rpc чи канал агентів): адресу сервера додає викликач; без адреси (агент говорить з програмою через процес, а не за адресою) назвіть людині екран за label","Організацію не задано (org): чи є екран у меню організації (профіль ФОП, без виробництва…), не перевірено — shown немає"]}
```

Помилки з випадків:

- `1001` «Ціль 2: поле «Валюта»: очікується літерний код валюти з трьох латинських літер (USD); Організацію не знайдено» — Сценарій «Цілі інтерфейсу — екран як дані, посилання на нього й права людини», крок 13

### user.agentToken.create

Видати собі токен ШІ-агента (показується один раз): агент діятиме від вашого імені

> Видати собі токен ШІ-агента (показується один раз): агент діє від вашого імені й бачить усе, що бачите ви; «Система» токена не видає (1006).

вид `COMMAND`; ефект `ACCESS`; квитанція `CREDENTIAL`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `access` | READ \| WRITE | так | Доступ | `["required",{"one_of":["READ","WRITE"]}]` |
| `label` | string |  | Призначення токена | `["trim","string",{"max_length":100}]` |

Результат: об'єкт.
 Поля: `token`, `id`, `user`, `label`, `tokenHint`, `access`, `createdAt`, `createdBy`, `lastUsedAt`, `revokedAt`, `revokedBy`, `active`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Файли для агента — READ читає без окремого дозволу, додає лише WRITE, від імені людини», крок 2):

```json
{"access":"READ"}
→ {"id":"$reader","user":{"id":"$anna","name":"Анна Коваль","disabled":false},"label":"","access":"READ","createdAt":"2026-11-12T10:00:00Z","createdBy":"Анна Коваль","lastUsedAt":null,"revokedAt":null,"revokedBy":null,"active":true}
```

Помилки з випадків:

- `1006` «Токен ШІ-агента видає користувач, що увійшов у програму: агент діятиме від його імені» — Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 3
- `1007` «Агентам недоступний метод «user.agentToken.create» (x-effect ACCESS): адміністрування і дії поза програмою виконує людина» — Сценарій «Агент записує дані від імені людини — журнал «через ШІ-агента», ідемпотентний requestId, пробний запуск з проводками», крок 10

### user.agentToken.list

Токени ШІ-агентів користувачів бази

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `user` | `Id` |  | Користувач | `"uuid"` |
| `includeRevoked` | boolean |  | Показати відкликані | `"boolean"` |

Результат: об'єкт.
 Поля: `items`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 21):

```json
{"user":"$petro"}
→ {"items":[{"id":"$petroTok","user":{"id":"$petro","name":"Петро Сидоренко","disabled":false},"label":"Каса","access":"READ","createdAt":"2026-07-31T10:00:00Z","createdBy":"Петро Сидоренко","lastUsedAt":null,"revokedAt":null,"revokedBy":null,"active":true}]}
```

Помилки з випадків:

- `1007` «Агентам недоступний метод «user.agentToken.list» (x-effect NONE): адміністрування і дії поза програмою виконує людина» — Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 16

### user.agentToken.revoke

Відкликати токен агента

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; **спитайте людину**: Відкликати токен ШІ-агента: агент, що з ним працює, втратить доступ; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | string | так | Токен агента | `["trim","required","string",{"max_length":64}]` |

Результат: об'єкт.
 Поля: `id`, `user`, `label`, `tokenHint`, `access`, `createdAt`, `createdBy`, `lastUsedAt`, `revokedAt`, `revokedBy`, `active`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 23):

```json
{"id":"$readTok"}
→ {"id":"$readTok","user":{"id":"$anna","name":"Анна Коваль","disabled":false},"label":"Аналітика продажів","access":"READ","createdAt":"2026-07-31T10:00:00Z","createdBy":"Анна Коваль","lastUsedAt":null,"revokedAt":"2026-07-31T10:00:00Z","revokedBy":"Анна Коваль","active":false}
```

Помилки з випадків:

- `1006` «Токен «Аналітика продажів» користувача «Анна Коваль» уже відкликано» — Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 25

### user.create

Створення користувача

> password — обов'язковий (6–128 символів); mustChangePassword (типово false; форма «Новий користувач» — так) — людина задасть свій пароль під час першого входу (auth.login відповідає 1006 PASSWORD_CHANGE_REQUIRED, далі auth.password.set з currentPassword). roles — коди ролей бази (access.role.list), [] — без ролей; обов'язкове для всіх, крім першого користувача бази: він «Адміністратор». Змінює ролі access.userRoles.set.

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `name` | string | так | Ім'я | `["trim","required","string",{"max_length":100}]` |
| `position` | string |  | Посада | `["trim","string",{"max_length":100}]` |
| `password` | string |  | Пароль | `["string",{"max_length":128}]` |
| `mustChangePassword` | boolean |  | Попросити змінити пароль під час першого входу | `"boolean"` |
| `kind` | PERSON |  | Вид користувача | `{"one_of":["PERSON"]}` |
| `roles` | [string] |  | Ролі | `[{"list_of":["required","string"]}]` |

Результат: об'єкт.
 Поля: `id`, `name`, `kind`, `position`, `hasPassword`, `mustChangePassword`, `disabled`, `version`, `createdAt`, `lastLoginAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 32):

```json
{"name":"Ірина Тестова","position":"Бухгалтер","password":"пароль-ірини","roles":["viewer"]}
→ {"id":"$accountant","name":"Ірина Тестова","kind":"PERSON","position":"Бухгалтер","hasPassword":true,"mustChangePassword":false,"disabled":false,"version":1,"createdAt":"2027-01-15T10:00:00Z","lastLoginAt":null}
```

Помилки з випадків:

- `1001` «Ролі «cashier» у базі немає» — Сценарій «Вузька роль — чужий документ і методи ролей недоступні (1007), «Адміністратор» і своє — доступні», крок 26
- `1007` «Агентам недоступний метод «user.create» (x-effect ACCESS): адміністрування і дії поза програмою виконує людина» — Сценарій «Токен ШІ-агента — від імені людини, що його видала; READ лише читає, адміністрування заборонено», крок 15

### user.disable

Вимкнути користувача: без входу й сеансів, ім'я лишається в журналі

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; **спитайте людину**: Вимкнути користувача: його сеанси буде завершено; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Користувач | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `name`, `kind`, `position`, `hasPassword`, `mustChangePassword`, `disabled`, `version`, `createdAt`, `lastLoginAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 5):

```json
{"id":"$oleg"}
→ {"id":"$oleg","name":"Олег Петренко","kind":"PERSON","position":"","hasPassword":true,"mustChangePassword":false,"disabled":true,"version":2,"createdAt":"2026-03-31T10:00:00Z","lastLoginAt":null}
```

Помилки з випадків:

- `1006` «Не можна вимкнути останнього активного користувача» — Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 7

### user.enable

Увімкнути вимкненого користувача

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Користувач | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `id`, `name`, `kind`, `position`, `hasPassword`, `mustChangePassword`, `disabled`, `version`, `createdAt`, `lastLoginAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 8):

```json
{"id":"$oleg"}
→ {"id":"$oleg","name":"Олег Петренко","kind":"PERSON","position":"","hasPassword":true,"mustChangePassword":false,"disabled":false,"version":3,"createdAt":"2026-03-31T10:00:00Z","lastLoginAt":null}
```

### user.list

Користувачі бази

> hasPassword, version, createdAt, lastLoginAt — лише з правом «Користувачі й ролі».

вид `QUERY`; ефект `NONE`; швидкість `FAST`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `includeDisabled` | boolean |  | Показати вимкнених | `"boolean"` |
| `includeSystem` | boolean |  | Показати службового | `"boolean"` |

Результат: [`UserListItem`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 4):

```json
{}
→ [{"id":"$anna","name":"Анна Коваль","kind":"PERSON","position":"Головний бухгалтер","hasPassword":true,"mustChangePassword":false,"disabled":false,"version":1,"createdAt":"2026-03-31T10:00:00Z","lastLoginAt":null},{"id":"$oleg","name":"Олег Петренко","kind":"PERSON","position":"","hasPassword":true,"mustChangePassword":false,"disabled":false,"version":1,"createdAt":"2026-03-31T10:00:00Z","lastLoginAt":null}]
```

### user.setPassword

Задати пароль користувача

вид `COMMAND`; ефект `ACCESS`; квитанція `RECORD`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Користувач | `["required","uuid"]` |
| `password` | string |  | Пароль | `["string",{"max_length":128}]` |
| `currentPassword` | string |  | Поточний пароль | `"string"` |
| `mustChangePassword` | boolean |  | Попросити змінити пароль під час першого входу | `"boolean"` |

Результат: об'єкт.
 Поля: `id`, `hasPassword`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Зміна пароля завершує інші сеанси людини — які зміни вдаються, які відмовлені», крок 5):

```json
{"id":"$anna","password":"новий-пароль-анни","currentPassword":"аннин-пароль"}
→ {"id":"$anna","hasPassword":true}
```

Помилки з випадків:

- `1006` «Службовому користувачу не можна задати пароль» — Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 14
- `1001` «Неправильний поточний пароль» — Сценарій «Зміна пароля завершує інші сеанси людини — які зміни вдаються, які відмовлені», крок 1

### user.update

Зміна імені або посади користувача

вид `COMMAND`; ефект `ACCESS`; квитанція `ID`; журнал `AUTO`/`USERS`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `id` | `Id` | так | Користувач | `["required","uuid"]` |
| `version` | integer | так | Версія | `["required","positive_integer"]` |
| `name` | string |  | Ім'я | `["trim","string",{"max_length":100}]` |
| `position` | string |  | Посада | `["trim","string",{"max_length":100}]` |

Результат: об'єкт.
 Поля: `id`, `name`, `kind`, `position`, `hasPassword`, `mustChangePassword`, `disabled`, `version`, `createdAt`, `lastLoginAt`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `CONFLICT` | 1005 | Прочитайте знову (get) і повторіть зміну з новою version |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 33):

```json
{"id":"$accountant","version":1,"position":"Головний бухгалтер"}
→ {"id":"$accountant","name":"Ірина Тестова","kind":"PERSON","position":"Головний бухгалтер","hasPassword":true,"mustChangePassword":false,"disabled":false,"version":2,"createdAt":"2027-01-15T10:00:00Z","lastLoginAt":null}
```

Помилки з випадків:

- `1006` «Службового користувача не можна змінити» — Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 16
- `1005` «Поки ви редагували користувача «Олег Петренко», його змінено (версія 4, у вашій формі — 1). Оновіть дані й повторіть зміни» — Сценарій «Користувачі бази — унікальне ім'я, пароль, вимкнення, журнал без паролів», крок 15

