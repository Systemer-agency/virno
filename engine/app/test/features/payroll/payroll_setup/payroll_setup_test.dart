// Checks the `payroll` part of the «Нова організація» wizard
// (`payroll_setup.dart`): the «Зарплата» tab of «Залишки» between «Запаси» and
// «Податки», its checks and `draft.balances.payroll`. Without the module there
// is no tab and no salary debts.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../setup/setup_wizard_page/setup_wizard_fixtures.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/hr/hr_module.dart';
import 'package:oblik/features/payroll/payroll_module.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';

import 'payroll_setup_harness.dart';

/// The setup parts of every module, as the program's wizard has them.
final parts = setupPartsOf(ActiveModules(clientModules));

/// A draft with the salary debts entered on 31.12.2025.
SetupDraft withPayroll() => SetupDraft(parts)..set('start.date', '2026-01-01');

void main() {
  testWidgets(
    'balances: the hire date typed as digits becomes a date when the field is left',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {
          'draft': {
            ...llcSetupDraft('7'),
            'profile': {'hasEmployees': true},
          },
        })
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = app.harness(SetupWizardPageHarness.kind);
      await w.openBalanceTab('payroll');
      await w.addBalanceRow('payroll');
      final hire = w.balanceField('payroll', 'hireDate');
      await hire.tap();
      await w.keys.typeText('01032024');
      await w.keys.tab();
      expect(hire.text, '01.03.2024');
    },
  );

  test('an employee needs a name and a unique 10-digit РНОКПП', () {
    final d = withPayroll()
      ..setRows('balances.payroll', [
        {'uid': '1', 'employee': '', 'amount': '100'},
        {'uid': '2', 'employee': 'Іваненко Іван', 'amount': '100'},
        {
          'uid': '3',
          'employee': 'Петренко Петро',
          'rnokpp': '3000000008',
          'amount': '100',
        },
        {
          'uid': '4',
          'employee': 'Петренко Павло',
          'rnokpp': '3000000008',
          'amount': '100',
        },
        // An empty row is ignored.
        {'uid': '5', 'employee': '', 'amount': ''},
      ]);
    expect(
      balanceRowChecks(d).errors,
      containsAll([
        'Зарплата: вкажіть працівника в кожному рядку',
        'Зарплата, Іваненко Іван: РНОКПП має містити 10 цифр',
        'Зарплата: РНОКПП 3000000008 введено двічі',
      ]),
    );
  });

  testWidgets('«Зарплата» stands between «Запаси» and «Податки»; its row '
      'goes to org.create', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'profile': {'hasEmployees': true, 'hasInventory': true},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(
      w.balanceTabs.labels,
      containsAllInOrder(['Запаси', 'Зарплата', 'Податки']),
    );
    await w.openPayrollTab();
    await w.addBalanceRow('payroll');
    await w.payrollField('employee').enterText('Коваленко Ірина Петрівна');
    await w.payrollField('amount').enterText('5000');
    await w.next();
    expect(
      app.screen,
      showsText(
        'Зарплата, Коваленко Ірина Петрівна: РНОКПП має містити 10 цифр',
      ),
    );
  });

  testWidgets('without the module `payroll`: no tab «Зарплата» and no salary '
      'debts in org.create', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'profile': {'hasEmployees': true},
        },
      })
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/setup',
      modules: [
        for (final m in clientModules)
          if (!identical(m, payrollModule) && !identical(m, hrModule)) m,
      ],
    );
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.balanceTabs.labels, isNot(contains('Зарплата')));
    await w.step('summary').tap();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(asJsonMap(draft['balances']).keys, [
      'cash',
      'customers',
      'suppliers',
      'stock',
      'accounts',
    ]);
  });
}
