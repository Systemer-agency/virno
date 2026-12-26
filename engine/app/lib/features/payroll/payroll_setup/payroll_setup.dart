import 'package:material_ui/material_ui.dart';

import '../../../core/models/server_enums.g.dart';
import '../../../core/format/formatters.dart';
import '../../../core/format/requisites.dart';
import '../../setup/setup_logic.dart';
import '../../setup/setup_slots.dart';

/// The tab «Зарплата» of «Залишки»: the salary debts by employee (661),
/// between «Запаси» and «Податки».
const payrollBalanceTab = BalanceTab('payroll', 'Зарплата', order: 50);

/// The `payroll` module's part of the wizard: the «Зарплата» tab of «Залишки»,
/// its checks and `draft.balances.payroll` of `org.create`, which creates the
/// employee cards and posts the rows (the entries come from the server:
/// `setup.preview`).
final payrollSetupParts = <SetupPart>[
  SetupPart(
    SetupStep.balances,
    tabs: [
      SetupBalanceTab(
        payrollBalanceTab,
        shown: (d) => d.flag('profile.hasEmployees'),
        build: _payrollTab,
        control: _control,
        request: _request,
        rowName: (r) => r['employee'],
      ),
    ],
  ),
];

/// A salary debt on the balances step: employee, РНОКПП, amount (`null` if not
/// entered), and the hire date and salary of the employee taken over (`null` if
/// not given).
typedef PayrollBalance = ({
  String name,
  String rnokpp,
  String? amount,
  String? hireDate,
  String? salary,
});

/// The salary debts of the draft, every row in order: an employee without a debt
/// (0) gets the card too, and the server leaves a blank row out. An error of
/// `draft.balances.payroll[i]` is that of row i.
List<PayrollBalance> payrollBalances(SetupDraft d) => [
  for (final r in d.rows('balances.payroll'))
    (
      name: r['employee']?.toString().trim() ?? '',
      rnokpp: r['rnokpp']?.toString().trim() ?? '',
      amount: draftEntered(r['amount']),
      hireDate: Fmt.parseDateInput(r['hireDate']?.toString() ?? ''),
      salary: draftNonZero(r['salary']) ? draftWire(r['salary']) : null,
    ),
];

/// Whether the row [r] has nothing entered: it is left out.
bool _blank(Map<String, Object?> r) => [
  for (final f in const ['employee', 'rnokpp', 'amount', 'hireDate', 'salary'])
    r[f]?.toString().trim() ?? '',
].every((v) => v.isEmpty);

/// Salary debts per employee (наказ Мінфіну № 291: аналітичний облік 661 — за
/// працівниками): `org.create` creates each employee's card in the new
/// organization and posts the 661 row with the card as the subconto.
Object _request(SetupDraft d) => [
  for (final b in payrollBalances(d))
    {
      'employee': {
        'name': b.name,
        'rnokpp': b.rnokpp,
        'employmentType': EmploymentType.main.wire,
        // Taken over with the card: the payroll counts the employee from
        // this date without a hire order.
        'hireDate': ?b.hireDate,
        'salary': ?b.salary,
        // No wage account is set here: the server fills in an empty one the way
        // the card does (the division's account, otherwise its default); the
        // accountant sets the division and the account in the card.
      },
      'amount': ?b.amount,
    },
];

final _rnokpp = RegExp(r'^\d{10}$');

/// Зарплата: 661 is kept per employee (наказ № 291, аналітичний облік
/// розрахунків з оплати праці — за працівниками), so every row names the
/// employee and the РНОКПП that the card is created with.
StepCheck _control(SetupDraft d) {
  final warnings = <String>[];
  final errors = <String>[];
  final codes = <String>{};
  for (final r in d.rows('balances.payroll')) {
    if (_blank(r)) continue;
    final name = r['employee']?.toString().trim() ?? '';
    final code = r['rnokpp']?.toString().trim() ?? '';
    if (name.isEmpty) {
      errors.add('Зарплата: вкажіть працівника в кожному рядку');
      continue;
    }
    if (!_rnokpp.hasMatch(code)) {
      errors.add('Зарплата, $name: РНОКПП має містити 10 цифр');
    } else if (!codes.add(code)) {
      errors.add('Зарплата: РНОКПП $code введено двічі');
    } else if (rnokppWarning(code) case final w?) {
      warnings.add('Зарплата, $name: РНОКПП $w');
    }
    if (draftAmount(r['amount']).isNegative) {
      errors.add('Зарплата, $name: заборгованість не може бути від\'ємною');
    }
    // The card takes the employee over: the hire date is before the start of
    // accounting, so the hire is not an event of the first month (Д5 J0510511).
    // Without that date, the payroll does not see the employee until there is a
    // hire order.
    final hireText = r['hireDate']?.toString().trim() ?? '';
    final hire = Fmt.parseDateInput(hireText);
    final until = d.balancesDate;
    if (hireText.isEmpty) {
      warnings.add(
        'Зарплата, $name: без дати прийняття працівник не потрапить у '
        'розрахунок зарплати — вкажіть дату або після створення оформіть '
        '«Прийняття на роботу» (Кадри)',
      );
    } else if (hire == null) {
      errors.add('Зарплата, $name: дата прийняття у форматі ДД.ММ.РРРР');
    } else if (until != null && hire.compareTo(until) > 0) {
      errors.add(
        'Зарплата, $name: дата прийняття має бути не пізніше дати залишків '
        '${Fmt.date(until)}; прийняття після початку обліку оформлюють '
        'документом «Прийняття на роботу»',
      );
    }
    if (draftAmount(r['salary']).isNegative) {
      errors.add('Зарплата, $name: оклад не може бути від\'ємним');
    }
  }
  return StepCheck(errors: errors, warnings: warnings);
}

Widget _payrollTab(SetupPartContext ctx) {
  const p = 'balances.payroll';
  return ctx.rows(
    payrollBalanceTab,
    (r) => [
      ctx.rowText(
        p,
        r,
        'employee',
        'Працівник (Прізвище Ім\'я По батькові)',
        320,
      ),
      ctx.rowText(p, r, 'rnokpp', 'РНОКПП', 140),
      ctx.rowText(
        p,
        r,
        'amount',
        'Заборгованість із зарплати (661)',
        220,
        amount: true,
      ),
      ctx.rowDate(p, r, 'hireDate', 'Дата прийняття', 160),
      ctx.rowText(p, r, 'salary', 'Оклад', 140, amount: true),
    ],
    () => {},
    note:
        'Заборгованість перед кожним працівником (кредитове сальдо 661 '
        'за працівниками). Картки працівників буде створено з РНОКПП, '
        'датою прийняття й окладом: з ними працівник одразу потрапить '
        'у розрахунок зарплати, без наказу про прийняття (працівника '
        'взято на облік з попередньої програми). Посаду й рахунок '
        'витрат уточніть у довіднику «Працівники».',
  );
}
