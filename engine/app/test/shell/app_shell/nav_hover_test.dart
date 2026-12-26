// Mouse feedback in the side menu is minimal, in every theme: an entry
// immediately gets a barely visible fill (≤ 6 %), the selected entry does not
// change, and a press makes no ripple.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/core/theme/app_theme.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

/// The fills [after] has and [before] had not.
List<({String shape, Color color})> _added(
  List<({String shape, Color color})> before,
  List<({String shape, Color color})> after,
) => [
  for (final f in after)
    if (!before.contains(f)) f,
];

void main() {
  for (final variant in AppThemeVariant.values) {
    testWidgets('«${variant.label}»: an entry under the mouse — a fill of '
        'at most 6 %; the selected one does not change', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1440, 900),
        store: {
          'session.period': '2026-03',
          StoreKeys.themeVariant: variant.name,
        },
        pinnedMenu: true,
      );
      final nav = app.shell.sideNavigation;
      final selected = nav.selected!;
      final other = app.shell.sections.firstWhere((c) => c != selected);

      final entry = nav.entryOf(other);
      final before = entry.inkFills;
      await entry.hover();
      final added = _added(before, entry.inkFills);
      expect(added, isNotEmpty, reason: 'the entry answers the mouse');
      for (final f in added) {
        expect(f.color.a, lessThanOrEqualTo(0.06), reason: '$f');
      }

      final chosen = nav.entryOf(selected);
      final still = chosen.inkFills;
      await chosen.hover();
      expect(chosen.inkFills, still, reason: 'the selected entry');
    });
  }

  testWidgets('a press on an entry makes no wave: no circle, no fill '
      'stronger than a press', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final other = app.shell.sections.firstWhere((c) => c != nav.selected);
    final entry = nav.entryOf(other);
    final pressed = await entry.readWhilePressed(() => entry.inkFills);
    expect(pressed.where((f) => f.shape == 'circle'), isEmpty);
    for (final f in pressed) {
      expect(f.color.a, lessThanOrEqualTo(0.06), reason: '$f');
    }
  });
}
