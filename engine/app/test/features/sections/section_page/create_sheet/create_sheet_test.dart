// Checks the «Створити» sheet of a phone: the actions of the area in order, each
// with the picture of its document, rows a finger can hit, no keys, and «Усі види
// документів…» last.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/core/models/target.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/documents/document_picture.dart';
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

/// The sheet of [_actions] on a phone; every document has the picture of sales.
Future<CreateSheetHarness> _open(
  WidgetTester tester, {
  required bool allTypes,
}) async {
  final screen = await pumpComponent(
    tester,
    ProviderScope(
      overrides: [
        documentPictureProvider.overrideWithValue((_) => GlassIcons.sales),
      ],
      child: CreateSheet(actions: _actions, allTypes: allTypes),
    ),
    window: const Size(390, 844),
  );
  return screen.first(CreateSheetHarness.kind);
}

void main() {
  testWidgets('the actions in their order with the line under the name, '
      '«Усі види документів…» last; every row is a finger\'s', (tester) async {
    final sheet = await _open(tester, allTypes: true);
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
    expect([
      for (final p in sheet.all(GlassIconHarness.kind)) p.picture,
    ], List.filled(_actions.length, GlassIcons.sales));
    for (final h in sheet.rowHeights) {
      expect(h, greaterThanOrEqualTo(DsWorkspace.touchRow));
    }
    // No keys on the rows: the sheet is a finger's.
    expect(sheet, isNot(showsText('1')));
  });

  testWidgets('no document type to create: no «Усі види документів…»', (
    tester,
  ) async {
    final sheet = await _open(tester, allTypes: false);
    expect(sheet.allTypes.exists, isFalse);
    expect(sheet.labels, ['Реалізація товарів і послуг', 'Рахунок покупцю']);
  });
}
