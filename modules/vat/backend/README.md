# mod-vat — ПДВ

Обліковий модуль. Податок на додану вартість платника ПДВ: видані й отримані податкові накладні та розрахунки коригування, перша подія за кожним договором і формування податкових накладних за нею, реєстрація в ЄРПН (детермінований симулятор зі строками й штрафами), ліміт реєстрації в СЕА ПДВ, декларація з додатками й уточнюючий розрахунок, XML для ДПС і крок контролю під час закриття місяця.

Модуль не називає об'єктів інших модулів: документи-підстави він знаходить за їхніми можливостями (`engine::caps`), а дані інших ділянок отримує через точки розширення рушія. Подіями ПДВ (`vat_events`) і їхніми типами володіє рушій (`engine::vat`).

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** збирає `ImportVat` (надає `mod-trade`), `VatLiabilityExplainer`, `VatPostingRoles`, `VatInputRows`, `ConditionalSupplyRows`, `DailyInvoiceGroups`, `SupplyLinesOf`, `RegForms`; використовує, якщо є, `ProductMaterials` (надає `mod-production`) і `AssignedAdvances` (надає `mod-trade`); надає `VatReturn`, `IssuedTaxInvoices`, `PurchaseTaxInvoices`, `ReverseChargeStatus`, `VatPostingRoles`.
- **Довідка:** `engine/docs/help/12-vat.md`, `18-regforms.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `vat.tax_invoice`, `vat.tax_adjustment`, `vat.correction`, `vat.complaint`, `vat.share_recalculation` — кожен зі своєю друкованою формою (форма розрахунку коригування — `vat.adjustment`); `vat.incoming_tax_invoice`, `vat.incoming_tax_adjustment` — без друку |
| Регістри | `vat.invoices`, `vat.deadline_lines`; модуль також пише й читає регістр рушія `vat_events` |
| Калькулятори | `vat.input_credit`, `vat.line15`, `vat.buyer_supply` |
| Крок закриття (порядок) | `vat.control` (50); знімок закритого місяця для декларації |
| Звіти | `vat.register_out`, `vat.register_in`, `vat.register_credit_documents` (з друкованою формою), `vat.control`, `vat.first_event`, `vat.declaration_lines` |
| Форми ДПС | податкова накладна `J1201016` / `F1201016`, розрахунок коригування `J1201216` / `F1201216`; декларація `J0200126` / `F0200126` з додатками Д1 `J0200526` / `F0200426`, Д2 `J0215226`, Д3 `J0299826`, Д4 `J0299326`, Д5 `J0215726`, Д6 `J0215826` (і їхні F-форми); уточнюючий розрахунок `J0217026` / `F0217026` |
| Правила | відповідність книзі: `vat.output_ledger_matches_invoices`, `.input_ledger_matches_invoices`, `.pending_liabilities_match_643`, `.unconfirmed_credit_matches_644`, `.declaration_matches_ledger`; повнота й строки: `vat.invoices_cover_first_event`, `.adjustments_cover_decreases`, `.registration_in_term`, `.retail_daily_invoice`, `.reverse_charge_nonresident`, `.min_base_respected`, `.compensating_liabilities`, `.share_recalculated`, `.credit_only_registered_in_term`, `.input_within_first_event`; стан: `vat.registered_is_posted`, `.erpn_state_follows_posting`, `.paid_from_sea`, `.sea_limit_nonnegative`, `.no_credit_from_non_payer`, `.invoice_unit_codes_match_source` |
| Розширення | поля в картках договору (`vatContinuousSupply`) і номенклатури (звичайна ціна); вхідні податкові накладні серед пов'язаних об'єктів надходження |
| Розділ облікової політики | `vat` |
| Параметри законодавства | версії з датою дії (`norms/vat.yaml`) |
| Початкове заповнення | `vat.compensating`; крок створення організації `vat.setup` |
| Методи RPC | податкові накладні: `vat.taxInvoice.generate`, `vat.incomingInvoice.fill` / `.check` / `.import`; ЄРПН: `vat.erpn.submit` / `.explain` / `.record` / `.registerByBuyer`, `vat.erpnReceipt.list`, `vat.erpnStatus.list`, `vat.erpnStatusTotals.get`, `vat.deadline.list`, `vat.deadlineTotals.get`, `vat.dataTable.get` / `.set`; СЕА: `vat.registrationLimit.get`; декларація: `vat.declaration.get`, `vat.declarationSettings.get` / `.set`, `vat.filedDeclaration.list`, `vat.correctionPlan.get`, `vat.correction.fill`, `vat.complaint.fill`, `vat.shareRecalculation.fill` |

Модуль має власні таблиці (стани ЄРПН і квитанції, таблиця даних платника, налаштування декларації, початковий ліміт СЕА). Ще він додає розділ меню «ПДВ» з обробками й екраном форм ДПС.

## Будова

Модуль поділено на ділянки; кожна має ту саму внутрішню будову (`documents/`, `domain/`, `queries/`, `reports/`, `regforms/`, `closing/` — де вони потрібні).

```
src/
  lib.rs           VatModule: маніфест і register()
  sections.rs      розділ «ПДВ» у меню
  model/           код модуля, розділ облікової політики, параметри законодавства, ставки, типи причин, джерела за можливостями, власні таблиці
  domain/          чисті розрахунки: суми за ставками, строки й штрафи
  extensions/      поля в картках договору й номенклатури, зв'язок із надходженнями
  registers/       регістр `vat.invoices` і його відповідність книзі
  queries/         митний ПДВ, власна поставка покупця, параметри законодавства на дату
  invoices/        податкові накладні: документи, генератор, перша подія, ЄРПН, імпорт вхідних, друк, XML, реєстри
  vat_return/      декларація: документи, рядки й додатки, XML, звіт розшифровки, знімок закриття
  sea/             ліміт реєстрації СЕА ПДВ
  control/         контроль: крок закриття, правила, контрольні співвідношення, звіти
  calculators/     файл на кожен калькулятор
  rules/           повідомлення
  review/          строки реєстрації для блоку «Потребує уваги»
  ports/           точки розширення, які модуль надає
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, крок створення організації, демодані, зразки друку
norms/vat.yaml     вбудовані версії параметрів законодавства
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-vat`: unit-тести в `src/` та один інтеграційний бінарник `tests/it/` — документи та їхні перевірки, перша подія й генератор, ЄРПН, контроль, декларація, вхідні коригування, роздрібні Z-звіти, друковані форми, XML побайтово проти зразків з `engine/crates/regforms/xsd`, правила (зокрема proptest-перевірка), пошкоджені збережені значення, відповідність результатів методів RPC їхнім схемам. Документи інших модулів у тестах заміняють тестові документи з `tests/it/common/`.
