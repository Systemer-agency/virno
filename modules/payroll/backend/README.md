# mod-payroll — Зарплата і кадри

Обліковий модуль. Кадровий облік і заробітна плата українського роботодавця: прийняття, переведення, звільнення й інші накази, табель і графіки роботи, штатний розпис, відпустки, військовий облік; нарахування місяця (оклад, відпускні й лікарняні за середнім заробітком, індексація, робота понад норму, доплата до мінімальної зарплати), ПДФО, військовий збір і ЄСВ, утримання, виплата, договори ЦПХ, режим Дія Сіті, кроки закриття, податковий розрахунок і статистичні форми.

Модуль поділено на дві ділянки з однаковою внутрішньою будовою: `src/hr/` — «Кадри» (методи `hr.*`) і `src/payroll/` — «Зарплата» (методи `payroll.*`). Окремий крейт для кадрів неможливий: розрахунок зарплати читає кадрові дані всюди. Ділянки бачать одна одну лише через фасади `src/hr/mod.rs` і `src/payroll/mod.rs` (`pub(crate) use`), а не через шляхи до чужих тек.

- **Залежить від:** `engine`, `kernel`, `print`, `regforms`; від інших модулів — ні.
- **Точки розширення:** надає `Staffing`, `WagePayments`, `WorkCalendar`, `PreStartSource` (початкові дані для середнього заробітку); збирає `PersonIncome` (доходи фізичних осіб від інших модулів для 4ДФ) і `RegForms`.
- **Довідка:** `engine/docs/help/10-hr.md`, `11-payroll.md`, `26-diia-city.md`.

## Що реєструє

| Що | Коди |
|---|---|
| Документи «Кадри» (21) | `hr.` + `hire`, `transfer`, `dismissal`, `vacation`, `vacation_compensation`, `vacation_opening`, `vacation_schedule`, `time_sheet`, `shift_roster`, `staff_schedule`, `salary_change`, `suspension`, `suspension_renewal`, `military_call_up`, `military_reconciliation`, `reservation`, `tck_notice`, `business_trip`, `incentive_order`, `disciplinary_action`, `disciplinary_removal` |
| Документи «Зарплата» (12) | `payroll.` + `accrual`, `salary_advance`, `salary_payment`, `sick_leave`, `maternity_leave`, `average_payment`, `extra_work`, `indexation_base`, `deduction_order`, `gph_act`, `history`, `diia_limit_opening` |
| Друковані форми | накази П-1, П-3, П-4, табель П-5, особова картка П-2, розрахункова й платіжна відомості, розрахунковий листок, реєстр для банку та інші — у теках `print/` документів і звітів |
| Довідники | `payroll.accrual_kind`, `payroll.gph_contract`, `hr.tck`, `hr.time_code`, `hr.work_schedule`, `hr.profession`, `hr.critical_decision` |
| Розширення довідників рушія | `employee`, `position`, `person`, `division`, `item`, `income_item`, `bank_account` (зарплатний проєкт); документи оплати інших модулів |
| Регістри «Зарплата» | `payroll.accruals`, `payroll.taxes`, `payroll.deductions`, `payroll.settlements`, `payroll.diia_city_compliance`, `payroll.diia_city_surcharge`, `payroll.diia_city_tax_debt` |
| Регістри «Кадри» | `payroll.hr`, `payroll.planned`, `hr.worked_time`, `hr.vacation_days`, `hr.staff_schedule`, `hr.tck_notices`, `hr.disciplinary`, `hr.reservations` |
| Обчислювач | `payroll.gph_advance` |
| Правила | відповідність книзі `payroll.settlements_match_ledger`, `payroll.accruals_match_ledger`, `payroll.taxes_match_ledger`, `payroll.deductions_match_ledger`, `payroll.reports_match_ledger`; правила розрахунку — у `payroll/rules/`, `hr/rules/` і файлах регістрів |
| Кроки закриття (порядок) | `diia_city_check` (28), `vacation_reserve` (31), `check` (60) — усі з префіксом `payroll.` |
| Звіти «Кадри» (17) | `hr.` + `personal_card`, `staffing`, `employees_list`, `personnel_history`, `turnover`, `contract_control`, `work_time_usage`, `vacation_schedule_progress`, `sick_register`, `discipline_journal`, `military_list`, `military_control`, `military_check_journal`, `reservation_check`, `pfu_labour_records`, `pfu_claim`, `pfu_payment_notice` |
| Звіти «Зарплата» (12) | `payroll.` + `sheet`, `payslip`, `pay_terms`, `tax_report`, `tax_quarterly`, `vacation_balances`, `stat_1pv`, `stat_1pv_quarterly`, `stat_3borg`, `diia_city_limit`, `diia_city_qualified_income`, `diia_city_annual` |
| Форми ДПС | `J0500111` з додатками Д1, 4ДФ, Д5 (`J0510111`, `J0510411`, `J0510511`); попередня редакція `J0500110`; `F0500111` для ФОП-роботодавця; `J3001005` |
| Форми Держстату | `S0301016`, `S0301121` (1-ПВ), `S0220104` (3-борг) |
| Розділи облікової політики | `payroll`, `hr` |
| Предикати вибору | `@employedOn`, `@employedIn`, `@employedFrom`, `@notEmployedOn`, `@paidIn`, `@contractActiveOn`, `@mvoOn` |
| Методи RPC «Кадри» | `hr.staffing.get`, `hr.personalCard.get`, `hr.tenure.get`, `hr.vacationRights.get`, `hr.event.list`, `hr.timeSheetGrid.get`, `hr.disciplinaryAction.list`, `hr.profession.import`; команди форм `hr.timeSheet.fill`, `hr.shiftRoster.fill`, `hr.staffSchedule.fill`, `hr.salaryChange.fill`, `hr.vacationSchedule.fill`, `hr.tckNotice.fill`, `hr.militaryReconciliation.fill` |
| Методи RPC «Зарплата» | `payroll.calculate`, `payroll.preview`, `payroll.employee.list`, `payroll.headcount.get`, `payroll.payslip.get`, `payroll.vacationBalance.get`, `payroll.bankRegister.export`, `payroll.diiaCityCompliance.get` / `.set` / `.preview`, `payroll.diiaCityTaxDebt.set`; команди форм `payroll.payrollAccrual.fill`, `payroll.salaryPayment.fill` |

