// Checks the module parts of the «Нова організація» wizard (`setupPart`): those
// of the real modules in the order of lib/modules.dart, and what the wizard
// builds from them (the steps, the tabs of «Залишки», the lines of «Підсумок»)
// among those of the core, each in its place.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/modules.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';
import 'setup_wizard_page/setup_wizard_fixtures.dart';
import 'setup_wizard_page/setup_wizard_page_harness.dart';

void main() {
  final parts = setupPartsOf(ActiveModules(clientModules));

  test('the parts of the real modules, in the order of the modules', () {
    String describe(SetupPart p) => [
      p.step.name,
      if (p.body != null) 'own step',
      for (final t in p.tabs) 'tab ${t.tab.name}',
      if (p.defaults != null) 'defaults',
      if (p.normalize != null) 'normalize',
      if (p.vatPayer != null) 'vatPayer',
      if (p.check != null) 'check',
      if (p.summary != null) 'summary',
      if (p.organization != null) 'organization',
      if (p.policy != null) 'policy',
      if (p.modules != null) 'modules',
      if (p.fieldOfPath != null) 'fieldOfPath',
      if (p.lockDeferred != null) 'lockDeferred',
      if (p.afterCreate != null) 'afterCreate',
      if (p.nextSteps != null) 'nextSteps',
      for (final k in p.created.keys) 'created $k',
    ].join(' · ');
    expect(
      [
        for (final m in clientModules)
          for (final c in m.contributes)
            if (identical(c.slot, setupPart))
              '${m.code}: ${describe(c.value as SetupPart)}',
      ],
      [
        'vat: vat · own step · defaults · normalize · vatPayer · check · '
            'summary · organization · policy · modules · fieldOfPath',
        'vat: start · check',
        'vat: balances · tab sea · check',
        'assets: summary · created assets.opening',
        'payroll: balances · tab payroll',
        // «Що налаштувати для Дія Сіті» after the wizard
        'payroll: summary · nextSteps',
        'fop: balances · tab fopOpening · summary · modules · fieldOfPath',
        'migration: balances · tab bas · summary · lockDeferred · afterCreate',
      ],
    );
    expect(parts.all, hasLength(8));
  });

  test('the steps: those of the core, «ПДВ» of `vat` after the tax system', () {
    expect(
      [for (final s in parts.steps) s.name],
      [
        'kind',
        'requisites',
        'tax',
        'vat',
        'policy',
        'chart',
        'start',
        'balances',
        'summary',
      ],
    );
    expect(SetupParts.none.steps, SetupStep.core);
  });

  test('the tabs of «Залишки» by their order, every name once', () {
    final names = [for (final t in allBalanceTabs(SetupDraft(parts))) t.name];
    expect(names, [
      'cash',
      'customers',
      'suppliers',
      'stock',
      'payroll',
      'taxes',
      'equity',
      'sea',
      'preStart',
      'assets',
      'fopOpening',
      'bas',
    ]);
    expect(names.toSet(), hasLength(names.length));
    // A separate step belongs to one part only.
    final own = [
      for (final p in parts.all)
        if (p.body != null) p.step.name,
    ];
    expect(own.toSet(), hasLength(own.length));
    expect(own, isNot(anyElement(isIn(SetupStep.core.map((s) => s.name)))));
  });

  test('without the parts: the wizard of the core, not a VAT payer', () {
    final d = SetupDraft(SetupParts.none);
    expect(setupStepsOf(d), SetupStep.core);
    expect(d.vatPayer, isFalse);
    // The profile flags come from the server (`setup.profileDefault.get`), so a
    // new draft sets none itself.
    expect(d.toJson().keys, [
      'version',
      'legalForm',
      'requisites',
      'tax',
      'policy',
      'subaccounts',
      'start',
      'balances',
      'kind',
    ]);
    // With them, the VAT section is at its step.
    expect(SetupDraft(parts).toJson().keys, [
      'version',
      'legalForm',
      'requisites',
      'tax',
      'vat',
      'policy',
      'subaccounts',
      'start',
      'balances',
      'kind',
    ]);
  });

  test('byOrder: by the order, the one listed first among equals', () {
    expect(byOrder([(2, 'b'), (1, 'a'), (2, 'c'), (1, 'd'), (0, 'e')]), [
      'e',
      'a',
      'd',
      'b',
      'c',
    ]);
  });

  testWidgets('the tabs of «Залишки» of a VAT-paying ТОВ on the single tax '
      'from July: the tabs of the parts among those of the core', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '3'},
          'vat': {'vatPayer': true},
          'profile': {
            'hasInventory': true,
            'hasEmployees': true,
            'hasFixedAssets': true,
          },
          'start': {'date': '2026-07-01', 'setLockDate': true},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w.balanceTabs.labels, [
      'Гроші',
      'Покупці',
      'Постачальники',
      'Запаси',
      'Зарплата',
      'Податки',
      'Капітал і інше',
      'ПДВ',
      'Обороти з 1 січня',
      'ОЗ і НМА',
      'Дохід з початку року',
      'З BAS / 1С',
    ]);
  });

  testWidgets('«Підсумок»: the lines of the parts in the place of their '
      'step, the lock date last', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('8'),
          'tax': {
            'taxSystem': 'GENERAL',
            'profitTaxPeriod': 'YEAR',
            'diiaCityResident': true,
            'diiaCityStatusDate': '2025-03-14',
            'diiaCityProfitRegime': 'GENERAL',
          },
          'vat': {'vatPayer': true, 'ipn': '345543226543'},
          'balances': {'fromBas': true},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.summary.ids, [
      'legalForm',
      'fullName',
      'shortName',
      'code',
      'address',
      'activities',
      'bankAccounts',
      'taxSystem',
      'diiaCity',
      'vatPayer',
      'ipn',
      'inventoryMethod',
      'reportingFramework',
      'start',
      'fromBas',
      'lockDate',
    ]);
  });

  // His own funds (Кт 401) are a line of the `setup.preview` entries, not of
  // the client's.
  testWidgets('«Підсумок» of a ФОП from July: the income of the year of '
      '`fop` before the balances of BAS of `migration`', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 2,
          'legalForm': 'fop',
          'step': '5',
          'requisites': {
            'fullName': 'Фізична особа — підприємець Вступна',
            'shortName': 'ФОП Вступна',
            'code': '3111111116',
            'address': 'м. Львів',
          },
          'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
          'start': {'date': '2026-07-01'},
          'balances': {
            'fromBas': true,
            'cash': [
              {'uid': '1', 'kind': 'CASH', 'amount': '1000.00'},
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 6 з 6: Підсумок');
    expect(w.summary.ids, [
      'legalForm',
      'fullName',
      'shortName',
      'code',
      'address',
      'activities',
      'bankAccounts',
      'taxSystem',
      'vatPayer',
      'start',
      'fopOpening',
      'fromBas',
      'lockDate',
    ]);
  });
}
