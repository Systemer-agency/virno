# mod-trade — Продаж і закупівля

Обліковий модуль. Продаж і закупівля товарів і послуг: рахунки покупцям, реалізація, надходження, повернення, коригування цін, додаткові витрати, імпорт за митною декларацією, товарно-транспортні накладні, взаємозаліки, переведення боргу, відступлення права вимоги, правонаступництво контрагента й стан розрахунків з контрагентами.

Самі розрахунки (регістр `settlements`, залік авансів, валюта договору, курсові різниці) належать рушію (`engine::settlements`, `engine::fx`), так само як запаси (`engine::stock`) і події ПДВ (`engine::vat`). Модуль лише записує запити на собівартість, тому постачальник собівартості йому не потрібен.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** використовує, якщо є, `RetailPricing` (надає `mod-retail`), `PurchaseTaxInvoices`, `ReverseChargeStatus` (надає `mod-vat`) і `InvoicePayments`; надає `ImportVat`, `AssignedAdvances`, `VatPostingRoles`.
- **Довідка:** `engine/docs/help/03-sales.md`, `04-purchases.md`, `17-print-forms.md`, `28-statistics.md`, `30-party-change.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `trade.customer_invoice`, `trade.sales_invoice`, `trade.customer_return`, `trade.sales_adjustment`, `trade.purchase_receipt`, `trade.purchase_adjustment`, `trade.additional_costs`, `trade.supplier_return`, `trade.customs_declaration`, `trade.transport_note`, `trade.debt_offset`, `trade.refund_demand`, `trade.debt_transfer`, `trade.claim_assignment`, `trade.succession` — усі з друкованими формами |
| Регістри | `trade.customs_vat`, `trade.services` |
| Калькулятори | `trade.return_diff`, `trade.min_base` |
| Крок закриття (порядок) | `trade.settlements_check` (45) |
| Звіти | `trade.reconciliation_act` — з друкованою формою; `trade.settlements`, `trade.sales_gross_profit`, `trade.customs_declarations`, `trade.min_base`, `trade.fx_settlement_terms`, `trade.unpaid_invoices`, `trade.stat_9zez` |
| Форма Держстату | `S0500913` (№ 9-ЗЕЗ) |
| Правила | `trade.customs_vat_matches_ledger`, `trade.mutual_debts_offset`, `trade.offset_within_limitation`, `trade.reconciliation_act_equals_ledger` |
| Розширення довідників | розділ «Звітність» картки договору для № 9-ЗЕЗ; маса одиниці в картці номенклатури |
| Розділи облікової політики | `trade`, `trade_accounts` |
| Довідкові дані | `trade.pkv` |
| Початкове заповнення | `trade.return_items` |
| Методи RPC | `trade.basis.fill`, `trade.customsDeclaration.fill`, `trade.debtOffset.calculate`, `trade.returnableQty.get` |

Власних таблиць модуль не має. Документи й звіти розміщуються в розділах меню «Продаж» і «Закупівля».

## Будова

```
src/
  lib.rs           TradeModule: маніфест і register()
  sections.rs      документи й звіти в розділах «Продаж» і «Закупівля»
  model/           код модуля, розділи облікової політики, рахунки рядка, умови вибору, ролі сторін
  registers/       файл на кожен регістр
  documents/       тека на кожен тип документа з його друкованими формами; common/ — спільне для кількох документів
  calculators/     калькулятори різниці повернення і мінімальної бази ПДВ
  domain/          чисті розрахунки з unit-тестами: митні платежі, різниця повернення, строки заборгованості, валютні строки
  queries/         читання для методів RPC, звітів і сигналів
  rules/           правила й повідомлення
  closing/         крок закриття
  reports/         звіти; reconciliation_act/ і stat_9zez/ — теки з друком і XML
  print/           порядок друкованих форм і спільне для них
  review/          сигнали блоку «Потребує уваги» розділів
  ports/           точки розширення, які модуль надає й використовує
  extensions/      поля в картках договору й номенклатури
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, демодані, зразки друку
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-trade`: unit-тести в `src/` — чисті розрахунки в `domain/`, рядки ПДВ і коригування документів, розділи облікової політики, № 9-ЗЕЗ, правило строку давності взаємозаліку, відповідність результатів методів RPC їхнім схемам. Інтеграційних тестів у крейті немає.
