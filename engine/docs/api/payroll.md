<!-- Згенеровано `ledgerd api-docs` з документа OpenRPC збірки; не редагуйте вручну. Оновити: `ledgerd api-docs --out engine/docs/api`. -->
# `payroll` — Зарплата і кадри

Нарахування, податки, ЄСВ, табель

[← Зміст](README.md). Методів: 28; типів документів: 33; звітів: 29. Для агента те саме дає `api.module {code: "payroll"}`.

Область «Кадри»: методи `hr.*` і документи, довідники, звіти розділу — `api.module {code: "hr"}`.

## Типи документів

| Код | Назва | Проводиться | Команди форми |
|---|---|---|---|
| `doc:payroll.accrual` | Нарахування зарплати | так | `payroll.payrollAccrual.fill` |
| `doc:payroll.salary_payment` | Виплата зарплати | так | `payroll.salaryPayment.fill` |
| `doc:hr.hire` | Прийняття на роботу | так |  |
| `doc:hr.transfer` | Кадрове переведення | так |  |
| `doc:hr.dismissal` | Звільнення | так |  |
| `doc:hr.vacation` | Відпустка | так |  |
| `doc:payroll.sick_leave` | Тимчасова непрацездатність | так |  |
| `doc:payroll.history` | Початкові дані для середнього заробітку | так |  |
| `doc:payroll.salary_advance` | Нарахування за першу половину місяця | так | `payroll.payrollAccrual.fill` |
| `doc:hr.time_sheet` | Табель обліку використання робочого часу | так | `hr.timeSheet.fill` |
| `doc:payroll.maternity_leave` | Відпустка у зв'язку з вагітністю та пологами | так |  |
| `doc:payroll.average_payment` | Оплата за середнім заробітком | так |  |
| `doc:payroll.extra_work` | Робота понад норму | так |  |
| `doc:hr.suspension` | Призупинення дії трудового договору | так |  |
| `doc:hr.suspension_renewal` | Відновлення дії трудового договору | так |  |
| `doc:hr.military_call_up` | Призов на військову службу | так |  |
| `doc:hr.vacation_compensation` | Компенсація відпустки | так |  |
| `doc:payroll.indexation_base` | Встановлення базового місяця індексації | так |  |
| `doc:payroll.deduction_order` | Утримання з працівника | так |  |
| `doc:payroll.gph_act` | Акт виконаних робіт (ЦПД, гіг-контракт) | так |  |
| `doc:hr.shift_roster` | Графік змінності | так | `hr.shiftRoster.fill` |
| `doc:hr.staff_schedule` | Штатний розпис | так | `hr.staffSchedule.fill` |
| `doc:hr.vacation_opening` | Введення залишків відпусток | так |  |
| `doc:hr.salary_change` | Зміна окладів | так | `hr.salaryChange.fill` |
| `doc:hr.vacation_schedule` | Графік відпусток | так | `hr.vacationSchedule.fill` |
| `doc:hr.tck_notice` | Повідомлення до ТЦК | так | `hr.tckNotice.fill` |
| `doc:hr.disciplinary_action` | Дисциплінарне стягнення | так |  |
| `doc:hr.disciplinary_removal` | Зняття дисциплінарного стягнення | так |  |
| `doc:hr.incentive_order` | Заохочення | так |  |
| `doc:hr.business_trip` | Відрядження | так |  |
| `doc:hr.military_reconciliation` | Звіряння військового обліку | так | `hr.militaryReconciliation.fill` |
| `doc:hr.reservation` | Бронювання працівника | так |  |
| `doc:payroll.diia_limit_opening` | Дохід спеціалістів Дія Сіті до початку обліку (ліміт 240 000 €) | так |  |

## Довідники

| Код | Назва |
|---|---|
| `catalog:payroll.accrual_kind` | Вид нарахування |
| `catalog:payroll.gph_contract` | Договір ЦПД / гіг-контракт |
| `catalog:hr.tck` | ТЦК та СП |
| `catalog:hr.time_code` | Вид робочого часу |
| `catalog:hr.work_schedule` | Графік роботи |
| `catalog:hr.profession` | Професія |
| `catalog:hr.critical_decision` | Рішення про критичність |

## Звіти

| Код | Назва |
|---|---|
| `report:payroll.sheet` | Розрахункова відомість |
| `report:payroll.pay_terms` | Строки виплати зарплати |
| `report:payroll.payslip` | Розрахунковий листок |
| `report:payroll.tax_report` | Зведення ПДФО, військового збору і ЄСВ (J0500111) |
| `report:payroll.vacation_balances` | Залишки відпусток |
| `report:payroll.tax_quarterly` | Податковий розрахунок за місяцями кварталу (ФОП-роботодавець, F0500111) |
| `report:payroll.diia_city_limit` | Дія Сіті: річний ліміт доходу спеціалістів для ПДФО 5 % |
| `report:payroll.stat_1pv` | № 1-ПВ (місячна) «Звіт із праці» |
| `report:payroll.stat_1pv_quarterly` | № 1-ПВ (квартальна) «Звіт із праці» |
| `report:payroll.stat_3borg` | № 3-борг (місячна) «Звіт про заборгованість з оплати праці» |
| `report:payroll.diia_city_qualified_income` | Дія Сіті: частка кваліфікованого доходу |
| `report:payroll.diia_city_annual` | Дія Сіті: звіт про відповідність вимогам (дані для Мінцифри) |
| `report:hr.staffing` | Штатна розстановка |
| `report:hr.vacation_schedule_progress` | Виконання графіка відпусток |
| `report:hr.work_time_usage` | Використання робочого часу |
| `report:hr.personnel_history` | Кадрова історія |
| `report:hr.personal_card` | Особова картка працівника (П-2) |
| `report:hr.military_list` | Список персонального військового обліку |
| `report:hr.military_control` | Контроль військового обліку |
| `report:hr.discipline_journal` | Журнал стягнень і заохочень |
| `report:hr.turnover` | Рух і плинність кадрів |
| `report:hr.employees_list` | Списки працівників |
| `report:hr.contract_control` | Строки договорів і випробувань |
| `report:hr.sick_register` | Реєстр листків непрацездатності (ЕЛН) |
| `report:hr.pfu_labour_records` | Відомості про трудову діяльність для реєстру застрахованих осіб |
| `report:hr.pfu_claim` | Дані для заяви-розрахунку до ПФУ |
| `report:hr.pfu_payment_notice` | Дані для повідомлення про виплату страхових коштів (ПФУ) |
| `report:hr.reservation_check` | Контроль критеріїв бронювання |
| `report:hr.military_check_journal` | Журнал обліку результатів перевірок військового обліку |

## Методи

