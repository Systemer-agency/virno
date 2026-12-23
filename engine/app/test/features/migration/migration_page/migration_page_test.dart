import 'dart:convert';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/period_lock.dart';
import 'package:oblik/features/migration/migration_api.dart';
import 'package:oblik/features/migration/migration_models.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'migration_page_harness.dart';

final _csv = MigrationFile(
  name: 'counterparties.csv',
  bytes: Uint8List.fromList(
    utf8.encode('Найменування;Код за ЄДРПОУ\nТОВ «А»;45200114\n'),
  ),
);
final _osv = MigrationFile(
  name: 'osv-361.xlsx',
  bytes: Uint8List.fromList([0x50, 0x4B, 3, 4, 0, 0]),
);

JsonMap _analysis() => {
  'files': [
    {
      'name': 'counterparties.csv',
      'format': 'csv',
      'encoding': 'utf-8',
      'errors': const <Object?>[],
      'sheets': [
        {
          'sheet': 0,
          'title': '',
          'kind': 'counterparties',
          'kindLabel': 'Контрагенти',
          'rowCount': 1,
          'columns': [
            {
              'index': 1,
              'header': 'Найменування',
              'field': 'name',
              'fieldLabel': 'Найменування',
            },
            {
              'index': 2,
              'header': 'Код за ЄДРПОУ',
              'field': 'code',
              'fieldLabel': 'Код за ЄДРПОУ / РНОКПП',
            },
          ],
          'fields': [
            {'field': 'name', 'label': 'Найменування'},
            {'field': 'code', 'label': 'Код за ЄДРПОУ / РНОКПП'},
          ],
          'sample': [
            ['Найменування', 'Код за ЄДРПОУ'],
            ['ТОВ «А»', '45200114'],
          ],
          'errors': const <Object?>[],
        },
      ],
    },
    {
      'name': 'osv-361.xlsx',
      'format': 'xlsx',
      'encoding': null,
      'errors': const <Object?>[],
      'sheets': [
        {
          'sheet': 0,
          'title': 'ОСВ 361',
          'kind': 'trial_balance',
          'rowCount': 2,
          'columns': const <Object?>[],
          'sample': const <Object?>[],
          'errors': const <Object?>[],
          'account': '361',
          'period': {'from': '2025-12-01', 'to': '2025-12-31'},
          'orgName': 'ТОВ «Тестова організація»',
          'levels': ['counterparty', 'contract'],
          'levelNames': ['Контрагенти', 'Договори'],
        },
      ],
    },
  ],
};

JsonMap _report({bool errors = false}) => {
  'summary': {
    'counterparty': {
      'create': 1,
      'update': 0,
      'match': 0,
      'duplicate': 0,
      'skip': 0,
    },
    'errors': errors ? 1 : 0,
    'warnings': 1,
    'conflicts': 0,
  },
  'items': [
    {
      'file': 'counterparties.csv',
      'row': 2,
      'type': 'counterparty',
      'action': 'create',
      'source': 'ТОВ «А»',
      'name': 'ТОВ «А»',
      'changes': const <Object?>[],
      'conflicts': const <Object?>[],
    },
  ],
  'accountMap': [
    {
      'from': errors ? '36' : '361',
      'fromName': 'Розрахунки з покупцями',
      'to': errors ? null : '361',
      'rule': errors ? 'error' : 'same',
      'dr': '30000.00',
      'cr': '0',
    },
  ],
  'balances': {
    'dr': '30000.00',
    'cr': '0',
    'difference': '30000.00',
    'accounts': [
      {'account': '361', 'dr': '30000.00', 'cr': '0'},
    ],
    'documents': [
      {
        'type': 'opening_balance',
        'action': 'create',
        'id': null,
        'number': null,
        'accounts': {
          'added': ['361'],
          'replaced': const <Object?>[],
          'kept': const <Object?>[],
        },
      },
    ],
  },
  'errors': errors
      ? [
          {
            'code': 'synthetic_account',
            'file': 'osv-361.xlsx',
            'row': 7,
            'message': 'osv-361.xlsx, рядок 7: рахунок 36 має субрахунки',
          },
        ]
      : const <Object?>[],
  'warnings': [
    {'code': 'migration.unbalanced', 'message': 'Залишки не збалансовані'},
  ],
  'hash': 'abc',
};

