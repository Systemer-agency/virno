# mod-fuel — Транспорт і ПММ

Обліковий модуль. Пальне транспортних засобів підприємства: наказ про норми витрат палива, подорожній лист, який заправляє бак, рахує норму поїздки й списує пальне на витрати в межах норми і понад неї, та акт списання ПММ за період.

Пальне — це запаси в регістрі рушія `stock` на рахунку 203 з розрізом за місцями зберігання (склад пального, бак автомобіля, талони, паливна картка). Собівартість списаного пального рахує постачальник оцінки запасів, а ПДВ умовного постачання на пальне понад норму — механізм рушія `engine::vat::conditional`.

- **Залежить від:** `engine`, `kernel`, `print`; від інших модулів — ні.
- **Точки розширення:** потребує `CostingProvider` (надає `mod-inventory`); використовує, якщо є, `StockCard`; дає рядки умовного постачання для ПДВ (`ConditionalSupplyRows`).
- **Довідка:** `engine/docs/help/23-fuel.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `fuel.norm_order`, `fuel.waybill`, `fuel.writeoff_act` — кожен зі своєю друкованою формою |
| Друковані форми | `fuel.norm_order`, `fuel.waybill_car`, `fuel.waybill_truck`, `fuel.writeoff_act` |
| Довідники | `fuel.card`, `fuel.coefficient_kind` |
| Розширення довідників рушія | `vehicle` (розділ «Подорожні листи і пальне»), `warehouse` (місце зберігання пального) |
| Регістри | `fuel.vehicle_work`, `fuel.vehicle_fuel`, `fuel.norms` |
| Обчислювач | `fuel.conditional` |
| Правила | `fuel.register_matches_ledger`, `fuel.tank_bounds` |
| Крок закриття (порядок) | `fuel.check` (29) |
| Звіти | `fuel.waybill_journal`, `fuel.norm_fact`, `fuel.movement` |
| Перевірка обліку | `fuel.waybills_without_act` |
| Нормативні параметри з датою дії | `fuel.hw_max_petrol`, `fuel.hw_max_diesel`, `fuel.hw_outside_max_petrol`, `fuel.hw_outside_max_diesel` |
| Розділ облікової політики | `fuel` |
| Методи RPC | `fuel.tankBalance.get`, `fuel.odometer.get`, `fuel.norm.calculate`, `fuel.tank.create`, `fuel.waybill.repost`; команди форм `fuel.waybill.fill`, `fuel.writeoffAct.fill` |

Документи і звіти модуля — у розділі меню `inventory` («Склад»).

## Будова

```
src/
  lib.rs           FuelModule: маніфест і register()
  model/           код модуля, рахунки, розділ облікової політики, норми, бак, довідники
  extensions/      розширення довідників рушія `vehicle` і `warehouse`
  documents/       тека на кожен тип документа з його друкованими формами
  registers/       файл на кожен регістр
  calculators/     обчислювач ПДВ умовного постачання
  rules/           правила відповідності книзі й місткості бака
  domain/          чисті розрахунки норм і коефіцієнтів з unit-тестами
  queries/         типізовані читання: ланцюг подорожніх листів, бак, одометр, норма
  closing/         крок закриття fuel.check
  reports/         файл на кожен звіт
  review/          перевірка обліку для розділу «Склад»
  print/           спільне для друкованих форм
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, зразки друку
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-fuel`: unit-тести чистих розрахунків у `domain/`, розділу облікової політики, обчислювача, звіту `fuel.norm_fact` і методів RPC; у `tests/it/` — правила модуля і картка транспортного засобу.
