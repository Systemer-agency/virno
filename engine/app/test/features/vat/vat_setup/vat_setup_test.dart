// Tests the `vat` part of the «Нова організація» wizard (`vat_setup.dart`): the
// «ПДВ» step after «Система оподаткування», the VAT status that follows the
// rate of the single tax, the warning of «Дата початку обліку» and the «ПДВ»
// tab of «Залишки»; without the module there is none of them.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../setup/setup_wizard_page/setup_wizard_fixtures.dart';
import '../../setup/setup_wizard_page/setup_wizard_page_harness.dart';

import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_tax_options.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/features/vat/vat_module.dart';
import 'package:oblik/features/vat/vat_setup/vat_setup.dart';

import 'vat_setup_harness.dart';

/// The setup parts of every module, as the program's wizard has them.
final parts = setupPartsOf(ActiveModules(clientModules));

/// Every module but `vat`.
final _withoutVat = <ClientModule>[
  for (final m in clientModules)
    if (!identical(m, vatModule)) m,
];

/// The accounts of «Залишки» by the server (`setup.balanceTables.get`).
final _tables = SetupBalanceTables.fromJson(setupBalanceTables());

void main() {
  testWidgets('the «ПДВ» tab of the balances: ΣНакл, then Enter to the share '
      'of the taxable supplies of 2025; a share over 100 % is '
      'refused at once, the valid one goes to org.create', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': <Object?>[],
        'warnings': <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await fillUpToBalances(w);
    await w.addBalanceRow('cash');
    await w.balanceField('cash', 'amount').enterText('5000');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('5000');

    await w.openBalanceTab('sea');
    expect(
      w,
      showsText('Частка оподатковуваних операцій за попередній рік, %'),
    );
    expect(w, showsTextContaining('постачань 2025 року'));
    final sigma = w.input('balances.sea.sigmaNakl');
    await sigma.tap();
    await sigma.commitText('50000');
    // Enter = the next field: the share
    final share = w.input('balances.sea.previousYearShare');
    expect(share.hasFocus, isTrue);
    await share.enterText('130');
    expect(w, showsText('Частка оподатковуваних операцій — від 0 до 100 %'));
    await w.next();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w, showsTextContaining('ПДВ: частка оподатковуваних операцій'));
    await share.enterText('30,5');
    expect(
      w,
      isNot(showsText('Частка оподатковуваних операцій — від 0 до 100 %')),
    );
    expect(share.text, '30,5');
    await w.next();
    await w.create();

    final vat = asJsonMap(
      asJsonMap(
        asJsonMap(rpc.lastParams('org.create')['draft'])['modules'],
      )['vat'],
    );
    expect(vat['seaBalance'], '50000.00');
    expect(vat['previousYearShare'], '30.5');
  });

  testWidgets('ФОП 3 групи: 5 % — no step «ПДВ»; 3 % — the step asks the ІПН '
      'and the date, not the status again; the hint does not apply п. 181.1 '
      'to a single tax payer', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 2,
          'legalForm': 'fop',
          'step': '2',
          'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 3 з 6: Система оподаткування');
    expect(w.step('vat'), isNotShown);
    // The labels of the rates are the server's (`setup.taxOption.list`).
    expect(
      app.screen,
      showsText('5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)'),
    );
    await w
        .choice('tax.singleTaxRate', 'WITHOUT_VAT')
        .choose('3 % доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)');
    expect(w.stepTitle, 'Крок 3 з 7: Система оподаткування');
    await w.next();
    expect(w.stepTitle, 'Крок 4 з 7: ПДВ');
    // The rate answered «Платник ПДВ»: no box to tick again.
    expect(app.screen, hidesText('Платник ПДВ'));
    expect(
      app.screen,
      showsTextContaining(
        'на платників єдиного податку 1–3 груп не поширюється',
      ),
    );
    expect(w.input('vat.ipn'), isShown);
    await w.next();
    expect(app.screen, showsText('ІПН платника ПДВ має містити 10 цифр'));
  });

  testWidgets(
    '«ПДВ» opens in «Платник ПДВ» after Ctrl+Enter from the last field of «Система оподаткування»: Space checks it, the first Tab is not «Почати спочатку»',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('2')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = app.harness(SetupWizardPageHarness.kind);
      expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
      await w.toggle('tax.diiaCityResident');
      await w.type('tax.diiaCityStatusDate', '05.03.2025');
      await w.choice('tax.diiaCityProfitRegime', 'GENERAL').focus();
      await w.keys.submit();
      expect(w.stepTitle, 'Крок 4 з 9: ПДВ');
      expect(w.field('vat.vatPayer').checkbox.hasFocus, isTrue);
      await w.keys.space();
      expect(w.input('vat.ipn').exists, isTrue);
    },
  );

  test('the share of the taxable supplies of the previous year: 0–100 %, '
      'two decimals', () {
    expect(previousYearShareProblem(''), isNull);
    expect(previousYearShareProblem('0'), isNull);
    expect(previousYearShareProblem('52,94'), isNull);
    expect(previousYearShareProblem('100'), isNull);
    expect(previousYearShareProblem('100,01'), contains('від 0 до 100'));
    expect(previousYearShareProblem('-1'), contains('від 0 до 100'));
    expect(previousYearShareProblem('abc'), contains('від 0 до 100'));
    expect(previousYearShareProblem('12,345'), contains('двох знаків'));
    final d = SetupDraft(parts)
      ..set('vat.vatPayer', true)
      ..set('balances.sea.previousYearShare', '30,50');
    final vat =
        (setupRequest(tables: _tables, d)['modules']! as Map)['vat'] as Map;
    expect(vat['previousYearShare'], '30.5');
    d.set('balances.sea.previousYearShare', '101');
    expect(
      checkStep(SetupStep.balances, d).errors,
      contains('ПДВ: частка оподатковуваних операцій — від 0 до 100 %'),
    );
  });

  test('tax and VAT consistency (ПКУ п. 293.3): the rate is the one source '
      'of the VAT status of the 3rd group; «ПДВ» only when it asks '
      'something', () {
    // The systems and the rates of the kind are the server's
    // (`setup.taxOption.list`).
    final d = SetupDraft(parts)
      ..set('legalForm', 'llc')
      ..taxOptions = SetupTaxOptions.fromJson(
        OrgKind.legal,
        setupTaxOptions(false),
      )
      ..set('tax.taxSystem', 'SINGLE_2')
      ..normalize();
    expect(d.taxSystem, 'SINGLE_3');
    // 5 % (the default): not a VAT payer, no step «ПДВ»
    expect(d.vatPayer, isFalse);
    expect(setupStepsOf(d), isNot(contains(vatSetupStep)));
    d
      ..set('vat.vatPayer', true)
      ..normalize();
    expect(d.vatPayer, isFalse, reason: 'the rate decides, not the box');
    d
      ..set('tax.singleTaxRate', 'WITH_VAT')
      ..normalize();
    expect(d.vatPayer, isTrue);
    expect(setupStepsOf(d), contains(vatSetupStep));
    d.set('vat.ipn', '123456789012');
    expect(checkStep(vatSetupStep, d).errors, [
      'Вкажіть дату реєстрації платником ПДВ',
    ]);
    d.set('vat.ipn', '1234567890');
    expect(
      checkStep(vatSetupStep, d).errors.first,
      'ІПН платника ПДВ має містити 12 цифр',
    );
    // ФОП 2 групи: not a VAT payer, no step
    final fop = SetupDraft(parts)
      ..set('legalForm', 'fop')
      ..taxOptions = SetupTaxOptions.fromJson(
        OrgKind.fop,
        setupTaxOptions(true),
      )
      ..set('tax.taxSystem', 'SINGLE_2')
      ..set('vat.vatPayer', true)
      ..normalize();
    expect(fop.vatPayer, isFalse);
    expect(setupStepsOf(fop), hasLength(6));
    // With the general system the wizard asks about VAT.
    final general = SetupDraft(parts)..set('legalForm', 'llc');
    expect(setupStepsOf(general), contains(vatSetupStep));
  });

  testWidgets('the step «ПДВ» stands after «Система оподаткування»; its tab '
      'of «Залишки» after «Капітал і інше»', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'vat': {'vatPayer': true, 'ipn': '345543226543'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepNames, [
      'kind',
      'requisites',
      'tax',
      'vat',
      'policy',
      'chart',
      'start',
      'balances',
      'summary',
    ]);
    expect(w.balanceTabs.labels, containsAllInOrder(['Капітал і інше', 'ПДВ']));
    await w.openVatTab();
    expect(w.seaBalance, isShown);
    await w.step('summary').tap();
    expect(w.summaryValue('vatPayer'), 'так');
    expect(w.summaryValue('ipn'), '345543226543');
  });

  testWidgets('without the module `vat`: no step «ПДВ», no tab «ПДВ», no '
      'line of the VAT status — the organization is not a VAT payer', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('6'),
          'vat': {'vatPayer': true, 'ipn': '345543226543'},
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
      modules: _withoutVat,
    );
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 7 з 8: Залишки');
    expect(w.vatStep, isNotShown);
    expect(w.stepNames, isNot(contains('vat')));
    expect(w.balanceTabs.labels, isNot(contains('ПДВ')));
    // The VAT columns of the advances follow the status.
    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    expect(w.hasRowField('customers', 0, 'advanceVat'), isFalse);
    await w.step('summary').tap();
    expect(w.summary.ids, isNot(contains('vatPayer')));
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(asJsonMap(draft['organization']).containsKey('vatPayer'), isFalse);
    expect(draft.containsKey('modules'), isFalse);
  });
}
