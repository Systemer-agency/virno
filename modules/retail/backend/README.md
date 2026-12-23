# mod-retail — Роздрібна торгівля

Обліковий модуль. Магазини організації з обліком товарів за цінами продажу: передача товарів у магазин з торговою націнкою, Z-звіти ПРРО (виручка, ПДВ, списання проданих товарів), оплати карткою, переоцінка, інвентаризація, списання й оприбуткування лишків у магазині, а також продажі через службу доставки й платіжного агента. Під час закриття місяця модуль списує торгову націнку на продані товари. Магазин, що веде облік за собівартістю, працює зі складськими документами рушія.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** потребує `engine::stock::CostingProvider` і `NaturalLossNorms` (надає `mod-inventory`); використовує, якщо є, `IssuedTaxInvoices` (надає `mod-vat`) і `CashOrderSeries`; надає `RetailPricing`, реалізації `DailyInvoiceGroups` і `ConditionalSupplyRows`.
- **Довідка:** `engine/docs/help/07-retail.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `retail.opening`, `retail.transfer_in`, `retail.transfer_out`, `retail.price_setting`, `retail.sales_report`, `retail.inventory`, `retail.regrading_offset`, `retail.writeoff`, `retail.surplus`, `retail.delivery_handover`, `retail.delivery_report`, `retail.delivery_return`, `retail.agent_payment`, `retail.agent_settlement` — кожен зі своєю друкованою формою |
| Довідник | `retail.store` «Магазин (торгова точка)» |
| Вид аналітики | `retail.point` «Точка продажу» |
| Регістри | `retail.stock`, `retail.sales` |
| Регістр відомостей | `retail.prices` |
| Калькулятор | `retail.transfer_markup` |
| Кроки закриття (порядок) | `checks` (26), `markup` (42), `transit_check` (62) — усі з префіксом `retail.` |
| Звіти | `retail.goods_report`, `retail.markup_calc` — з друкованими формами; `retail.z_journal`, `retail.sales_analysis`, `retail.stock_balance` |
| Правила | `retail.stock_matches_ledger`, `retail.store_stock_matches_ledger`, `retail.sales_match_ledger`, `retail.zero_qty_zero_sale`, `retail.markup_within_sale_value`, `retail.markup_formula`, `retail.z_complete` |
| Розширення документів | рухи `retail.stock` і `retail.prices` для надходження товарів одразу в магазин (`extensions/purchase.rs`) |
| Розділ облікової політики | `retail` |
| Початкове заповнення | `retail.defaults` — також крок створення організації |
| Обробка | `retail.import` «Імпорт Z-звітів ПРРО» |
| Методи RPC | `retail.inventory.fill`, `retail.writeoff.fillNaturalLoss`, `retail.salesReport.reserveCashOrderNumber`, `retail.zReport.import` |

Ще модуль додає вид субконто «Склад» до рахунку 641 і розділ меню «Роздріб».

## Будова

```
src/
  lib.rs           RetailModule: маніфест і register()
  sections.rs      обробка «Імпорт Z-звітів ПРРО» в меню
  model/           код модуля, розділ облікової політики, «Неплатник», статті, умови вибору, ролі сторін, довідник магазинів
  registers/       файл на кожен регістр
  documents/       тека на кожен тип документа з його друкованими формами
  calculators/     калькулятор націнки передачі в магазин
  domain/          чисті розрахунки з unit-тестами: середній відсоток націнки, списання за обліковою ціною
  queries/         залишки магазину, облікові ціни, націнка місяця
  closing/         файл на кожен крок закриття
  reports/         звіти та їхні друковані форми
  rules/           правила й повідомлення
  print/           спільне для друкованих форм
  import/          імпорт Z-звітів зі зовнішнього сервісу ПРРО
  review/          сигнали блоку «Потребує уваги» сторінки розділу
  ports/           точки розширення, які модуль надає
  extensions/      рухи магазину для надходження товарів
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, крок створення організації, демодані, зразки друку
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-retail`: unit-тести чистих розрахунків і модуля в `src/` та інтеграційний тест `tests/it/rules.rs` — правило `retail.sales_match_ledger`. Порти `CostingProvider` і `NaturalLossNorms` тести заміняють підставними постачальниками.