FakeRpc _rpc({bool errors = false}) => standardRpc()
  ..onValue('migration.analyze', _analysis())
  ..on('migration.preview', (p) {
    final accounts = asJsonList(p['accounts']);
    return _report(errors: errors && accounts.isEmpty);
  })
  // The import answers the record of the journal it wrote.
  ..onValue('migration.import', {
    'id': 'b1',
    'at': '2026-03-20T10:00:00.000Z',
    'user': {'name': 'Система'},
    'date': '2025-12-31',
    'files': [
      {'name': 'counterparties.csv'},
    ],
    'summary': _report()['summary'],
    'documents': [
      {
        'type': 'opening_balance',
        'id': '0192f000-0000-7000-8000-00000000d001',
        'number': 'ВЗ-000001',
        'version': 1,
      },
    ],
  })
  ..onValue('migration.batch.list', {
    'items': [
      {
        'at': '2026-03-20T10:00:00.000Z',
        'user': {'name': 'Система'},
        'date': '2025-12-31',
        'files': [
          {'name': 'counterparties.csv'},
        ],
      },
    ],
  });

Future<TestApp> _pump(
  WidgetTester tester,
  FakeRpc rpc,
  List<MigrationFile> files, {
  Size window = const Size(1600, 1000),
}) => pumpApp(
  tester,
  rpc,
  location: '/migration',
  window: window,
  overrides: [migrationPickerProvider.overrideWithValue(() async => files)],
);

