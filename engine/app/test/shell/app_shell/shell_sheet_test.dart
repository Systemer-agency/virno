// The page is a sheet lying on the paper of the menu: all its corners are eased and
// it has the colour of the section that is open. On a phone, where nothing stands
// beside it, it fills the window. The menu has a picture of each section, and the mark
// of the open one has the colour of its page.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('beside the menu the page is a sheet with eased corners, on the '
      'paper of the menu', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
    );
    final sheet = app.shell.pageSheet;
    expect(sheet.clipBehavior, Clip.antiAlias);
    expect(
      sheet.borderRadius,
      const BorderRadius.all(Radius.circular(DsRadius.page)),
    );
    // What shows through the corner is the paper.
    final colors = DsColors.of(app.shell.element);
    expect(app.shell.frameColor, colors.navBackground);
    final rect = app.shell.pageRect;
    expect(rect.right, lessThan(1440));
    expect(rect.bottom, lessThan(900));
    expect(
      rect.left,
      greaterThanOrEqualTo(app.shell.sideNavigation.rect.right),
    );
  });

  testWidgets(
    'the page and the mark of its section have one colour, another one '
    'in another section',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1440, 900),
        store: {'session.period': '2026-03', 'ui.theme': 'virno'},
      );
      final shell = app.shell;
      final sections = DsSections.maybeOf(shell.element)!;
      final seen = <Color>{};
      for (final (code, kind) in const [
        ('sales', DsSectionKind.sales),
        ('cash', DsSectionKind.bank),
        ('closing', DsSectionKind.closing),
      ]) {
        await shell.openSection(code);
        final band = sections.of(kind).band;
        expect(shell.pageSheet.color, band, reason: code);
        expect(shell.sideNavigation.highlight.fill, band, reason: code);
        seen.add(band);
      }
      expect(seen, hasLength(3));
    },
  );

  testWidgets('on a phone the page fills the window', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(390, 844),
    );
    expect(app.shell.pageSheet.borderRadius, isNull);
    expect(app.shell.pageRect.width, 390);
  });

  testWidgets('every section of the menu has its own picture', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
    );
    final nav = app.shell.sideNavigation;
    final pictures = [for (final c in nav.listed) nav.pictureOf(c).picture];
    expect(pictures.toSet(), hasLength(pictures.length));
  });
}
