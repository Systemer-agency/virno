// The titles of the dashboard cards are read whole: three cards stand in a row
// beside the menu, and a title with the month in it was cut («Поточний період —
// Берез…»). Real fonts: the letters of the test font are twice as wide.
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
  }
}
