// Checks the `migration` part of the «Нова організація» wizard
// (`migration_setup.dart`), the «З BAS / 1С» tab of «Залишки»: its flag holds
// back the period lock and opens the migration after «Створити». Without the
// module there is no tab and no «Шаблон XLSX», and the lock is set as
// requested.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../setup/setup_wizard_page/setup_wizard_fixtures.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

import 'package:oblik/features/migration/migration_module.dart';

import 'migration_setup_harness.dart';

void main() {
  testWidgets('«З BAS / 1С» on «Залишки»: the flag sets no lock '
      'date, the summary says so, «Створити» opens the migration on the '
      'same date; «Структура файлів» opens its help', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'start': {'date': '2026-02-01', 'setLockDate': true},
        },
      })
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': const <Object?>[],
        'warnings': const <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(
      w,
      showsTextContaining('можна не вводити вручну — вкладка «З BAS / 1С»'),
    );
    await w.openBalanceTab('bas');
    expect(w.basTemplateButton, isShown);
    expect(w.basStructureButton, isShown);
    expect(w, showsTextContaining('з датою залишків 31.01.2026. Там'));
    await w.toggleFromBas();
    expect(w, showsTextContaining('Дату заборони змін на 31.01.2026'));
    expect(w, showsTextContaining('Залишки буде перенесено з BAS / 1С після'));

    await w.step('summary').tap();
    expect(
      w.summary.value('Залишки з BAS / 1С'),
      contains('«Перенесення з BAS / 1С» з датою залишків 31.01.2026'),
    );
    expect(
      w.summary.value('Дата заборони змін'),
      startsWith('після перенесення з BAS / 1С'),
    );
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft['lockOpening'], isFalse);
    expect(app.location, '/migration');
  });

  testWidgets('«Структура файлів» of «З BAS / 1С» opens the help of the '
      'migration at the section of the files', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.openBalanceTab('bas');
    await w.basStructureButton.tap();
    expect(app.location, '/help/migration?anchor=files');
  });

  testWidgets('without the module `migration`: no tab «З BAS / 1С», no '
      '«Шаблон XLSX»; the lock is set as asked and «Створити» goes to the '
      'dashboard', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'start': {'date': '2026-02-01', 'setLockDate': true},
          'balances': {'fromBas': true},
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
          if (!identical(m, migrationModule)) m,
      ],
    );
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w.balanceTabs.labels, isNot(contains('З BAS / 1С')));
    expect(w.basHint, isNotShown);
    expect(w.basTemplateButton, isNotShown);
    await w.step('summary').tap();
    expect(w.summary.ids, isNot(contains('fromBas')));
    expect(w.summaryValue('lockDate'), '31.01.2026');
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft['lockOpening'], isTrue);
    expect(app.location, '/');
  });
}
