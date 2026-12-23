// Checks byte by byte what the «Нова організація» wizard sends: the body of
// every `setup.draft.set` and of `org.create`, driven through its steps on a
// few scenarios, and the draft of a few drafts built in code.
// setup_wizard_golden.json holds these texts: splitting the wizard into module
// parts moves code and must not change what goes to the server.
// `SETUP_GOLDEN_WRITE=1` writes the file again; a change to it is a change of
// behaviour and needs its own reason.
import 'dart:convert';
import 'dart:io';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/features/vat/vat_setup/vat_setup.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../diia_city/diia_city_fixtures.dart';
import 'setup_wizard_fixtures.dart';
import 'setup_wizard_page_harness.dart';

const _goldenPath =
    'test/features/setup/setup_wizard_page/'
    'setup_wizard_golden.json';

/// The setup parts of every module, as the program's wizard has them.
final _parts = setupPartsOf(ActiveModules(clientModules));

final bool _write = Platform.environment['SETUP_GOLDEN_WRITE'] == '1';

/// The texts recorded so far, by scenario.
final Map<String, Object?> _golden = File(_goldenPath).existsSync()
    ? asJsonMap(jsonDecode(File(_goldenPath).readAsStringSync()))
    : <String, Object?>{};

/// Compares the texts [actual] of [scenario] with the recorded ones (or
/// records them with `SETUP_GOLDEN_WRITE=1`).
void _check(String scenario, List<String> actual) {
  if (_write) {
    _golden[scenario] = actual;
    final sorted = {
      for (final k in _golden.keys.toList()..sort()) k: _golden[k],
    };
    File(_goldenPath).writeAsStringSync(
      '${const JsonEncoder.withIndent('  ').convert(sorted)}\n',
    );
    return;
  }
  expect(
    _golden.containsKey(scenario),
    isTrue,
    reason: 'no golden of $scenario',
  );
  expect(actual, asJsonList(_golden[scenario]).cast<String>());
}

/// The bodies of the wizard's calls in the order they were sent.
List<String> _wire(FakeRpc rpc) => [
  for (final p in rpc.paramsOf('setup.draft.set'))
    'setup.draft.set ${jsonEncode(p)}',
  for (final p in rpc.paramsOf('org.create')) 'org.create ${jsonEncode(p)}',
];

FakeRpc _rpc({Object? draft}) {
  final rpc = standardRpc()
    ..onValue('meta.policyOptions', setupPolicyOptions)
    // The texts of «Дохід з початку року» come from its document.
    ..onValue('meta.documentTypes', [...documentTypes, fopOpeningMeta])
    ..onValue('setup.draft.get', {'draft': draft})
    ..onValue('setup.draft.set', {})
    ..onValue('org.create', {
      'org': {'id': orgId},
      'documents': const <Object?>[],
      'warnings': const <Object?>[],
    });
  final catalogs = rpc.handlerOf('catalog.list');
  rpc.on(
    'catalog.list',
    (p) => p['type'] == 'tax'
        ? {
            'items': [
              {'id': 'tax-pdfo', 'code': 'pdfo', 'name': 'ПДФО'},
              {'id': 'tax-vat', 'code': 'vat', 'name': 'ПДВ'},
              {'id': 'tax-ep', 'code': 'single_tax_fop', 'name': 'ЄП'},
            ],
            'total': 3,
          }
        : (catalogs == null ? {'items': <Object?>[], 'total': 0} : catalogs(p)),
  );
  return rpc;
}

/// Presses «Створити»; a balance that does not close is created as it is.
Future<void> _create(SetupWizardPageHarness w) async {
  await w.create();
  final anyway = w.screen.button(const Key('setup-create-anyway'));
  if (anyway.exists) await anyway.tap();
  final close = w.screen.button(const Key('setup-result-close'));
  if (close.exists) await close.tap();
}

/// The accounts of «Залишки» by the server (`setup.balanceTables.get`).
final _tables = SetupBalanceTables.fromJson(setupBalanceTables());