- [`hr.disciplinaryAction.list`](#hrdisciplinaryactionlist) — Чинні на дату дисциплінарні стягнення працівника (не зняті, строк дії не минув)
- [`hr.event.list`](#hreventlist) — Кадрові події за період: документ, тип, дата дії, працівник, зміст змін
- [`hr.militaryReconciliation.fill`](#hrmilitaryreconciliationfill) — Рядки звіряння військового обліку з розбіжностей у картках осіб на обліку, без запису
- [`hr.personalCard.get`](#hrpersonalcardget) — Особова справа працівника на дату
- [`hr.profession.import`](#hrprofessionimport) — Імпорт класифікатора професій ДК 003:2010 з файлу CSV (колонки «код;назва», UTF-8 або windows-1251, base64)
- [`hr.salaryChange.fill`](#hrsalarychangefill) — Рядки зміни окладів з працівників за охопленням, без запису
- [`hr.shiftRoster.fill`](#hrshiftrosterfill) — Зміни графіка змінності за циклом графіка роботи для працівників підрозділу з цим графіком, без запису
- [`hr.staffSchedule.fill`](#hrstaffschedulefill) — Штатний розпис з поточної розстановки (EMPLOYEES) або копії чинного розпису (PREVIOUS), без запису
- [`hr.staffing.get`](#hrstaffingget) — Чинний штатний розпис на дату і зайнятість посад: одиниць, оклад, зайнято, тимчасово відсутні, вакантно
- [`hr.tckNotice.fill`](#hrtcknoticefill) — Повідомлення до ТЦК з проведених прийнять і звільнень осіб на військовому обліку без повідомлення, без запису
- [`hr.tenure.get`](#hrtenureget) — Страховий і загальний стаж особи на дату (періоди картки і роботи в базі) та відсоток оплати лікарняних за стажем
- [`hr.timeSheet.fill`](#hrtimesheetfill) — Відмітки табеля за графіками роботи і проведеними документами, без запису
- [`hr.timeSheetGrid.get`](#hrtimesheetgridget) — Сітка табеля «працівники × дні місяця»: дні з нормою, працівники з графіком, клітинки за днями, підсумки, коди П-5
- [`hr.vacationRights.get`](#hrvacationrightsget) — Права на відпустки працівника за робочими роками і видами на дату
- [`hr.vacationSchedule.fill`](#hrvacationschedulefill) — Графік відпусток з працівників з невикористаним залишком на 1 січня і правом року, без запису
- [`payroll.bankRegister.export`](#payrollbankregisterexport) — Файл реєстру зарплатного проєкту для банку з виплати зарплати через банк: CSV за шаблоном
- [`payroll.calculate`](#payrollcalculate) — Розрахувати й записати зарплату за місяць
- [`payroll.diiaCityCompliance.get`](#payrolldiiacitycomplianceget) — Відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)
- [`payroll.diiaCityCompliance.preview`](#payrolldiiacitycompliancepreview) — Попередня оцінка відповідності вимогам Дія Сіті за місяць до його закриття, без запису
- [`payroll.diiaCityCompliance.set`](#payrolldiiacitycomplianceset) — Встановити вручну відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)
- [`payroll.diiaCityTaxDebt.set`](#payrolldiiacitytaxdebtset) — Податковий борг
- [`payroll.employee.list`](#payrollemployeelist) — Працівники організації зі станом на дату (за кадровими наказами)
- [`payroll.headcount.get`](#payrollheadcountget) — Чисельність працівників за місяць
- [`payroll.payrollAccrual.fill`](#payrollpayrollaccrualfill) — Нарахування зарплати за місяць: заповнити або перерахувати той самий документ, без запису
- [`payroll.payslip.get`](#payrollpayslipget) — Розрахунковий листок працівника
- [`payroll.preview`](#payrollpreview) — Попередній розрахунок зарплати за місяць без запису
- [`payroll.salaryPayment.fill`](#payrollsalarypaymentfill) — Рядки виплати зарплати всім до виплати за місяць, без запису
- [`payroll.vacationBalance.get`](#payrollvacationbalanceget) — Залишок щорічної основної відпустки працівника на дату: днів стажу для відпустки, належить, використано, не використано

### hr.disciplinaryAction.list

Чинні на дату дисциплінарні стягнення працівника (не зняті, строк дії не минув)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `employee` | `Id` | так | Працівник | `["required","uuid"]` |
| `date` | `Date` | так | На дату | `["required","date"]` |

Результат: об'єкт.
 Поля: `actions`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Стягнення: місяць з дня виявлення подовжується на дні ТН (до 12.10.2026); шість місяців; пояснення; одне стягнення за проступок; діє до 05.10.2027», крок 9):

```json
{"org":"$org","employee":"$worker","date":"2027-10-06"}
→ {"actions":[]}
```

Помилки з випадків:

- `1001` «Поле «Працівник»: некоректний ідентифікатор; Поле «На дату»: некоректна дата (очікується РРРР-ММ-ДД)» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 19

### hr.event.list

Кадрові події за період: документ, тип, дата дії, працівник, зміст змін

> Кадрові події за період: документ, тип, дата дії, працівник, зміст «було → стало».

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `from` | `Date` | так | Початок періоду | `["required","date"]` |
| `to` | `Date` | так | Кінець періоду | `["required","date"]` |
| `employee` | `Id` |  | Працівник | `"uuid"` |
| `kinds` | [string] |  | Види документів | `{"list_of":"string"}` |

Результат: [`HrEvent`].

Таблиця «Кадрові події» (``): `doc`, `docType`, `number`, `date`, `effectiveDate`, `employee`, `event`, `summary`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Кадровий журнал: стягнення ДС-, зняття ЗДС-, заохочення ЗАО-, відрядження ВДР-, звіряння ЗВО-, бронювання БР- — у журналі за жовтень–листопад 2026 на дату наказу (відрядження — на дату початку)», крок 10):

```json
{"org":"$org","from":"2026-10-01","to":"2026-11-30","employee":"$other"}
→ []
```

Помилки з випадків:

- `1001` «Кінець періоду раніший за початок» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 7

### hr.militaryReconciliation.fill

Рядки звіряння військового обліку з розбіжностей у картках осіб на обліку, без запису

> Заповнити звіряння військового обліку розбіжностями з карток осіб на обліку (без ВОД, ВОД старше року, без номера в Реєстрі, ТЦК або ВОС).  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.military_reconciliation`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Звіряння військового обліку: без звіряння з ТЦК — warning з 01.11, error з 02.12; «Заповнити» — розбіжності з картки; журнал за додатком 9», крок 4):

```json
{"doc":{"type":"hr.military_reconciliation","org":"$org","date":"2026-11-20","header":{"kind":"TCK","tck":"$tck","checkedBy":"$inspector_p"}}}
→ {"id":"$filled","type":"hr.military_reconciliation","org":"$org","number":"","date":"2026-11-20","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"kind":"TCK","tck":"$tck","checkedBy":"$inspector_p","kind$":"Звіряння з ТЦК та СП","tck$":"Дарницький РТЦК та СП м. Києва","checkedBy$":"Коваль Оксана Петрівна","checkedBy$role":null,"checkedBy$role$":null},"tables":{"discrepancies":[{"employee":"$worker","field":"Номер облікового запису в Реєстрі","inList":"немає","fixed":false,"employee$":"Дорошенко Дмитро Олегович","employee$role":"EMPLOYEE","employe…
```

Помилки з випадків:

- `1001` «Заповнити можна лише звіряння військового обліку» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 20

### hr.personalCard.get

Особова справа працівника на дату

> Особова справа працівника на дату: картка, умови, кадрова історія, відпустки за робочими роками, відсутності року, військовий облік, стаж, строки.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `employee` | `Id` | так | Працівник | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `employee`, `person`, `terms`, `history`, `vacations`, `absences`, `military`, `tenure`, `deadlines`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Довідкові читання демо-бази — опис API, модель, журнал, друк, кадри, подання», крок 27):

```json
{"org":"$org","employee":"$employee:0001","date":"2027-01-15"}
→ {"employee":{"id":"$employee:0001","name":"Бондаренко Олег Іванович","tabNumber":"0001","rnokpp":"2637121410","employment":"MAIN","employment$":"Основне місце роботи","hireDate":"2019-03-01","dismissalDate":null,"contractKind":"INDEFINITE","contractKind$":"Безстроковий","contractEnd":null,"probationEnd":null,"person":"$person:00001"},"person":{"lastName":"Бондаренко","firstName":"Олег","middleName":"Іванович","rnokpp":"2637121410","sex":"MALE","military":[{"from":"2025-12-31","category":"LIABLE","staffKind":"SOLDIER","rank":"солдат","vos":"100915","registryNumber":"000000000001","vodKind":"ELE…
```

Помилки з випадків:

- `1001` «Поле «Працівник»: некоректний ідентифікатор; Не заповнено поле «Дата»» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 4

### hr.profession.import

Імпорт класифікатора професій ДК 003:2010 з файлу CSV (колонки «код;назва», UTF-8 або windows-1251, base64)

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`IMPORT`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `file` | string | так | Файл | `["required","string"]` |
| `edition` | string | так | Редакція класифікатора | `["required","string"]` |
| `linkPositions` | boolean |  | Зв'язати посади | `"boolean"` |

Результат: об'єкт.
 Поля: `created`, `updated`, `skipped`, `errors`, `linkedPositions`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Кадри й зарплата за ролями — розрахунок, розрахунковий листок, особова справа, команди форм, закриті типи», крок 20):

```json
{"file":"MzQzMzvQkdGD0YXQ…","edition":"Зміна № 17"}
→ {"created":3,"updated":0,"skipped":0,"errors":[{"line":3,"message":"Рядок 3: код «34А3» не відповідає формату ДК 003:2010 (3433, 1210.1)"}],"linkedPositions":3}
```

Помилки з випадків:

- `1001` «Поле «Файл»: очікується текст; Не заповнено поле «Редакція класифікатора»; Поле «Зв'язати посади»: очікується так/ні (true або false)» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 10

### hr.salaryChange.fill

Рядки зміни окладів з працівників за охопленням, без запису

> Заповнити зміну окладів працівниками за охопленням (усі, підрозділ, посада) і способом (відсоток, сума, нове значення) з округленням (KOP, UAH, TEN).  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.salary_change`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `scope` | ALL \| DIVISION \| POSITION | так | Охоплення | `["required",{"one_of":["ALL","DIVISION","POSITION"]}]` |
| `method` | PERCENT \| AMOUNT \| SET | так | Спосіб | `["required",{"one_of":["PERCENT","AMOUNT","SET"]}]` |
| `value` | `Decimal` | так | Значення | `["required","number"]` |
| `division` | `Id` |  | Підрозділ | `"uuid"` |
| `position` | `Id` |  | Посада | `"uuid"` |
| `rounding` | KOP \| UAH \| TEN |  | Округлення | `{"one_of":["KOP","UAH","TEN"]}` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Масова зміна окладів +10 % до гривні з 01.11.2026: 22 000,00 / 17 050,00 / 9 512,00; листопад — за новими окладами», крок 1):

```json
{"doc":{"type":"hr.salary_change","org":"$org","date":"2026-10-26","header":{"effectiveDate":"2026-11-01","basis":"Наказ № 77-к від 26.10.2026"}},"scope":"ALL","method":"PERCENT","value":10,"rounding":"UAH"}
→ {"id":"$filled","type":"hr.salary_change","org":"$org","number":"","date":"2026-10-26","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"effectiveDate":"2026-11-01","basis":"Наказ № 77-к від 26.10.2026","indexationRaise":false,"manualFields":["effectiveDate"]},"tables":{"rows":[{"employee":"$ivanenko","newSalary":"22000.00","oldSalary":"20000.00","oldRate":"1","delta":"2000.00","employee$":"Іваненко Ірина Петрівна","employee$role":"EMPLOYEE","employee$role$":"Працівник"},{"employee":"$kravets","newSalary":"17050.00","oldSalary":"15500.00","oldRate…
```

Помилки з випадків:

- `1001` «Посада потрібна для охоплення «посада»» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 13

### hr.shiftRoster.fill

Зміни графіка змінності за циклом графіка роботи для працівників підрозділу з цим графіком, без запису

> Заповнити графік змінності змінами за циклом графіка роботи шапки для працівників підрозділу з цим графіком (або перелічених).  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.shift_roster`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `employees` | [`Id`] |  | Працівники | `{"list_of":"uuid"}` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Норма часу за графіком: п'ятиденка 21 / 168, шестиденка 27 / 179, змінний 2/2 по 12 год — 16 / 192», крок 2):

```json
{"doc":{"type":"hr.shift_roster","org":"$org","date":"2026-11-05","header":{"period":"2026-11","workSchedule":"$shifts"},"tables":{}}}
→ {"id":"$id4","type":"hr.shift_roster","org":"$org","number":"","date":"2026-11-05","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"period":"2026-11","workSchedule":"$shifts","workSchedule$":"Змінний 2/2 по 12 год"},"tables":{"cells":[{"employee":"$lysenko","date":"2026-11-01","hours":"12","employee$":"Лисенко Тарас Миколайович","employee$role":"EMPLOYEE","employee$role$":"Працівник"},{"employee":"$lysenko","date":"2026-11-02","hours":"12","employee$":"Лисенко Тарас Миколайович","employee$role":"EMPLOYEE","employee$role$":"Працівник"},{"employee"…
```

Помилки з випадків:

- `1001` «Поле «Працівники»: некоректний ідентифікатор» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 17

### hr.staffSchedule.fill

Штатний розпис з поточної розстановки (EMPLOYEES) або копії чинного розпису (PREVIOUS), без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.staff_schedule`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `source` | EMPLOYEES \| PREVIOUS | так | Джерело | `["required",{"one_of":["EMPLOYEES","PREVIOUS"]}]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Штатний розпис «Заповнити» за розстановкою: працівники без підрозділу — рядок посади з порожнім підрозділом (Бухгалтер 1,5 × 16 000,00)», крок 1):

```json
{"doc":{"type":"hr.staff_schedule","org":"$org","date":"2026-11-13","header":{"kind":"FULL","effectiveDate":"2026-11-16","manualFields":["effectiveDate"]},"tables":{}},"source":"EMPLOYEES"}
→ {"id":"$filled","type":"hr.staff_schedule","org":"$org","number":"","date":"2026-11-13","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"kind":"FULL","effectiveDate":"2026-11-16","manualFields":["effectiveDate"],"kind$":"Затвердження штатного розпису"},"tables":{"units":[{"position":"$position:accountant","units":"1.5","salary":"16000.00","classifierCode":"3433","monthlyFund":"24000.00","position$":"Бухгалтер"},{"division":"$adm","position":"$position:director","units":"1","salary":"40000.00","classifierCode":"1210.1","monthlyFund":"40000.00","di…
```

Помилки з випадків:

- `1001` «Не заповнено поле «Джерело»» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 15

### hr.staffing.get

Чинний штатний розпис на дату і зайнятість посад: одиниць, оклад, зайнято, тимчасово відсутні, вакантно

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `division` | `Id` |  | Підрозділ | `"uuid"` |
| `position` | `Id` |  | Посада | `"uuid"` |

Результат: об'єкт.
 Поля: `schedule`, `rows`, `totals`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Заміщення на час декрету: зайнято 1, тимчасово відсутні 0, вакантно 0; прийняття строкового працівника без попередження», крок 4):

```json
{"org":"$org","date":"2026-10-05"}
→ {"schedule":{"doc":"$hr.staff_schedule:ШР-000001:2026-09-25","number":"ШР-000001","effectiveDate":"2026-10-01"},"rows":[{"division":"$acc","division$":"Бухгалтерія","position":"$position:accountant","position$":"Бухгалтер","classifierCode":"3433","units":"1","salary":"18000.00","monthlyFund":"18000.00","occupied":"1","temporarilyAbsent":"1","vacant":"0","outside":false,"employees":[{"employee":"$fedorova","name":"Федорова Христина Іванівна","tabNumber":"0001","rate":"1","salary":"18000.00","employment":"MAIN","since":"2025-10-01","absent":true,"replaced":false}]}],"totals":{"units":"1","occupi…
```

Помилки з випадків:

- `1001` «Не заповнено поле «Організація»; Поле «Підрозділ»: некоректний формат значення» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 2

### hr.tckNotice.fill

Повідомлення до ТЦК з проведених прийнять і звільнень осіб на військовому обліку без повідомлення, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.tck_notice`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `from` | `Date` |  | З | `"date"` |
| `to` | `Date` |  | По | `"date"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Повідомлення до ТЦК: звільнення військовозобов'язаного — строк 7 днів від наказу; призовник іншого ТЦК не йде в повідомлення першому ТЦК; знятий з обліку — без повідомлення», крок 5):

```json
{"doc":{"type":"hr.tck_notice","org":"$org","date":"2026-11-17","header":{"tck":"$tck1"}}}
→ {"id":"$id4","type":"hr.tck_notice","org":"$org","number":"","date":"2026-11-17","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"tck":"$tck1","tck$":"Перший тестовий ТЦК та СП"},"tables":{"rows":[{"employee":"$bondar","event":"DISMISSAL","order":"$dism","snapshot":"Військовозобов'язаний; звання: сержант; ВОС: 113110; Реєстр: ; наказ ЗВЛ-000001 від 16.11.2026","employee$":"Бондар Богдан Іванович","event$":"Звільнення","order$":"Звільнення ЗВЛ-000001 від 16.11.2026","employee$role":"EMPLOYEE","employee$role$":"Працівник"}]},"totals":{},"parties":[…
```

### hr.tenure.get

Страховий і загальний стаж особи на дату (періоди картки і роботи в базі) та відсоток оплати лікарняних за стажем

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `person` | `Id` | так | Фізична особа | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |
| `org` | `Id` |  | Організація | `"uuid"` |

Результат: об'єкт.
 Поля: `insurance`, `general`, `ours`, `sickPercent`, `periods`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Лікарняний на межі страхового стажу: рівно 3 / 5 / 8 років — 60 / 70 / 70 %, 5 днів по 500,00 — 1 500,00 / 1 750,00 / 1 750,00; 8 років і 1 день — 100 %, 2 500,00», крок 2):

```json
{"person":"$p36","date":"2026-09-30","org":"$org"}
→ {"insurance":{"years":3,"months":0,"days":0},"general":{"years":3,"months":0,"days":0},"ours":{"years":1,"months":0,"days":0},"sickPercent":60,"periods":[{"from":"2023-10-01","to":"2025-09-30","source":"card","employer":"ТОВ «Попередній роботодавець»"},{"from":"2025-10-01","to":"2026-09-30","source":"employment","employer":"ТОВ «Тестова організація»"}]}
```

Помилки з випадків:

- `1001` «Поле «Фізична особа»: некоректний ідентифікатор; Поле «Організація»: некоректний формат значення» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 5

### hr.timeSheet.fill

Відмітки табеля за графіками роботи і проведеними документами, без запису

> Заповнити табель відмітками за графіками роботи і проведеними документами (відпустки, лікарняні, відрядження, робота понад норму).  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.time_sheet`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `keepManual` | boolean |  | Зберегти змінені вручну | `"boolean"` |
| `employees` | [`Id`] |  | Працівники | `{"list_of":"uuid"}` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дострокове відновлення дії трудового договору: призупинення 01.10–29.12.2026, повідомлення 03.11, вихід 17.11 — листопад 7 142,86 (10 з 21 дня), ЄСВ 1 902,34; повідомлення пізніше ніж за 14 днів — помилка; у відомостях для ПФУ «Поновлення» 17.11.2026», крок 8):

```json
{"doc":{"type":"hr.time_sheet","org":"$org","date":"2026-11-30","header":{"period":"2026-11"}}}
→ {"id":"$id8","type":"hr.time_sheet","org":"$org","number":"","date":"2026-11-30","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"period":"2026-11","mode":"FULL","normDays":21,"normHours":"168","mode$":"Суцільний облік"},"tables":{"cells":["…","…","…"],"rows":["…"]},"totals":{"total":10},"parties":[{"field":"employee","table":"cells","row":0,"role":"EMPLOYEE","role$":"Працівник","side":null,"settles":false,"id":"$lytvyn","name":"Литвин Леонід Петрович"},{"field":"employee","table":"cells","row":1,"role":"EMPLOYEE","role$":"Працівник","side":null,…
```

Помилки з випадків:

- `1001` «Поле «Зберегти змінені вручну»: очікується так/ні (true або false)» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 16

### hr.timeSheetGrid.get

Сітка табеля «працівники × дні місяця»: дні з нормою, працівники з графіком, клітинки за днями, підсумки, коди П-5

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `Id` або `DocumentInput` |  | Табель | `{"or":["uuid",{"nested_object":{"id":"uuid","type":["required","string"],"org":[…` |
| `org` | `Id` |  | Організація | `"uuid"` |
| `period` | `Period` |  | Місяць | `"period"` |
| `division` | `Id` |  | Підрозділ | `"uuid"` |

Результат: об'єкт.
 Поля: `period`, `division`, `days`, `employees`, `codes`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Табель листопада 2026 «Відділ розроблення»: записаний з 1 працівником, «Заповнити» — 3 × 21 день = 63 клітинки, сітка й запис бачать усіх трьох; Дорош прибрано з причиною», крок 2):

```json
{"doc":"$ts"}
→ {"period":"2026-11","division":"$dev","days":[{"date":"2026-11-01","day":1,"weekday":7,"working":false,"holiday":false,"normHours":"0"},{"date":"2026-11-02","day":2,"weekday":1,"working":true,"holiday":false,"normHours":"8"},{"date":"2026-11-03","day":3,"weekday":2,"working":true,"holiday":false,"normHours":"8"}],"employees":[{"employee":"$bondar","name":"Бондар Анна Іванівна","tabNumber":"0001","position":null,"position$":null,"schedule":{"id":null,"code":"5x40","name":"П'ятиденка 40 год"},"rate":"1","normDays":21,"normHours":"168","cells":{"02":[{"code":"Р","hours":"8","source":null,"manual"…
```

Помилки з випадків:

- `1001` «Вкажіть табель (doc) або організацію і місяць; Вкажіть табель (doc) або організацію і місяць» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 9

### hr.vacationRights.get

Права на відпустки працівника за робочими роками і видами на дату

> Права на відпустки працівника за робочими роками і видами на дату: належить, нараховано, введено залишком, використано, компенсовано, залишок, відкладено (ч. 1 ст. 12 Закону № 2136-IX).

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `employee` | `Id` | так | Працівник | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `employee`, `date`, `workYears`, `totals`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Відпустка на дітей батькові: на 08.05.2021 права немає (коло — жінка), на 09.05.2021 — 10 днів (один з батьків)», крок 1):

```json
{"org":"$org","employee":"$father","date":"2021-05-08"}
→ {"employee":"$father","date":"2021-05-08","workYears":[{"from":"2021-01-04","to":"2022-01-03","excluded":0,"counted":125,"kinds":[{"kind":"ANNUAL","kindLabel":"Щорічна основна","entitled":"24","accrued":"8","opening":"0","used":"0","compensated":"0","balance":"8","deferredMartial":"0"}]}],"totals":[{"kind":"ANNUAL","kindLabel":"Щорічна основна","balance":"8","deferredMartial":"0","advance":"0"}]}
```

Помилки з випадків:

- `1001` «Поле «Працівник»: некоректний ідентифікатор; Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 3

### hr.vacationSchedule.fill

Графік відпусток з працівників з невикористаним залишком на 1 січня і правом року, без запису

> Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `hr.vacation_schedule`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |
| `includeRights` | boolean |  | Додати права року | `"boolean"` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Графік відпусток 2026: з 01.12 на 14 днів — повідомити до 17.11.2026; на 18.11 без повідомлення — прострочено; фактично з 07.12 — перенесено; перетин рядків — помилка», крок 1):

```json
{"doc":{"type":"hr.vacation_schedule","org":"$org","date":"2025-12-15","header":{"year":2026},"tables":{}}}
→ {"id":"$id4","type":"hr.vacation_schedule","org":"$org","number":"","date":"2025-12-15","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"year":2026},"tables":{"rows":[{"employee":"$oliynyk","vacationKind":"ANNUAL","days":48,"employee$":"Онищенко Оксана Павлівна","vacationKind$":"Щорічна основна","employee$role":"EMPLOYEE","employee$role$":"Працівник"},{"employee":"$pylypenko","vacationKind":"ANNUAL","days":48,"employee$":"Пилипенко Петро Сергійович","vacationKind$":"Щорічна основна","employee$role":"EMPLOYEE","employee$role$":"Працівник"}]},"tota…
```

Помилки з випадків:

- `1001` «Поле «Додати права року»: очікується так/ні (true або false)» — Сценарій «Параметри методів кадрів неправильних типів — 1001 з усіма полями», крок 18

### payroll.bankRegister.export

Файл реєстру зарплатного проєкту для банку з виплати зарплати через банк: CSV за шаблоном

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `Id` | так | Виплата зарплати | `["required","uuid"]` |
| `encoding` | windows-1251 \| UTF-8 |  | Кодування файла | `["trim",{"one_of":["windows-1251","UTF-8"]}]` |

Результат: об'єкт.
 Поля: `encoding`, `fileName`, `content`, `text`, `count`, `total`, `lines`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `NOT_FOUND` | 1004 | Знайдіть id через *.list; не вигадуйте id |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Реєстр зарплатного проєкту з виплати через банк: друкована форма і файл CSV (загальний формат і шаблон банку), працівник без картрахунку, виплата з каси, право друку», крок 7):

```json
{"doc":"$paid","encoding":"UTF-8"}
→ {"encoding":"UTF-8","fileName":"salary_register_2026-04-05_000001.csv","content":"RklPO0lCQU47U1VN…","text":"FIO;IBAN;SUM\r\nПетренко Петро Петрович;UA903999990000026201000000101;10000.00\r\nГречко Остап Петрович;UA633999990000026201000000102;8000.00\r\n","count":2,"total":"18000.00","lines":[{"number":1,"name":"Петренко Петро Петрович","rnokpp":"3000000102","iban":"UA903999990000026201000000101","amount":"10000.00"},{"number":2,"name":"Гречко Остап Петрович","rnokpp":"3000009414","iban":"UA633999990000026201000000102","amount":"8000.00"}]}
```

Помилки з випадків:

- `1004` «Документ $id4 не знайдено» — Сценарій «Реєстр зарплатного проєкту з виплати через банк: друкована форма і файл CSV (загальний формат і шаблон банку), працівник без картрахунку, виплата з каси, право друку», крок 12
- `1006` «Реєстр зарплатного проєкту складається для виплати «Через банк»; виплата з каси друкує платіжну відомість» — Сценарій «Реєстр зарплатного проєкту з виплати через банк: друкована форма і файл CSV (загальний формат і шаблон банку), працівник без картрахунку, виплата з каси, право друку», крок 11

### payroll.calculate

Розрахувати й записати зарплату за місяць

> Заповнює й записує «Нарахування зарплати» місяця (з firstHalf — «Нарахування за першу половину місяця»): наявний документ місяця оновлюється, рядки, введені вручну, лишаються; з post: true — ще й проводить.

вид `COMMAND`; ефект `LEDGER`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `post` | boolean |  | Провести | `[{"default":false},"boolean"]` |
| `firstHalf` | boolean |  | Перша половина місяця | `[{"default":false},"boolean"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |
| `INTEGRITY` | 1008 | Дефект програми, відкочено: зупиніться, повідомте людину (data.violations) |

Приклад (Сценарій «Зарплата за місяць — нарахування, утримання, ЄСВ, виплата, сплата податків, закриття», крок 1):

```json
{"org":"$org","period":"2026-03","post":true}
→ {"id":"$march_payroll","type":"payroll.accrual","org":"$org","number":"НЗ-000001","date":"2026-03-31","seq":2,"status":"POSTED","deletionMark":false,"version":1,"basedOn":null,"comment":"","header":{"period":"2026-03","manualFields":["period"]},"tables":{"accruals":[{"employee":"$ivanenko","kind":"$payroll.accrual_kind:salary","actionPeriod":"2026-03","dateFrom":"2026-03-01","dateTo":"2026-03-31","days":22,"normDays":22,"workRate":"1","base":"20000.00","amount":"20000.00","note":"Оклад 20 000,00 × ставка 1 × 22 / 22 роб. дн.","rowOrigin":"…","employee$":"Іваненко Іван Іванович","kind$":"Оплата…
```

Помилки з випадків:

- `1006` «За вересень 2026 немає нарахувань: в організації немає працівників, які працювали в цьому місяці» — Сценарій ««Заповнити» нарахування: працівник, прийнятий карткою з 01.10.2026, — у вересні команда вимкнена й відмовляє тією самою причиною, у жовтні заповнює оклад 20 000,00», крок 3
- `1001` «Василенко Василь Олегович: утримання перевищують суму до виплати — зменште добровільні утримання» — Сценарій «Добровільні утримання понад суму до виплати — помилка проведення», крок 2
- `1006` «Максимальну величину бази нарахування єдиного внеску за періоди до 01.01.2018 програма не визначає: до цієї дати її встановлювали в прожиткових мінімумах для працездатних осіб — п'ятнадцять, з 01.10.2…» — Сценарій «Зарплата за грудень 2015 і грудень 2017 — відмова (ЄСВ за класами ризику, дві ставки ПДФО, максимальна база в прожиткових мінімумах); січень 2018 — ЄСВ 11 000,00, ПДФО 9 000,00, ВЗ 750,00», крок 2

### payroll.diiaCityCompliance.get

Відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)

> Дія Сіті: відповідність вимогам ст. 5 Закону № 1667-IX за місяць — пільгові нарахування, кількість спеціалістів, середньомісячна винагорода в євро, ознаки, донарахування ПДФО.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |

Результат: `PayrollDiiaCityCompliance`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дія Сіті: попередня оцінка листопада до закриття — 1 129,55 € < 1 200 €, донарахування ПДФО 63 700,00 і ЄСВ 90 678,94 — закриття дає ті самі числа до копійки», крок 5):

```json
{"org":"$org","period":"2026-11"}
→ {"checked":false}
```

### payroll.diiaCityCompliance.preview

Попередня оцінка відповідності вимогам Дія Сіті за місяць до його закриття, без запису

> Дія Сіті: попередня оцінка вимог ст. 5 Закону № 1667-IX за місяць за даними обліку зараз — той самий розрахунок, що й крок закриття «Перевірка вимог Дія Сіті» (нарахування місяця, середньооблікова кількість спеціалістів, курс євро НБУ на перше число), без проводок донарахувань і без запису в регістр. Остаточну оцінку дає закриття місяця.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |

Результат: `PayrollDiiaCityCompliance`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Дія Сіті: попередня оцінка — 1 182,57 € < 1 200 € (ризик донарахування 66 690,00 і 95 738,94), премія по 1 000,00 — 1 203,32 €, закриття підтверджує до копійки», крок 2):

```json
{"org":"$org","period":"2026-11"}
→ {"preliminary":true,"checked":false,"diagnostics":[],"missing":["Пільгових нарахувань за листопад 2026 ще немає (працівників — 9): Андрієнко Андрій Андрійович, Бондар Богдана Борисівна, Вакуленко Віктор Васильович, Гриценко Галина Григорівна, Дорошенко Денис Данилович та ще 4. Після нарахування зарплати місяця оцінка зміниться."]}
```

### payroll.diiaCityCompliance.set

Встановити вручну відповідність вимогам Дія Сіті за місяць (ст. 5 Закону № 1667-IX)

> Дія Сіті: встановити вручну відповідність вимогам ст. 5 ч. 1 п. 2, 3 Закону № 1667-IX за місяць (дані Мінцифри) — крок закриття «Перевірка вимог Дія Сіті» бере ці ознаки; з clear: true — зняти ручний запис.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `avgPayOk` | boolean |  | Середньомісячна винагорода не менша за встановлену (п. 2 ч. 1 ст. 5 Закону № 1667-IX) | `"boolean"` |
| `headcountOk` | boolean |  | Кількість спеціалістів не менша за встановлену (п. 3 ч. 1 ст. 5 Закону № 1667-IX) | `"boolean"` |
| `comment` | string |  | Коментар | `"string"` |
| `clear` | boolean |  | Зняти ручний запис | `[{"default":false},"boolean"]` |

Результат: `PayrollDiiaCityCompliance` або null.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |

Приклад (Сценарій «Дія Сіті: курс євро на 1-ше число місяця; без курсу — помилка закриття, ручний запис діє; після зняття — ПДФО 13 000,00 і ЄСВ 20 097,66», крок 9):

```json
{"org":"$org","period":"2026-11","clear":true}
→ null
```

Помилки з випадків:

- `1001` «Вкажіть підставу: дані Мінцифри або інший документ» — Сценарій «DC-P4: 4 спеціалісти по 30 000,00 при курсі 48,00 — 625 € < 1 200 €, донарахування ПДФО 15 600,00 Дт 949 Кт 641 і ЄСВ 18 790,64 Дт 92 Кт 651», крок 10

### payroll.diiaCityTaxDebt.set

Податковий борг

> Дія Сіті: позначка, що в місяці резидент мав податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX), з підставою. Крок закриття «Перевірка вимог Дія Сіті» за такий місяць не застосовує мінімальний страховий внесок (ч. 14¹ ст. 8 Закону № 2464-VI) — ЄСВ спеціалістів з фактичної бази; ставка ПДФО 5 % лишається. З clear: true — зняти позначку.

вид `COMMAND`; ефект `DATA`; квитанція `RECORD`; журнал `AUTO`/`OTHER`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `taxDebt` | boolean |  | Податковий борг понад 10 мінімальних заробітних плат довше 30 днів (п. 10 ч. 2 ст. 5 Закону № 1667-IX) | `"boolean"` |
| `comment` | string |  | Підстава | `"string"` |
| `clear` | boolean |  | Зняти позначку | `[{"default":false},"boolean"]` |

Результат: `PayrollDiiaCityTaxDebt` або null.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `PERIOD_LOCKED` | 1002 | Період закрито (data.lockDate): не змінюйте, спитайте людину |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Дія Сіті: місяць і невідповідності вимогам, і податкового боргу — ЄСВ донараховано один раз 18 790,64, ПДФО 15 600,00; зняття позначки про борг донарахувань не змінює», крок 8):

```json
{"org":"$org","period":"2026-11","clear":true}
→ null
```

Помилки з випадків:

- `1002` «Період закрито: дата заборони змін 30.11.2026. Документи з датою 01.11.2026 змінювати не можна» — Сценарій «Дія Сіті: місяць з податковим боргом понад 10 мінімальних заробітних плат довше 30 днів — донараховано лише ЄСВ 180 878,94 (Дт 92 Кт 651), ПДФО 5 % без донарахування», крок 7
- `1006` «У лютий 2026 організація не була резидентом Дія Сіті: мінімальний єдиний внесок не застосовувався, позначка про податковий борг не потрібна» — Сценарій «Дія Сіті: позначка про податковий борг за місяць — без коментаря не приймається; за місяць, коли організація не була резидентом, — помилка», крок 4
- `1001` «Вкажіть підставу: інтегрована картка платника, довідка ДПС або інший документ» — Сценарій «Дія Сіті: позначка про податковий борг за місяць — без коментаря не приймається; за місяць, коли організація не була резидентом, — помилка», крок 2

### payroll.employee.list

Працівники організації зі станом на дату (за кадровими наказами)

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `date` | `Date` |  | Дата стану | `"date"` |

Результат: [`PayrollEmployee`].

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Демо-шаблон 2026 — робоча дата, працівники, стани ЄРПН і налаштування декларації ПДВ», крок 7):

```json
{"org":"$org"}
→ [{"id":"$employee:0001","code":"0001","name":"Бондаренко Олег Іванович","rnokpp":"2637121410","employed":true,"hireDate":"2019-03-01","dismissalDate":null,"salary":"30000.00","workRate":"1","position":"$position:director","position$":"Директор"},{"id":"$employee:0005","code":"0005","name":"Кравчук Денис Олегович","rnokpp":"3597359350","employed":true,"hireDate":"2026-02-09","dismissalDate":null,"salary":"14000.00","workRate":"1","position":"$position:driver","position$":"Водій автотранспортних засобів"},{"id":"$employee:0004","code":"0004","name":"Мельник Ольга Сергіївна","rnokpp":"3438112862"…
```

### payroll.headcount.get

Чисельність працівників за місяць

> Чисельність працівників за місяць: середньооблікова кількість штатних працівників (Інструкція № 286), на кінець місяця, з інвалідністю, за ЦПХ.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |

Результат: об'єкт.
 Поля: `period`, `average`, `averageRounded`, `onLastDay`, `disabled`, `employees`, `gph`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Категорія — середня кількість працівників за рік з модуля «Зарплата» (сума місяців / 12)», крок 1):

```json
{"org":"$org","period":"2025-06"}
→ {"period":"2025-06","average":"3","averageRounded":3,"onLastDay":3,"disabled":0,"employees":3,"gph":0}
```

Помилки з випадків:

- `1001` «Поле «Місяць»: некоректний місяць (очікується РРРР-ММ)» — Сценарій «Середньооблікова кількість штатних працівників за жовтень 2026 — 2 (66 / 31)», крок 3

### payroll.payrollAccrual.fill

Нарахування зарплати за місяць: заповнити або перерахувати той самий документ, без запису

> Заповнює табличну частину «Нарахування зарплати» (або «Нарахування за першу половину місяця») за місяць документа так само, як payroll.calculate: оклади й тарифи за кадровими наказами і табелем, індексація, відпускні й лікарняні місяця; рядки, введені вручну, лишаються. Документ повертається перерахованим, не записаним: проведений документ перепроводиться, коли його записують (doc.save).  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `payroll.accrual`, `payroll.salary_advance`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій ««Заповнити» нарахування: працівник, прийнятий карткою з 01.10.2026, — у вересні команда вимкнена й відмовляє тією самою причиною, у жовтні заповнює оклад 20 000,00», крок 5):

```json
{"doc":{"type":"payroll.accrual","org":"$org","date":"2026-10-31","header":{"period":"2026-10"},"tables":{}}}
→ {"id":"$id6","type":"payroll.accrual","org":"$org","number":"","date":"2026-10-31","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"period":"2026-10","derivedValues":{"period":"2026-10"}},"tables":{"accruals":[{"employee":"$melnyk","kind":"$payroll.accrual_kind:salary","actionPeriod":"2026-10","dateFrom":"2026-10-01","dateTo":"2026-10-31","days":22,"normDays":22,"workRate":"1","base":"20000.00","amount":"20000.00","note":"Оклад 20 000,00 × ставка 1 × 22 / 22 роб. дн.","rowOrigin":{"key":"$melnyk|$payroll.accrual_kind:salary|2026-10|2026-10-01|202…
```

Помилки з випадків:

- `1006` «За січень 2020 немає нарахувань: в організації немає працівників, які працювали в цьому місяці» — Сценарій ««Заповнити» (перерахунок) проведене нарахування жовтня після відпустки без збереження — 22 000,00 → 17 000,00 у тому самому документі», крок 7
- `1001` «Заповнити можна лише нарахування зарплати» — Сценарій «fop3: ФОП групи 3 з працівником — нарахування датується робочим періодом і заповнюється з форми; календар не пише «сплачено» про ненараховане; меню без розкриття оренди й податкової відпустки», крок 6
- `1006` «Максимальну величину бази нарахування єдиного внеску за періоди до 01.01.2018 програма не визначає: до цієї дати її встановлювали в прожиткових мінімумах для працездатних осіб — п'ятнадцять, з 01.10.2…» — Сценарій «Зарплата за грудень 2015 і грудень 2017 — відмова (ЄСВ за класами ризику, дві ставки ПДФО, максимальна база в прожиткових мінімумах); січень 2018 — ЄСВ 11 000,00, ПДФО 9 000,00, ВЗ 750,00», крок 4

### payroll.payslip.get

Розрахунковий листок працівника

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `employee` | `Id` | так | Працівник | `["required","uuid"]` |

Результат: об'єкт.
 Поля: `title`, `subtitle`, `columns`, `rows`, `totals`, `notices`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Виплата частинами: березень 15 400,00 — 10 000,00 31.03 і 5 400,00 06.04; розрахунковий листок квітня — борг на початок 5 400,00, на кінець 15 400,00», крок 5):

```json
{"org":"$org","period":"2026-03","employee":"$kovalchuk"}
→ {"title":"Розрахунковий листок: Ковальчук Клим Андрійович","subtitle":"березень 2026 (з 01.03.2026 по 31.03.2026)","columns":[{"key":"name","label":"Показник","type":"STRING"},{"key":"actionPeriod","label":"Період дії","type":"PERIOD"},{"key":"days","label":"Дні","type":"INT"}],"rows":[{"level":0,"cells":{"name":"Заборгованість на початок місяця"},"style":"TOTAL","drill":{"amount":{"kind":"REPORT","code":"account_card","params":{"org":"$org","from":"2026-03-01","to":"2026-03-31","account":"661","sub1":"$kovalchuk"}}}},{"level":0,"cells":{"name":"Нараховано","amount":"20000.00"},"style":"GROUP"…
```

### payroll.preview

Попередній розрахунок зарплати за місяць без запису

> Заповнює документ «Нарахування зарплати» місяця (з firstHalf — «Нарахування за першу половину місяця») так само, як payroll.calculate, але нічого не записує: результат — незаписана форма, яку можна змінити й записати doc.save.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; пробний метод на записувачі бази, поступається записам (`x-holdsWriter: INTERACTIVE`).

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `period` | `Period` | так | Місяць | `["required","period"]` |
| `firstHalf` | boolean |  | Перша половина місяця | `[{"default":false},"boolean"]` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій «Графік змінності переносить зміни розкладу 2/2: «Заповнити» табель — 15 змін (180 год) за графіком змінності, а не 16 за циклом; оплата 180 × 110,00 = 19 800,00», крок 3):

```json
{"org":"$org","period":"2026-12"}
→ {"id":"$id5","type":"payroll.accrual","org":"$org","number":"","date":"2026-12-31","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"period":"2026-12","manualFields":["period"]},"tables":{"accruals":[{"employee":"$tkachuk","kind":"$payroll.accrual_kind:salary","actionPeriod":"2026-12","dateFrom":"2026-12-01","dateTo":"2026-12-31","days":15,"normDays":16,"workRate":"1","base":"110.00","amount":"19800.00","note":"Погодинна оплата: 180 год × 110,00 грн","hours":"180","rowOrigin":{"key":"$tkachuk|$payroll.accrual_kind:salary|2026-12|2026-12-01|2026-12…
```

Помилки з випадків:

- `1006` «За серпень 2022 немає нарахувань: в організації немає працівників, які працювали в цьому місяці» — Сценарій «Мобілізованому до 18.07.2022 зберігається середній заробіток (ч. 3 ст. 119 КЗпП): призов 01.04.2022 — 77 робочих днів × 40 000 / 42 = 73 333,33 (квітень 20 000,00, травень і червень по 20 952,38, липень 11 428,57), ЄСВ 16 133,33; з 19.07.2022 — нічого», крок 8
- `1001` «Поле «Місяць»: некоректний місяць (очікується РРРР-ММ)» — Сценарій «Параметри методів модулів — місяць, рік, перелік, список, булеві», крок 8
- `1006` «Максимальну величину бази нарахування єдиного внеску за періоди до 01.01.2018 програма не визначає: до цієї дати її встановлювали в прожиткових мінімумах для працездатних осіб — п'ятнадцять, з 01.10.2…» — Сценарій «Зарплата за грудень 2015 і грудень 2017 — відмова (ЄСВ за класами ризику, дві ставки ПДФО, максимальна база в прожиткових мінімумах); січень 2018 — ЄСВ 11 000,00, ПДФО 9 000,00, ВЗ 750,00», крок 3

Усі приклади: `engine/docs/api/examples/payroll.preview.json`.

### payroll.salaryPayment.fill

Рядки виплати зарплати всім до виплати за місяць, без запису

> Заповнити виплату зарплати всім до виплати за місяць: зарплата за проведеним нарахуванням і невиплачені акти за договорами ЦПХ і гіг-контрактами.  Будує рядки документа з даних обліку, не зберігаючи; записати й провести — doc.save {doc, post: true}.

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`; заповнює документ `payroll.salary_payment`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `doc` | `DocumentInput` | так | Документ | `["required",{"nested_object":{"id":"uuid","type":["required","string"],"org":["r…` |

Результат: `Document`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |
| `BUSINESS` | 1006 | Правило обліку не дозволяє: прочитайте message, без змін не повторюйте |

Приклад (Сценарій ««Заповнити» виплату за жовтень (до початку обліку) — борг 661 зі вступних залишків: 54 000,00 і 49 500,00; після виплати першому — лише другий», крок 4):

```json
{"doc":{"type":"payroll.salary_payment","org":"$org","date":"2026-11-12","header":{"period":"2026-10","method":"BANK","bankAccount":"$bank"}}}
→ {"id":"$id6","type":"payroll.salary_payment","org":"$org","number":"","date":"2026-11-12","seq":0,"status":"DRAFT","deletionMark":false,"version":0,"basedOn":null,"comment":"","header":{"period":"2026-10","method":"BANK","bankAccount":"$bank","method$":"Через банк","bankAccount$":"Поточний рахунок"},"tables":{"payments":[{"employee":"$b","account":"661","amount":"49500.00","rowOrigin":{"key":"$b|661|","rule":"payroll.payment_due","stamp":"f9ddb07d097c8c80"},"employee$":"Петренко Олег Васильович","account$":"Заробітна плата (661)","employee$role":"EMPLOYEE","employee$role$":"Працівник"}]},"tota…
```

Помилки з випадків:

- `1006` «За лютий 2026 нічого виплачувати: немає проведеного нарахування зарплати з невиплаченими сумами (нараховане за місяць уже виплачено проведеними виплатами) і невиплачених актів за договорами ЦПХ» — Сценарій «hr-payroll-c-01: «Заповнити» виплату за місяць — лише невиплачений залишок місяця; повторна виплата понад нараховане за місяць — попередження», крок 9
- `1006` «Зарплату за жовтень 2026 нараховано документом НЗ-000001 від 31.10.2026, а дата виплати 08.10.2026 — раніша: на цю дату зарплата за місяць ще не нарахована, і до виплати лише борги попередніх місяців.…» — Сценарій «hr-payroll-02/03: «Заповнити» виплату до нарахування місяця — помилка з поясненням; після нарахування — новоприйнята і лікарняні 663», крок 4

### payroll.vacationBalance.get

Залишок щорічної основної відпустки працівника на дату: днів стажу для відпустки, належить, використано, не використано

вид `QUERY`; ефект `NONE`; швидкість `SLOW_ON_LARGE_DATA`.

| Параметр | Тип | Обов'язковий | Назва | LIVR |
|---|---|---|---|---|
| `org` | `Id` | так | Організація | `["required","uuid"]` |
| `employee` | `Id` | так | Працівник | `["required","uuid"]` |
| `date` | `Date` | так | Дата | `["required","date"]` |

Результат: об'єкт.
 Поля: `countedDays`, `entitled`, `used`, `unused`.

| Помилка | Код | Що робити |
|---|---:|---|
| `VALIDATION` | 1001 | Виправте поля з data.messages (pointer) і повторіть |

Приклад (Сценарій «Залишок відпустки на 31.10.2026: належить 20 днів, використано 10, залишок 10», крок 2):

```json
{"org":"$org","employee":"$zhuk","date":"2026-10-31"}
→ {"countedDays":304,"entitled":20,"used":10,"unused":10}
```

