import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/vat/vat_page/vat_data_table_view.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/permits.dart';
import '../../../support/test_app.dart';
import 'vat_data_table_harness.dart';

/// mod-vat stand-in: the table as stored on the server.
FakeRpc _rpc(List<JsonMap> stored) {
  final rpc = standardRpc()
    ..on('vat.erpnStatus.list', (_) => <JsonMap>[])
    ..on(
      'vat.dataTable.get',
      (p) => {
        'org': p['org'],
        'codes': stored,
        'updatedAt': '2026-03-02T08:30:00Z',
      },
    )
    ..on('vat.dataTable.set', (p) {
      stored
        ..clear()
        ..addAll([for (final c in asJsonList(p['codes'])) asJsonMap(c)]);
      return {
        'org': p['org'],
        'codes': stored,
        'updatedAt': '2026-03-20T10:00:00Z',
      };
    });
  return rpc;
}

/// The tab «Таблиця даних» of the VAT page.
Future<(TestApp, VatDataTableViewHarness)> _openTab(
  WidgetTester tester,
  FakeRpc rpc,
) async {
  final app = await pumpApp(tester, rpc, location: '/vat?tab=dataTable');
  await tester.pumpAndSettle();
  return (app, app.harness(VatDataTableViewHarness.kind));
}

void main() {
  group('code formats (as the server checks them)', () {
    test('УКТЗЕД: 4–10 digits or dotted ДКПП groups', () {
      expect(dataCodeError(DataCodeKind.uktzed, '8703'), isNull);
      expect(dataCodeError(DataCodeKind.uktzed, '8703239013'), isNull);
      expect(dataCodeError(DataCodeKind.uktzed, '49.41'), isNull);
      expect(dataCodeError(DataCodeKind.uktzed, '870'), isNotNull);
      expect(dataCodeError(DataCodeKind.uktzed, '87032390131'), isNotNull);
      expect(dataCodeError(DataCodeKind.uktzed, '1.2.3.4.5'), isNotNull);
      expect(dataCodeError(DataCodeKind.uktzed, '87A3'), isNotNull);
      expect(dataCodeError(DataCodeKind.uktzed, '  '), 'Введіть код');
    });

    test('КВЕД: two digits, a dot, one or two digits', () {
      expect(dataCodeError(DataCodeKind.kved, '46.90'), isNull);
      expect(dataCodeError(DataCodeKind.kved, '46.9'), isNull);
      expect(dataCodeError(DataCodeKind.kved, '4690'), isNotNull);
      expect(dataCodeError(DataCodeKind.kved, '461.90'), isNotNull);
    });
  });

  testWidgets('lists the table, adds and removes codes, saves with Ctrl+S', (
    tester,
  ) async {
    final stored = <JsonMap>[
      {'kind': 'UKTZED', 'code': '0901'},
      {'kind': 'KVED', 'code': '46.37'},
    ];
    final rpc = _rpc(stored);
    final (app, view) = await _openTab(tester, rpc);
    expect(rpc.lastParams('vat.dataTable.get'), {'org': orgId});
    expect(view, showsText('0901'));
    expect(view, showsText('46.37'));
    expect(view, showsText('КВЕД', times: null));
    expect(view.saveButton.isEnabled, isFalse); // nothing changed yet

    // A malformed code is refused on the client.
    await view.addCode('870');
    expect(view, showsTextContaining('4–10 цифр'));

    await view.addCode('8703239013');
    expect(view, showsText('8703239013'));
    expect(view, showsText('Є незаписані зміни'));

    // The same code again is a duplicate.
    await view.codeField.enterText('8703239013');
    await view.addButton.tap();
    expect(view, showsText('Код 8703239013 уже є в таблиці'));

    await view.removeButton('KVED', '46.37').tap();
    expect(app.screen, hidesText('46.37'));

    await view.keys.save();
    expect(rpc.lastParams('vat.dataTable.set'), {
      'org': orgId,
      'codes': [
        {'kind': 'UKTZED', 'code': '0901'},
        {'kind': 'UKTZED', 'code': '8703239013'},
      ],
    });
    expect(app.screen, showsText('Таблицю даних записано'));
    expect(app.screen, hidesText('Є незаписані зміни'));
  });

  testWidgets('the keys of the table: Del removes the selected code, Ins '
      'goes to the code field', (tester) async {
    final rpc = _rpc([
      {'kind': 'UKTZED', 'code': '0901'},
      {'kind': 'KVED', 'code': '46.37'},
    ]);
    final (app, view) = await _openTab(tester, rpc);
    await view.table.rowWithText('46.37').select();
    await view.table.keys.deleteRow();
    expect(app.screen, hidesText('46.37'));
    expect(view, showsText('0901'));
    expect(view, showsText('Є незаписані зміни'));
    expect(view.saveButton.isEnabled, isTrue);

    await view.table.keys.insertRow();
    expect(view.codeField.hasFocus, isTrue);
    // Del in the code field edits the text, the table keeps its rows.
    await view.codeField.enterText('8703');
    await view.codeField.keys.deleteRow();
    expect(view, showsText('0901'));
  });

  testWidgets('server validation errors are shown and nothing is lost', (
    tester,
  ) async {
    final rpc = _rpc([
      {'kind': 'UKTZED', 'code': '0901'},
    ]);
    rpc.onError(
      'vat.dataTable.set',
      const RpcException(
        code: RpcErrorCode.validation,
        message: 'Помилка перевірки даних',
        data: {
          'kind': 'VALIDATION',
          'messages': [
            {
              'field': 'codes[1].code',
              'message':
                  'Рядок 2: некоректний код «46.371» — код КВЕД має '
                  'вигляд 46.90',
            },
          ],
        },
      ),
    );
    final (_, view) = await _openTab(tester, rpc);
    await view.chooseKind('КВЕД');
    await view.addCode('46.37');
    await view.saveButton.tap();
    expect(view, showsTextContaining('Рядок 2: некоректний код'));
    expect(view, showsText('46.37'));
    expect(view, showsText('Є незаписані зміни'));
  });

  testWidgets('without the right the table only reads: «Додати», «Записати» '
      'and the remove buttons are disabled with the reason', (tester) async {
    final noRun = refusalOf('Запуск', 'обробки «Таблиця даних платника ПДВ»');
    final rpc = _rpc([
      {'kind': 'UKTZED', 'code': '0901'},
    ]);
    refuseMethods(rpc, {'vat.dataTable.set': noRun});
    final (_, view) = await _openTab(tester, rpc);
    expect(view, showsText('0901'));
    expect(view.addButton.isEnabled, isFalse);
    expect(view.addButton.tooltip, contains(noRun));
    expect(view.saveButton.isEnabled, isFalse);
    expect(view.saveButton.tooltip, contains(noRun));
    expect(view.codeField.isReadOnly, isTrue);
    expect(view.removeButton('UKTZED', '0901').isEnabled, isFalse);
    expect(rpc.count('vat.dataTable.set'), 0);
  });
}
