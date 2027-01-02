// Tests that the names of «Опис API» can be read in full without a mouse: every
// entry of the contents (a module and a namespace) and every name of «Модулі й
// простори», in the real font of the program (the square glyphs of the test
// font are twice as wide), on the overview list of the fixture. The contents
// stay cards: a table picked with the switch of the grid shows only the names,
// and that choice is not saved.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../../support/app_fonts.dart';
import '../../../harness_core/harness.dart';
import '../api_docs_fixtures.dart';
import '../api_overview_page/api_overview_page_harness.dart';
import 'api_docs_frame_harness.dart';

/// Every name in the overview of the fixture: modules and namespaces.
Set<String> _names() {
  final o = apiFixture('api.overview');
  return {
    for (final m in o['modules']! as List)
      (m as Map<String, Object?>)['label']! as String,
    for (final n in o['namespaces']! as List)
      (n as Map<String, Object?>)['label']! as String,
  };
}

const _sizes = [Size(1280, 700), Size(1920, 1080), Size(2560, 1440)];

void main() {
  setUpAll(loadAppFonts);

  for (final size in _sizes) {
    final at = '${size.width.toInt()}×${size.height.toInt()}';

    testWidgets('$at: no name of the contents is cut — a module or a '
        'namespace', (tester) async {
      final app = await pumpApiDocs(tester);
      await resizeWindow(tester, size);
      final frame = app.harness(ApiDocsFrameHarness.kind);
      final names = _names();
      await frame.waitPastKeepFocus();
      await frame.nav.focus();
      final seen = <String>{};
      for (var i = 0; i < frame.nav.rowCount; i++) {
        final row = frame.nav.row(frame.nav.selectedPosition);
        final name = row.cell('Зміст').text;
        if (names.contains(name)) {
          seen.add(name);
          expect(textIsCut(row, name), isFalse, reason: name);
        }
        await app.screen.keys.arrowDown();
      }
      expect(seen, names);
      expect(tester.takeException(), isNull);
    });

    testWidgets('$at: no name of «Модулі й простори» is cut', (tester) async {
      final app = await pumpApiDocs(tester);
      await resizeWindow(tester, size);
      final page = app.harness(ApiOverviewPageHarness.kind);
      await page.tabs.select('Модулі й простори (48)');
      final names = _names();
      await page.places.focus();
      final seen = <String>{};
      for (var i = 0; i < page.places.rowCount; i++) {
        final row = page.places.row(page.places.selectedPosition);
        final name = row.cell('Назва').text;
        seen.add(name);
        expect(textIsCut(row, name), isFalse, reason: name);
        await app.screen.keys.arrowDown();
      }
      expect(seen, names);
      expect(tester.takeException(), isNull);
    });
  }

  // What a module does is read by its first words even where the list scrolls
  // sideways; at 1440 beside the strip of icons only the module lies past the
  // edge (the code of a namespace names it too), and a wider window fits it all
  // either way.
  for (final (size, :pinned) in [
    (const Size(1440, 900), pinned: false),
    (const Size(1440, 900), pinned: true),
    (const Size(1600, 900), pinned: true),
    for (final size in _sizes) (size, pinned: false),
  ]) {
    final at =
        '${size.width.toInt()}×${size.height.toInt()}'
        '${pinned ? ' beside the whole menu' : ''}';
    // The narrowest window with room for the whole menu and the whole list: the
    // list gives the switch of the grid its place out of this column.
    final words = size.width == 1600 ? 200 : 220;
    testWidgets(
      '$at: «Що в ньому» is at least $words px wide — the first three '
      'or four words; the list scrolls sideways only below 1600',
      (tester) async {
        final app = await pumpApiDocs(tester, foldedMenu: !pinned);
        await resizeWindow(tester, size);
        final page = app.harness(ApiOverviewPageHarness.kind);
        await page.tabs.select('Модулі й простори (48)');
        // The column keeps the width of its sample «Довідники, документи,
        // проводки»; a table that fits takes the space for the switch from this
        // column, leaving it a few px below the sample, rather than scrolling.
        final about = page.places.row(0).cell('Що в ньому').rect.width;
        expect(about, greaterThanOrEqualTo(words));
        expect(page.places.scrollsHorizontally, size.width < 1600);
        if (size.width >= (pinned ? 1600 : 1440)) {
          final methods = page.places.row(0).cell('Методів').rect;
          expect(methods.right, lessThanOrEqualTo(page.places.rect.right));
        }
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('the contents are cards; a table picked by the switch of the '
      'grid shows the names alone and whole, stays from page to page of '
      '«Опис API» and is not kept on the device', (tester) async {
    // A table kept by an older version under the key of the grid is not read:
    // the contents open as cards.
    final app = await pumpApiDocs(
      tester,
      store: const {
        'session.period': '2026-03',
        'ui.gridLayout.apiDocs.nav': 'table',
      },
    );
    await resizeWindow(tester, const Size(1280, 700));
    var frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav.showsCards, isTrue);

    await frame.nav.layoutToggle.table();
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav.showsCards, isFalse);
    expect(frame.nav.columns, ['Зміст']);
    for (var p = 0; p < frame.nav.rowsShown; p++) {
      final name = frame.nav.row(p).cell('Зміст').text;
      expect(textIsCut(frame.nav.row(p), name), isFalse, reason: name);
    }
    // The table stays while the user is in «Опис API»: a module, back, another
    // module.
    await frame.nav.rowWithText('ПДВ').select();
    await frame.nav.openSelected();
    expect(app.location, '/api-docs/module/vat');
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav.showsCards, isFalse);
    expect(frame.nav.columns, ['Зміст']);
    await frame.back();
    expect(app.location, '/api-docs');
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav.showsCards, isFalse);
    await frame.nav.rowWithText('Банк і каса').select();
    await frame.nav.openSelected();
    expect(app.location, '/api-docs/module/cash');
    frame = app.harness(ApiDocsFrameHarness.kind);
    expect(frame.nav.showsCards, isFalse);
    expect(tester.takeException(), isNull);
  });
}
