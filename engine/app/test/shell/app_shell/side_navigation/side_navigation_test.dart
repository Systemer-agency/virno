// The side menu: the pictures of the sections, the lines between the parts of the
// menu, a section that is not in use, and what it shows without sections. Its two
// widths are in nav_fold_test.dart, its mark in nav_highlight_test.dart, the keys in
// nav_keys_test.dart.
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/sections.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/shell/app_shell/side_navigation/side_navigation.dart';

import '../../../core/ui/ds/gallery_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/app_fonts.dart';
import '../../../support/fixtures_sections.dart';

const _reason = 'немає документів';

/// The menu of a demo database with [unused] sections shown too.
Future<SideNavigationHarness> _pump(
  WidgetTester tester, {
  Set<String> unused = const {},
}) async {
  final sections = [
    for (final json in recordedSections('trade'))
      if (json['visible'] != false)
        SectionInfo.fromJson({
          ...json,
          if (unused.contains(json['code'])) ...{
            'visible': false,
            'hiddenReason': _reason,
          },
        }),
  ];
  final screen = await pumpComponent(
    tester,
    ProviderScope(
      overrides: [currentUserProvider.overrideWithValue(null)],
      child: SideNavigation(
        sections: sections,
        visible: [
          for (final s in sections)
            if (s.visible) s,
        ],
        selected: 'sales',
        wide: true,
        onSelect: (_) {},
        onFold: () {},
      ),
    ),
    window: const Size(1440, 1000),
  );
  return screen.first(SideNavigationHarness.kind);
}

void main() {
  setUpAll(loadAppFonts);

  testWidgets('a line parts the start, the daily work, the taxes with the '
      'reports and the service part; inside a part the entries touch', (
    tester,
  ) async {
    final nav = await _pump(tester);
    final listed = nav.listed;
    final parted = <String>[];
    for (final (before, code) in listed.skip(1).indexed) {
      final gap =
          nav.entryRectOf(code).top - nav.entryRectOf(listed[before]).bottom;
      if (gap > 8) {
        parted.add(code);
      } else {
        expect(gap, moreOrLessEquals(0), reason: code);
      }
    }
    expect(listed.first, SideNavigation.homeCode);
    expect(parted, ['sales', 'vat', 'catalogs']);
  });

  testWidgets('a section that is not in use steps back with its picture, and '
      'its tooltip says why', (tester) async {
    final nav = await _pump(tester, unused: {'assets'});
    expect(nav.pictureOf('assets').isFaded, isTrue);
    expect(nav.tooltipOf('assets'), endsWith('— $_reason'));
    expect(nav.pictureOf('inventory').isFaded, isFalse);
    expect(nav.tooltipOf('inventory'), isNot(contains(_reason)));
  });

  group('without sections', () {
    testWidgets('while the menu loads, the place is empty and still', (
      tester,
    ) async {
      final screen = await pumpComponent(tester, const NavStatus());
      final status = screen.first(NavStatusHarness.kind);
      expect(status.text, isEmpty);
      expect(status.retry, isNotShown);
    });

    for (final wide in [true, false]) {
      testWidgets('${wide ? 'with names' : 'pictures only'}: a menu that could '
          'not be loaded says so and «Повторити» asks again', (tester) async {
        var asked = 0;
        final screen = await pumpComponent(
          tester,
          SizedBox(
            width: wide ? SideNavigation.wideWidth : SideNavigation.railWidth,
            child: NavStatus(
              wide: wide,
              error: StateError('немає відповіді'),
              onRetry: () => asked++,
            ),
          ),
        );
        final status = screen.first(NavStatusHarness.kind);
        const said = 'Не вдалося завантажити розділи';
        if (wide) {
          expect(status, showsText(said));
        } else {
          expect(status.retry.tooltip, '$said. Повторити');
        }
        expect(status.clippedTexts(), isEmpty);
        await status.retry.tap();
        expect(asked, 1);
      });
    }
  });
}
