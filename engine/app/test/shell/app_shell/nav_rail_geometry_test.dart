// The icon panel of the side menu (a tablet, a narrow window: 600 to 1100 px;
// in the compact menu the item «Склад» must not look shifted and smaller when
// it is active). Every entry of the panel is one box: the fill of the selected
// entry has the same size and position whichever entry it is (centred in the
// panel, its icon on the middle line and at the same height whether the label
// takes one line or two), and no label is cut («Банк і к…», «Місцеві …»,
// «Адмініст…» at 76 px), at the widths of a tablet held either way, with a
// mouse and with a finger. In a low window the entries draw together until the
// whole menu is in sight; only a label of two lines keeps its room there. The
// test uses the program's fonts, because whether a label is cut depends on the
// real width of the text.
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
    bool low = false,
  }) async {
    final nav = shell.sideNavigation;
    final rail = nav.rect;
    final faults = <String>[];
    Rect? first;
    double? iconTop;
    // The height of the fill, by the lines of the label.
    final heights = <int, double>{};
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
      iconTop ??= icon.top - fill.top;
      if ((icon.top - fill.top - iconTop).abs() > 0.01) {
        faults.add(
          '«$code»: the icon stands ${icon.top - fill.top} px below the top '
          'of its fill, not $iconTop as in the first one',
        );
      }
      if (fill.width != first.width || fill.left != first.left) {
        faults.add(
          '«$code»: the fill $fill is not where the first one, $first',
        );
      }
      final lines = (nav.labelRectOf(code).height / DsFontSize.small).floor();
      final height = heights.putIfAbsent(lines, () => fill.height);
      if (fill.height != height) {
        faults.add('«$code»: the fill is ${fill.height} px high, not $height');
      }
      // The fill of the open section goes into the page, as the tab of a folder:
      // it reaches the edge of the panel.
      if (fill.right != rail.right || fill.left <= rail.left) {
        faults.add('«$code»: the fill $fill does not reach the page, $rail');
      }
      if ((icon.center.dx - rail.center.dx).abs() > 0.01) {
        faults.add(
          '«$code»: the icon $icon is not on the middle of the panel $rail',
        );
      }
      if (nav.labelCutOf(code)) {
        faults.add('«$code»: the label is cut');
      }
    }
    // Where there is room, every entry is as high as the one of two lines.
    if (heights.values.toSet().length > 1 && !low) {
      faults.add('the fills are of different heights: $heights');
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

    testWidgets('$name: the selected fill is the same box for every entry, '
        'no label is cut', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: window,
        pinnedMenu: true,
      );
      expect(app.shell.sideNavigation.width, SideNavigation.railWidth);
      expect(app.shell.sections, hasLength(greaterThan(9)));
      expect(await faultsOf(app.shell, low: window.height < 768), isEmpty);
    });
  }

  // The insides of a browser on a laptop of 1366×768 and of 1280×720, where the
  // program starts with this menu.
  for (final window in const [
    Size(1280, 700),
    Size(1366, 650),
    Size(1280, 620),
  ]) {
    final name = '${window.width.toInt()}×${window.height.toInt()}';

    testWidgets('$name: the whole menu is in sight over «Вийти», no label is '
        'cut', (tester) async {
      final app = await pumpApp(
        tester,
        withAuth(standardRpc(), signedIn: annaId),
        window: window,
        store: {
          'session.period': '2026-03',
          AuthStoreKeys.lastBase(testServer): baseId,
          AuthStoreKeys.token(testServer, baseId): '$baseId.secret-$annaId',
        },
      );
      final nav = app.shell.sideNavigation;
      expect(nav.width, SideNavigation.railWidth);
      expect(nav.listed, hasLength(13));
      final exit = app.shell.railLogout.rect;
      expect(exit.bottom, lessThanOrEqualTo(window.height));
      var above = nav.brandBand.rect.bottom;
      for (final code in nav.listed) {
        final entry = nav.entryRectOf(code);
        expect(entry.top, greaterThanOrEqualTo(above), reason: code);
        expect(nav.labelRectOf(code).bottom, lessThanOrEqualTo(entry.bottom));
        above = entry.bottom;
      }
      expect(above, lessThanOrEqualTo(exit.top));
      expect(await faultsOf(app.shell, low: true), isEmpty);
    });
  }

  testWidgets(
    'the panel of icons shows the check mark of the logo in its middle, '
    'the panel with labels the logo at the left',
    (tester) async {
      final rail = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1024, 768),
        pinnedMenu: true,
      );
      var nav = rail.shell.sideNavigation;
      expect(nav.logo.markOnly, isTrue);
      expect(nav.logo.size.height, BrandLogo.markHeight);
      expect(nav.logo.size.width, lessThan(nav.rect.width - 16));
      expect(nav.logo.center.dx, closeTo(nav.rect.center.dx, 0.01));
      expect(nav.logo.center.dy, closeTo(nav.brandBand.center.dy, 0.01));

      final wide = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(1440, 900),
        pinnedMenu: true,
      );
      nav = wide.shell.sideNavigation;
      expect(nav.logo.markOnly, isFalse);
      expect(nav.logo.size.height, BrandLogo.panelHeight);
      // On one line with the icons of the sections.
      expect(nav.logo.rect.left, nav.iconRectOf(nav.listed.first).left);
      expect(nav.logo.center.dy, closeTo(nav.brandBand.center.dy, 0.01));
    },
  );

  testWidgets(
    'the logo is the entry of «Головне»: on it the logo stands on the '
    'tab of the open section, which reaches the page',
    (tester) async {
      for (final window in const [Size(1024, 768), Size(1440, 900)]) {
        final app = await pumpApp(
          tester,
          standardRpc(),
          window: window,
          pinnedMenu: true,
        );
        final shell = app.shell;
        final nav = shell.sideNavigation;
        expect(shell.sections.first, 'main');
        expect(nav.listed, isNot(contains('main')));
        expect(nav.paintedSelectedKey, 'nav-main');
        final tab = nav.fillRectOf('main');
        final other = nav.fillRectOf(nav.listed.first);
        expect(tab.left, other.left);
        expect(tab.right, nav.rect.right);
        expect(tab.contains(nav.logo.center), isTrue);

        await shell.openSection('sales');
        expect(app.location, '/section/sales');
        expect(nav.paintedSelectedKey, 'nav-sales');
        await shell.section('main').tap();
        expect(app.location, '/');
        expect(nav.paintedSelectedKey, 'nav-main');
      }
    },
  );

  testWidgets('a finger (no digits of Alt): the same boxes', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.tablet,
      pinnedMenu: true,
    );
    expect(await faultsOf(app.shell, finger: true), isEmpty);
  });

  testWidgets('the digit of Alt stands at the top right corner of the icon', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1024, 768),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final first = nav.listed.first;
    await app.shell.holdAlt(const Duration(milliseconds: 300));
    final tip = nav.keyTipRectOf(first);
    final icon = nav.iconRectOf(first);
    expect(tip.left, greaterThanOrEqualTo(icon.right));
    expect(tip.left - icon.right, lessThanOrEqualTo(4));
    expect(tip.top, lessThan(icon.center.dy));
    expect(tip.right, lessThanOrEqualTo(nav.fillRectOf(first).right));
    await app.shell.releaseAlt();
  });
}
