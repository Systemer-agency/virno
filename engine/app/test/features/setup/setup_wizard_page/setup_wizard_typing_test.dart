// Checks that no typed character is lost after Enter in the setup wizard.
//
// On the web, Enter moves the framework focus to the next field immediately,
// but the engine moves the DOM focus to the `input` of that field only with the
// semantics update of a later frame. Until then the browser types the text of a
// key into the `input` of the field just left, where nobody takes it. The
// fields of the core keep such a key (`keepTypedKey`), and the wizard's own
// text boxes (the rows of «Залишки» and «План рахунків», the amounts the form
// did not draw) must keep it too; otherwise «4554325» appears for «34554325».
import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../core/ui/fields/field_editor/field_editor_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'setup_wizard_page_harness.dart';

/// A filled draft of a ТОВ, not a VAT payer, on the step [step] (from 0).
JsonMap _draft(String step) => {
  'version': 2,
  'legalForm': 'llc',
  'step': step,
  'requisites': {
    'fullName': 'Товариство «Рахунки»',
    'shortName': 'ТОВ «Рахунки»',
    'code': '34554325',
    'address': 'м. Київ',
    'directorName': 'Олена ТЕСТОВА',
    'accountantName': 'Оксана СИДОРЕНКО',
  },
  'tax': {'taxSystem': 'GENERAL', 'profitTaxPeriod': 'QUARTER'},
  'vat': {'vatPayer': false},
  'policy': {'inventoryMethod': 'FIFO', 'assetThreshold': '20000.00'},
  'start': {'date': '2026-10-01', 'setLockDate': false},
};

Future<(TestApp, SetupWizardPageHarness)> _open(
  WidgetTester tester,
  String step,
) async {
  final rpc = standardRpc()
    ..onValue('setup.draft.get', {'draft': _draft(step)})
    ..onValue('setup.draft.set', <String, Object?>{});
  final app = await pumpApp(tester, rpc, location: '/setup');
  return (app, app.harness(SetupWizardPageHarness.kind));
}

void main() {
  setUp(() => refKeepsTypedKeys = true);
  tearDown(() => refKeepsTypedKeys = false);

  testWidgets('a row of «Залишки»: the code and the debt typed right after '
      'Enter keep their first digits', (tester) async {
    final (app, w) = await _open(tester, '7');
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');

    final name = w.rowField('customers', 0, 'counterparty');
    await name.enterText('ТОВ «Бета»');
    await name.commit();
    final code = w.rowField('customers', 0, 'edrpou');
    expect(code.hasFocus, isTrue);
    // «3» arrives while the name's input still has the DOM focus.
    await typeWhileTheInputLagsAt(
      app.screen,
      '34554325',
      leftId: 'table:customers/0/field:counterparty',
      keyOnly: {0},
    );
    await app.screen.settle();
    expect(code.text, '34554325');

    await code.commit();
    // The card's «Вид» is next; Enter on it goes on.
    final kind = w.rowList('customers', 0, 'kind');
    expect(kind.hasFocus, isTrue);
    await app.screen.keys.enter();
    final currency = w.rowField('customers', 0, 'currency');
    expect(currency.hasFocus, isTrue);
    await currency.commit();
    // Every row has «Країна» (a counterparty from another country is a
    // nonresident even in hryvnias).
    final country = w.rowField('customers', 0, 'country');
    expect(country.hasFocus, isTrue);
    await country.commit();
    final debt = w.rowField('customers', 0, 'debt');
    expect(debt.hasFocus, isTrue);
    await typeWhileTheInputLagsAt(
      app.screen,
      '1500',
      leftId: 'table:customers/0/field:country',
      keyOnly: {0, 1},
    );
    await app.screen.settle();
    expect(debt.text, '1500');
    expect(name.text, 'ТОВ «Бета»', reason: 'the name stays');
  });

  testWidgets('a subaccount of «План рахунків»: the code typed right after '
      'Enter in the parent keeps its first digit', (tester) async {
    final (app, w) = await _open(tester, '5');
    expect(w.stepTitle, 'Крок 6 з 9: План рахунків');
    await w.rows('subaccounts').addButton.tap();
    final parent = w.rowField('subaccounts', 0, 'parent');
    await parent.enterText('311');
    await parent.commit();
    final code = w.rowField('subaccounts', 0, 'code');
    expect(code.hasFocus, isTrue);
    await typeWhileTheInputLagsAt(
      app.screen,
      '3111',
      leftId: 'table:subaccounts/0/field:parent',
      keyOnly: {0},
    );
    await app.screen.settle();
    expect(code.text, '3111');
  });

  testWidgets('the amounts of «Облікова політика»: the revenue typed right '
      'after Enter in the assets keeps its first digits', (tester) async {
    final (app, w) = await _open(tester, '4');
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    final assets = w.input('policy.categoryAssetsEur');
    await assets.ensureVisible();
    await assets.enterText('1000000');
    await assets.commit();
    final revenue = w.input('policy.categoryRevenueEur');
    expect(revenue.hasFocus, isTrue);
    await typeWhileTheInputLagsAt(
      app.screen,
      '2500000',
      leftId: 'field:policy.categoryAssetsEur',
      keyOnly: {0, 1},
    );
    await app.screen.settle();
    expect(revenue.text, '2500000');
  });

  testWidgets('«Реквізити»: the late «focus» of the browser for the fields '
      'already left does not take the focus back — ЄДРПОУ «34554325» stays, '
      'not «5» (QA client-fixes-4 «Не виправлено», keyboard-faults §1)', (
    tester,
  ) async {
    // On the web a field that gets the focus again selects all its text (as on
    // the desktop), so a key typed then replaces it.
    debugDefaultTargetPlatformOverride = TargetPlatform.linux;
    try {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {
          'draft': {
            ..._draft('1'),
            'requisites': {
              'fullName': 'Товариство «Клавіша»',
              'shortName': 'ТОВ «Клавіша»',
            },
          },
        })
        ..onValue('setup.draft.set', <String, Object?>{});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = app.harness(SetupWizardPageHarness.kind);
      expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
      final short = w.input('requisites.shortName');
      await short.focus();
      // The semantics update moves the DOM focus into each field the
      // framework focuses; the engine tells the framework of that «focus»
      // in a timer that ran up to a second late.
      browserFocusesFocusedBox('field:requisites.shortName');
      await short.commit();
      final code = w.input('requisites.code');
      expect(code.hasFocus, isTrue);
      browserFocusesFocusedBox('field:requisites.code');
      await typeWhileTheInputLagsAt(app.screen, '3455432', leftId: null);
      await lateFocusActionOf(app.screen, 'field:requisites.shortName');
      await lateFocusActionOf(app.screen, 'field:requisites.code');
      expect(code.hasFocus, isTrue);
      // The last digit arrives while no text field has the DOM focus.
      await typeWhileTheInputLagsAt(
        app.screen,
        '5',
        leftId: null,
        keyOnly: {0},
      );
      await app.screen.settle();
      expect(code.text, '34554325');
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });
}
