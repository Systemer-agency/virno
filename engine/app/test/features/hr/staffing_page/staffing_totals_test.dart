// Checks that the «Штатний розпис» totals show in full in every window. A
// one-line footer would cut all five to «Штатн… Зайнят… Тимчас… Вакант… Фонд:
// …» on a phone, and on a narrow tablet or a phone in landscape it would put
// them behind the right edge of the table. There they wrap under the table;
// wider windows keep the table footer.
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/theme/app_theme.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures_hr.dart';
import '../../../support/test_app.dart';
import 'staffing_page_harness.dart';

/// Whether the totals fit is the point: the real font of the app, not the
/// square glyphs of the test font.
Future<void> _loadAppFont() async {
  final loader = FontLoader(AppTheme.fontFamily);
  for (final f in ['Regular', 'Medium', 'SemiBold', 'Bold']) {
    final bytes = File('assets/fonts/InterTight-$f.ttf').readAsBytesSync();
    loader.addFont(Future.value(ByteData.sublistView(bytes)));
  }
  await loader.load();
}

void main() {
  setUpAll(_loadAppFont);

  for (final window in [
    WindowSize.phone,
    WindowSize.phoneLandscape,
    WindowSize.tablet,
    WindowSize.tabletLandscape,
    const Size(1280, 700),
  ]) {
    testWidgets('${window.width.toInt()}×${window.height.toInt()}: the '
        'totals are whole, under the positions', (tester) async {
      final app = await pumpApp(
        tester,
        hrRpc(),
        location: '/hr/staffing?date=2026-11-01',
        window: window,
      );
      final page = app.harness(StaffingPageHarness.kind);
      final totals = page.totals;
      await totals.ensureVisible();
      expect(page.totalsCut, isFalse);
      for (final text in [
        'Штатних одиниць: 2,5',
        'Зайнято: 2',
        'Тимчасово відсутні: 0',
        'Вакантно: 0,5',
        'Фонд: 47 000,00',
      ]) {
        expect(totals, showsText(text));
      }
      expect(totals.rect.left, greaterThanOrEqualTo(0));
      expect(totals.rect.right, lessThanOrEqualTo(window.width));
      expect(totals.rect.top, greaterThan(page.positions.rect.top));
    });
  }
}
