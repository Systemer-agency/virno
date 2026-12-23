# mod-localtax — Місцеві податки

Обліковий модуль. Місцеві податки й платежі юридичної особи на загальній системі: плата за землю (земельний податок власника й орендна плата за державні та комунальні землі), податок на нерухоме майно, відмінне від земельної ділянки, транспортний податок, екологічний податок, рентна плата за спеціальне водокористування й мінімальне податкове зобов'язання сільськогосподарських ділянок.

Об'єкти оподаткування — довідники модуля і розширення карток рушія (транспортний засіб, основний засіб); власних таблиць модуль не має.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** використовує, якщо є, `AssetUsage` (надає `mod-assets`); надає `BudgetPayee`; дає вхідні дані закритого місяця (`ClosingInputs`).
- **Довідка:** `engine/docs/help/24-localtax.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи | `localtax.eco_tax_calc`, `localtax.water_rent_calc` — кожен зі своєю друкованою формою |
| Довідники | `localtax.territorial_community`, `localtax.land_plot`, `localtax.real_estate`, `localtax.luxury_car_entry`, `localtax.pollutant`, `localtax.waste_kind`, `localtax.emission_source`, `localtax.water_source` |
| Розширення рушія | довідники `vehicle` (розділ «Транспортний податок»), `tax`, `fixed_asset`; документи оплати з банку (громада місцевого податку) |
| Регістр | `localtax.settlements` |
| Правила | `localtax.settlements_match_ledger`, `localtax.object_held`, `localtax.rate_present` |
| Крок закриття (порядок) | `localtax.local_taxes` (22) |
| Звіти | `localtax.land_calc`, `localtax.property_calc`, `localtax.transport_calc`, `localtax.settlements`, `localtax.mpz` |
| Форми ДПС | `J0602008`, `J0302108` з додатками `J0312108`, `J0312208`, `J0303604`, `J0302006` з додатком `J0320106`, `J0800108` з додатком `J0810508` |
| Перевірка обліку | `localtax.calendar`, `localtax.deadlines` |
| Методи RPC | `localtax.calendar.get`, `localtax.calculate`, `localtax.minimumTaxLiability.get`, `localtax.taxObject.new`, `localtax.luxuryCar.import`, `localtax.luxuryCar.list` |

Ще модуль має свій розділ меню з обробками `localtax.calendarScreen` («Податковий календар місцевих податків») і `localtax.regforms` («Регламентована звітність (XML для ДПС)») та додає свою частину ролі «Податковий бухгалтер».

## Будова

```
src/
  lib.rs           LocalTaxModule: маніфест і register()
  sections.rs      розділ меню модуля, обробки й доступи
  model/           код модуля, рахунки, нормативні параметри, ставки, об'єкти, довідники
  extensions/      файл на кожен чужий об'єкт, який модуль доповнює
  documents/       тека на кожен тип документа з його друкованою формою
  registers/       регістр розрахунків з бюджетом
  rules/           правила модуля
  domain/          чиста арифметика кожного податку з unit-тестами
  queries/         річні розрахунки об'єктів, податковий календар
  closing/         крок закриття localtax.local_taxes
  reports/         файл на кожен звіт
  regforms/        файл на кожну форму ДПС
  review/          перевірка обліку: строки податкового календаря
  ports/           точки розширення, які модуль надає й використовує
  print/           спільне для друкованих форм
  usecases/        файл на кожен метод RPC
  setup/           початкове заповнення, зразки друку
templates/         шаблон Typst друкованих форм розрахунків
```

## Тести

`cargo test -p mod-localtax`: unit-тести чистих розрахунків у `domain/`, нормативних параметрів, початкового заповнення, перевірки обліку й методів RPC; `tests/typed_ui.rs` перевіряє, що код модуля не компілюється з посиланням на тип іншого модуля.
