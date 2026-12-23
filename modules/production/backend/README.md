# mod-production — Виробництво

Обліковий модуль. Облік витрат промислового підприємства: відпуск матеріалів у виробництво, випуск продукції за плановою собівартістю протягом місяця і її коригування до фактичної під час закриття місяця — по підрозділах і рівнях переділів. Тут же брак, допоміжне виробництво, інвентаризація незавершеного виробництва, розподіл загальновиробничих витрат і виробничі замовлення.

Будову цього крейта варто брати за зразок для нового модуля: `lib.rs` лише реєструє, кожна тека має свою `register(m: &mut ModuleBuilder<'_>)`, а все про один тип — це один ланцюжок викликів на його дескрипторі.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** потребує `engine::stock::CostingProvider` (надає `mod-inventory`); надає `OverheadDistributor`, `ProductMaterials`, `WipCount`.
- **Довідка:** `engine/docs/help/06-production.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `production.material_issue`, `production.output`, `production.aux_service_report`, `production.defect_act`, `production.wip_count` — зі своїми друкованими формами; `production.allocation_base_input`, `production.planned_cost_setting`, `production.order`, `production.division_setup` — без друку |
| Довідник | `production.bom` «Специфікація (норми витрат)» |
| Вид аналітики | `production.order` «Виробниче замовлення» |
| Регістри | `production.output`, `production.issues`, `production.aux`, `production.wip`, `production.bases`, `production.orders`, `production.calc`, `production.overhead`, `production.capacity` |
| Регістри відомостей | `production.division_settings`, `production.planned_cost` |
| Кроки закриття (порядок) | `checks` (32), `defects` (33), `level_1` … `level_5` (34–38), `final_check` (39) — усі з префіксом `production.` |
| Звіти | `production.cost_sheet`, `production.overhead_allocation_sheet` — з друкованими формами; `production.wip_statement`, `production.output_report`, `production.material_norms_report`, `production.aux_services_report`, `production.defects_report`, `production.orders_progress` |
| Правила | `production.wip_matches_ledger`, `production.wip_not_credit`, `production.overhead_fully_allocated`, `production.output_matches_ledger`, `production.issues_match_ledger` |
| Розширення довідника | поля статті калькуляції в картці статті витрат (`extensions/expense_item.rs`) |
| Розділ облікової політики | `production` |
| Початкове заповнення | `production.expense_items` |
| Методи RPC | `production.materials.fill`, `production.waste.fill`, `production.wipCount.fill`, `production.plannedCost.calculate`, `production.plannedCost.fill`, `production.costArticle.list` / `.set`, `production.divisionSettings.get` |

Власних таблиць модуль не має. Ще він додає розділ меню «Виробництво».

## Будова

```
src/
  lib.rs           ProductionModule: маніфест і register()
  sections.rs      обробки модуля в меню
  model/           код модуля, розділ облікової політики, статті калькуляції, підрозділи, план, довідник специфікацій
  extensions/      поля статті калькуляції в картці статті витрат
  registers/       файл на кожен регістр
  documents/       тека на кожен тип документа з його друкованими формами
  closing/         файл на кожен крок закриття; production_level/ — крок рівня, поділений за обов'язками
  domain/          чисті розрахунки закриття з unit-тестами
  queries/         дані місяця для кроків закриття і звітів
  reports/         звіти та їхні друковані форми
  rules/           правила відповідності регістрів книзі
  print/           спільне для друкованих форм
  review/          сигнали блоку «Потребує уваги» сторінки розділу
  ports/           точки розширення, які модуль надає
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, демодані, зразки друку
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-production`: unit-тести чистих розрахунків і порядку кроків закриття в `src/` та інтеграційні тести в `tests/it/` — розділ меню, порт `OverheadDistributor` і правила документів. Порт `CostingProvider` вони заміняють підставним постачальником.