void main() {
  testWidgets('a VAT-paying ТОВ with balances on every tab', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.chooseKind('llc');
    await w.next();
    await w.type(
      'requisites.fullName',
      'Товариство з обмеженою відповідальністю «Золота»',
    );
    await w.type('requisites.code', '34554325');
    await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
    await w.type('requisites.directorName', 'Олена ТЕСТОВА');
    await w.type('requisites.accountantName', 'Ірина ПРИКЛАДНА');
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    await w.next();
    await w.toggle('vat.vatPayer');
    await w.type('vat.ipn', '345543226543');
    await w.type('vat.registrationDate', '01.01.2020');
    await w.next();
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    await typeVacationReservePercent(w);
    await w.next();
    await w.next();
    await w.pickStart(1);
    await w.next();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');

    await w.type(cashDeskLimitPath, '20000');
    await w.addBalanceRow('cash');
    await w.balanceField('cash', 'amount').enterText('5000');

    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    await w.rowField('customers', 0, 'counterparty').enterText('ТОВ «Альфа»');
    await w.rowField('customers', 0, 'debt').enterText('30000');
    await w.rowField('customers', 0, 'advance').enterText('12000');

    await w.openBalanceTab('suppliers');
    await w.addBalanceRow('suppliers');
    await w.rowField('suppliers', 0, 'counterparty').enterText('ТОВ «Бета»');
    await w.rowField('suppliers', 0, 'debt').enterText('25000');
    await w.rowField('suppliers', 0, 'advance').enterText('6000');
    await w.rowCheck('suppliers', 0, 'vatRegistered').tap();

    await w.openBalanceTab('stock');
    await w.addBalanceRow('stock');
    await w.rowField('stock', 0, 'item').enterText('Цукор білий');
    await w.rowField('stock', 0, 'qty').enterText('10');
    await w.rowField('stock', 0, 'amount').enterText('1000');

    await w.openBalanceTab('payroll');
    await w.addBalanceRow('payroll');
    await w
        .rowField('payroll', 0, 'employee')
        .enterText('Коваленко Ірина Петрівна');
    await w.rowField('payroll', 0, 'rnokpp').enterText('3000000008');
    await w.rowField('payroll', 0, 'amount').enterText('5000');
    await w.rowField('payroll', 0, 'hireDate').enterText('15.03.2024');
    await w.rowField('payroll', 0, 'salary').enterText('20000');

    await w.openBalanceTab('taxes');
    await w.addBalanceRow('taxes');
    await w.rowField('taxes', 0, 'amount').enterText('1000');

    await w.openBalanceTab('equity');
    // The vacation reserve is on: the tab offers 471 first; the capital is the
    // row added after it.
    await w.addBalanceRow('equity');
    await w.rowField('equity', 1, 'amount').enterText('100000');

    await w.openBalanceTab('sea');
    await w.type('balances.sea.sigmaNakl', '50000');
    await w.type('balances.sea.previousYearShare', '30,5');
    await w.next();
    expect(w, showsText('Перевірте дані'));
    await _create(w);
    expect(rpc.count('org.create'), 1);
    _check('ui: llc vat balances', _wire(rpc));
  });

  testWidgets('a ФОП of the 3rd group at 3 % from July with the income of '
      'the year and the balances from BAS', (tester) async {
    final rpc = _rpc(
      draft: {
        'version': 2,
        'legalForm': 'fop',
        'step': '2',
        'requisites': {
          'fullName': 'Фізична особа — підприємець Вступна',
          'shortName': 'ФОП Вступна',
          'code': '3111111116',
          'address': 'м. Львів',
          'directorName': 'Ганна ВСТУПНА',
          'activities': [
            {
              'kved': 'k1',
              'kved\$': '74.10 Спеціалізована діяльність із дизайну',
              'main': true,
            },
          ],
        },
        'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
        'start': {'date': '2026-07-01', 'setLockDate': true},
      },
    );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 3 з 6: Система оподаткування');
    await w
        .choice('tax.singleTaxRate', 'WITHOUT_VAT')
        .choose('3 % доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)');
    await w.next();
    expect(w.stepTitle, 'Крок 4 з 7: ПДВ');
    await w.type('vat.ipn', '3111111116');
    await w.type('vat.registrationDate', '01.02.2021');
    await w.next();
    await w.next();
    expect(w.stepTitle, 'Крок 6 з 7: Залишки');
    await w.addBalanceRow('cash');
    await w.balanceField('cash', 'amount').enterText('1000');
    await w.openBalanceTab('fopOpening');
    await w.type('fopOpening.q1.income', '550000');
    await w.type('fopOpening.q2.income', '650000');
    await w.type('fopOpening.q2.incomeExcess', '1000');
    await w.type('fopOpening.singleTax', '60000');
    await w.type('fopOpening.militaryLevy', '12000');
    await w.openBalanceTab('bas');
    await w.toggle('balances.fromBas');
    await w.next();
    expect(w, showsText('Перевірте дані'));
    await _create(w);
    expect(rpc.count('org.create'), 1);
    expect(app.location, '/migration');
    _check('ui: fop 3 vat opening bas', _wire(rpc));
  });

  testWidgets('a resident of Дія Сіті on the special conditions', (
    tester,
  ) async {
    final rpc = _rpc()..onValue('meta.infoRegisters', diiaInfoRegisters);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.chooseKind('pe');
    await w.next();
    await w.type('requisites.fullName', 'Приватне підприємство «Код Сіті»');
    await w.type('requisites.code', '40000081');
    await w.type('requisites.address', 'м. Київ, вул. Тестова, 1');
    await w.type('requisites.directorName', 'Олег БОНДАРЕНКО');
    await w.type('requisites.accountantName', 'Ірина КОВАЛЕНКО');
    await w.next();
    await w.toggle('tax.diiaCityResident');
    await w.type('tax.diiaCityStatusDate', '14.03.2025');
    await w
        .choice('tax.diiaCityProfitRegime', 'GENERAL')
        .choose('Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)');
    await w.type('tax.diiaCitySpecialFrom', '01.07.2025');
    await w.next();
    await w.next();
    await typeVacationReservePercent(w);
    await w.next();
    await w.next();
    await w.pickStart(1);
    await w.next();
    await w.next();
    expect(w, showsText('Перевірте дані'));
    await _create(w);
    expect(rpc.count('org.create'), 1);
    _check('ui: pe diia city special', _wire(rpc));
  });

  test('drafts built in code: a new one, an older one, a rich one', () {
    String request(SetupDraft d) => jsonEncode(
      setupRequest(
        tables: _tables,
        d,
        taxIds: const {'pdfo': 'tax-pdfo', 'vat': 'tax-vat'},
      ),
    );

    final fresh = SetupDraft(_parts);
    final out = <String>[
      'new draft ${jsonEncode(fresh.toJson())}',
      'new request ${request(fresh)}',
    ];

    // A draft of version 1: the IBANs of «Реквізити» and «ПДВ», a typed bank of
    // a money row, the free-text КВЕД, a typed credit of an advance.
    final old = SetupDraft(_parts, {
      'version': 1,
      'legalForm': 'llc',
      'requisites': {
        'fullName': 'Товариство з обмеженою відповідальністю «Стара»',
        'iban': 'UA21 3223 1300 0002 6007 2335 6600 1',
        'bankName': 'АТ «Банк»',
        'kved': '62.01',
      },
      'tax': {'taxSystem': 'GENERAL'},
      'vat': {
        'vatPayer': true,
        'ipn': '345543226543',
        'seaIban': 'UA17 3000 0100 0002 6007 0000 0000 1',
      },
      'balances': {
        'cash': [
          {
            'uid': '1',
            'kind': 'BANK_FX',
            'name': 'UA21 3223 1300 0002 6007 2335 6600 1',
            'currency': 'usd',
            'amount': '4100.00',
            'amountCur': '100.00',
          },
        ],
        'suppliers': [
          {
            'uid': '2',
            'counterparty': 'ТОВ «Бета»',
            'advance': '6000.00',
            'advanceVat': '1000.00',
            'vatRegistered': true,
          },
        ],
      },
      'start': {'date': '2026-03-01', 'setLockDate': true},
    });
    out
      ..add('old draft ${jsonEncode(old.toJson())}')
      ..add('old request ${request(old)}');

    final rich = SetupDraft(_parts)
      ..set('legalForm', 'jsc')
      ..set('requisites.fullName', 'Акціонерне товариство «Багате»')
      ..set('requisites.shortName', 'АТ «Багате»')
      ..set('requisites.code', '34554325')
      ..set('requisites.katottg', 'ua80000000000093317')
      ..set('requisites.koatuu', '8000000000')
      ..set('requisites.directorName', 'Олена ТЕСТОВА')
      ..set('requisites.directorRnokpp', '3000000008')
      ..set('vat.vatPayer', true)
      ..set('vat.ipn', '345543226543')
      ..set('vat.registrationDate', '2020-01-01')
      ..set(erpnExternalPath, true)
      ..set('tax.applyTaxDifferences', true)
      ..set('policy.categoryAssetsEur', '100000')
      ..set('policy.categoryRevenueEur', '200000')
      ..set('policy.categoryEmployees', '5')
      ..set('start.date', '2026-04-01')
      ..set(cashDeskLimitPath, '15000')
      ..set('balances.sea.sigmaNakl', '1234.5')
      ..set('balances.sea.previousYearShare', '80')
      ..setRows('requisites.bankAccounts', [
        {'uid': 'b1', 'iban': 'UA17 3000 0100 0002 6007 0000 0000 1'},
        {
          'uid': 'b2',
          'iban': 'UA213223130000026007233566001',
          'currency': 'c-usd',
          'currency\$': 'USD Долар США',
          'kind': 'CURRENT',
        },
      ])
      ..setRows('requisites.activities', [
        {'kved': 'k1', 'kved\$': '62.01 Програмування', 'main': true},
        {'kved': 'k2', 'kved\$': '62.02 Консультування'},
      ])
      ..setRows('subaccounts', [
        {'uid': '9', 'parent': '311', 'code': '3111', 'name': 'Основний'},
      ])
      ..setRows('balances.cash', [
        {'uid': '1', 'kind': 'CASH', 'amount': '500'},
        {'uid': '2', 'kind': 'BANK', 'account': 'b2', 'amount': '41000'},
      ])
      ..setRows('balances.customers', [
        {
          'uid': '3',
          'counterparty': 'Northwind Apps LLC',
          'country': 'us',
          'currency': 'USD',
          'debt': '41000',
          'amountCur': '1000',
          'ipn': '123',
          'vatPayer': true,
        },
        {
          'uid': '4',
          'counterparty': 'ТОВ «Гамма»',
          'edrpou': '40000081',
          'advance': '12000',
          'advanceVat': '2000',
        },
      ])
      ..setRows('balances.suppliers', [
        {
          'uid': '5',
          'counterparty': 'ТОВ «Бета»',
          'advance': '6000',
          'vatRegistered': true,
          'advanceVat': '999',
          'advanceVatManual': true,
        },
        {'uid': '6', 'counterparty': 'ТОВ «Дельта»', 'advance': '100'},
      ])
      ..setRows('balances.payroll', [
        {
          'uid': '7',
          'employee': 'Коваленко Ірина Петрівна',
          'rnokpp': '3000000008',
          'amount': '5000',
          'hireDate': '15.03.2024',
        },
        {'uid': '8', 'employee': 'Без суми', 'amount': '0'},
      ])
      ..setRows('balances.taxes', [
        {'uid': '10', 'tax': 'vat', 'side': 'OVERPAID', 'amount': '300'},
        {'uid': '11', 'tax': 'pdfo', 'side': 'DEBT', 'amount': '200'},
      ])
      ..setRows('balances.equity', [
        {'uid': '12', 'account': '401', 'side': 'CREDIT', 'amount': '1000'},
        {'uid': '13', 'account': '442', 'side': 'DEBIT', 'amount': '50'},
      ]);
    rich.normalize();
    out
      ..add('rich draft ${jsonEncode(rich.toJson())}')
      ..add('rich request ${request(rich)}');

    // The single tax of a legal entity at 5 %, the BAS flag, a resident field
    // left over from the general system.
    final single = SetupDraft(_parts)
      ..set(
        'requisites.fullName',
        'Товариство з обмеженою відповідальністю «Єдина»',
      )
      ..set('tax.taxSystem', 'SINGLE_3')
      ..set('tax.diiaCityResident', true)
      ..set('balances.fromBas', true)
      ..set('start.date', '2026-01-01');
    single.normalize();
    out
      ..add('single draft ${jsonEncode(single.toJson())}')
      ..add('single request ${request(single)}');
    _check('code: drafts', out);
  });
}