void main() {
  test('the default date is the last day of the month before the start', () {
    expect(defaultOpeningDate(DateTime(2026, 1, 1)), '2025-12-31');
    expect(defaultOpeningDate(DateTime(2026, 3, 20)), '2026-02-28');
  });

  test('choices become the params of the use cases', () {
    const c = MigrationChoices(
      kinds: {(1, 0): 'trial_balance'},
      accounts: {'36': '361'},
      skipped: {'00'},
      taxes: {'6415': 'pdfo'},
    );
    expect(c.sheetsParam, [
      {'file': 1, 'sheet': 0, 'kind': 'trial_balance'},
    ]);
    expect(c.accountsParam, [
      {'from': '36', 'to': '361'},
      {'from': '00', 'skip': true},
      {
        'from': '6415',
        'sub': {'tax': 'pdfo'},
      },
    ]);
  });

  testWidgets('five steps with the keyboard: files, recognition, accounts, '
      'preview, import', (tester) async {
    final rpc = _rpc();
    final app = await _pump(tester, rpc, [_csv, _osv]);
    final wizard = app.harness(MigrationPageHarness.kind);
    expect(app.screen, showsText('Перенесення з BAS / 1С', times: null));
    expect(wizard.part('migration-hint'), isShown);

    // Ins adds files (the list of files has the focus)
    await wizard.keys.insertRow();
    expect(app.screen, showsText('counterparties.csv'));
    expect(app.screen, showsText('osv-361.xlsx'));
    expect(app.screen, showsText('XLSX'));
    expect(wizard.files.columnTexts('Файл'), [
      'counterparties.csv',
      'osv-361.xlsx',
    ]);

    await wizard.next();
    expect(rpc.count('migration.analyze'), 1);
    final files = asJsonList(rpc.lastParams('migration.analyze')['files']);
    expect(asJsonMap(files.first)['name'], 'counterparties.csv');
    expect(
      utf8.decode(base64Decode(asJsonMap(files.first)['content']! as String)),
      startsWith('Найменування;Код'),
    );
    expect(app.screen, showsText('Поле програми'));
    expect(app.screen, showsText('Код за ЄДРПОУ / РНОКПП', times: null));

    await wizard.next();
    expect(rpc.count('migration.preview'), 1);
    expect(rpc.lastParams('migration.preview')['date'], '2026-02-28');
    expect(wizard.accounts, isShown);
    expect(app.screen, showsText('Той самий'));
    // The step's table has the focus, so Enter opens the account immediately.
    await wizard.keys.enter();
    expect(wizard.accountOkButton, isShown);
    await wizard.keys.escape();
    expect(wizard.accountOkButton, isNotShown);
    expect(wizard.accounts, isShown);

    await wizard.next();
    expect(rpc.count('migration.preview'), 2);
    expect(wizard.part('migration-summary'), isShown);

    await wizard.next();
    expect(wizard.confirmDialog, isShown);
    await wizard.confirmOkButton.tap();
    final imp = rpc.lastParams('migration.import');
    expect(imp['expectedHash'], 'abc');
    expect(imp['org'], orgId);
    expect(wizard.part('migration-done'), isShown);
    expect(app.screen, showsText('ВЗ-000001'));
    expect(rpc.count('migration.batch.list'), 1);
    // The documents table has the focus, so Enter opens the document.
    await wizard.keys.enter();
    expect(app.location, '/documents/0192f000-0000-7000-8000-00000000d001');
  });

  for (final (window, phone) in [
    (WindowSize.phone, true),
    (WindowSize.tabletLandscape, false),
  ]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the panes '
        'of a step stand ${phone ? 'one under the other' : 'side by side'}; '
        'the steps go on to the preview', (tester) async {
      final app = await _pump(tester, _rpc(), [_csv, _osv], window: window);
      final wizard = app.harness(MigrationPageHarness.kind);
      await wizard.addFiles();
      final files = wizard.files.rect;
      final hint = wizard.part('migration-hint').rect;
      expect(hint.top >= files.bottom, phone);
      expect(files.width, greaterThan(phone ? 250 : 500));
      await wizard.next();
      final sheets = wizard.sheets.rect;
      final columns = wizard.columns.rect;
      expect(columns.top >= sheets.bottom, phone);
      await wizard.next();
      expect(wizard.accounts, isShown);
      await wizard.next();
      expect(wizard.part('migration-summary'), isShown);
    });
  }

  testWidgets('errors keep «Перенести» disabled until the account is mapped', (
    tester,
  ) async {
    final rpc = _rpc(errors: true);
    final app = await _pump(tester, rpc, [_osv]);
    final wizard = app.harness(MigrationPageHarness.kind);
    await wizard.addFiles();
    await wizard.next();
    await wizard.next();
    expect(app.screen, showsText('Помилка'));
    await wizard.next();
    expect(wizard.errors, isShown);
    expect(
      app.screen,
      showsText('osv-361.xlsx, рядок 7: рахунок 36 має субрахунки'),
    );
    expect(wizard.nextButton.isEnabled, isFalse);
    // Ctrl+Enter does nothing either.
    await wizard.next();
    expect(rpc.count('migration.import'), 0);
  });

  testWidgets('Del removes a file; Esc asks before leaving', (tester) async {
    final rpc = _rpc();
    final app = await _pump(tester, rpc, [_csv]);
    final wizard = app.harness(MigrationPageHarness.kind);
    await wizard.addFiles();
    expect(app.screen, showsText('counterparties.csv'));
    await wizard.files.rowWithText('counterparties.csv').select();
    await wizard.keys.deleteRow();
    expect(app.screen, hidesText('counterparties.csv'));

    await wizard.addFiles();
    // After the step «Розпізнавання» and back the list of files has the focus.
    await wizard.next();
    expect(wizard.sheets, isShown);
    await wizard.keys.previousTab();
    expect(wizard.files.hasFocus, isTrue);
    await wizard.keys.deleteRow();
    expect(app.screen, hidesText('counterparties.csv'));

    await wizard.addFiles();
    await wizard.keys.escape();
    expect(wizard.abortDialog, isShown);
    expect(wizard.abortDialog.confirmButton.label, 'Перервати');
    await wizard.abortDialog.confirm();
    expect(app.location, '/section/main');
  });

  testWidgets('F4 on a column chooses its field; the choice goes to analyze', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await _pump(tester, rpc, [_csv]);
    final wizard = app.harness(MigrationPageHarness.kind);
    await wizard.addFiles();
    await wizard.next();
    await wizard.columns.rowWithText('Код за ЄДРПОУ').select();
    await wizard.keys.openPicker();
    expect(wizard.fieldPicker, isShown);
    await wizard.keys.send(LogicalKeyboardKey.home);
    await wizard.keys.enter();
    expect(rpc.count('migration.analyze'), 2);
    final sheets = asJsonList(rpc.lastParams('migration.analyze')['sheets']);
    expect(asJsonMap(sheets.single)['columns'], {'name': 1});
  });

  testWidgets('«Структура файлів» opens the help of the migration at the '
      'sheets and columns', (tester) async {
    final rpc = _rpc();
    final app = await _pump(tester, rpc, [_csv]);
    final wizard = app.harness(MigrationPageHarness.kind);
    expect(wizard.part('migration-hint'), showsTextContaining('ФОП'));
    await wizard.structureButton.tap();
    expect(app.location, '/help/migration?anchor=files');
  });
}
