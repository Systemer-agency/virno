// Tests the pickers of the cells of a tabular section:
// * F4 in a date cell opens the calendar, in a month cell the month picker; the
//   current cell shows the same as a button for the mouse;
// * `+` / `-` / `т` change a date cell as in a header field;
// * a code of a catalog item (`codeOf`) opens the catalog picker on F4, Enter
//   or typing, and the item's code becomes the value.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// The sales invoice with a date, a month and a code column in its goods.
FakeRpc _rpc() {
  final meta = deepCopyMap(salesInvoiceMeta);
  final goods = asJsonMap(asJsonList(meta['tables']).first);
  goods['fields'] = [
    ...asJsonList(goods['fields']),
    {'name': 'shipDate', 'label': 'Відвантажено', 'kind': 'DATE'},
    {
      'name': 'month',
      'label': 'Місяць',
      'kind': 'PERIOD',
      'hint': 'Місяць, за який відвантажено',
    },
    {
      'name': 'mark',
      'label': 'Код',
      'kind': 'STRING',
      'codeOf': 'counterparty',
    },
  ];
  final doc = invoiceJson();
  final row = asJsonMap(asJsonList(asJsonMap(doc['tables'])['goods']).first);
  row['shipDate'] = '2024-01-10';
  row['month'] = '2024-01';
  row['mark'] = 'Х';
  return standardRpc()
    ..onValue('system.info.get', {
      'version': '0.1.0',
      'dbPath': 'demo.db',
      'modules': <JsonMap>[],
      'today': '2025-06-10',
    })
    ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', doc);
}

JsonMap _sentRow(FakeRpc rpc) {
  final sent = asJsonMap(rpc.lastParams('doc.recalculate')['doc']);
  return asJsonMap(asJsonList(asJsonMap(sent['tables'])['goods']).single);
}

/// The goods grid of the opened invoice with the cell [column] of the
/// first row selected; [shown] is what the cell shows before.
Future<TableSectionGridHarness> _select(
  TestApp app,
  String column,
  String shown,
) async {
  final goods = app.documentForm.table('goods');
  expect(goods.cell(0, column).text, shown);
  await goods.select(0, column);
  return goods;
}

Future<void> _confirmCalendar(TestApp app, int day) async {
  final calendar = app.screen.datePicker;
  await calendar.chooseDay(day);
  await calendar.confirm();
}

void main() {
  testWidgets(
    'the hint of a column is the tooltip of its header: a short header, the full name in the hint',
    (tester) async {
      final app = await pumpApp(
        tester,
        _rpc(),
        location: '/documents/$invoiceId',
      );
      final goods = app.documentForm.table('goods');
      expect(goods.columns, contains('Місяць'));
      expect(goods.hasTooltip('Місяць, за який відвантажено'), isTrue);
    },
    skip: tableLayoutOnly,
  );

  testWidgets('F4 in a date cell opens the calendar', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    await goods.openPicker();
    expect(app.screen, showsTextContaining('січень', times: null));
    await _confirmCalendar(app, 20);
    expect(_sentRow(rpc)['shipDate'], '2024-01-20');
    expect(goods.cell(0, 'Відвантажено').text, '20.01.2024');
  });

  // The calendar that F4 opens (advance report, the date of a receipt) takes
  // the keyboard focus: the arrows and Enter work, and Tab does not go to the
  // month selector first. The calendar opens on the day of the cell: the arrows
  // move it, Enter takes it and closes the calendar, and the grid edits the
  // next cell.
  testWidgets('the calendar of a date cell takes the keys: → and Enter take '
      'the next day, the grid goes on to the next cell', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    await goods.openPicker();
    expect(app.screen.datePicker, isShown);
    await app.screen.keys.arrowRight();
    await app.screen.keys.enter();
    expect(app.screen.datePicker, isNotShown);
    expect(_sentRow(rpc)['shipDate'], '2024-01-11');
    expect(goods.currentColumn, 'Місяць');
  });

  testWidgets('F4 while typing a date opens the calendar on that date', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    await goods.edit();
    await goods.editor.enterText('15.03.2025');
    await goods.openPicker();
    expect(app.screen, showsTextContaining('березень', times: null));
    expect(goods.editor, isNotShown);
    await _confirmCalendar(app, 17);
    expect(_sentRow(rpc)['shipDate'], '2025-03-17');
  });

  testWidgets('the current date cell has a calendar button', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final grid = app.documentForm.table('goods');
    expect(grid.calendarButton, isNotShown);
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    expect(goods.calendarButton, isShown);
    await goods.calendarButton.tap();
    await _confirmCalendar(app, 25);
    expect(_sentRow(rpc)['shipDate'], '2024-01-25');
  });

  testWidgets('+, - and т change a date cell without opening it', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    await goods.pressChar('+');
    expect(goods.editor, isNotShown);
    expect(_sentRow(rpc)['shipDate'], '2024-01-11');
    await goods.sendChar('-');
    await goods.pressChar('-');
    expect(_sentRow(rpc)['shipDate'], '2024-01-09');
    // т: the business date of the server, not the clock of the device
    await goods.pressChar('т');
    expect(_sentRow(rpc)['shipDate'], '2025-06-10');
    expect(goods.cell(0, 'Відвантажено').text, '10.06.2025');
  });

  testWidgets('+ while typing a date moves the typed date', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final goods = await _select(app, 'Відвантажено', '10.01.2024');
    await goods.edit();
    await goods.editor.enterText('31.12.2025');
    await goods.sendChar('+');
    await tester.pump();
    expect(goods.editorText, '01.01.2026');
    await goods.enter();
    expect(_sentRow(rpc)['shipDate'], '2026-01-01');
  });

  testWidgets('F4 in a month cell opens the month picker', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      // The test font is wide: the last column needs the room of the menu.
      foldedMenu: true,
    );
    final goods = await _select(app, 'Місяць', '01.2024');
    await goods.openPicker();
    final months = app.screen.monthPicker;
    expect(app.screen, showsText('2024', times: null));
    expect(months.year, 2024);
    await months.choose(5);
    expect(_sentRow(rpc)['month'], '2024-05');
  });

  testWidgets('a code cell opens the catalog picker with the typed text', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      // The test font is wide: the last column needs the room of the menu.
      foldedMenu: true,
    );
    final goods = await _select(app, 'Код', 'Х');
    expect(goods.pickButton, isShown);
    // The fake catalog searches by name: «Т» of «ТОВ «Альфа»».
    await goods.pressChar('Т');
    final picker = app.screen.picker;
    expect(picker.title, 'Вибір: Контрагенти');
    expect(app.screen, showsText('Вибір: Контрагенти'));
    expect(picker.searchText, 'Т');
    await picker.table.rowWithText('ТОВ «Альфа»').select();
    await picker.chooseButton.tap();
    expect(_sentRow(rpc)['mark'], 'К-001');
    expect(goods.cell(0, 'Код').text, 'К-001');
  });

  testWidgets('F4 in a code cell opens the catalog picker', (tester) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/$invoiceId',
      // The test font is wide: the last column needs the room of the menu.
      foldedMenu: true,
    );
    final goods = await _select(app, 'Код', 'Х');
    await goods.openPicker();
    expect(app.screen.picker.title, 'Вибір: Контрагенти');
    expect(app.screen, showsText('Вибір: Контрагенти'));
    expect(goods.editor, isNotShown);
  });
}
