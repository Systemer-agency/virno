// The cell of a report without a mouse: a long press of a finger opens the menu of
// the cell as the right button does; the tooltips are the mouse's.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_table.dart';

import '../../harness_core/harness.dart';
import 'report_table_harness.dart';

final _result = ReportResult.fromJson({
  'title': 'Оборотно-сальдова відомість',
  'columns': [
    {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
    {'key': 'name', 'label': 'Назва рахунку', 'type': 'string'},
    {'key': 'closing_dr', 'label': 'Сальдо на кінець, Дт', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {
        'account': '361',
        'name': 'Розрахунки з вітчизняними покупцями',
        'closing_dr': '1440.00',
      },
    },
  ],
});

void main() {
  testWidgets('a long press of a finger opens the menu of the cell', (
    tester,
  ) async {
    final menus = <ReportCellRef>[];
    final table = await pumpReportTable(tester, _result, onCellMenu: menus.add);
    expect(table.tooltipsShown, isTrue);
    // Switches to touch mode first: a touch drills (there is nothing to drill
    // here).
    await table.cell(0, 'Рахунок').touch();
    expect(menus, isEmpty);
    expect(table.tooltipsShown, isFalse);
    await table.cell(0, 'closing_dr').touchAndHold();
    expect(menus.single.column.key, 'closing_dr');
    expect(menus.single.text.replaceAll(RegExp(r'\s'), ''), '1440,00');
  });

  testWidgets('the right button opens it; the mouse held long does not: '
      'it drills as a click', (tester) async {
    final menus = <ReportCellRef>[];
    final drills = <DrillTarget>[];
    final table = await pumpReportTable(
      tester,
      _drilling,
      onCellMenu: menus.add,
      onDrill: drills.add,
    );
    await table.cell(0, 'Рахунок').clickAndHold();
    expect(menus, isEmpty);
    expect(drills, hasLength(1));
    await table.cell(0, 'Рахунок').rightClick();
    expect(menus.single.column.key, 'account');
    expect(drills, hasLength(1));
  });

  testWidgets('the first long touch after the mouse opens the menu: the '
      'finger decides, not the mode the layout is still in', (tester) async {
    final menus = <ReportCellRef>[];
    final table = await pumpReportTable(tester, _result, onCellMenu: menus.add);
    await table.cell(0, 'Рахунок').click();
    await table.cell(0, 'closing_dr').touchAndHold();
    expect(menus.single.column.key, 'closing_dr');
  });

  testWidgets('the first slow click after a finger drills: the tooltips the '
      'mouse brings back are under the tap of the cell, not over it', (
    tester,
  ) async {
    final drills = <DrillTarget>[];
    final table = await pumpReportTable(
      tester,
      _drilling,
      onCellMenu: (_) {},
      onDrill: drills.add,
    );
    await table.cell(0, 'closing_dr').touch();
    expect(table.tooltipsShown, isFalse);
    await table.cell(0, 'Рахунок').clickAndHold();
    expect(table.tooltipsShown, isTrue);
    expect(drills, hasLength(1));
  });

  testWidgets('the first long touch after the mouse on a cell that drills: '
      'the menu, not the tooltip of the mouse nor the drill', (tester) async {
    final menus = <ReportCellRef>[];
    final drills = <DrillTarget>[];
    final table = await pumpReportTable(
      tester,
      _drilling,
      onCellMenu: menus.add,
      onDrill: drills.add,
    );
    await table.cell(0, 'closing_dr').click();
    expect(table.tooltipsShown, isTrue);
    await table.cell(0, 'Рахунок').touchAndHold();
    expect(menus.single.column.key, 'account');
    expect(drills, isEmpty);
  });
}

/// [_result] whose account drills into its card.
final _drilling = ReportResult.fromJson({
  'title': 'Оборотно-сальдова відомість',
  'columns': [
    {'key': 'account', 'label': 'Рахунок', 'type': 'string'},
    {'key': 'closing_dr', 'label': 'Сальдо на кінець, Дт', 'type': 'amount'},
  ],
  'rows': [
    {
      'cells': {'account': '361', 'closing_dr': '1440.00'},
      'drill': {
        'account': {
          'kind': 'REPORT',
          'code': 'account_card',
          'params': {'account': '361'},
        },
      },
    },
  ],
});
