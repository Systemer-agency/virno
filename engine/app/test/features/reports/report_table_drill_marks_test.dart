// A row whose document, date and numbers all lead to the same document reads as
// one link: only its main cell (the document) is underlined, while the other
// cells click the same way and show the hand.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';

const _doc = {'kind': 'DOCUMENT', 'id': 'd-1'};

final _card = ReportResult.fromJson({
  'title': 'Картка складського обліку',
  'columns': [
    {'key': 'document', 'label': 'Документ', 'type': 'string'},
    {'key': 'inQty', 'label': 'Надходження, к-сть', 'type': 'qty'},
    {'key': 'inAmount', 'label': 'Надходження, сума', 'type': 'amount'},
    {'key': 'balAmount', 'label': 'Залишок, сума', 'type': 'amount'},
    {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
  ],
  'rows': [
    {
      'cells': {
        'document': 'Надходження № 1',
        'inQty': '2.000',
        'inAmount': '100.00',
        'balAmount': '100.00',
      },
      'drill': {'document': _doc, 'inQty': _doc, 'inAmount': _doc},
      'drillUnmarked': ['inQty', 'inAmount'],
    },
    // An older response without `drillUnmarked`: every drill cell is a link.
    {
      'cells': {'account': '281', 'balAmount': '5.00'},
      'drill': {
        'account': {
          'kind': 'REPORT',
          'code': 'account_card',
          'params': {'account': '281'},
        },
        'balAmount': {
          'kind': 'REPORT',
          'code': 'account_card',
          'params': {'account': '281'},
        },
      },
    },
  ],
});

void main() {
  test('drillUnmarked keeps only keys with a drill', () {
    final row = ReportRow.fromJson({
      'cells': {'a': 'x'},
      'drill': {'a': _doc, 'b': _doc},
      'drillUnmarked': ['b', 'c'],
    });
    expect(row.drillUnmarked, {'b'});
    expect(row.marksDrill('a'), isTrue);
    expect(row.marksDrill('b'), isFalse);
    expect(row.marksDrill('c'), isFalse);
  });

  test('a row whose main cell is blank draws its drill cells as links', () {
    // The title of the document is empty, so nothing would be underlined.
    final blank = ReportRow.fromJson({
      'cells': {'document': '', 'sum': '5.00'},
      'drill': {'document': _doc, 'sum': _doc},
      'drillUnmarked': ['sum'],
    });
    expect(blank.drillUnmarked, isEmpty);
    expect(blank.marksDrill('sum'), isTrue);
    // A marked cell that leads elsewhere does not stand for the document.
    final elsewhere = ReportRow.fromJson({
      'cells': {'partner': 'ТОВ «Альфа»', 'sum': '5.00'},
      'drill': {
        'partner': {'kind': 'DOCUMENT', 'id': 'd-2'},
        'sum': _doc,
      },
      'drillUnmarked': ['sum'],
    });
    expect(elsewhere.marksDrill('sum'), isTrue);
  });

  testWidgets('only the main cell of a document row is underlined', (
    tester,
  ) async {
    final opened = <DrillTarget>[];
    final t = await pumpReportTable(tester, _card, onDrill: opened.add);

    expect(t.cellDecoration('0', 'document'), TextDecoration.underline);
    expect(t.cellDecoration('0', 'inQty'), isNot(TextDecoration.underline));
    expect(t.cellDecoration('0', 'inAmount'), isNot(TextDecoration.underline));
    // The numbers keep the colour of a number, the document is a link.
    expect(t.cellText('0', 'inAmount').color, isNull);
    expect(t.cellText('0', 'document').color, isNotNull);

    // Every cell that leads to the document shows the hand; the balance leads
    // nowhere.
    expect(t.cellShowsHand('0', 'document'), isTrue);
    expect(t.cellShowsHand('0', 'inAmount'), isTrue);
    expect(t.cellShowsHand('0', 'balAmount'), isFalse);

    // A click on an unmarked number opens the same document.
    await t.cell(0, 'inAmount').tap();
    expect(opened, hasLength(1));
    expect((opened.single as DocumentDrill).id, 'd-1');
  });

  testWidgets('Enter and a touch on an unmarked number open the document', (
    tester,
  ) async {
    final opened = <DrillTarget>[];
    final t = await pumpReportTable(tester, _card, onDrill: opened.add);
    // The balance does not drill: a click only puts the cursor there.
    await t.cell(0, 'balAmount').tap();
    expect(opened, isEmpty);
    await t.keys.press(LogicalKeyboardKey.arrowLeft);
    await t.keys.enter();
    expect((opened.single as DocumentDrill).id, 'd-1');
    await t.cell(0, 'inQty').touch();
    expect(opened, hasLength(2));
    expect((opened.last as DocumentDrill).id, 'd-1');
  });

  // Ctrl+click is the right click on a Mac: it opens the cell menu, not the
  // document the cell leads to.
  testWidgets(
    'on a Mac Ctrl+click on a cell that drills opens the menu, not the '
    'document',
    (tester) async {
      final opened = <DrillTarget>[];
      final menus = <ReportCellRef>[];
      final t = await pumpReportTable(
        tester,
        _card,
        onDrill: opened.add,
        onCellMenu: menus.add,
      );
      await t.cell(0, 'inAmount').ctrlClick();
      expect(opened, isEmpty);
      expect(menus, hasLength(1));

      final alone = await pumpReportTable(tester, _card, onDrill: opened.add);
      await alone.cell(0, 'document').ctrlClick();
      expect(opened, isEmpty);
      expect(MenuHarness(tester).isOpen, isTrue);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.macOS),
  );

  testWidgets('a row without drillUnmarked underlines every drill cell', (
    tester,
  ) async {
    final t = await pumpReportTable(tester, _card);
    expect(t.cellDecoration('1', 'account'), TextDecoration.underline);
    expect(t.cellDecoration('1', 'balAmount'), TextDecoration.underline);
  });
}
