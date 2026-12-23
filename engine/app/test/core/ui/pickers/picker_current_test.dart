// Tests that a picker opens on the value of its field or cell, as in BAS: the
// cursor is on the row of the value, the server is asked for the page around
// it, and Enter without moving keeps the value, so nothing is recalculated.
// After the picker of a cell closes, the keyboard is back in the grid: Tab and
// Shift+Tab move to the next / previous cell. Enter typed before the list for
// the typed text arrives takes the row for all that was typed («34567890⏎»).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'pickers_harness.dart';

const _gammaId = '0192f000-0000-7000-8000-0000000000a3';
const _deltaId = '0192f000-0000-7000-8000-0000000000a4';

JsonMap _counterparty(String id, String code, String name, String edrpou) => {
  'id': id,
  'code': code,
  'name': name,
  'isGroup': false,
  'parent': null,
  'deletionMark': false,
  'data': {'edrpou': edrpou, 'kind': 'LEGAL'},
};

/// An invoice whose counterparty, «ТОВ «Альфа»», is the last of three
/// counterparties and whose goods row, «Стілець офісний», is the last of the
/// items. The search finds by ЄДРПОУ and puts its exact match first, as the
/// server does (`catalog-search-ranking`).
FakeRpc _rpc() {
  final rpc = standardRpc()..onValue('doc.get', invoiceJson());
  final parties = [
    _counterparty(_gammaId, 'К-003', 'ТОВ «Гамма»', '23456789'),
    _counterparty(_deltaId, 'К-004', 'ТОВ «Дельта»', '34567890'),
    {...counterparties.first},
  ];
  rpc.on('catalog.list', (p) {
    final search = (p['search'] as String?)?.toLowerCase() ?? '';
    final source = switch (p['type']) {
      'counterparty' => parties,
      'item' => items.reversed.toList(),
      _ => <JsonMap>[],
    };
    final found =
        [
          for (final i in source)
            if ('${i['name']} ${asJsonMap(i['data'])['edrpou'] ?? ''}'
                .toLowerCase()
                .contains(search))
              i,
        ]..sort((a, b) {
          int rank(JsonMap i) =>
              asJsonMap(i['data'])['edrpou'] == search ? 0 : 1;
          return rank(a).compareTo(rank(b));
        });
    return page(found);
  });
  return rpc;
}

void main() {
  testWidgets('F4 in a filled reference field opens on its value; Enter '
      'keeps it and recalculates nothing', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    expect(field.text, 'ТОВ «Альфа»');
    final recalcs = rpc.count('doc.recalculate');

    await field.openPicker();
    expect(rpc.lastParams('catalog.list')['around'], alphaId);
    final picker = app.screen.picker;
    expect(picker.table.selectedIndex, 2);
    expect(picker.table.cell(2, 'Назва').text, 'ТОВ «Альфа»');

    await picker.chooseSelected();
    expect(app.screen.dialogCount, 0);
    expect(field.text, 'ТОВ «Альфа»');
    expect(rpc.count('doc.recalculate'), recalcs);
    // After a choice the focus moves on, as after a choice in a cell.
    expect(app.documentForm.field('warehouse').hasFocus, isTrue);
  });

  testWidgets('the list opened by typing and the picker opened from it '
      'search and ask for no page around the value', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    await field.focus();
    await app.screen.keys.typeText('т');
    await app.screen.awaitRefSuggest();
    expect(rpc.lastParams('catalog.list')['search'], 'т');
    expect(rpc.lastParams('catalog.list').containsKey('around'), isFalse);
    await app.screen.keys.openPicker();
    expect(app.screen.picker.searchText, 'т');
    expect(rpc.lastParams('catalog.list').containsKey('around'), isFalse);
  });

  testWidgets('«34567890⏎» typed fast takes the counterparty with that '
      'ЄДРПОУ, not the first row of the list for «3»', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    await field.focus();
    final keys = app.screen.keys;
    await keys.typeText('3');
    await app.screen.awaitRefSuggest();
    await keys.typeText('34567890');
    await keys.send(LogicalKeyboardKey.enter);
    // The pause of the search passes, and its list arrives.
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(app.screen.dialogCount, 0);
    expect(field.text, 'ТОВ «Дельта»');
  });

  testWidgets('«34567890⏎» typed within the frames that open the picker: '
      'Enter waits for the list of the whole number', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final field = app.documentForm.field('counterparty');
    await field.focus();
    final keys = app.screen.keys;
    for (final digit in '34567890'.split('')) {
      await keys.browserLetter(keyOfCharacter(digit), digit, frame: false);
    }
    await keys.send(LogicalKeyboardKey.enter);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    await tester.pumpAndSettle();
    expect(app.screen.dialogCount, 0);
    expect(field.text, 'ТОВ «Дельта»');
  });

  testWidgets('F4 in a filled cell opens on its value; Enter keeps it, the '
      'row is not recalculated, Tab goes on to the next cell', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    await goods.select(0, 'Номенклатура');
    final recalcs = rpc.count('doc.recalculate');

    await goods.openPicker();
    expect(rpc.lastParams('catalog.list')['around'], itemChairId);
    final picker = app.screen.picker;
    expect(picker.table.selectedIndex, 1);
    await picker.chooseSelected();

    expect(app.screen.dialogCount, 0);
    expect(goods.cell(0, 'Номенклатура').text, 'Стілець офісний');
    expect(rpc.count('doc.recalculate'), recalcs);
    // Enter took the value and went on to the next cell, as after a choice
    final after = goods.currentCell;
    expect(after.$1, 0);
    expect(goods.hasFocus, isTrue);
    await goods.keys.tab();
    expect(goods.currentCell.$2, greaterThan(after.$2));
    await goods.keys.shiftTab();
    expect(goods.currentCell, after);
  });

  testWidgets('after another value is chosen in a cell the keyboard is in '
      'the grid: Tab and Shift+Tab move between the cells', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = app.documentForm.table('goods');
    await goods.select(0, 'Номенклатура');
    await goods.openPicker();
    final picker = app.screen.picker;
    await picker.keys.arrowUp();
    await picker.chooseSelected();

    expect(goods.cell(0, 'Номенклатура').text, 'Стіл письмовий');
    expect(goods.hasFocus, isTrue);
    final after = goods.currentCell;
    await goods.keys.tab();
    expect(goods.hasFocus, isTrue);
    expect(goods.currentCell.$2, greaterThan(after.$2));
    await goods.keys.shiftTab();
    await goods.keys.shiftTab();
    expect(goods.currentColumn, startsWith('Номенклатура'));
  });
}
