import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

Future<GridSheetHarness> _pump(
  WidgetTester tester,
  Size window, {
  EdgeInsets margin = DsPage.body,
}) async {
  final screen = await pumpComponent(
    tester,
    GridSheet(margin: margin, child: const SizedBox.expand()),
    window: window,
  );
  return screen.first(GridSheetHarness.kind);
}

void main() {
  testWidgets('the table is a card in the margins of the page', (tester) async {
    final sheet = await _pump(tester, const Size(1280, 700));
    expect(sheet.isCard, isTrue);
    expect(
      sheet.content.rect,
      DsPage.body.deflateRect(Offset.zero & const Size(1280, 700)),
    );
  });

  testWidgets('under a row of filters it starts right away', (tester) async {
    final sheet = await _pump(
      tester,
      const Size(1280, 700),
      margin: GridSheet.underToolbar,
    );
    expect(sheet.content.rect.topLeft, const Offset(DsPage.gutter, 0));
  });

  testWidgets('in a phone window the rows go from edge to edge, no card', (
    tester,
  ) async {
    final sheet = await _pump(tester, const Size(390, 844));
    expect(sheet.isCard, isFalse);
    expect(sheet.content.rect, Offset.zero & const Size(390, 844));
  });
}
