// Checks the «Залишки» rows and the requisites of the wizard: the currency and
// the country are chosen from their catalogs and are empty if not chosen; a row
// error after «Створити» opens its tab and field and names the counterparty;
// the columns of the rows stay aligned; the control of 00 names the fixed
// assets the wizard does not take; the name and the РНОКПП of one person follow
// each other.
import 'dart:ui' show Size;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart' show DsSize;
import 'package:oblik/core/json.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/app_fonts.dart';
import '../../../support/test_app.dart';
import 'setup_wizard_fixtures.dart';
import 'setup_wizard_page_harness.dart';

JsonMap _item(String id, String code, String name, [JsonMap data = const {}]) =>
    {
      'id': id,
      'code': code,
      'name': name,
      'isGroup': false,
      'parent': null,
      'deletionMark': false,
      'data': data,
    };

/// The catalogs `country` and `currency` as the server has them: shown by
/// «{code} {name}», a country found also by its numeric code.
final _countries = [
  _item('c-pl', 'PL', 'Польща', {'numeric': '616'}),
  _item('c-ua', 'UA', 'Україна', {'numeric': '804'}),
  _item('c-us', 'US', 'Сполучені Штати Америки', {'numeric': '840'}),
];
final _currencies = [
  _item('k-eur', 'EUR', 'Євро'),
  _item('k-uah', 'UAH', 'Гривня'),
  _item('k-usd', 'USD', 'Долар США'),
];

JsonMap _type(String code, String label) => {
  'code': code,
  'label': label,
  'labelPlural': label,
  'creatable': false,
  'presentation': '{code} {name}',
  'searchBy': ['code', 'name', if (code == 'country') 'numeric'],
  'fields': const <Object?>[],
};

FakeRpc _rpc(JsonMap draft) {
  final rpc = standardRpc()
    ..onValue('setup.draft.get', {'draft': draft})
    ..onValue('setup.draft.set', <String, Object?>{})
    ..onValue('meta.catalogTypes', [
      ...catalogTypes,
      _type('country', 'Країна світу (ПК КС)'),
      _type('currency', 'Валюта'),
    ]);
  final list = rpc.handlerOf('catalog.list')!;
  rpc
    ..on('catalog.list', (p) {
      final source = switch (p['type']) {
        'country' => _countries,
        'currency' => _currencies,
        _ => null,
      };
      if (source == null) return list(p);
      final search = (p['search'] as String?)?.toLowerCase() ?? '';
      return page([
        for (final c in source)
          if ('${c['code']} ${c['name']} ${asJsonMap(c['data'])['numeric'] ?? ''}'
              .toLowerCase()
              .contains(search))
            c,
      ]);
    })
    ..on(
      'catalog.get',
      (p) =>
          [..._countries, ..._currencies].firstWhere((c) => c['id'] == p['id']),
    );
  return rpc;
}

/// A VAT-paying ТОВ at «Залишки» (step 8), starting in October 2026.
JsonMap _draft({
  String step = '7',
  JsonMap balances = const {},
  JsonMap profile = const {},
}) => {
  'version': 2,
  'legalForm': 'llc',
  'step': step,
  'requisites': {
    'fullName': 'Товариство «Зерно»',
    'shortName': 'ТОВ «Зерно»',
    'code': '34554325',
    'address': 'м. Київ',
    'directorName': 'Олена ТЕСТОВА',
    'accountantName': 'Оксана СИДОРЕНКО',
  },
  'tax': {'taxSystem': 'GENERAL', 'profitTaxPeriod': 'QUARTER'},
  'vat': {
    'vatPayer': true,
    'ipn': '345543226543',
    'registrationDate': '2020-01-01',
  },
  'policy': {'inventoryMethod': 'FIFO', 'assetThreshold': '20000.00'},
  'profile': profile,
  'start': {'date': '2026-10-01', 'setLockDate': false},
  'balances': balances,
};

