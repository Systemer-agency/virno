// The keyboard focus in the side menu is a ring in the colour of the text, in
// every theme: the focus fill of the theme is made for a white sheet, and the
// white labels of a dark panel would vanish on it. The first entry of the menu slid
// out over the page has the focus at once, so there it would be seen every time.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'nav_ink_harness.dart';

double _contrast(Color a, Color b) {
  final (x, y) = (a.computeLuminance(), b.computeLuminance());
  return x > y ? (x + 0.05) / (y + 0.05) : (y + 0.05) / (x + 0.05);
}

void main() {
  for (final variant in AppThemeVariant.values) {
    testWidgets('«${variant.label}»: the focus is a ring that is seen, and no '
        'fill under the text', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1000, 800),
        store: {
          'session.period': '2026-03',
          StoreKeys.themeVariant: variant.name,
        },
      );
      final colors = DsColors.of(app.shell.element);
      await app.shell.foldMenuButton.tap();
      final NavInkHarness first = app.shell.navDrawer.first(NavInkHarness.kind);
      expect(first.ring, isNotNull);
      expect(
        _contrast(first.ring!, colors.navSelectedBackground),
        greaterThanOrEqualTo(3),
      );

      // Down the menu with Tab: an entry that is not selected.
      final entry = app.shell.navDrawer
          .all(NavInkHarness.kind)
          .firstWhere((e) => e.inkKey == const Key('nav-sales'));
      final before = entry.inkFills;
      for (var i = 0; i < 12 && entry.ring == null; i++) {
        await app.shell.press(LogicalKeyboardKey.tab);
      }
      expect(first.ring, isNull);
      expect(
        _contrast(entry.ring!, colors.navBackground),
        greaterThanOrEqualTo(3),
      );
      // The ring itself is drawn as a filled outline; nothing else is new.
      final ring = entry.ring!.toARGB32();
      expect(entry.inkFills.where((f) => f.color.toARGB32() != ring), before);
    });
  }
}
