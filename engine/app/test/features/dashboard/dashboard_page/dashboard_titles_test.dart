// What the dashboard cards are read for is whole: three cards stand in a row
// beside the menu, and a title with the month in it was cut («Поточний період —
// Берез…»), as was the number of an invoice in the narrow card of its row
// («ПН-0000…»). Real fonts: the letters of the test font are twice as wide.
import 'package:flutter/widgets.dart' show Size;
import 'package:flutter_test/flutter_test.dart';

import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'dashboard_page_harness.dart';

void main() {
  setUpAll(loadAppFonts);

  for (final window in const [Size(1280, 700), Size(1440, 900)]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: no title of '
        'a card is cut', (tester) async {
      final app = await pumpApp(tester, standardRpc(), window: window);
      final dash = app.harness(DashboardPageHarness.kind);
      final cards = [
        dash.unpostedCard,
        dash.vatCard,
        dash.periodCard,
        dash.closingCard,
        dash.favouritesCard,
        dash.orgCard,
      ];
      expect([
        for (final c in cards)
          if (c.heading.isCut) c.heading.text,
      ], isEmpty);
    });

    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the number '
        'of a tax invoice and its delay are not cut', (tester) async {
      final rpc = standardRpc()
        ..onValue('vat.deadline.list', [
          {
            'docId': invoiceId,
            'number': 'ПН-000031',
            'deadline': '2026-03-13',
            'status': 'NOT_SUBMITTED',
          },
        ]);
      final app = await pumpApp(tester, rpc, window: window);
      final table = app.harness(DashboardPageHarness.kind).vatTable;
      final cut = {for (final t in table.clippedTexts()) t.text};
      expect(table.columnTexts('ПН'), ['ПН-000031']);
      expect(cut, isNot(contains('ПН-000031')));
      expect(cut, isNot(contains(table.columnTexts('Залишилось').single)));
    });
  }
}
