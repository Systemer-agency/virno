# mod-inventory — Склад і собівартість

Обліковий модуль. Складські документи підприємства (переміщення, списання, оприбуткування лишків, інвентаризація, уцінка до чистої вартості реалізації, безоплатне отримання й передача, пересортиця) і механізм собівартості регістру рушія `stock`: ФІФО за партіями або середньозважена за обліковою політикою, з інкрементним перерахунком і контрольними точками.

Модулі, які видають запаси (торгівля, виробництво, роздріб, пальне, основні засоби), надсилають запити на оцінку; цей модуль оцінює їх і записує похідні рухи та проводки. Регістр `stock` і протокол оцінки належать рушію (`engine::stock`).

- **Залежить від:** `engine`, `kernel`, `print`; від інших модулів — ні.
- **Точки розширення:** надає `CostingProvider`, `NaturalLossNorms`, `StockCard`; збирає `ValuedRegisters`; використовує, якщо є, `RetailPricing`, `PurchaseTaxInvoices`; дає рядки умовного постачання для ПДВ (`ConditionalSupplyRows`).
- **Довідка:** `engine/docs/help/05-inventory.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `inventory.stock_transfer`, `inventory.stock_writeoff`, `inventory.stock_surplus`, `inventory.count`, `inventory.writedown`, `inventory.free_receipt`, `inventory.free_transfer`, `inventory.regrading_offset` |
| Друковані форми | `inventory.transfer_waybill`, `inventory.writeoff_act`, `inventory.surplus_act`, `inventory.list`, `inventory.count_comparison`, `inventory.writedown_act`, `inventory.free_receipt_act`, `inventory.free_transfer_act`, `inventory.regrading_act` |
| Довідник | `inventory.natural_loss_norm` |
| Розширення довідника рушія | `item` (група пересортиці) |
| Обчислювачі | `inventory.costing`, `inventory.conditional`, `inventory.off_balance`, `inventory.regrading` |
| Правила | `inventory.nrv_restoration_within_writedown`, `inventory.return_cost_from_sale` |
| Кроки закриття (порядок) | `inventory.costing_check` (30), `inventory.nrv_writedown` (43) |
| Звіти | `inventory.stock_balance`, `inventory.stock_card`, `inventory.writedowns` |
| Перевірка обліку | `inventory.negative_stock` |
| Розділ облікової політики | `inventory` |
| Предикат вибору | `@lossNormOfItem` |
| Власна таблиця | `cost_checkpoints` — контрольні точки оцінки (кеш, повний перерахунок відновлює її) |
| Методи RPC | `inventory.costing.recalculate`, `inventory.costing.check` (обидва — також обробки меню); команди форм `inventory.count.fill`, `inventory.writedown.fill` |

## Будова

```
src/
  lib.rs           InventoryModule: маніфест і register()
  sections.rs      місця документів, звітів і обробок у меню «Склад»
  model/           код модуля, рахунки, розділ облікової політики, власна таблиця, довідник норм убутку
  extensions/      розширення картки номенклатури
  documents/       тека на кожен тип документа з його друкованими формами
  calculators/     оцінка запасів (costing/), умовне постачання, позабалансові рахунки, пересортиця
  domain/costing/  чистий алгоритм собівартості з unit-тестами
  queries/         події й контрольні точки оцінки, стан ключа, книжкові залишки
  rules/           правила модуля
  closing/         файл на кожен крок закриття
  reports/         файл на кожен звіт
  review/          перевірка обліку «Від'ємні залишки»
  ports/           точки розширення, які модуль надає
  print/           спільне для друкованих форм
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, зразки друку
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-inventory`: unit-тести алгоритму собівартості в `domain/costing/`; у `tests/it/` — ФІФО і середня на розрахованих вручну числах, переміщення, документи, звіти, друковані форми, методи RPC, правила, навантаження, а також властивості (proptest) інкрементної оцінки проти повного перерахунку й повернень у межах продажу.