void main() {
  // The rows are laid out by the measured labels: in the program's fonts.
  setUpAll(loadAppFonts);

  testWidgets('«Валюта» and «Країна» of a row are '
      'chosen from their catalogs — empty ones are empty, «840» finds the US, '
      'the codes go to org.create', (tester) async {
    final rpc = _rpc(_draft())
      ..onValue('org.create', {
        'org': {'id': orgId},
      });
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    await w
        .rowField('customers', 0, 'counterparty')
        .enterText('Northwind Software Inc.');

    // No grey sample in an empty field: the hryvnia and Ukraine.
    final currency = w.rowField('customers', 0, 'currency');
    final country = w.rowField('customers', 0, 'country');
    expect(currency.text, isEmpty);
    expect(currency.hintText, isNull);
    expect(country.text, isEmpty);
    expect(country.hintText, isNull);
    expect(country.label, 'Країна');
    expect(w.hasRowField('customers', 0, 'amountCur'), isFalse);

    // The currency by its code, the country by its numeric code.
    await currency.focus();
    await w.keys.typeText('usd');
    await w.awaitRefSuggest();
    expect(w.refSuggest().rows, ['USD Долар США']);
    await w.keys.enter();
    expect(currency.text, 'USD Долар США');
    final amountCur = w.rowField('customers', 0, 'amountCur');
    expect(amountCur.hasFocus, isTrue);
    await amountCur.commitText('15000');
    expect(country.hasFocus, isTrue);
    // A text that is not in the catalog (an amount typed into the wrong field)
    // gives no value, and the list says so.
    await w.keys.typeText('15000');
    await w.awaitRefSuggest();
    expect(w.refSuggest().rows, isEmpty);
    await w.keys.escape();
    expect(country.text, isEmpty);
    await w.keys.typeText('840');
    await w.awaitRefSuggest();
    expect(w.refSuggest().rows, ['US Сполучені Штати Америки']);
    await w.keys.enter();
    expect(country.text, 'US Сполучені Штати Америки');
    final debt = w.rowField('customers', 0, 'debt');
    expect(debt.hasFocus, isTrue);
    await debt.commitText('622500');

    await w.openBalanceTab('equity');
    await w.addBalanceRow('equity');
    await w.balanceField('equity', 'amount').enterText('622500');
    await w.next();
    await w.create();
    final draft = asJsonMap(rpc.lastParams('org.create')['draft']);
    final customers = asJsonList(asJsonMap(draft['balances'])['customers']);
    final row = asJsonMap(customers.single);
    expect(asJsonMap(row['counterparty'])['country'], 'US');
    expect(row['currency'], 'USD');
    expect(row['curAmount'], '15000.00');
  });

  // Del in a row's «Валюта» or «Країна» deletes the chosen value; on an empty
  // field it deletes the row, after a question with «Скасувати» first.
  // Otherwise the empty reference would swallow Del and the row would stay.
  testWidgets('Del in «Валюта» clears the currency, Del on the '
      'empty «Валюта» or «Країна» asks to delete the row', (tester) async {
    final rpc = _rpc(_draft());
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.openBalanceTab('customers');
    await w.addBalanceRow('customers');
    await w.addBalanceRow('customers');
    final rows = w.rows('customers');
    expect(rows.rowCount, 2);

    final currency = w.rowField('customers', 0, 'currency');
    await currency.focus();
    await w.keys.typeText('usd');
    await w.awaitRefSuggest();
    await w.keys.enter();
    expect(currency.text, 'USD Долар США');
    await currency.focus();

    // The chosen currency: Del deletes it and the row stays.
    await rows.deleteRow();
    expect(w.screen.dialogCount, 0);
    expect(currency.text, isEmpty);
    expect(rows.rowCount, 2);
    expect(currency.hasFocus, isTrue);

    // The empty «Валюта»: the question, Enter refuses.
    await rows.deleteRow();
    expect(w.screen.confirmDialog.cancelButton.hasFocus, isTrue);
    await w.screen.keys.enter();
    expect(rows.rowCount, 2);

    // On the empty «Країна» of the other row, the row is removed.
    final country = w.rowField('customers', 1, 'country');
    await country.focus();
    expect(country.text, isEmpty);
    await rows.deleteRow();
    expect(w.screen.confirmDialog.cancelButton.hasFocus, isTrue);
    await w.screen.confirmDialog.confirm();
    expect(rows.rowCount, 1);
  });

  testWidgets('an error of a row of «Залишки» after «Створити» '
      'opens its tab with the cursor in the wrong field and names the party '
      'and the row', (tester) async {
    const message =
        'Вкажіть код країни з двох латинських літер за Переліком кодів країн '
        'світу (ПК КС, ISO 3166-1), наприклад TR, PL, DE: коду «840» у '
        'переліку немає';
    final rpc =
        _rpc(
          _draft(
            step: '8',
            balances: {
              'customers': [
                {
                  'uid': '1',
                  'counterparty': 'ТОВ «Гастроном Плюс»',
                  'debt': '60000.00',
                },
                {
                  'uid': '2',
                  'counterparty': 'Northwind Software Inc.',
                  'country': '840',
                  'debt': '622500.00',
                },
              ],
              'equity': [
                {
                  'uid': '3',
                  'account': '401',
                  'side': 'CREDIT',
                  'amount': '682500.00',
                },
              ],
            },
          ),
        )..onError(
          'org.create',
          const RpcException(
            code: RpcErrorCode.validation,
            message: message,
            data: {
              'messages': [
                {
                  'field': 'draft.balances.customers[1].counterparty.country',
                  'message': message,
                },
              ],
            },
          ),
        );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 9 з 9: Підсумок');
    await w.create();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    // The row's tab opens, not «Гроші».
    expect(w.balanceTabs.selectedLabel, 'Покупці');
    final country = w.rowField('customers', 1, 'country');
    expect(country.hasFocus, isTrue);
    expect(country.errorText, message);
    expect(w.rowField('customers', 0, 'country').errorText, isNull);
    expect(
      w.messages('setup-server-errors'),
      contains('Залишки, Покупці, рядок 2 «Northwind Software Inc.»: $message'),
    );
  });

  // «у т. ч. ЄСВ» is only in the 471 row, as the next Enter stop after its
  // amount; in the rows of other accounts its place is empty and is not a stop.
  // A server rejection (blank, more than 471) goes to the field of its row.
  testWidgets('471: «у т. ч. ЄСВ» is the next stop after the amount, only in '
      'the row of 471; the refusal of the server opens it', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    const message = 'Вкажіть ЄСВ у залишку (з акта інвентаризації); немає — 0';
    final rpc =
        _rpc(
          _draft(
            step: '8',
            balances: {
              'equity': [
                {
                  'uid': '2',
                  'account': '401',
                  'side': 'CREDIT',
                  'amount': '5000.00',
                },
                {
                  'uid': '3',
                  'account': '471',
                  'side': 'CREDIT',
                  'amount': '24400.00',
                },
              ],
            },
          ),
        )..onError(
          'org.create',
          const RpcException(
            code: RpcErrorCode.validation,
            message: message,
            data: {
              'messages': [
                {'field': 'draft.balances.accounts[1].esv', 'message': message},
              ],
            },
          ),
        );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.create();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w.balanceTabs.selectedLabel, 'Капітал і інше');
    final esv = w.rowField('equity', 1, 'esv');
    expect(esv.hasFocus, isTrue);
    expect(esv.errorText, message);
    expect(w.hasRowField('equity', 0, 'esv'), isFalse);
    // The message under the step names the tab and the row.
    expect(w.messages('setup-server-errors'), [
      'Залишки, Капітал і інше, рядок 2 «471 Забезпечення виплат '
          'відпусток»: $message',
    ]);
    // The columns stay aligned: the row of 401 keeps an empty place.
    expect(
      w.rowField('equity', 0, 'amount').rect.left,
      w.rowField('equity', 1, 'amount').rect.left,
    );
    // Enter after the amount of 471 goes to «у т. ч. ЄСВ», also with the long
    // error under it (the row follows the declared order).
    await w.rowField('equity', 1, 'amount').focus();
    await w.rowField('equity', 1, 'amount').commit();
    expect(w.rowField('equity', 1, 'esv').hasFocus, isTrue);
    // An empty field stays empty: the note of the tab says what the sum is (no
    // sample inside a field).
    expect(w.rowField('equity', 1, 'esv').hintText, isNull);
    await w.rowField('equity', 1, 'esv').enterText('4400');
    await w.rowField('equity', 1, 'esv').commit();
    expect(w.rowField('equity', 1, 'esv').hasFocus, isFalse);
  });

  // When `setup.preview` rejects «Далі» for 471, its line appears once, not
  // twice (in the band of 00 and under the step).
  testWidgets('a refusal of setup.preview for a row of «Інші залишки»: «Далі» '
      'puts the cursor into the field, the line is listed once and names the '
      'row', (tester) async {
    const message = 'Вкажіть ЄСВ у залишку (з акта інвентаризації); немає — 0';
    final rpc =
        _rpc(
          _draft(
            step: '7',
            balances: {
              'equity': [
                {
                  'uid': '3',
                  'account': '471',
                  'side': 'CREDIT',
                  'amount': '24400.00',
                },
              ],
            },
          ),
        )..onError(
          'setup.preview',
          const RpcException(
            code: RpcErrorCode.validation,
            message: message,
            data: {
              'messages': [
                {'field': 'draft.balances.accounts[0].esv', 'message': message},
              ],
            },
          ),
        );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    await w.next();
    expect(w.stepTitle, 'Крок 8 з 9: Залишки');
    expect(w.balanceTabs.selectedLabel, 'Капітал і інше');
    expect(w.rowField('equity', 0, 'esv').hasFocus, isTrue);
    final line =
        'Залишки, Капітал і інше, рядок 1 «471 Забезпечення виплат '
        'відпусток»: $message';
    final all = [
      ...w.messages('setup-balance-errors'),
      if (w.hasId('status:setup-server-errors'))
        ...w.messages('setup-server-errors'),
    ];
    expect(all.where((m) => m.contains(message)), [line]);
    // After the field changes, the line of the old rejection does not stay
    // under the step; otherwise «Вкажіть ЄСВ…» would remain under «ЄСВ
    // 30 000,00 більший…».
    const greater = 'ЄСВ 30 000,00 більший за залишок 24 400,00';
    rpc.onError(
      'setup.preview',
      const RpcException(
        code: RpcErrorCode.validation,
        message: greater,
        data: {
          'messages': [
            {'field': 'draft.balances.accounts[0].esv', 'message': greater},
          ],
        },
      ),
    );
    await w.rowField('equity', 0, 'esv').commitText('30000');
    await w.previewed();
    final now = [
      ...w.messages('setup-balance-errors'),
      if (w.hasId('status:setup-server-errors'))
        ...w.messages('setup-server-errors'),
    ];
    expect(now.where((m) => m.contains(message)), isEmpty);
    expect(now.where((m) => m.contains(greater)), hasLength(1));
  });

  testWidgets('the columns of the supplier rows stay under each '
      'other — a row in a currency, a row with the mark «Вхідну ПН '
      'зареєстровано»; the mark is on one line', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final rpc = _rpc(
      _draft(
        balances: {
          'suppliers': [
            {
              'uid': '1',
              'counterparty': 'ТОВ «Агроцукор»',
              'edrpou': '44677120',
              'debt': '48000.00',
            },
            {
              'uid': '2',
              'counterparty': 'ТОВ «Олійний Край»',
              'advance': '12000.00',
              'vatRegistered': true,
            },
            {
              'uid': '3',
              'counterparty': 'Sunflower Trading Sp. z o.o.',
              'currency': 'EUR',
              'country': 'PL',
              'amountCur': '3000.00',
              'debt': '145500.00',
            },
          ],
        },
      ),
    );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.openBalanceTab('suppliers');
    for (final field in ['country', 'debt', 'advance']) {
      final lefts = {
        for (var r = 0; r < 3; r++) w.rowField('suppliers', r, field).rect.left,
      };
      expect(lefts, hasLength(1), reason: '«$field» in one column');
    }
    // The mark of the second row does not affect the row below it.
    final mark = w.rowCheck('suppliers', 1, 'vatRegistered');
    final below = w.rowField('suppliers', 2, 'counterparty');
    expect(mark.rect.bottom, lessThanOrEqualTo(below.rect.top));
    expect(mark.label, 'Вхідну ПН зареєстровано');
    expect(mark.labelHeight, lessThan(DsSize.control));
  });

  // The words come from the server (`setup.preview`: the balance of 00 and the
  // hint of the assets module).
  testWidgets('credit balances over the debit ones name the '
      'fixed assets the wizard does not take and their document', (
    tester,
  ) async {
    final rpc = _rpc(
      _draft(
        profile: {'hasFixedAssets': true},
        balances: {
          'cash': [
            {'uid': '1', 'kind': 'CASH', 'amount': '8000.00'},
          ],
          'equity': [
            {
              'uid': '2',
              'account': '441',
              'side': 'CREDIT',
              'amount': '56000.00',
            },
          ],
        },
      ),
    );
    rpc.onValue(
      'setup.preview',
      setupAnswer(
        entries: [
          ['301', '00', '8000.00'],
          ['00', '441', '56000.00'],
        ],
        dr: '8000.00',
        cr: '56000.00',
        difference: '-48000.00',
        warnings: [
          (
            'draft.balances',
            'Залишки не збалансовані: кредит більше на 48 000,00. Перевірте '
                'капітал (40, 44)',
          ),
          ('draft.balances', 'Сальдо рахунку 00 — 48 000,00 (Дт)'),
          (
            'draft.balances',
            'Якщо різниця — залишкова вартість основних засобів і НМА, '
                'введіть їх документом «Введення залишків необоротних '
                'активів» (розділ «ОЗ і НМА») датою 30.09.2026',
          ),
        ],
      ),
    );
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    await w.previewed();
    expect(
      w.balanceFigure('state'),
      'Залишки не збалансовані: кредит більше на 48 000,00. Перевірте '
      'капітал (40, 44)',
    );
    expect(
      w.balanceWarnings.join('\n'),
      contains('«Введення залишків необоротних активів»'),
    );
    await w.openBalanceTab('assets');
    expect(
      app.screen,
      showsTextContaining('Документ відкривається з датою залишків 30.09.2026'),
    );
  });

  testWidgets('Enter goes from a name to the РНОКПП of the '
      'same person: «Керівник» → «РНОКПП керівника» → «Головний бухгалтер» → '
      '«РНОКПП бухгалтера»', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final rpc = _rpc(_draft(step: '1'));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/setup',
      pinnedMenu: true,
    );
    final w = app.harness(SetupWizardPageHarness.kind);
    expect(w.stepTitle, 'Крок 2 з 9: Реквізити');
    // The driver types through «Реквізити» in this order with no pause (the
    // browser test of typing without pauses), so changing the order changes the
    // Enter presses there too; a stale test would, for example, go from
    // «Керівник» straight to «Головний бухгалтер».
    final order = [
      'requisites.directorName',
      'requisites.directorRnokpp',
      'requisites.accountantName',
      'requisites.accountantRnokpp',
    ];
    await w.input(order.first).focus();
    for (final (i, next) in order.skip(1).indexed) {
      await w.input(order[i]).commit();
      expect(w.input(next).hasFocus, isTrue, reason: next);
    }
    // Each РНОКПП is in its person's row, to the right of the name, and the
    // other person is not in that row, in two columns of groups as in one wide
    // column. The test font draws every letter as wide as it is high, so what
    // it does not fit and the real font does is checked live: a narrower window
    // (1280×700 with the menu), and the two columns that a page of 1440 px has
    // beside the strip of icons.
    for (final size in const [Size(1440, 900), Size(2560, 1440)]) {
      await tester.binding.setSurfaceSize(size);
      await tester.pumpAndSettle();
      for (final (name, code, other) in [
        (
          'requisites.directorName',
          'requisites.directorRnokpp',
          'requisites.accountantName',
        ),
        (
          'requisites.accountantName',
          'requisites.accountantRnokpp',
          'requisites.directorRnokpp',
        ),
      ]) {
        final n = w.input(name).rect;
        final c = w.input(code).rect;
        expect(c.top, n.top, reason: '$code at $size');
        expect(c.left, greaterThan(n.left), reason: '$code at $size');
        expect(
          w.input(other).rect.top,
          isNot(n.top),
          reason: '$other at $size',
        );
      }
    }
  });

  // A code of digits takes digits only, in every field of the step: the codes
  // of the persons, the ЄДРПОУ, the postal index. Otherwise «РНОКПП керівника»
  // accepts letters and only warns «РНОКПП має містити 10 цифр».
  testWidgets('the codes of the requisites take digits only: letters are '
      'not typed, a pasted code keeps its digits', (tester) async {
    await tester.binding.setSurfaceSize(const Size(1440, 900));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final rpc = _rpc(_draft(step: '1'));
    final app = await pumpApp(tester, rpc, location: '/setup');
    final w = app.harness(SetupWizardPageHarness.kind);
    final rnokpp = w.input('requisites.directorRnokpp');
    await rnokpp.enterText('12ab');
    expect(rnokpp.text, '12');
    await rnokpp.keys.typeAtCaret('Ш');
    expect(rnokpp.text, '12');
    await rnokpp.keys.typeAtCaret('3');
    expect(rnokpp.text, '123');
    // A paste with spaces and dashes.
    await rnokpp.enterText('34 56-78 90 12');
    expect(rnokpp.text, '3456789012');
    // An eleventh digit is not typed.
    await rnokpp.keys.typeAtCaret('5');
    expect(rnokpp.text, '3456789012');
    final zip = w.input('requisites.zip');
    await zip.enterText('0 1 0 0 1 kyiv');
    expect(zip.text, '01001');
    // A text field keeps its letters.
    final name = w.input('requisites.directorName');
    await name.enterText('Олег БОНДАРЕНКО');
    expect(name.text, 'Олег БОНДАРЕНКО');
  });
}
