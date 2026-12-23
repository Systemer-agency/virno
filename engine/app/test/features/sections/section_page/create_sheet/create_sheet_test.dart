// Checks the «Створити» sheet of a phone: the actions of the area in order,
// rows a finger can hit, no keys, and «Усі види документів…» last.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/sections/section_page/create_sheet/create_sheet.dart';

import '../../../../core/ui/ds/gallery_harness.dart';
import '../../../../harness_core/harness.dart';
import 'create_sheet_harness.dart';

WorkspaceAction _action(String code, String label, {String? hint}) =>
    WorkspaceAction(
      code: code,
      label: label,
      hint: hint,
      target: NewDocumentTarget(code),
    );

final _actions = [
  _action(
    'trade.sales_invoice',
    'Реалізація товарів і послуг',
    hint: 'видаткова накладна, акт',
  ),
  _action('trade.customer_invoice', 'Рахунок покупцю'),
];

void main() {
  testWidgets('the actions in their order with the line under the name, '
      '«Усі види документів…» last; every row is a finger\'s', (tester) async {
    final screen = await pumpComponent(
      tester,
      CreateSheet(actions: _actions, allTypes: true),
      window: const Size(390, 844),
    );
    final sheet = screen.first(CreateSheetHarness.kind);
    expect(sheet.dialog.title, 'Створити');
    expect(sheet.labels, [
      'Реалізація товарів і послуг',
      'Рахунок покупцю',
      'Усі види документів…',
    ]);
    expect(
      sheet.row('trade.sales_invoice'),
      showsText('видаткова накладна, акт'),
    );
    for (final h in sheet.rowHeights) {
      expect(h, greaterThanOrEqualTo(DsWorkspace.touchRow));
    }
    // No keys on the rows: the sheet is a finger's.
    expect(sheet, isNot(showsText('1')));
  });

  testWidgets('no document type to create: no «Усі види документів…»', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      CreateSheet(actions: _actions, allTypes: false),
      window: const Size(390, 844),
    );
    final sheet = screen.first(CreateSheetHarness.kind);
    expect(sheet.allTypes.exists, isFalse);
    expect(sheet.labels, ['Реалізація товарів і послуг', 'Рахунок покупцю']);
  });
}
