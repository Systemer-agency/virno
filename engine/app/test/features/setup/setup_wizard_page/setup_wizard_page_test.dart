import 'dart:async';
import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart' show Key;
import 'package:oblik/core/format/formatters.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/modules/active_modules.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/setup/setup_logic.dart';
import 'package:oblik/features/setup/setup_slots.dart';
import 'package:oblik/features/setup/setup_tax_options.dart';
import 'package:oblik/features/setup/setup_wizard_page/setup_wizard_page.dart';
import 'package:oblik/modules.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../diia_city/diia_city_fixtures.dart';
import 'setup_wizard_fixtures.dart';
import 'setup_wizard_page_harness.dart';

/// The wizard of [app].
SetupWizardPageHarness _wizard(TestApp app) =>
    app.harness(SetupWizardPageHarness.kind);

/// The accounts of «Залишки» by the server (`setup.balanceTables.get`).
final _tables = SetupBalanceTables.fromJson(setupBalanceTables());

void main() {
  // The preview comes from the server: a counterparty from another country is a
  // nonresident, and its debt is on 362 also in hryvnias; the wizard sends the
  // country.
  testWidgets('a customer of the US with a debt in hryvnias is Дт 362 '
      'Кт 00 in the preview of the server; its country goes to '
      'setup.preview and org.create', (tester) async {
    final answer = setupAnswer(
      entries: [
        ['362', '00', '1000.00', 'Northwind Apps LLC'],
        ['00', '401', '1000.00'],
      ],
      dr: '1000.00',
    );
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', answer)
      ..onValue('org.create', {...answer, 'org': orgId});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);

    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    await w
        .rowField('customers', 0, 'counterparty')
        .enterText('Northwind Apps LLC');
    // «Країна» is there without a currency
    await w.rowField('customers', 0, 'country').enterText('US');
    await w.rowField('customers', 0, 'debt').enterText('1000');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('1000');
    await w.previewed();
    expect(w.balanceFigure('state'), 'збалансовано');
    expect(w.balanceFigure('debit'), 'Дт 00: ${Fmt.amount('1000')}');
    await w.next();

    final rows = [
      for (var r = 0; r < w.entries.rowCount; r++)
        '${w.entryCell(r, 'dr')} ${w.entryCell(r, 'cr')} '
            '${w.entryCell(r, 'amount')}',
    ];
    expect(rows.map((r) => r.replaceAll('\u00a0', ' ')), [
      '362 00 1 000,00',
      '00 401 1 000,00',
    ]);
    // The preview was requested for the same draft as the creation.
    final shown = asJsonMap(rpc.lastParams('setup.preview')['draft']);
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft, shown);
    final customers = asJsonList(asJsonMap(draft['balances'])['customers']);
    expect(asJsonMap(asJsonMap(customers.single)['counterparty']), {
      'name': 'Northwind Apps LLC',
      'country': 'US',
    });
  });

  // A buyer with a РНОКПП must not become a «ФОП», so the wizard has a «Вид»
  // for the counterparty. The column is the `kind` field of the `counterparty`
  // card as the server describes it. A chosen value is sent as the card's kind;
  // if it is left blank, the server decides it from the code and the side.
  testWidgets('«Вид» of a customer goes to setup.preview and '
      'org.create as the kind of its card; a blank one is not sent', (
    tester,
  ) async {
    final answer = setupAnswer(
      entries: [
        ['361', '00', '1000.00', 'Іваненко Олена Петрівна'],
        ['361', '00', '500.00', 'ТОВ «Сонях»'],
        ['00', '401', '1500.00'],
      ],
      dr: '1500.00',
    );
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', answer)
      ..onValue('org.create', {...answer, 'org': orgId});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);

    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    await w
        .rowField('customers', 0, 'counterparty')
        .enterText('Іваненко Олена Петрівна');
    await w.rowField('customers', 0, 'edrpou').enterText('3111111116');
    final kind = w.rowList('customers', 0, 'kind');
    expect(kind.label, contains('Вид'));
    // Not required here: «—» leaves the kind to the server.
    expect(kind.options, [
      '—',
      'Юридична особа',
      'ФОП',
      'Фізична особа',
      'Нерезидент',
    ]);
    await kind.choose('Фізична особа');
    await w.rowField('customers', 0, 'debt').enterText('1000');
    await w.addBalanceRow('customers');
    await w.rowField('customers', 1, 'counterparty').enterText('ТОВ «Сонях»');
    await w.rowField('customers', 1, 'edrpou').enterText('30000005');
    await w.rowField('customers', 1, 'debt').enterText('500');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('1500');
    await w.previewed();
    final shown = asJsonList(
      asJsonMap(
        asJsonMap(rpc.lastParams('setup.preview')['draft'])['balances'],
      )['customers'],
    );
    expect(
      [for (final r in shown) asJsonMap(asJsonMap(r)['counterparty'])],
      [
        {
          'name': 'Іваненко Олена Петрівна',
          'edrpou': '3111111116',
          'kind': 'PERSON',
        },
        {'name': 'ТОВ «Сонях»', 'edrpou': '30000005'},
      ],
    );
    await w.next();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    final customers = asJsonList(asJsonMap(draft['balances'])['customers']);
    expect(
      asJsonMap(asJsonMap(customers.first)['counterparty'])['kind'],
      'PERSON',
    );
  });

  // The «Вхідну ПН зареєстровано» mark must reach org.create, or the advance
  // credit (Дт 00 Кт 644) is not posted and 00 does not close; the
  // counterparties carry ІПН and «Платник ПДВ», or else all of them are
  // non-payers: 6 000,00 × 20/120 = 1 000,00.
  testWidgets('a supplier\'s advance with a registered tax invoice: the mark '
      'and the VAT status go to org.create, the server\'s entry Дт 00 Кт 644 '
      'is shown', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      // The card fields as the server's model describes them.
      ..onValue('meta.catalogTypes', [
        for (final t in catalogTypes)
          if (t['code'] == 'counterparty')
            {
              ...t,
              'fields': [
                ...(t['fields']! as List),
                {
                  'name': 'ipn',
                  'label': 'ІПН платника ПДВ',
                  'kind': 'STRING',
                  'maxLength': 12,
                },
              ],
            }
          else
            t,
      ])
      // The server: 6 000 × 20/120 = 1 000,00 Кт 644, its value for the blank
      // field «ПК з авансу (644)».
      ..onValue(
        'setup.preview',
        setupAnswer(
          entries: [
            ['371', '00', '6000.00', 'ТОВ «Олійний Край»'],
            ['00', '644', '1000.00', 'ТОВ «Олійний Край»'],
            ['00', '401', '5000.00'],
          ],
          dr: '6000.00',
          derived: [
            (
              'draft.balances.suppliers[0].advanceVat',
              '1000.00',
              '20/120 від авансу (ПКУ п. 198.6, 193.1)',
            ),
          ],
        ),
      )
      ..onValue(
        'org.create',
        setupAnswer(
          org: orgId,
          entries: [
            ['371', '00', '6000.00', 'ТОВ «Олійний Край»'],
            ['00', '644', '1000.00', 'ТОВ «Олійний Край»'],
            ['00', '401', '5000.00'],
          ],
          dr: '6000.00',
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);

    await w.openBalanceTab('suppliers');
    await w.addBalanceRow('suppliers');
    await w
        .rowField('suppliers', 0, 'counterparty')
        .enterText('ТОВ «Олійний Край»');
    await w.rowField('suppliers', 0, 'edrpou').enterText('42000015');
    // ІПН and «Платник ПДВ» are the fields of the card `counterparty`
    expect(w.field('ipn').label, 'ІПН платника ПДВ');
    await w.rowField('suppliers', 0, 'ipn').enterText('420000150002');
    await w.rowCheck('suppliers', 0, 'vatPayer').toggle();
    await w.rowField('suppliers', 0, 'advance').enterText('6000');
    expect(w.hasRowField('suppliers', 0, 'advanceVat'), isFalse);
    await w.rowCheck('suppliers', 0, 'vatRegistered').toggle();
    await w.previewed();
    // The field is not filled by the client: the server's credit shows as its
    // hint.
    expect(w.rowField('suppliers', 0, 'advanceVat').text, isEmpty);
    expect(
      app.screen,
      showsTextContaining('${Fmt.amount('1000')} — 20/120 від авансу'),
    );

    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('5000');
    await w.previewed();
    // The server's balance: Кт 00 371 6 000; Дт 00 644 1 000 + 401 5 000.
    expect(w.balanceFigure('state'), 'збалансовано');
    await w.next();

    // «Підсумок»: the credit is a credit balance of 644
    final rows = [
      for (var r = 0; r < w.entries.rowCount; r++)
        '${w.entryCell(r, 'dr')} ${w.entryCell(r, 'cr')} '
            '${w.entryCell(r, 'amount')}',
    ];
    expect(rows.map((r) => r.replaceAll('\u00a0', ' ')), [
      '371 00 6 000,00',
      '00 644 1 000,00',
      '00 401 5 000,00',
    ]);
    await w.create();

    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    final suppliers = asJsonList(asJsonMap(draft['balances'])['suppliers']);
    expect(suppliers, [
      {
        'counterparty': {
          'name': 'ТОВ «Олійний Край»',
          'edrpou': '42000015',
          'ipn': '420000150002',
          'vatPayer': true,
        },
        'advance': '6000.00',
        // The amount is the server's: it is not sent.
        'vatRegistered': true,
      },
    ]);
    // The result shows what the server posted.
    final posted = w.postedEntries;
    expect(posted.cellById(1, 'dr'), '00');
    expect(posted.cellById(1, 'cr'), '644');
    expect(posted.cellById(1, 'amount').replaceAll('\u00a0', ' '), '1 000,00');
    expect(posted.cellById(1, 'content'), 'ТОВ «Олійний Край»');
  });

  // An organization that starts after 1 January enters its income and expense
  // turnovers from 1 January on «Обороти з 1 січня»; org.create gets them in
  // `balances.preStart` and creates «Обороти до початку обліку». With a start
  // on 1 January there is no such tab.
  testWidgets('«Обороти з 1 січня» of a start after January go '
      'to org.create', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', setupAnswer())
      ..onValue('org.create', setupAnswer(org: orgId))
      ..onValue('meta.accounts', _incomeAccounts);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w, startMonth: 10);

    expect(w.balanceTabs.labels, contains('Обороти з 1 січня'));
    await w.openBalanceTab('preStart');
    await w.addBalanceRow('preStart');
    // With the code typed, the list under the field picks the exact account.
    await w.balanceField('preStart', 'account').focus();
    await w.keys.typeText('703');
    await app.screen.awaitRefSuggest();
    await w.keys.enter();
    await w.balanceField('preStart', 'amount').enterText('600000');
    await w.previewed();
    await w.next();
    await w.create();

    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(asJsonMap(draft['balances'])['preStart'], [
      {'account': '703', 'cr': '600000.00'},
    ]);
  });

  // The tab is filled without the mouse, like every row of «Залишки»: Ins, F4
  // for the account of the chart, Enter, Del.
  testWidgets('«Обороти з 1 січня» from the keyboard: Ins adds '
      'a row with the focus in «Рахунок», F4 chooses the account of the '
      'chart, Enter after the amount goes to «Додати рядок», Del asks', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', setupAnswer())
      ..onValue('meta.accounts', _incomeAccounts);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w, startMonth: 10);

    await w.openBalanceTab('preStart');
    await w.keys.press(LogicalKeyboardKey.insert);
    final rows = w.rows('preStart');
    expect(rows.rowCount, 1);
    expect(rows.focusedRow, 0);
    await w.keys.openPicker();
    final picker = app.screen.picker;
    await picker.table
        .rowWithText('Собівартість реалізованих робіт і послуг')
        .select();
    await picker.chooseSelected();
    expect(app.screen.dialogCount, 0);
    expect(w.balanceField('preStart', 'account').text, contains('903'));
    expect(rows.focusedRow, 0);

    final amount = w.balanceField('preStart', 'amount');
    await amount.tap();
    await amount.commitText('450000');
    expect(rows.addButton.hasFocus, isTrue);
    await rows.keys.enter();
    expect(rows.rowCount, 2);
    expect(rows.focusedRow, 1);

    // The row is deleted from a text field with the caret at the end (from a
    // reference too, once it is empty: the test below).
    await w.rowField('preStart', 1, 'amount').tap();
    await rows.deleteRow();
    expect(w.screen.confirmDialog.cancelButton.hasFocus, isTrue);
    await w.screen.confirmDialog.confirm();
    expect(rows.rowCount, 1);
    expect(w.balanceField('preStart', 'account').text, contains('903'));
    expect(w.balanceField('preStart', 'amount').text, contains('450'));
  });

  // Del in a row's reference field first deletes what the field holds (the
  // chosen value at once), and on an empty field deletes the row, as in a text
  // field with nothing after the caret. Otherwise an empty «Рахунок», «Валюта»
  // or «Країна» would swallow Del and the row would stay.
  testWidgets('Del in «Рахунок» of «Обороти з 1 січня» clears '
      'the account, a second Del on the empty field asks to delete the row, '
      '«Скасувати» first', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', setupAnswer())
      ..onValue('meta.accounts', _incomeAccounts);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w, startMonth: 10);

    await w.openBalanceTab('preStart');
    await w.keys.press(LogicalKeyboardKey.insert);
    final rows = w.rows('preStart');
    await w.keys.openPicker();
    await app.screen.picker.table
        .rowWithText('Собівартість реалізованих робіт і послуг')
        .select();
    await app.screen.picker.chooseSelected();
    final account = w.rowField('preStart', 0, 'account');
    expect(account.text, contains('903'));
    // After the choice the keyboard went on: back into «Рахунок».
    await account.focus();
    expect(account.hasFocus, isTrue);

    // The chosen account: Del deletes it and the row stays.
    await rows.deleteRow();
    expect(w.screen.dialogCount, 0);
    expect(account.text, isEmpty);
    expect(rows.rowCount, 1);
    expect(account.hasFocus, isTrue);

    // On the empty field, Del asks about deleting the row, and Enter declines.
    await rows.deleteRow();
    expect(w.screen.confirmDialog.cancelButton.hasFocus, isTrue);
    await w.screen.keys.enter();
    expect(rows.rowCount, 1);
    await rows.deleteRow();
    await w.screen.confirmDialog.confirm();
    expect(rows.rowCount, 0);
  });

  testWidgets('a start on 1 January has no «Обороти з 1 січня»', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('setup.preview', setupAnswer());
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);

    expect(w.balanceTabs.labels, isNot(contains('Обороти з 1 січня')));
  });

  testWidgets('a ТОВ goes through the wizard; org.create gets the draft; the '
      'organization and the start month become current', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.policyOptions', setupPolicyOptions)
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      // The server: money without the capital leaves 5 000,00 on 00.
      ..on('setup.preview', (p) {
        final balances = asJsonMap(asJsonMap(p['draft'])['balances']);
        return asJsonList(balances['accounts']).isEmpty
            ? setupAnswer(
                entries: [
                  ['301', '00', '5000.00'],
                ],
                dr: '5000.00',
                cr: '0.00',
                difference: '5000.00',
                warnings: [
                  (
                    'draft.balances',
                    'Залишки не збалансовані: дебет більше на 5 000,00. '
                        'Перевірте капітал (40, 44)',
                  ),
                ],
              )
            : setupAnswer(
                entries: [
                  ['301', '00', '5000.00'],
                  ['00', '401', '5000.00'],
                ],
                dr: '5000.00',
              );
      })
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': [
          {'id': invoiceId},
        ],
        'warnings': [
          {'field': 'edrpou', 'message': 'Код перевірено попередженням'},
        ],
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 1 з 9: Вид суб\'єкта');
    await fillUpToBalances(w);

    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    // The cash desk limit on «Гроші».
    await w.type(cashDeskLimitPath, '20000');
    // Money: 5 000,00 in the bank; capital 40: 5 000,00.
    await w.addBalanceRow('cash');
    await w.balanceField('cash', 'amount').enterText('5 000,00');
    await w.previewed();
    expect(w, showsTextContaining('Залишки не збалансовані'));
    await w.openBalanceTab('equity');
    // The vacation reserve is on: the tab offers 471 first; the capital is the
    // row added after it.
    await w.addBalanceRow('equity');
    await w.rowField('equity', 1, 'amount').enterText('5000');
    await w.previewed();
    expect(w.balanceFigure('state'), 'збалансовано');
    await w.next();

    expect(w, showsText('Перевірте дані'));
    expect(w, showsText('301'));
    expect(w, showsText('401'));
    await w.create();

    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft['kind'], 'LEGAL');
    final org = asJsonMap(draft['organization']);
    expect(org['name'], 'ТОВ «Моя тестова»');
    expect(org['kopfg'], '240');
    expect(org['edrpou'], '34554325');
    expect(
      asJsonMap(asJsonMap(draft['modules'])['vat'])['registrationDate'],
      '2020-01-01',
    );
    expect(draft['accountingStartDate'], '2026-01-01');
    // The cost scheme the step showed (classes 8 and 9 by default) is sent as
    // the server's option `policy.costs.scheme`.
    expect(
      asJsonMap(asJsonMap(draft['policy'])['costs'])['scheme'],
      'CLASS8_AND_9',
    );
    expect(asJsonMap(draft['balances'])['accounts'], [
      {'account': '401', 'cr': '5000.00'},
    ]);
    expect(draft['cashDesk'], {'limit': '20000.00'});
    // The draft was saved on the server along the way.
    expect(rpc.count('setup.draft.set'), greaterThan(5));

    expect(app.screen, showsTextContaining('Код перевірено попередженням'));
    expect(w.resultDialog, showsTextContaining('Код перевірено попередженням'));
    // The content of the result is read by its addresses, not as the text of
    // the whole dialog
    expect(
      w.resultDialog.semanticsTextOf('status:setup-result-warnings'),
      // A banner with the server's notice (ServerNotices), its text under the
      // same address.
      'Попередження:\nКод перевірено попередженням',
    );
    await w.closeResult();
    expect(app.location, '/');
    expect(app.store.getString(StoreKeys.organization), orgId);
    expect(app.store.getString(StoreKeys.period), '2026-01');
    // The draft is cleared after the creation.
    expect(rpc.lastParams('setup.draft.set'), {'draft': null});
  });

  testWidgets('step 3: «Резидент Дія Сіті», the date of the entry and the '
      'profit tax regime go to org.create', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.infoRegisters', diiaInfoRegisters)
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': <Object?>[],
        'warnings': <Object?>[],
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();
    await w.type(
      'requisites.fullName',
      'Товариство з обмеженою відповідальністю «Код Сіті»',
    );
    await w.type('requisites.code', '40000081');
    await w.type('requisites.address', 'м. Київ, вул. Тестова, 1');
    await w.type('requisites.directorName', 'Олег БОНДАРЕНКО');
    await w.type('requisites.accountantName', 'Ірина КОВАЛЕНКО');
    await w.next();

    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    await w.toggle('tax.diiaCityResident');
    // The date is required for a resident.
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(
      w,
      showsTextContaining('Вкажіть дату внесення до реєстру резидентів'),
    );
    await w.type('tax.diiaCityStatusDate', '14.03.2025');
    await w.toggle('tax.diiaCityStartup');
    expect(w.field('tax.diiaCityDefenceCity').isChecked, isFalse);
    // The regimes come from the model (meta.infoRegisters).
    await w
        .choice('tax.diiaCityProfitRegime', 'GENERAL')
        .choose('Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)');
    await w.next();
    await w.next();
    await w.next();
    await w.next();
    await w.pickStart(1);
    await w.next();
    await w.next();
    // The special conditions apply from the quarter after the entry
    // (пп. 141.10.2 ПКУ) when «Особливі умови з» is blank.
    expect(
      w,
      showsText(
        'резидент з 14.03.2025, податок на виведений капітал з 01.04.2025, '
        'статус набуто за ч. 3 ст. 5',
      ),
    );
    await w.create();

    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(asJsonMap(draft['organization'])['taxSystem'], 'GENERAL');
    expect(draft['diiaCity'], {
      'resident': true,
      'statusDate': '2025-03-14',
      'profitRegime': 'SPECIAL',
      'qualifiedIncomeOk': true,
      'startup': true,
      'defenceCity': false,
    });
  });

  testWidgets('step 3: the flag of a Дія Сіті resident is where the server '
      'offers it — a ТОВ on the single tax too, without the regime of '
      'the profit tax (a ФОП has none: `diiaCity` of the server, '
      'scenario engine-core/setup-defaults-by-profile)', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.infoRegisters', diiaInfoRegisters)
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();
    await w.type(
      'requisites.fullName',
      'Товариство з обмеженою відповідальністю «Код Сіті»',
    );
    await w.type('requisites.code', '40000081');
    await w.type('requisites.address', 'м. Київ, вул. Тестова, 1');
    await w.type('requisites.directorName', 'Олег БОНДАРЕНКО');
    await w.type('requisites.accountantName', 'Ірина КОВАЛЕНКО');
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    await w
        .choice('tax.taxSystem', 'GENERAL')
        .choose('Єдиний податок, група 3');
    await w.toggle('tax.diiaCityResident');
    expect(w.fieldNames, contains('tax.diiaCityStatusDate'));
    expect(w.fieldNames, isNot(contains('tax.diiaCityProfitRegime')));
  });

  testWidgets('the flags of the profile of a new draft are the server\'s '
      '(setup.profileDefault.get): the client keeps none of its own', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      ..on('setup.profileDefault.get', (p) {
        final d = setupDefaults(asJsonMap(p));
        // A value no client default has: the draft shows the server's.
        return {
          ...d,
          'profile': {...asJsonMap(d['profile']), 'hasInventory': false},
        };
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();
    final saved = asJsonMap(rpc.lastParams('setup.draft.set')['draft']);
    expect(asJsonMap(saved['profile'])['hasInventory'], false);
    expect(asJsonMap(saved['profile'])['hasEmployees'], true);
  });

  testWidgets('an older server keeps the draft locally and explains why the '
      'creation is not possible', (tester) async {
    final app = await pumpApp(tester, standardRpc(), location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);
    await w.next();
    await w.create();
    expect(
      app.screen,
      showsTextContaining('Сервер ще не вміє створювати підприємство майстром'),
    );
    final local = app.store.getString('setup.draft');
    expect(local, isNotNull);
    expect(asJsonMap(jsonDecode(local!))['legalForm'], 'llc');
  });

  testWidgets('a saved draft is restored; ФОП has 7 steps', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'fop',
          'step': '1',
          'requisites': {'fullName': 'Фізична особа — підприємець Тестова'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 2 з 7: Реквізити');
    expect(w, showsText('РНОКПП *'));
    expect(w.step('policy'), isNotShown);
    expect(w.step('chart'), isNotShown);
  });

  testWidgets('a ФОП of the 3rd group registered within the '
      'accounting is offered only the rate the server allows from the state '
      'registration (5 %), with its reason; registered before — both rates '
      '(пп. 298.1.2 абз. 2, пп. 4 п. 293.8 ПКУ)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 2,
          'legalForm': 'fop',
          'step': '2',
          'requisites': {
            'fullName': 'Фізична особа — підприємець Новостворений',
            'shortName': 'ФОП Новостворений',
            'code': '3222233331',
            'address': 'м. Київ',
          },
          'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': 'WITH_VAT'},
          'start': {'date': '2026-03-01'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 3 з 7: Система оподаткування');
    expect(w.choice('tax.singleTaxRate', 'WITH_VAT').options, [
      '5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)',
      '3 % доходу — платник ПДВ (пп. 1 п. 293.3 ПКУ)',
    ]);

    await w.registrationDate.ensureVisible();
    await w.registrationDate.enterText('16.03.2026');
    await tester.pumpAndSettle();
    final asked = rpc.lastParams('setup.taxOption.list');
    expect(asked['registrationDate'], '2026-03-16');
    expect(asked['date'], '2026-03-01');
    // The rates come from the server: from the registration only 5 %, the draft
    // keeps a rate that is offered, and the reason is the server's text.
    expect(w.choice('tax.singleTaxRate', 'WITHOUT_VAT').options, [
      '5 % доходу — неплатник ПДВ (пп. 2 п. 293.3 ПКУ)',
    ]);
    expect(
      w,
      showsTextContaining(
        "З дати державної реєстрації новостворений суб'єкт господарювання "
        'може обрати лише ставку групи 3 без ПДВ (пп. 298.1.2 ПКУ)',
      ),
    );

    // Registered before the start of the accounting: both rates again.
    await w.registrationDate.enterText('15.03.2019');
    await tester.pumpAndSettle();
    expect(
      rpc.lastParams('setup.taxOption.list')['registrationDate'],
      '2019-03-15',
    );
    expect(w.choice('tax.singleTaxRate', 'WITHOUT_VAT').options, hasLength(2));
    expect(
      w,
      isNot(showsTextContaining('З дати державної реєстрації новостворений')),
    );
  });

  testWidgets(
    'the systems of the step are those the server offers to the kind (`setup.taxOption.list`): a legal entity — the general system and the 3rd group, a ФОП — the groups 3, 2 and 1',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('2')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, contains('Система оподаткування'));
      expect(w.choice('tax.taxSystem', 'GENERAL').options, [
        'Загальна',
        'Єдиний податок, група 3',
      ]);
      expect(rpc.lastParams('setup.taxOption.list')['kind'], 'LEGAL');
      // A ФОП gets the options the server gives his kind.
      final fop = standardRpc()
        ..onValue('setup.draft.get', {
          'draft': {
            'version': 2,
            'legalForm': 'fop',
            'step': '2',
            'requisites': {
              'fullName': 'Фізична особа — підприємець Кейсенко',
              'shortName': 'ФОП Кейсенко',
              'code': '2680821211',
              'address': 'м. Київ',
            },
            'tax': {'taxSystem': 'SINGLE_2'},
            'start': {'date': '2026-01-01'},
          },
        })
        ..onValue('setup.draft.set', {});
      final fopApp = await pumpApp(tester, fop, location: '/setup');
      expect(_wizard(fopApp).choice('tax.taxSystem', 'SINGLE_2').options, [
        'Єдиний податок, група 3',
        'Єдиний податок, група 2',
        'Єдиний податок, група 1',
      ]);
      expect(fop.lastParams('setup.taxOption.list')['kind'], 'FOP');
    },
  );

  testWidgets(
    'a ФОП chooses the single tax of the 1st group: no VAT step, no hired employees — the wizard does not ask «Є наймані працівники», as the card does not (the server\'s list of the flags; ПКУ пп. 1 п. 291.4)',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {
          'draft': {
            'version': 2,
            'legalForm': 'fop',
            'step': '2',
            'requisites': {
              'fullName': 'Фізична особа — підприємець Кейсенко',
              'shortName': 'ФОП Кейсенко',
              'code': '2680821211',
              'address': 'м. Київ',
            },
            'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': '5'},
            'start': {'date': '2026-01-01'},
          },
        })
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 3 з 6: Система оподаткування');
      // The 3rd group has hired employees.
      await w.toggle('profile.hasEmployees');
      final system = w.choice('tax.taxSystem', 'SINGLE_3');
      expect(system.options, [
        'Єдиний податок, група 3',
        'Єдиний податок, група 2',
        'Єдиний податок, група 1',
      ]);
      await system.choose('Єдиний податок, група 1');
      // Why the group excludes employees is a rule of the server
      // (`setup.taxOption.list`).
      expect(
        w,
        showsTextContaining(
          'Платник єдиного податку 1 групи не використовує праці найманих осіб',
        ),
      );
      // The 1st group has no hired employees, so the flag switches nothing on
      // for it (`setup.profileDefault.get` `switchingFlags`): it is not asked,
      // its «так» is gone, and «Далі» goes on.
      await tester.pumpAndSettle();
      expect(w.fieldNames, isNot(contains('profile.hasEmployees')));
      expect(
        w.fieldNames,
        containsAll(['profile.hasProduction', 'profile.hasFixedAssets']),
      );
      await w.next();
      // No step «ПДВ»: the 1st group is not a VAT payer (пп. 297.1.3 ПКУ).
      expect(w.step('vat'), isNotShown);
      expect(w.stepTitle, isNot('Крок 3 з 6: Система оподаткування'));
    },
  );

  testWidgets('the МНМА limit (an option of the metadata) is shown as an '
      'amount (20 000,00), edited without grouping and kept in the draft as '
      'a wire value; the limit of an older draft is kept', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.policyOptions', setupPolicyOptions)
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'llc',
          'step': '4',
          'profile': {'hasFixedAssets': true},
          // The field as an older draft's step stores it; it is now addressed
          // by the option's path.
          'policy': {'assetThreshold': '25000.00', 'inventoryMethod': 'FIFO'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    // The form editor groups digits with a no-break space.
    String plain(String t) => t.replaceAll('\u00a0', ' ');
    final field = w.input('policy.assets.assetThreshold');
    final eur = w.input('policy.categoryAssetsEur');
    expect(plain(field.text), '25 000,00');
    expect(app.screen, hidesText('25000.00'));

    await field.tap();
    expect(plain(field.text), '25000,00');
    await field.enterText('15000');
    // Moving on leaves the field, and the value is grouped again.
    await eur.tap();
    expect(plain(field.text), '15 000,00');
    await eur.enterText('1 200 000');
    await field.tap();
    expect(plain(eur.text), '1 200 000,00');
    // The form editor: a letter cannot be typed into an amount, and a value
    // that is not a number says so under the field.
    await field.enterText('15 000,5x');
    expect(plain(field.text), '15 000,5');
    expect(app.screen, hidesText('Введіть число'));
    await field.enterText('15,000,5');
    expect(app.screen, showsText('Введіть число'));
    await field.enterText('15 000,50');
    await w.next();
    expect(w.stepTitle, 'Крок 6 з 9: План рахунків');
    final saved = asJsonMap(
      asJsonMap(rpc.lastParams('setup.draft.set')['draft'])['policy'],
    );
    expect(asJsonMap(saved['assets']), {
      'assetThreshold': '15000.50',
      'mnmaMethod': '100',
    });
    expect(saved.containsKey('assetThreshold'), isFalse);
  });

  testWidgets('validation errors of org.create are listed', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.set', {})
      ..onError(
        'org.create',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки в даних майстра',
          data: {
            'messages': [
              {
                'field': 'draft.organization.edrpou',
                'message': 'Такий код уже є в базі',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);
    await w.next();
    await w.create();
    expect(app.screen, showsText('Помилки в даних майстра'));
    // The server's path leads back to the step where the code is entered.
    expect(app.screen, showsText('Реквізити: Такий код уже є в базі'));
    expect(app.screen, showsText('Повне найменування *'));
  });

  testWidgets('a wrong check digit of the ЄДРПОУ is a warning: shown under '
      'the field, the field is not marked wrong, «Далі» goes on', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();
    await w.type('requisites.fullName', 'Товариство «Моя тестова»');
    await w.type('requisites.code', '34554321');
    await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
    await w.type('requisites.directorName', 'Олена ТЕСТОВА');
    await w.type('requisites.accountantName', 'Оксана СИДОРЕНКО');
    const warning = 'Контрольний розряд не збігається — перевірте код';
    final code = w.input('requisites.code');
    expect(code.errorText, isNull);
    expect(code.helperText, warning);
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
  });

  // «ПІБ можна вводити й повністю, як у ЄДР, — формат підпису складає
  // програма»: a warning with the signature, not a rejection.
  testWidgets('step 2 takes «Прізвище Ім\'я По батькові» of the chief '
      'accountant as in ЄДР, warning what the signature will be', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();
    // How the name may be entered is shown under both signatory fields.
    expect(app.screen, showsText(signatoryNameHelper, times: 2));
    await w.type('requisites.fullName', 'Товариство «Моя тестова»');
    await w.type('requisites.code', '34554325');
    await w.type('requisites.address', 'м. Київ, вул. Прикладна, 1');
    await w.type('requisites.directorName', 'Олена ТЕСТОВА');
    await w.type('requisites.accountantName', 'Сидоренко Оксана Іванівна');
    const message =
        '«Головний бухгалтер» записано не у форматі підпису: у підписах '
        'друкованих форм буде «Оксана СИДОРЕНКО»';
    // Shown under the field while typing, and «Далі» goes on.
    expect(app.screen, showsTextContaining(message, times: null));
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(rpc.count('org.create'), 0);
  });

  testWidgets('the server message of a field is not shown twice', (
    tester,
  ) async {
    const m =
        '«Головний бухгалтер для підпису» вкажіть у форматі «Власне ім\'я '
        'ПРІЗВИЩЕ», наприклад «Олег БОНДАРЕНКО»';
    final rpc = standardRpc()
      ..onValue('setup.draft.set', {})
      ..onError(
        'org.create',
        const RpcException(
          code: RpcErrorCode.validation,
          message: m,
          data: {
            'messages': [
              {'field': 'draft.organization.accountantName', 'message': m},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);
    await w.next();
    await w.create();
    expect(app.screen, showsText('Реквізити: $m'));
    // Once more under the field that owns it, not as a bare second line at the
    // bottom.
    expect(app.screen, showsText(m));
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
  });

  testWidgets('salary debts by employee and tax debts by tax: org.create '
      'creates the employees and posts 661 by them with the lock', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {})
      // The server's entries: 661 by the employee, 641 by the tax.
      ..onValue(
        'setup.preview',
        setupAnswer(
          entries: [
            ['311', '00', '6000.00'],
            ['00', '661', '5000.00', 'Коваленко Ірина Петрівна'],
            ['00', '641', '1000.00', 'ПДФО'],
          ],
          dr: '6000.00',
        ),
      )
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': [
          {'id': 'doc-opening'},
        ],
        'created': [
          {
            'kind': 'catalog',
            'type': 'employee',
            'id': 'emp-1',
            'name': 'Коваленко Ірина Петрівна',
          },
          {
            'kind': 'document',
            'type': 'opening_balance',
            'id': 'doc-opening',
            'name': 'ВЗ-000001',
          },
          // A type of a module is named by its label in the
          // metadata, never by its code
          {
            'kind': 'document',
            'type': 'cash.bank_receipt',
            'id': 'doc-2',
            'name': 'НР-000001',
          },
          {
            'kind': 'document',
            'type': 'tax_status',
            'id': 'doc-3',
            'name': 'ПС-000001',
          },
        ],
        'balance': {'dr': '6000.00', 'cr': '6000.00', 'difference': '0.00'},
      })
      // The server gives the document its name, a ФОП's and a company's alike.
      ..onValue('meta.documentTypes', [
        ...documentTypes,
        {
          'code': 'tax_status',
          'label': 'Податковий статус',
          'labelPlural': 'Податкові статуси',
          'module': 'fop',
          'fields': <JsonMap>[],
        },
      ]);
    final catalogs = rpc.handlerOf('catalog.list');
    rpc.on(
      'catalog.list',
      (p) => p['type'] == 'tax'
          ? {
              'items': [
                {'id': 'tax-pdfo', 'code': 'pdfo', 'name': 'ПДФО'},
                {'id': 'tax-vz', 'code': 'military_levy', 'name': 'ВЗ'},
              ],
              'total': 2,
            }
          : (catalogs == null
                ? {'items': <Object?>[], 'total': 0}
                : catalogs(p)),
    );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await fillUpToBalances(w);

    await w.addBalanceRow('cash');
    await w.balanceField('cash', 'amount').enterText('6000');

    await w.openBalanceTab('payroll');
    await w.addBalanceRow('payroll');
    await w
        .balanceField('payroll', 'employee')
        .enterText('Коваленко Ірина Петрівна');
    await w.balanceField('payroll', 'amount').enterText('5000');
    // Without the РНОКПП «Далі» does not pass.
    await w.next();
    expect(
      app.screen,
      showsText(
        'Зарплата, Коваленко Ірина Петрівна: РНОКПП має містити 10 '
        'цифр',
      ),
    );
    await w.balanceField('payroll', 'rnokpp').enterText('3000000008');
    // Without the hire date the employee would be left out of the payroll, so a
    // warning says this and what to do.
    expect(
      app.screen,
      showsTextContaining(
        'Зарплата, Коваленко Ірина Петрівна: без дати прийняття працівник '
        'не потрапить у розрахунок зарплати',
      ),
    );
    // A hire after the date of the balances is a hire order of the books.
    await w.balanceField('payroll', 'hireDate').enterText('15.01.2026');
    await w.next();
    expect(
      app.screen,
      showsTextContaining(
        'дата прийняття має бути не пізніше дати залишків 31.12.2025',
      ),
    );
    await w.balanceField('payroll', 'hireDate').enterText('15.03.2024');
    await w.balanceField('payroll', 'salary').enterText('20000');
    expect(app.screen, hidesText('без дати прийняття'));

    await w.openBalanceTab('taxes');
    await w.addBalanceRow('taxes');
    // The first tax of the list is chosen: ПДФО on 641.
    expect(app.screen, showsText('ПДФО (641)'));
    await w.balanceField('taxes', 'amount').enterText('1000');
    await w.previewed();
    expect(w.balanceFigure('state'), 'збалансовано');
    await w.next();

    // The server's preview names the employee and the tax.
    expect(w.entryCell(1, 'content'), 'Коваленко Ірина Петрівна');
    expect(w.entryCell(2, 'content'), 'ПДФО');
    await w.create();

    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    final balances = asJsonMap(draft['balances']);
    // Under наказ № 291 the analytics of account 661 are by employee; org.setup
    // creates the employee card of the new organization, so the 661 row is
    // posted with that employee right away.
    expect(balances['payroll'], [
      {
        'employee': {
          'name': 'Коваленко Ірина Петрівна',
          'rnokpp': '3000000008',
          'employmentType': 'MAIN',
          // Taken over with the card: hired before the start, with the salary.
          'hireDate': '2024-03-15',
          'salary': '20000.00',
          // No account of the wages: the server fills it as the card does.
        },
        'amount': '5000.00',
      },
    ]);
    expect(balances['accounts'], [
      {'account': '641', 'cr': '1000.00', 'sub1': 'tax-pdfo'},
    ]);
    // The lock is set together with the opening, since nothing waits for the
    // employees.
    expect(draft['lockOpening'], isTrue);
    expect(rpc.count('catalog.save'), 0);
    expect(rpc.count('doc.save'), 0);
    expect(rpc.count('period.lock.set'), 0);
    expect(w.resultDialog, showsText('• Працівник: Коваленко Ірина Петрівна'));
    expect(
      w.resultDialog,
      showsText('• Надходження на банківський рахунок: НР-000001'),
    );
    // The name comes from the metadata, with no «ФОП» for a company.
    expect(w.resultDialog, showsText('• Податковий статус: ПС-000001'));
    expect(
      w.resultDialog.semanticsTextOf('status:setup-result-created'),
      contains('• Працівник: Коваленко Ірина Петрівна'),
    );
    expect(w.resultDialog, hidesTextContaining('tax_status'));
  });

  testWidgets('Enter goes to the next field of the wizard', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': null})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.chooseKind('llc');
    await w.next();

    final full = w.input('requisites.fullName');
    await full.tap();
    await full.commitText('Товариство з обмеженою відповідальністю «Код»');
    // Enter = the next field: the short name, then the code.
    expect(full.hasFocus, isFalse);
    final short = w.input('requisites.shortName');
    expect(short.hasFocus, isTrue);
    await short.commit();
    expect(w.input('requisites.code').hasFocus, isTrue);
    await w.input('requisites.code').commitText('34554325');
    expect(w.input('requisites.code').hasFocus, isFalse);
    expect(w.input('requisites.code').text, '34554325');
    expect(full.text, 'Товариство з обмеженою відповідальністю «Код»');
  });

  testWidgets('Enter in the last field of a step goes to «Далі», not to '
      '«Назад» (a second Enter took the step back)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'llc',
          'step': '3',
          'vat': {'vatPayer': true},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 4 з 9: ПДВ');

    final date = w.input('vat.registrationDate');
    await date.tap();
    await date.commitText('01.01.2025');
    expect(w.nextButton.hasFocus, isTrue);
    expect(w.stepTitle, 'Крок 4 з 9: ПДВ');
  });

  testWidgets('Enter on «Далі» goes to the next step and leaves the focus on '
      '«Далі»: the next Enter goes on again; Ctrl+Enter is «Далі» too', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 2,
          'legalForm': 'llc',
          'step': '4',
          'policy': {'inventoryMethod': 'FIFO', 'assetThreshold': '20000.00'},
        },
      })
      // The draft is saved a while: «Далі» is busy meanwhile.
      ..on('setup.draft.set', (_) async {
        await Future<void>.delayed(const Duration(milliseconds: 50));
        return <String, Object?>{};
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    await w.nextButton.focus();
    await w.nextButton.press(LogicalKeyboardKey.enter);
    expect(w.stepTitle, 'Крок 6 з 9: План рахунків');
    expect(w.nextButton.hasFocus, isTrue);
    await w.nextButton.press(LogicalKeyboardKey.enter);
    expect(w.stepTitle, 'Крок 7 з 9: Дата початку обліку');
    await w.keys.ctrl(LogicalKeyboardKey.enter);
    // The start month is not chosen, so the step stays and says why.
    expect(w.stepTitle, 'Крок 7 з 9: Дата початку обліку');
    expect(w.nextButton.hasFocus, isTrue);
  });

  testWidgets('Enter in the two-line address goes to the next field; Enter '
      'on a chosen tax office goes on instead of opening the choice again '
      '(it-diia2-09)', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.catalogTypes', [
        ...catalogTypes,
        {
          'code': 'tax_office',
          'label': 'Податкова інспекція',
          'labelPlural': 'Податкові інспекції',
          'hierarchical': false,
          'orgScoped': false,
          'fields': <Object?>[],
        },
      ])
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'llc',
          'step': '1',
          'requisites': {
            'taxOffice': 'office-1',
            'taxOfficeName': 'ГУ ДПС у м. Києві',
          },
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');

    final office = w.taxOffice;
    await office.focus();
    await office.press(LogicalKeyboardKey.enter);
    expect(app.screen, hidesText('Податкові інспекції'));
    final address = w.input('requisites.address');
    expect(address.hasFocus, isTrue);

    await address.commitText('м. Київ, вул. Хмарна, 1');
    expect(address.hasFocus, isFalse);
    expect(w.input('requisites.directorName').hasFocus, isTrue);
    expect(address.text, 'м. Київ, вул. Хмарна, 1');
  });

  testWidgets('step 3: a date typed without dots is shown as a date; the '
      'special conditions leave only the year for the profit tax '
      '(it-diia2-17)', (tester) async {
    final rpc = standardRpc()
      ..onValue('meta.infoRegisters', diiaInfoRegisters)
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'llc',
          'step': '2',
          'tax': {'taxSystem': 'GENERAL', 'profitTaxPeriod': 'QUARTER'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    await w.toggle('tax.diiaCityResident');
    final date = w.input('tax.diiaCityStatusDate');
    await date.tap();
    await date.enterText('14032025');
    await w.input('tax.diiaCityStatusDate').commit();
    expect(w.input('tax.diiaCityStatusDate').text, '14.03.2025');

    expect(w.choice('tax.profitTaxPeriod', 'QUARTER'), isShown);
    await w
        .choice('tax.diiaCityProfitRegime', 'GENERAL')
        .choose('Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)');
    expect(w.choice('tax.profitTaxPeriod', 'YEAR'), isShown);
    expect(w, showsTextContaining('не подає квартальних декларацій'));
  });

  testWidgets('step 5: the category fills the proposed composition of the '
      'statements until another one is chosen (it-diia2-17)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 1,
          'legalForm': 'llc',
          'step': '4',
          'policy': {'inventoryMethod': 'FIFO'},
        },
      })
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
    await w.input('policy.categoryAssetsEur').enterText('100000');
    await w.input('policy.categoryRevenueEur').enterText('500000');
    await w.type('policy.categoryEmployees', '9');
    expect(w, showsTextContaining('Категорія: мікропідприємство'));
    expect(w.choice('policy.reportingFramework', 'MICRO'), isShown);
  });

  // ---- the details, the bank accounts and the kinds of activity ---------

  testWidgets('a wrong IBAN typed in the table of bank accounts is named in '
      'its row at once; the money balance picks the account instead of '
      'typing it again', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    final grid = w.tables.grid;
    expect(grid.tableName, 'bankAccounts');
    await grid.focus();
    await grid.insertRow();
    await grid.typeInto(0, 'IBAN', '26000000012345678901');
    expect(
      grid.cellError(0, 'IBAN'),
      startsWith(
        'Банківські рахунки, рядок 1: «2600 0000 0123 4567 8901» не є номером '
        'IBAN',
      ),
    );
    await w.next();
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    await grid.typeInto(0, 'IBAN', 'UA21 3223 1300 0002 6007 2335 6600 1');
    expect(grid.cellError(0, 'IBAN'), isNull);
    // The hint tells what the server does: a wrong IBAN is not saved.
    expect(app.screen, showsTextContaining('рахунок з неправильним IBAN не'));

    await w.step('balances').tap();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.addBalanceRow('cash');
    // The first row added gets uid 1.
    const row = '1';
    await w.rowChoice(row, 'kind').choose('Банківський рахунок (311 / 312)');
    // With only one bank account, it is the one meant.
    expect(
      w.bankAccountOf(row).value,
      'UA21 3223 1300 0002 6007 2335 6600 1, UAH',
    );
    await w.balanceField('cash', 'amount').enterText('1000');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('1000');
    await w.next();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft['bankAccounts'], [
      {'iban': 'UA213223130000026007233566001', 'kind': 'CURRENT'},
    ]);
    expect(asJsonMap(draft['balances'])['cash'], [
      {'kind': 'BANK', 'bankAccount': 0, 'amount': '1000.00'},
    ]);
  });

  testWidgets('a step opens in its first field: when the wizard opens, after '
      'a click on «Далі» and on a step in the list', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(w.input('requisites.fullName').hasFocus, isTrue);

    await w.step('kind').tap();
    expect(w.stepTitle, 'Крок 1 з 9: Вид суб\'єкта');
    expect(w.input('requisites.fullName').exists, isFalse);
    await w.next();
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(w.input('requisites.fullName').hasFocus, isTrue);
  });

  testWidgets(
    '«Підсумок» opens on «Створити»: Ctrl+Enter from the field of «Залишки» goes there, the next Ctrl+Enter creates, Tab goes to «Назад»',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
        ..onValue('setup.draft.set', {})
        ..onValue('org.create', {
          'org': {'id': orgId},
          'documents': const <Object?>[],
          'warnings': const <Object?>[],
        });
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      await w.type(cashDeskLimitPath, '20000');
      await w.keys.submit();
      expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
      expect(w.createButton.hasFocus, isTrue);
      await w.keys.tab();
      expect(w.backButton.hasFocus, isTrue);
      await w.keys.shiftTab();
      expect(w.createButton.hasFocus, isTrue);
      await w.keys.submit();
      expect(rpc.count('org.create'), 1);
    },
  );

  testWidgets(
    'a click on a tab keeps the keyboard on the step: Ins adds a row to the tab clicked, Tab goes into it',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
      final tables = w.tables;
      await tables.show('activities');
      expect(tables.tabs.hasFocus, isTrue);
      final before = tables.grid.rowCount;
      await w.keys.press(LogicalKeyboardKey.insert);
      expect(tables.grid.rowCount, before + 1);
      expect(tables.grid.hasFocus, isTrue);
    },
  );

  testWidgets(
    'balances: a click on a tab from a field keeps the keyboard on the step: Tab goes into the tab, Ins adds its row',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      await w.type(cashDeskLimitPath, '20000');
      await w.openBalanceTab('equity');
      await w.keys.tab();
      expect(w.addBalanceRowButton('equity').hasFocus, isTrue);
      await w.openBalanceTab('equity');
      await w.keys.press(LogicalKeyboardKey.insert);
      expect(w.rows('equity').rowCount, 1);
      expect(w.rows('equity').focusedRow, 0);
    },
  );

  testWidgets('balances: Ins on the step adds a row to the open tab — from '
      'the tab bar and from «Далі», not only in the rows', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    final cash = w.rows('cash');
    expect(cash.rowCount, 0);
    // The step opens with the focus on its tab bar: Ins adds a row and its
    // first field takes the focus.
    await w.keys.press(LogicalKeyboardKey.insert);
    expect(cash.rowCount, 1);
    expect(cash.focusedRow, 0);

    await w.openBalanceTab('equity');
    await w.nextButton.focus();
    await w.keys.press(LogicalKeyboardKey.insert);
    expect(w.rows('equity').rowCount, 1);
    expect(w.rows('equity').focusedRow, 0);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
  });

  testWidgets('balances: Enter after the amount goes to «Додати рядок», not '
      'to the delete button, so a second Enter adds a row instead of '
      'deleting one; Del on a row asks, «Скасувати» first (w10-e2e №4)', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    final rows = w.rows('equity');
    expect(rows.rowCount, 1);
    final amount = w.balanceField('equity', 'amount');
    await amount.tap();
    await amount.commitText('500000');
    expect(rows.addButton.hasFocus, isTrue);
    await rows.keys.enter();
    expect(rows.rowCount, 2);
    expect(rows.focusedRow, 1);

    // Del on the new row: a question, Enter refuses
    await rows.deleteRow();
    expect(w.screen.confirmDialog.cancelButton.hasFocus, isTrue);
    await w.screen.keys.enter();
    expect(rows.rowCount, 2);
    await rows.deleteRow();
    await w.screen.confirmDialog.confirm();
    expect(rows.rowCount, 1);
    expect(w.balanceField('equity', 'amount').text, contains('500'));
  });

  testWidgets('balances typed on a step survive leaving the wizard (F1) and '
      'coming back: the draft is saved after an edit and when the wizard '
      'is left', (tester) async {
    Object? saved = llcSetupDraft('7');
    final rpc = standardRpc()
      ..on('setup.draft.get', (_) => {'draft': saved})
      ..on('setup.draft.set', (p) {
        saved = p['draft'];
        return {};
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    var w = _wizard(app);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('605000');
    // Presses F1 immediately, before the pause after the edit is over.
    await w.screen.press(LogicalKeyboardKey.f1);
    expect(app.location, isNot('/setup'));
    app.router.go('/setup');
    await tester.pumpAndSettle();
    w = _wizard(app);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.openBalanceTab('equity');
    expect(w.rows('equity').rowCount, 1);
    expect(w.balanceField('equity', 'amount').text, contains('605'));

    // An edit is saved by itself after a pause, without leaving the step.
    final before = rpc.count('setup.draft.set');
    await w.balanceField('equity', 'amount').enterText('700000');
    await tester.pump(SetupWizardPage.autosaveDelay);
    await tester.pumpAndSettle();
    expect(rpc.count('setup.draft.set'), before + 1);
    expect(jsonEncode(saved), contains('700000.00'));
  });

  testWidgets('«Види діяльності»: Ins → F4 → Enter → Tab goes to the next '
      'cell «Основний», not out of the table (w10-e2e №7); F4 on the chosen '
      'КВЕД opens on it and Enter keeps it (№5)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {});
    final handler = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p['type'] != 'kved') return handler(p);
      return page([
        for (final (id, code, name) in [
          ('k1', '01.11', 'Вирощування зернових культур'),
          ('k2', '46.90', 'Неспеціалізована оптова торгівля'),
        ])
          {
            'id': id,
            'code': code,
            'name': name,
            'isGroup': false,
            'parent': null,
            'deletionMark': false,
            'data': <String, Object?>{},
          },
      ]);
    });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.tables.show('activities');
    final grid = w.tables.grid;
    expect(grid.tableName, 'activities');
    await grid.focus();
    await grid.insertRow();
    await grid.openPicker();
    final picker = app.screen.picker;
    await picker.keys.arrowDown();
    await picker.chooseSelected();
    expect(app.screen.dialogCount, 0);
    expect(grid.cell(0, 'Вид діяльності (КВЕД)').text, contains('оптова'));
    expect(grid.hasFocus, isTrue);
    final afterPick = grid.currentCell;
    await grid.keys.shiftTab();
    expect(grid.hasFocus, isTrue);
    expect(grid.currentColumn, startsWith('Вид діяльності'));
    await grid.keys.tab();
    expect(grid.hasFocus, isTrue);
    expect(grid.currentCell, afterPick);
    expect(grid.currentColumn, 'Основний');
    // Space toggles the yes/no cell, as in every table part, also with
    // semantics on.
    final main = grid.cell(0, 'Основний');
    final was = main.isChecked;
    await grid.keys.space();
    expect(grid.cell(0, 'Основний').isChecked, !was);
    await grid.keys.space();
    expect(grid.cell(0, 'Основний').isChecked, was);

    // F4 on «46.90» opens on it, Enter keeps it
    await grid.keys.shiftTab();
    await grid.openPicker();
    expect(rpc.lastParams('catalog.list')['around'], 'k2');
    expect(app.screen.picker.table.selectedIndex, 1);
    await app.screen.picker.chooseSelected();
    expect(grid.cell(0, 'Вид діяльності (КВЕД)').text, contains('оптова'));
    expect(grid.hasFocus, isTrue);
  });

  testWidgets('«Основний» is one per table, as a radio button: Space on it '
      'in a second row takes it from the first (else both rows stay '
      'main, and the server silently keeps the first)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {});
    final handler = rpc.handlerOf('catalog.list')!;
    rpc.on('catalog.list', (p) {
      if (p['type'] != 'kved') return handler(p);
      return page([
        for (final (id, code, name) in [
          ('k1', '62.01', 'Комп\'ютерне програмування'),
          ('k2', '62.02', 'Консультування з питань інформатизації'),
        ])
          {
            'id': id,
            'code': code,
            'name': name,
            'isGroup': false,
            'parent': null,
            'deletionMark': false,
            'data': <String, Object?>{},
          },
      ]);
    });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.tables.show('activities');
    final grid = w.tables.grid;
    await grid.focus();
    for (final row in [0, 1]) {
      await grid.insertRow();
      await grid.openPicker();
      final picker = app.screen.picker;
      if (row == 1) await picker.keys.arrowDown();
      await picker.chooseSelected();
      // The choice moves the cursor on to «Основний» of the row.
      expect(grid.currentColumn, 'Основний');
    }
    // A radio button, not a box: one row of the table has it.
    expect(grid.cell(0, 'Основний').isRadio, isTrue);
    // The second row (62.02): Space marks it as main.
    await grid.keys.space();
    expect(grid.cell(1, 'Основний').isChecked, isTrue);
    expect(grid.cell(0, 'Основний').isChecked, isFalse);
    // The first row (62.01): Space moves the mark there from the second.
    await grid.keys.arrowUp();
    await grid.keys.space();
    expect(grid.cell(0, 'Основний').isChecked, isTrue);
    expect(grid.cell(1, 'Основний').isChecked, isFalse);
  });

  testWidgets('the main КВЕД 31.09 chosen in the table turns «Є виробництво» '
      'on: the choice gives the name, the code comes from the classifier, and '
      'the row shows «31.09 Виробництво інших меблів»', (tester) async {
    Object? saved;
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..on('setup.draft.set', (p) {
        saved = p['draft'];
        return {};
      });
    const furniture = {
      'id': 'k31',
      'code': '31.09',
      'name': 'Виробництво інших меблів',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': <String, Object?>{},
    };
    final handler = rpc.handlerOf('catalog.list')!;
    rpc
      ..on(
        'catalog.list',
        (p) => p['type'] == 'kved' ? page([furniture]) : handler(p),
      )
      ..on('catalog.get', (p) => furniture);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.tables.show('activities');
    final grid = w.tables.grid;
    await grid.focus();
    await grid.insertRow();
    await grid.openPicker();
    await app.screen.picker.chooseSelected();
    await tester.pumpAndSettle();
    expect(
      grid.cell(0, 'Вид діяльності (КВЕД)').text,
      '31.09 Виробництво інших меблів',
    );
    await tester.pump(SetupWizardPage.autosaveDelay);
    await tester.pumpAndSettle();
    final profile = asJsonMap(asJsonMap(saved)['profile']);
    expect(profile['hasProduction'], isTrue);
  });

  // ---- a ФОП too has production and fixed assets --------------------------

  testWidgets('a ФОП of the 3rd group with the main КВЕД 10.71: «Є власне '
      'виробництво» is on by the КВЕД, «Є основні засоби і НМА» is offered — '
      'with the labels of the card; «Залишки» have the tab «ОЗ і НМА» and no '
      'control of 00 (the server closes the difference to 401); org.create '
      'gets the flags of the profile fop3_production (Profile::flags of the '
      'matrix)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': _fopDraft('1')})
      ..onValue('setup.draft.set', {})
      // The rule of the profile closes the difference.
      ..onValue('setup.preview', {
        'org': {'id': orgId},
        'balance': null,
        'balanceClosedTo': '401',
      })
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    const bakery = {
      'id': 'k1071',
      'code': '10.71',
      'name': 'Виробництво хліба та хлібобулочних виробів',
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': <String, Object?>{},
    };
    final handler = rpc.handlerOf('catalog.list')!;
    rpc
      ..on(
        'catalog.list',
        (p) => p['type'] == 'kved' ? page([bakery]) : handler(p),
      )
      ..on('catalog.get', (p) => bakery);
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.tables.show('activities');
    final grid = w.tables.grid;
    await grid.focus();
    await grid.insertRow();
    await grid.openPicker();
    await app.screen.picker.chooseSelected();
    await tester.pumpAndSettle();
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 6: Система оподаткування');
    expect(
      w.fieldNames,
      containsAll([
        'profile.hasProduction',
        'profile.hasFixedAssets',
        'profile.hasEmployees',
      ]),
    );
    expect(w.field('profile.hasProduction').checkbox.isChecked, isTrue);
    expect(w.field('profile.hasFixedAssets').checkbox.isChecked, isFalse);
    // The text comes from the card (meta.catalogTypes `organization`), not from
    // the wizard.
    expect(
      w.field('profile.hasProduction').checkbox.label,
      'Є власне виробництво',
    );
    expect(
      w.field('profile.hasFixedAssets').checkbox.label,
      'Є основні засоби і НМА',
    );
    // «Комісія і переробка» is a flag of the card only
    expect(w.fieldNames, isNot(contains('profile.hasConsignment')));
    await w.toggle('profile.hasFixedAssets');
    await w.toggle('profile.hasEmployees');
    // Normalize after the next change keeps them (no rule of the kind).
    await w.next();
    await w.next();
    expect(w.stepTitle, 'Крок 5 з 6: Залишки');
    expect(w.balanceTabs.labels, contains('ОЗ і НМА'));
    await w.previewed();
    expect(w.balanceControl, isNotShown);
    await w.next();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(draft['kind'], 'FOP');
    expect(draft['profile'], {
      'hasInventory': true,
      'hasProduction': true,
      'hasRetail': false,
      'hasEmployees': true,
      'hasForeignCurrency': false,
      'hasFixedAssets': true,
      'hasTransport': false,
      'hasConsignment': false,
    });
  });

  testWidgets('F4 in «Валюта» of a bank account asks the choice of the card '
      'of a bank account, not of a table «bankAccounts» of the organization '
      '(the server refused it)', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    final grid = w.tables.grid;
    expect(grid.tableName, 'bankAccounts');
    await grid.focus();
    await grid.insertRow();
    await grid.typeInto(0, 'IBAN', 'UA21 3223 1300 0002 6007 2335 6600 1');
    await grid.select(0, 'Валюта');
    await grid.openPicker();
    final choice = asJsonMap(rpc.lastParams('catalog.list')['choice']);
    expect(choice['form'], 'catalog:bank_account');
    expect(choice['field'], 'currency');
    expect(choice.containsKey('table'), isFalse);
    expect(asJsonMap(choice['values'])['iban'], isNotNull);
  });

  testWidgets('an error of org.create on the second bank account opens '
      '«Реквізити» and stands in that row, naming the value', (tester) async {
    const message =
        'Банківські рахунки, рядок 2: «2600 0000 0123 4567 8901» не є номером '
        'IBAN';
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': llcSetupDraft(
          '8',
          requisites: {
            'bankAccounts': [
              {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
              // The server judges what the client let through.
              {'uid': 'b2', 'iban': 'UA903052992990004149123456789'},
            ],
          },
        ),
      })
      ..onValue('setup.draft.set', {})
      ..onError(
        'org.create',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Перевірте заповнення полів',
          data: {
            'messages': [
              {'field': 'draft.bankAccounts[1].iban', 'message': message},
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    await w.create();
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(app.screen, showsText('Реквізити: $message'));
    expect(w.tables.grid.cellError(1, 'IBAN'), message);
    expect(w.tables.grid.cellError(0, 'IBAN'), isNull);
  });

  testWidgets('the kinds of activity of the table go to org.create with the '
      'main one; the status of a single tax payer takes them on the server', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          'version': 2,
          'legalForm': 'fop',
          'step': '5',
          'requisites': {
            'fullName': 'Фізична особа — підприємець Кодова',
            'shortName': 'ФОП Кодова',
            'code': '3111111116',
            'address': 'м. Київ',
            'activities': [
              {
                'kved': 'k2',
                'kved\$': '62.02 Консультування з питань інформатизації',
              },
              {
                'kved': 'k1',
                'kved\$': '62.01 Комп\'ютерне програмування',
                'main': true,
              },
            ],
          },
          'tax': {'taxSystem': 'SINGLE_2'},
          'start': {'date': '2026-02-01'},
        },
      })
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 6 з 6: Підсумок');
    expect(
      app.screen,
      showsTextContaining('62.01 Комп\'ютерне програмування (основний)'),
    );
    await w.step('requisites').tap();
    expect(w.tables.tab('activities'), isShown);
    await w.tables.show('activities');
    expect(w.tables.grid.columnTexts('Вид діяльності (КВЕД)'), [
      '62.02 Консультування з питань інформатизації',
      '62.01 Комп\'ютерне програмування',
    ]);
    await w.step('summary').tap();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    expect(asJsonMap(draft['organization'])['activities'], [
      {'kved': 'k2', 'main': false},
      {'kved': 'k1', 'main': true},
    ]);
    expect(
      asJsonMap(asJsonMap(draft['modules'])['fop']),
      isNot(contains('kveds')),
    );
  });

  // ---- the rows of «Залишки» and «Реквізити» from the keyboard -------

  testWidgets(
    'balances from the keyboard: «Вид» → bank account → amount — the digits typed after a choice stay, and the row keeps them',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {
          'draft': llcSetupDraft(
            '7',
            requisites: {
              'bankAccounts': [
                {'uid': 'b1', 'iban': 'UA213223130000026007233566001'},
                {
                  'uid': 'b2',
                  'iban': 'UA903052990000026009123456789',
                  'currency': 'USD',
                  'currency\$': 'USD Долар США',
                },
              ],
            },
          ),
        })
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      await w.keys.insertRow();
      final cash = w.rows('cash');
      expect(cash.rowCount, 1);
      final kind = w.rowChoice('1', 'kind');
      expect(kind.hasFocus, isTrue);
      await w.keys.openList();
      await w.keys.arrowDown();
      await w.keys.enter();
      expect(kind.value, 'Банківський рахунок (311 / 312)');
      final bank = w.bankAccountOf('1');
      expect(bank.hasFocus, isTrue, reason: 'Enter goes on to the next field');
      await w.keys.openList();
      await w.keys.enter();
      expect(bank.value, startsWith('UA21 3223'));
      final amount = w.balanceField('cash', 'amount');
      expect(amount.hasFocus, isTrue);
      await w.keys.typeText('850000');
      await w.keys.tab();
      expect(amount.text, Fmt.amount('850000'));

      // A foreign account adds «Сума у валюті» before «Сума, грн», and the
      // focus stays in the same field.
      await bank.focus();
      await w.keys.openList();
      await w.keys.arrowDown();
      await w.keys.enter();
      expect(bank.value, startsWith('UA90 3052'));
      final cur = w.balanceField('cash', 'amountCur');
      expect(cur.hasFocus, isTrue);
      await w.keys.typeText('20000');
      await w.keys.tab();
      expect(cur.text, Fmt.amount('20000'));
      expect(w.balanceField('cash', 'amount').hasFocus, isTrue);
      await w.keys.typeText('836000');
      await w.keys.tab();
      await w.next();
      final draft = asJsonMap(rpc.lastParams('setup.draft.set')['draft']);
      expect(asJsonMap(draft['balances'])['cash'], [
        {
          'uid': '1',
          'kind': 'BANK',
          'account': 'b2',
          'amount': '836000.00',
          'amountCur': '20000.00',
        },
      ]);
    },
  );

  testWidgets(
    'balances: Ctrl+PgDn from a field of «Гроші» takes the keyboard into «Покупці» — Ins adds a row there, and Tab from the strip goes into the tab, not to «Назад»',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      await w.keys.insertRow();
      expect(w.rows('cash').rowCount, 1);
      expect(w.rows('cash').focusedRow, 0);
      await w.keys.nextTab();
      await w.keys.insertRow();
      expect(w.rows('customers').rowCount, 1, reason: 'the row of «Покупці»');
      expect(w.rows('customers').focusedRow, 0);
      await w.keys.typeText('Northwind Apps LLC');
      expect(
        w.balanceField('customers', 'counterparty').text,
        'Northwind Apps LLC',
      );

      await w.keys.nextTab();
      await w.keys.shiftTab();
      await w.keys.tab();
      expect(w.backButton.hasFocus, isFalse);
      expect(w.addBalanceRowButton('suppliers').hasFocus, isTrue);
    },
  );

  testWidgets(
    '«Особливі умови з» of a resident that passed to the special conditions later goes to org.create',
    (tester) async {
      final rpc = standardRpc()
        ..onValue('setup.draft.get', {'draft': llcSetupDraft('2')})
        ..onValue('setup.draft.set', {});
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
      await w.toggle('tax.diiaCityResident');
      await w.type('tax.diiaCityStatusDate', '10.05.2023');
      expect(w.input('tax.diiaCitySpecialFrom').exists, isFalse);
      await w
          .choice('tax.diiaCityProfitRegime', 'GENERAL')
          .choose(
            'Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)',
          );
      await w.type('tax.diiaCitySpecialFrom', '01.01.2025');
      await w.step('summary').tap();
      expect(
        w.summary.value('Дія Сіті'),
        'резидент з 10.05.2023, податок на виведений капітал з 01.01.2025',
      );
      final saved = asJsonMap(rpc.lastParams('setup.draft.set')['draft']);
      expect(asJsonMap(saved['tax'])['diiaCitySpecialFrom'], '2025-01-01');
      final draft = SetupDraft(setupPartsOf(ActiveModules(clientModules)))
        ..data.addAll(saved)
        // The tax system offers the status as the server says
        // (`setup.taxOption.list`).
        ..taxOptions = SetupTaxOptions.fromJson(
          OrgKind.legal,
          setupTaxOptions(false),
        );
      expect(
        asJsonMap(
          setupRequest(tables: _tables, draft)['diiaCity'],
        )['specialFrom'],
        '2025-01-01',
      );
    },
  );

  // «Особливі умови з» before the quarter after the entry (пп. 141.10.2 ПКУ)
  // was refused only by org.create on the last step; the wizard checks it under
  // the field and on «Далі».
  testWidgets('«Особливі умови з» is checked on the step, under the field', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('2')})
      ..onValue('setup.draft.set', {});
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    await w.toggle('tax.diiaCityResident');
    await w.type('tax.diiaCityStatusDate', '05.03.2025');
    await w
        .choice('tax.diiaCityProfitRegime', 'GENERAL')
        .choose('Особливі умови: податок на виведений капітал (п. 141.10 ПКУ)');
    await w.type('tax.diiaCitySpecialFrom', '01.03.2025');
    const early =
        'Не раніше 01.04.2025: першого числа кварталу після внесення до '
        'реєстру (пп. 141.10.2 ПКУ)';
    expect(w.field('tax.diiaCitySpecialFrom').errorText, early);
    await w.next();
    expect(w.stepTitle, 'Крок 3 з 9: Система оподаткування');
    expect(w, showsTextContaining('Особливі умови з: $early'));
    await w.type('tax.diiaCitySpecialFrom', '15.04.2025');
    expect(
      w.field('tax.diiaCitySpecialFrom').errorText,
      'Лише з 1 січня, 1 квітня, 1 липня або 1 жовтня (пп. 141.10.2 ПКУ)',
    );
    await w.type('tax.diiaCitySpecialFrom', '01.04.2025');
    expect(w.field('tax.diiaCitySpecialFrom').errorText, isNull);
    // The note of the step carries no developer markers.
    expect(w, hidesTextContaining('(перевірити)'));
    await w.next();
    expect(w.stepTitle, 'Крок 4 з 9: ПДВ');
  });

  // The column «Банк» of the table stayed empty while the card of the account,
  // saved, had the bank by the МФО of the IBAN.
  testWidgets('the bank of a typed IBAN shows in the table of bank accounts', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('1')})
      ..onValue('setup.draft.set', {})
      ..on(
        'org.requisites.validate',
        (p) => {
          'warnings': <Object>[],
          if ('${p['iban']}'.substring(4, 10) == '322313')
            'bank': 'АТ «Укрексімбанк»',
        },
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    final grid = w.tables.grid;
    await grid.focus();
    await grid.insertRow();
    await grid.typeInto(0, 'IBAN', 'UA21 3223 1300 0002 6007 2335 6600 1');
    expect(grid.cell(0, 'Банк').text, 'АТ «Укрексімбанк»');
    expect(rpc.lastParams('org.requisites.validate'), {
      'iban': 'UA213223130000026007233566001',
    });
  });

  // ---- a balance in a currency without a rate ----------------------------

  // The control of 00 is the balance of what the server would post
  // (`setup.preview`), and a 0 typed into «ПДВ з авансу (643)» is sent to it as
  // typed. Without the 0 the server would post Дт 643 Кт 00 3 000,00, and a
  // control computed by the client would leave out the 643 of the payer's
  // advance (12 000,00).
  testWidgets('a 0 typed into «ПДВ з авансу (643)» goes to setup.preview as '
      'typed; the control of 00 shows the server\'s balance with the VAT of '
      'the payer\'s advance', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'vat': {
            'vatPayer': true,
            'ipn': '345543226543',
            'registrationDate': '2020-01-01',
          },
          'balances': {
            'cash': [
              {'uid': '1', 'kind': 'CASH', 'amount': '78000.00'},
            ],
            'customers': [
              {
                'uid': '2',
                'counterparty': 'ТОВ «Фінтех Солюшнз»',
                'advance': '72000.00',
              },
              {
                'uid': '3',
                'counterparty': 'Петренко Олена Іванівна',
                'advance': '18000.00',
              },
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {})
      // The server posts 643 12 000,00 for the payer's advance of 72 000,00.
      // For the advance of Петренко it also posts 643 3 000,00 without the 0,
      // and none with it.
      ..on('setup.preview', (p) {
        final customers = asJsonList(
          asJsonMap(asJsonMap(p['draft'])['balances'])['customers'],
        );
        final zero = asJsonMap(customers[1])['advanceVat'] == '0.00';
        return setupAnswer(
          entries: [
            ['00', '681', '72000.00', 'ТОВ «Фінтех Солюшнз»'],
            ['643', '00', '12000.00', 'ТОВ «Фінтех Солюшнз»'],
            ['00', '681', '18000.00', 'Петренко Олена Іванівна'],
            if (!zero) ['643', '00', '3000.00', 'Петренко Олена Іванівна'],
            ['301', '00', '78000.00'],
          ],
          dr: zero ? '90000.00' : '93000.00',
          cr: '90000.00',
          difference: zero ? '0.00' : '3000.00',
          warnings: [
            if (!zero)
              (
                'draft.balances',
                'Залишки не збалансовані: дебет більше на 3 000,00. '
                    'Перевірте капітал (40, 44)',
              ),
          ],
          derived: [
            (
              'draft.balances.customers[0].advanceVat',
              '12000.00',
              '20/120 від авансу (ПКУ п. 187.1, 193.1)',
            ),
            if (!zero)
              (
                'draft.balances.customers[1].advanceVat',
                '3000.00',
                '20/120 від авансу (ПКУ п. 187.1, 193.1)',
              ),
          ],
        );
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.previewed();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    // The server's numbers: Кт 00 = 301 78 000 + 643 12 000 + 643 3 000.
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('93000')}');
    expect(w.balanceFigure('state'), startsWith('Залишки не збалансовані'));

    await w.openBalanceTab('customers');
    // The VAT the server took for the blank fields is shown as their hint.
    expect(
      app.screen,
      showsTextContaining('${Fmt.amount('12000')} — 20/120 від авансу'),
    );
    await w.rowField('customers', 1, 'advanceVat').enterText('0');
    await w.previewed();
    final sent = asJsonList(
      asJsonMap(
        asJsonMap(rpc.lastParams('setup.preview')['draft'])['balances'],
      )['customers'],
    );
    // A typed 0 is sent as typed; the blank field of the payer is not sent.
    expect(asJsonMap(sent[1])['advanceVat'], '0.00');
    expect(asJsonMap(sent[0]).containsKey('advanceVat'), isFalse);
    expect(w.balanceFigure('debit'), 'Дт 00: ${Fmt.amount('90000')}');
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('90000')}');
    expect(w.balanceFigure('state'), 'збалансовано');
  });

  // The errors stand under every tab of «Залишки»: the line of a row of «Гроші»
  // read on another tab opens «Гроші» with the cursor in the amount, and a
  // typed 0 (no balance) is sent as typed.
  testWidgets('balances: the line of an error opens the tab and the field of '
      'its row, with a click and from the keyboard; a 0 is accepted', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'balances': {
            'cash': [
              {'uid': '1', 'kind': 'CASH', 'amount': ''},
              {'uid': '2', 'kind': 'BANK', 'account': 'b1', 'amount': ''},
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {})
      ..on('setup.preview', (p) {
        final cash = asJsonList(
          asJsonMap(asJsonMap(p['draft'])['balances'])['cash'],
        );
        if (asJsonMap(cash[1])['amount'] != null) return setupAnswer();
        throw const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки в даних майстра',
          data: {
            'messages': [
              {
                'field': 'draft.balances.cash[1].amount',
                'message':
                    'Гроші, рядок 2: вкажіть суму або 0, якщо залишку немає',
              },
            ],
          },
        );
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.previewed();
    await w.openBalanceTab('taxes');
    // The row is named once.
    expect(w.messages('setup-balance-errors'), [
      'Помилки в даних майстра',
      'Залишки, Гроші, рядок 2: вкажіть суму або 0, якщо залишку немає',
    ]);

    await w.errorLink(1).tap();
    expect(w.balanceTabs.selectedLabel, 'Гроші');
    expect(w.rowField('cash', 1, 'amount').hasFocus, isTrue);

    await w.openBalanceTab('taxes');
    await w.errorLink(1).focus();
    await w.keys.enter();
    expect(w.balanceTabs.selectedLabel, 'Гроші');
    expect(w.rowField('cash', 1, 'amount').hasFocus, isTrue);

    await w.rowField('cash', 1, 'amount').enterText('0');
    await w.previewed();
    final sent = asJsonList(
      asJsonMap(
        asJsonMap(rpc.lastParams('setup.preview')['draft'])['balances'],
      )['cash'],
    );
    expect(asJsonMap(sent[1])['amount'], '0.00');
    expect(w.hasId('status:setup-balance-errors'), isFalse);
    expect(w.balanceFigure('state'), 'збалансовано');
    await w.next();
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    expect(app.screen, showsText('Залишків не введено.'));
  });

  // A server rejection on «Далі» of «Залишки» may name a field of another step:
  // the wizard goes there, with the error under the field, and does not skip
  // past it to the next step.
  testWidgets('a refusal of setup.preview for a field of another step: «Далі» '
      'of «Залишки» leads to that step with the error, not past it', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {'draft': llcSetupDraft('7')})
      ..onValue('setup.draft.set', {})
      ..onError(
        'setup.preview',
        const RpcException(
          code: RpcErrorCode.validation,
          message: 'Помилки в даних майстра',
          data: {
            'messages': [
              {
                'field': 'draft.organization.edrpou',
                'message': 'Такий код уже є в базі',
              },
            ],
          },
        ),
      );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.previewed();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.next();
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    expect(
      app.screen,
      showsTextContaining('Такий код уже є в базі', times: null),
    );
    expect(rpc.count('org.create'), 0);
  });

  // The numbers of an older draft are never shown as current: «рахується…» and
  // «—» stay until the response for the draft as it is now arrives; a server
  // that does not respond is reported, not waited for forever.
  testWidgets('the control of 00 shows «рахується…» and «—» until the answer '
      'for the draft as it is now; a server without an answer is said', (
    tester,
  ) async {
    final never = Completer<Object?>();
    var hang = false;
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'balances': {
            'cash': [
              {'uid': '1', 'kind': 'CASH', 'amount': '5000.00'},
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {})
      ..on('setup.preview', (p) {
        if (hang) return never.future;
        final cash = asJsonList(
          asJsonMap(asJsonMap(p['draft'])['balances'])['cash'],
        );
        final amount = asJsonMap(cash.first)['amount'];
        return setupAnswer(
          entries: [
            ['301', '00', '$amount'],
            ['00', '401', '$amount'],
          ],
          dr: '$amount',
        );
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.previewed();
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('5000')}');

    // Typed, not answered yet: no number of the older draft.
    await w.rowField('cash', 0, 'amount').enterText('7000');
    expect(w.balanceFigure('state'), 'рахується…');
    expect(w.balanceFigure('credit'), 'Кт 00: —');
    await w.previewed();
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('7000')}');
    expect(w.balanceFigure('state'), 'збалансовано');

    // The server does not respond: after the time-out this is reported, with
    // «Перерахувати».
    hang = true;
    await w.rowField('cash', 0, 'amount').enterText('8000');
    await w.previewed();
    expect(w.balanceFigure('state'), 'рахується…');
    await tester.pump(SetupWizardPage.previewTimeout);
    await w.settle();
    expect(w.balanceFigure('state'), 'не пораховано');
    expect(w.balanceFigure('credit'), 'Кт 00: —');
    expect(
      app.screen,
      showsTextContaining('Сервер не відповів за 30 с', times: null),
    );
    hang = false;
    await w.button(const Key('setup-preview-retry')).tap();
    await w.previewed();
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('8000')}');
  });

  // The help, «Обмеження» of 02-main (main-wizard-preview): the trial creation
  // is as heavy as the creation, so it is requested shortly after the last
  // edit, not on each letter.
  testWidgets('quick edits one after another ask setup.preview once, '
      'a moment after the last of them', (tester) async {
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft('7'),
          'balances': {
            'cash': [
              {'uid': '1', 'kind': 'CASH', 'amount': '5000.00'},
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {})
      ..on('setup.preview', (p) {
        final cash = asJsonList(
          asJsonMap(asJsonMap(p['draft'])['balances'])['cash'],
        );
        final amount = asJsonMap(cash.first)['amount'];
        return setupAnswer(
          entries: [
            ['301', '00', '$amount'],
            ['00', '401', '$amount'],
          ],
          dr: '$amount',
        );
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    await w.rowField('cash', 0, 'amount').enterText('7');
    await w.previewed();
    final before = rpc.count('setup.preview');

    // Types three more digits, each a quarter of the delay after the previous
    // one.
    final gap = SetupWizardPage.previewDelay ~/ 4;
    for (final digit in ['0', '0', '0']) {
      await w.keys.typeAtCaret(digit, settle: false);
      await tester.pump(gap);
    }
    expect(rpc.count('setup.preview'), before);
    await w.previewed();
    expect(rpc.count('setup.preview'), before + 1);
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('7000')}');
  });

  // The hryvnia amount of a foreign currency comes from the server, at the NBU
  // rate on the date of the balances; otherwise the rejection of the field is
  // under the row, with «Встановити курс НБУ…» right there.
  testWidgets('a balance on a dollar account without the amount in hryvnias '
      'and without the NBU rate: the refusal of the server under the row at '
      'once, «Встановити курс НБУ…» sets the rate right there and the server '
      'counts the row at it', (tester) async {
    String? rate;
    final rpc = standardRpc()
      ..onValue('setup.draft.get', {
        'draft': {
          ...llcSetupDraft(
            '7',
            requisites: {
              'bankAccounts': [
                {
                  'uid': 'b2',
                  'iban': 'UA903052990000026009123456789',
                  'currency': 'USD',
                  'currency\$': 'USD Долар США',
                },
              ],
            },
          ),
          'balances': {
            'cash': [
              {
                'uid': '1',
                'kind': 'BANK',
                'account': 'b2',
                'amountCur': '1000.00',
              },
            ],
            'equity': [
              {'uid': '2', 'account': '401', 'amount': '41600.00'},
            ],
          },
        },
      })
      ..onValue('setup.draft.set', {})
      // The server: without a rate, it rejects the field; with a rate, it gives
      // the hryvnias at it.
      ..on('setup.preview', (p) {
        if (rate == null) {
          throw const RpcException(
            code: RpcErrorCode.validation,
            message: 'Помилки в даних майстра',
            data: {
              'messages': [
                {
                  'field': 'draft.balances.cash[0].amount',
                  'message': 'Курс валюти USD на 31.01.2026 не встановлено',
                },
              ],
            },
          );
        }
        return setupAnswer(
          entries: [
            ['312', '00', '41600.00'],
            ['00', '401', '41600.00'],
          ],
          dr: '41600.00',
          derived: [
            (
              'draft.balances.cash[0].amount',
              '41600.00',
              'за курсом НБУ 41,6000 грн за 1 USD на 31.01.2026',
            ),
          ],
        );
      })
      ..on('rates.set', (p) {
        rate = '${p['rate']}';
        return null;
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = _wizard(app);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.previewed();
    final banner = w.first(NoticeBannerHarness.kind);
    expect(banner.tone, StatusTone.warning);
    expect(
      banner.message,
      startsWith(
        'Курс валюти USD на 31.01.2026 не встановлено: суму в '
        'гривні не пораховано',
      ),
    );
    expect(
      w.balanceFigure('state'),
      'не пораховано: виправте рядки, названі нижче',
    );

    await w.button(const Key('setup-cash-set-rate-0')).tap();
    final dialog = app.screen.first(FormDialogHarness.kind);
    expect(dialog.title, 'Курс НБУ USD на 31.01.2026');
    // Enter in the dialog's only field saves it (EnterSubmits).
    await dialog.form.field('rate').commitText('41,6');
    expect(app.screen.has(FormDialogHarness.kind), isFalse);
    expect(rpc.lastParams('rates.set'), {
      'currency': 'USD',
      'date': '2026-01-31',
      // The rate as the field of a rate writes it (4 digits).
      'rate': '41.6000',
    });
    await w.previewed();
    expect(w.has(NoticeBannerHarness.kind), isFalse);
    expect(
      w,
      showsText(
        'Сума в гривні за курсом НБУ 41,6000 грн за 1 USD на 31.01.2026: '
        '${Fmt.amount('41600')} грн',
      ),
    );
    expect(w.balanceFigure('credit'), 'Кт 00: ${Fmt.amount('41600')}');
    expect(w.balanceFigure('state'), 'збалансовано');
  });

  // ---- what to set up for «Дія Сіті» -------------------------------------

  testWidgets('a resident of «Дія Сіті» created: the result says what to set '
      'up for it and «Відкрити» leads there; a non-resident has no such '
      'hint', (tester) async {
    JsonMap draftOf({required bool resident}) => {
      ...llcSetupDraft('8'),
      'tax': {
        'taxSystem': 'GENERAL',
        'profitTaxPeriod': 'QUARTER',
        'diiaCityResident': resident,
        'diiaCityStatusDate': '2025-03-14',
        'diiaCityProfitRegime': 'GENERAL',
      },
    };
    for (final resident in [true, false]) {
      final rpc = standardRpc()
        ..onValue('meta.infoRegisters', diiaInfoRegisters)
        ..onValue('setup.draft.get', {'draft': draftOf(resident: resident)})
        ..onValue('setup.draft.set', {})
        ..onValue('org.create', {
          'org': {'id': orgId},
          'documents': <Object?>[],
          'warnings': <Object?>[],
          'created': [
            {'type': 'organization', 'id': orgId, 'name': 'ТОВ «Рахунки»'},
          ],
        });
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
      await w.create();
      final next = 'status:setup-result-next.diia-city';
      if (!resident) {
        expect(w.resultDialog.hasId(next), isFalse);
        continue;
      }
      final text = w.resultDialog.semanticsTextOf(next);
      expect(text, startsWith('Що налаштувати для Дія Сіті'));
      expect(text, contains('Гіг-спеціалісти'));
      expect(text, contains('Гіг-контракти'));
      expect(text, contains('ФОП-підрядники'));
      expect(text, contains('п. 177.8 ПКУ'));
      await app.screen.button(const Key('setup-next-gig-specialists')).tap();
      expect(app.location, '/catalogs/employee');
    }
  });

  // ---- the step «Облікова політика» from the metadata ----------------------

  group('the step «Облікова політика» from `meta.policyOptions` (A6b)', () {
    /// A ТОВ on the step «Облікова політика» with [profile] and the
    /// indicators of the category [category] (assets, revenue in euro,
    /// employees).
    JsonMap draftAt(
      String step, {
      JsonMap profile = const {'hasEmployees': true, 'hasFixedAssets': true},
      (String, String, String)? category,
      JsonMap policy = const {},
    }) => {
      ...llcSetupDraft(step),
      'profile': profile,
      'policy': {
        if (category case (final a, final r, final e)) ...{
          'categoryAssetsEur': a,
          'categoryRevenueEur': r,
          'categoryEmployees': e,
        },
        ...policy,
      },
    };

    FakeRpc rpcOf(JsonMap draft) => standardRpc()
      ..onValue('meta.policyOptions', setupPolicyOptions)
      ..onValue('setup.draft.get', {'draft': draft})
      ..onValue('setup.draft.set', {})
      ..onValue('org.create', {
        'org': {'id': orgId},
        'documents': const <Object?>[],
        'warnings': const <Object?>[],
      });

    testWidgets('an LLC that is not micro, with employees: the options with '
        '`setup` from the metadata, the vacation reserve and the method of '
        'the reserve for doubtful debts among them; not those of the tax '
        'step, not those without `setup`', (tester) async {
      final app = await pumpApp(
        tester,
        rpcOf(draftAt('4', category: ('5000000', '9000000', '60'))),
        location: '/setup',
      );
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
      expect(
        w.fieldNames,
        containsAllInOrder([
          'policy.inventoryMethod',
          'policy.costs.scheme',
          'policy.assets.assetThreshold',
          'policy.assets.mnmaMethod',
          'policy.payroll.vacationReserve',
          'policy.closing.doubtfulDebts.method',
          'policy.closing.doubtfulDebts.period',
          'policy.categoryAssetsEur',
        ]),
      );
      for (final hidden in [
        'policy.closing.profitTaxPeriod',
        'policy.closing.applyTaxDifferences',
        'policy.payroll.nightPercent',
        'policy.allowNegativeStock',
      ]) {
        expect(w.fieldNames, isNot(contains(hidden)), reason: hidden);
      }
      expect(
        w.policyOption('payroll.vacationReserve').checkbox.label,
        'Забезпечення виплат відпусток (471)',
      );
      expect(
        w.policyOption('closing.doubtfulDebts.method').label,
        'Резерв сумнівних боргів: метод',
      );
      // The metadata defaults and the cost accounts of a new organization.
      expect(w.policyOption('inventoryMethod').text, 'ФІФО');
      expect(w.policyOption('costs.scheme').text, 'Класи 8 і 9');
      expect(w.policyOption('assets.assetThreshold').text, '20\u00a0000,00');
      // The typical value of an employer that is not a micro-enterprise: the
      // reserve on; `visibleWhen` of a section: the percent follows the
      // reserve.
      expect(
        w.policyOption('payroll.vacationReserve').checkbox.isChecked,
        isTrue,
      );
      expect(w.fieldNames, contains('policy.payroll.vacationReservePercent'));
      await w.toggle('policy.payroll.vacationReserve');
      expect(
        w.fieldNames,
        isNot(contains('policy.payroll.vacationReservePercent')),
      );
      // The table of age groups is filled after the creation.
      await w
          .policyOption('closing.doubtfulDebts.method')
          .choose('За коефіцієнтом сумнівності');
      expect(
        w,
        showsTextContaining(
          '«Групи заборгованості за строками непогашення» '
          'заповніть після створення організації',
        ),
      );
    });

    testWidgets('a micro-enterprise is not asked the vacation reserve '
        '(НП(С)БО 25 розд. I п. 7); no employees — no salary options, no fixed '
        'assets — none of «Необоротні активи»', (tester) async {
      var app = await pumpApp(
        tester,
        rpcOf(draftAt('4', category: ('100000', '200000', '5'))),
        location: '/setup',
      );
      var w = _wizard(app);
      expect(w, showsTextContaining('Категорія: мікропідприємство'));
      expect(w.fieldNames, isNot(contains('policy.payroll.vacationReserve')));
      expect(w.fieldNames, contains('policy.closing.doubtfulDebts.method'));

      app = await pumpApp(
        tester,
        rpcOf(draftAt('4', profile: const {})),
        location: '/setup',
        // Every field of the step is in sight.
        window: const Size(1600, 1400),
      );
      w = _wizard(app);
      expect(
        w.fieldNames.where(
          (n) =>
              n.startsWith('policy.payroll.') || n.startsWith('policy.assets.'),
        ),
        isEmpty,
      );
      // The profile flag on the step brings them back.
      await w.toggle('profile.hasEmployees');
      expect(w.fieldNames, contains('policy.payroll.vacationReserve'));
    });

    testWidgets('an employer that is not a micro-enterprise does not pass '
        '«Облікова політика» with the vacation reserve off or without its '
        'percent (НП(С)БО 25 розд. I п. 7, НП(С)БО 11 п. 13)', (tester) async {
      final app = await pumpApp(
        tester,
        rpcOf(draftAt('4', category: ('5000000', '9000000', '60'))),
        location: '/setup',
      );
      final w = _wizard(app);
      await w.next();
      expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
      expect(
        w,
        showsTextContaining('Вкажіть відсоток забезпечення виплат відпусток'),
      );
      await w.toggle('policy.payroll.vacationReserve');
      await w.next();
      expect(w.stepTitle, 'Крок 5 з 9: Облікова політика');
      expect(
        w,
        showsTextContaining('Забезпечення виплат відпусток (471) обов\'язкове'),
      );
      await w.toggle('policy.payroll.vacationReserve');
      await w.type('policy.payroll.vacationReservePercent', '8,5');
      await w.next();
      expect(w.stepTitle, 'Крок 6 з 9: План рахунків');
    });

    testWidgets('an entrepreneur has no step «Облікова політика»', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        rpcOf({...draftAt('1'), 'legalForm': 'fop'}),
        location: '/setup',
      );
      final w = _wizard(app);
      expect(w.stepNames, isNot(contains('policy')));
      expect(w.stepNames, isNot(contains('chart')));
    });

    testWidgets('the vacation reserve switched on: «Капітал і інше» of '
        '«Залишки» offers the credit balance of 471', (tester) async {
      final rpc = rpcOf(
        draftAt(
          '7',
          policy: const {
            'payroll': {'vacationReserve': true},
          },
        ),
      );
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      expect(w.stepTitle, 'Крок 8 з 9: Залишки');
      await w.openBalanceTab('equity');
      final rows = w.rows('equity');
      expect(rows.rowCount, 1);
      expect(rows.dropdown(0, 0).text, '471 Забезпечення виплат відпусток');
      expect(rows.dropdown(0, 1).text, 'Кредит (капітал, прибуток)');
    });

    testWidgets('org.create gets the options of the step in the policy record: '
        'a flat option at the top, a module option in its section, a group '
        'option in its group, the profit tax of the tax step beside it', (
      tester,
    ) async {
      final rpc = rpcOf(
        draftAt(
          '4',
          category: ('5000000', '9000000', '60'),
          policy: const {
            'payroll': {'nightPercent': '30'},
          },
        ),
      );
      final app = await pumpApp(tester, rpc, location: '/setup');
      final w = _wizard(app);
      await w.type('policy.payroll.vacationReservePercent', '8,5');
      await w
          .policyOption('closing.doubtfulDebts.method')
          .choose('За абсолютною сумою');
      // «План рахунків», «Дата початку обліку», «Залишки», «Підсумок»
      for (var i = 0; i < 4; i++) {
        await w.next();
      }
      expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
      await w.create();
      final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
      final policy = asJsonMap(draft['policy']);
      expect(policy['inventoryMethod'], 'FIFO');
      expect(policy['costs'], {'scheme': 'CLASS8_AND_9'});
      expect(policy['assets'], {
        'assetThreshold': '20000.00',
        'mnmaMethod': '100',
      });
      // An option the step does not ask about is not sent.
      expect(policy['payroll'], {
        'vacationReserve': true,
        'vacationReservePercent': '8.5',
      });
      expect(policy['closing'], {
        'doubtfulDebts': {'method': 'ABSOLUTE', 'period': 'YEAR'},
        'profitTaxPeriod': 'QUARTER',
        'applyTaxDifferences': false,
      });
      expect(policy.containsKey('categoryAssetsEur'), isFalse);
    });
  });
}

/// A draft of a ФОП at step [step] with his requisites, the system of the 3rd
/// group without VAT, a start in January 2026 and the typical flags of a ФОП
/// profile (`setup.profileDefault.get`), as a new draft saves them.
JsonMap _fopDraft(String step) => {
  'version': 2,
  'legalForm': 'fop',
  'step': step,
  'requisites': {
    'fullName': 'Фізична особа — підприємець Пекаренко Олег Петрович',
    'shortName': 'ФОП Пекаренко',
    'code': '3111111116',
    'address': 'м. Київ, вул. Прикладна, 7',
  },
  'tax': {'taxSystem': 'SINGLE_3', 'singleTaxRate': 'WITHOUT_VAT'},
  'start': {'date': '2026-01-01'},
  'profile': setupDefaults({'kind': 'FOP'})['profile'],
};

/// The chart accounts that the «Обороти з 1 січня» tab chooses from.
const _incomeAccounts = [
  {
    'code': '703',
    'name': 'Дохід від реалізації робіт і послуг',
    'kind': 'P',
    'parentCode': '70',
    'subconto': <String>[],
  },
  {
    'code': '903',
    'name': 'Собівартість реалізованих робіт і послуг',
    'kind': 'A',
    'parentCode': '90',
    'subconto': <String>[],
  },
];