Ще модуль має розділи меню `hr` і `payroll` з обробками (особова справа, штатний розпис, табель, графік відпусток, розрахунок зарплати, вимоги Дія Сіті), перевірки обліку для панелі «Потребує уваги», кроки майстра створення організації і початкове заповнення довідників.

## Будова

```
src/
  lib.rs           PayrollModule: маніфест і register()
  sections.rs      розділи меню, обробки, доступи
  model/           код модуля, розділ облікової політики `payroll`
  domain/          чисті допоміжні функції обох ділянок
  documents/       спільне для документів обох ділянок
  review/          перевірки обліку
  setup/           кроки створення організації, початкове заповнення, зразки друку
  hr/              ділянка «Кадри»: model/ (календар, особа, розділ `hr`, нормативні
                   параметри, довідники), extensions/, registers/, documents/, queries/,
                   ports/, reports/, regforms/ (J3001005), rules/, usecases/
  payroll/         ділянка «Зарплата»: model/, registers/, documents/, calc/ (розрахунок
                   місяця), domain/rules/ (чиста арифметика з unit-тестами), explain/
                   (пояснення розрахунку), rules/, extensions/, calculators/, closing/,
                   reports/, regforms/, queries/, usecases/
templates/         шаблони Typst друкованих форм
```

## Тести

`cargo test -p mod-payroll`: unit-тести поруч із кодом (чиста арифметика в `payroll/domain/rules/`, розділи облікової політики, методи RPC); у `tests/it/` — один бінарник: `payroll/` (нарахування, податки, середній заробіток, кадрові документи, закриття, правила, форми ДПС, звіти) і `print/` (друковані форми).
