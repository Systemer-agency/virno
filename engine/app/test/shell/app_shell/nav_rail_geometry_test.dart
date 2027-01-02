// The boxes of the side menu. Every entry of the menu of pictures (a tablet, a
// narrow window, a menu folded by hand) is one box: the mark of the open section has
// the same size and place whichever entry it is, and its picture stands in the middle
// of the menu. In the menu with names no name is cut. In a low window the entries draw
// together until the whole menu is in sight, «Вийти» under it too. The test uses the
// program's fonts, because whether a name is cut depends on the real width of the
// text.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/auth/auth_controller.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/app_fonts.dart';
import '../../support/fixtures.dart';
import '../../support/fixtures_auth.dart';
import '../../support/test_app.dart';

void main() {
  setUpAll(loadAppFonts);

  /// Opens every menu section in turn and reports the faults of all their
  /// selected entries together, so one entry's fault does not hide another's.
  Future<List<String>> faultsOf(
    AppShellHarness shell, {
    bool finger = false,
  }) async {
    final nav = shell.sideNavigation;
    final menu = nav.rect;
    final wide = menu.width == SideNavigation.wideWidth;
    final faults = <String>[];
    Rect? first;
    Rect? firstIcon;
    for (final code in nav.listed) {
      if (finger) {
        await shell.revealSection(code);
        await shell.section(code).touch();
      } else {
        await shell.openSection(code);
      }
      if (nav.paintedSelectedKey != 'nav-$code') {
        faults.add('«$code»: not painted as selected');
      }
      final fill = nav.fillRectOf(code);
      final icon = nav.iconRectOf(code);
      first ??= fill;
      firstIcon ??= icon;
      if (fill.size != first.size || fill.left != first.left) {
        faults.add(
          '«$code»: the mark $fill is not where the first one, $first',
        );
      }
      if (icon.size != firstIcon.size || icon.left != firstIcon.left) {
        faults.add(
          '«$code»: the picture $icon is not where the first one, $firstIcon',
        );
      }
      if ((icon.center.dy - fill.center.dy).abs() > 0.01) {
        faults.add('«$code»: the picture $icon is not amid its mark $fill');
      }
      // The mark runs into the page: no paper between them.
      if (fill.left <= menu.left || fill.right < menu.right) {
        faults.add('«$code»: the mark $fill does not run out of $menu');
      }
      if (!wide && (icon.center.dx - menu.center.dx).abs() > 0.01) {
        faults.add('«$code»: the picture $icon is not in the middle of $menu');
      }
      if (wide && nav.labelCutOf(code)) {
        faults.add('«$code»: the name is cut');
      }
    }
    return faults;
  }

  for (final window in const [
    Size(600, 1024),
    Size(768, 1024),
    WindowSize.tablet,
    Size(900, 700),
    Size(1024, 768),
    Size(1099, 1366),
  ]) {
    final name = '${window.width.toInt()}×${window.height.toInt()}';

    testWidgets('$name: the pictures, the mark is the same box for every '
        'entry', (tester) async {
      final app = await pumpApp(tester, standardRpc(), window: window);
      expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
      expect(app.shell.sections, hasLength(greaterThan(9)));
      expect(await faultsOf(app.shell), isEmpty);
    });
  }

  // The insides of a browser on a laptop of 1366×768 and of 1280×720, with the
  // names and folded.
  for (final window in const [
    Size(1280, 700),
    Size(1366, 650),
    Size(1280, 620),
  ]) {
    for (final folded in const [false, true]) {
      final name = '${window.width.toInt()}×${window.height.toInt()}';

      testWidgets(
        '$name${folded ? ', folded' : ''}: the whole menu is in sight '
        'over «Вийти», no name is cut',
        (tester) async {
          final app = await pumpApp(
            tester,
            withAuth(standardRpc(), signedIn: annaId),
            window: window,
            foldedMenu: folded,
            store: {
              'session.period': '2026-03',
              AuthStoreKeys.lastBase(testServer): baseId,
              AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
            },
          );
          final nav = app.shell.sideNavigation;
          expect(
            nav.width,
            folded ? SideNavigation.railWidth : SideNavigation.wideWidth,
          );
          expect(nav.listed, hasLength(13));
          final exit = app.shell.logoutButton.rect;
          expect(exit.bottom, lessThanOrEqualTo(window.height));
          var above = nav.brandBand.rect.bottom;
          for (final code in nav.listed) {
            final entry = nav.entryRectOf(code);
            expect(entry.top, greaterThanOrEqualTo(above), reason: code);
            expect(entry.height, greaterThanOrEqualTo(24), reason: code);
            above = entry.bottom;
          }
          expect(above, lessThanOrEqualTo(app.shell.foldMenuButton.rect.top));
          expect(
            app.shell.foldMenuButton.rect.bottom,
            lessThanOrEqualTo(exit.top),
          );
          expect(await faultsOf(app.shell), isEmpty);
        },
      );
    }
  }

  testWidgets('a taller window gives the entries more room', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 620),
    );
    final shell = app.shell;
    final low = shell.navEntry('sales').size.height;
    tester.view.physicalSize = const Size(1280, 1000);
    await tester.pumpAndSettle();
    expect(shell.navEntry('sales').size.height, greaterThan(low));
  });

  testWidgets('the menu of pictures shows the check mark of the logo in its '
      'middle, the menu with names the whole logo at the left', (tester) async {
    final rail = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1024, 768),
    );
    var nav = rail.shell.sideNavigation;
    expect(nav.logo.markOnly, isTrue);
    expect(nav.logo.size.height, BrandLogo.markHeight);
    expect(nav.logo.size.width, lessThan(nav.rect.width - 16));
    expect(nav.logo.center.dx, closeTo(nav.rect.center.dx, 0.01));
    expect(nav.brandBand.rect.contains(nav.logo.center), isTrue);

    final wide = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
    );
    nav = wide.shell.sideNavigation;
    expect(nav.logo.markOnly, isFalse);
    expect(nav.logo.size.height, BrandLogo.panelHeight);
    expect(nav.logo.rect.left, lessThan(nav.iconRectOf('sales').right));
    expect(nav.brandBand.rect.contains(nav.logo.center), isTrue);
  });

  testWidgets('the logo opens «Головне», as the first entry does', (
    tester,
  ) async {
    for (final window in const [Size(1024, 768), Size(1440, 900)]) {
      final app = await pumpApp(tester, standardRpc(), window: window);
      final shell = app.shell;
      final nav = shell.sideNavigation;
      expect(nav.listed.first, 'main');
      expect(nav.paintedSelectedKey, 'nav-main');

      await shell.openSection('sales');
      expect(app.location, '/section/sales');
      expect(nav.paintedSelectedKey, 'nav-sales');
      await nav.brandBand.tap();
      expect(app.location, '/');
      expect(nav.paintedSelectedKey, 'nav-main');

      await shell.openSection('sales');
      await shell.section('main').tap();
      expect(app.location, '/');
    }
  });

  testWidgets('a finger (no digits of Alt): the same boxes', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.tablet);
    expect(await faultsOf(app.shell, finger: true), isEmpty);
  });

  testWidgets(
    'the digit of Alt stands at the top right corner of the picture',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1024, 768),
      );
      final nav = app.shell.sideNavigation;
      final first = nav.listed.first;
      await app.shell.holdAlt(const Duration(milliseconds: 300));
      final tip = nav.keyTipRectOf(first);
      final icon = nav.iconRectOf(first);
      expect((tip.left - icon.right).abs(), lessThanOrEqualTo(8));
      expect(tip.top, lessThan(icon.center.dy));
      expect(tip.right, lessThanOrEqualTo(nav.rect.right));
      await app.shell.releaseAlt();
    },
  );
}
