// The shell in the window of a phone and a tablet: the side menu under «☰», the
// top bar that is not cut, the keys of the shell at any width.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/storage/key_value_store.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  group('a phone', () {
    testWidgets('the side menu hides under «☰»: the same sections from the '
        'same menu, over the page; a section closes it; a wide window '
        'brings the panel back', (tester) async {
      final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
      final shell = app.shell;
      final desktop = shell.sections;
      expect(desktop, contains('reporting'));
      expect(shell.navMenuButton, isNotShown);

      tester.view.physicalSize = WindowSize.phone;
      await tester.pumpAndSettle();
      expect(shell.navMenuButton, isShown);
      expect(shell.sections, isEmpty, reason: 'the drawer is closed');
      expect(shell.sideMenuBesidePage, isFalse);

      await shell.navMenuButton.touch();
      expect(shell.navDrawer, isShown);
      expect(shell.sections, desktop);
      await shell.section('reporting').touch();
      expect(app.location, '/section/reporting');
      expect(shell.navDrawer, isNotShown);

      // Resized live with the drawer open: the panel is beside the page
      // again, the drawer is gone.
      await shell.openNavMenu();
      tester.view.physicalSize = const Size(1280, 700);
      await tester.pumpAndSettle();
      expect(shell.navMenuButton, isNotShown);
      expect(shell.navDrawer, isNotShown);
      expect(shell.sideMenuBesidePage, isTrue);
      expect(shell.sections, desktop);
    });

    testWidgets('sections that come and go during work are in «☰» at once; '
        'the organization is chosen in «⋮»', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/vat',
        window: WindowSize.phone,
      );
      final shell = app.shell;
      await shell.openNavMenu();
      expect(shell.section('vat'), isShown);
      await shell.navDrawer.keys.escape();

      final menu = await shell.openAppMenu();
      expect(menu.labels, contains('ТОВ «Приклад Трейд»'));
      await shell.appMenuOrganization(org2Id).tap();
      expect(app.store.getString(StoreKeys.organization), org2Id);
      // The message about the organization is on screen: «☰» still opens
      // beneath it. A ФОП without VAT, stock and fixed assets.
      await shell.openNavMenu();
      expect(shell.section('vat'), isNotShown);
      expect(shell.section('inventory'), isNotShown);
      expect(shell.section('closing'), isShown);
    });

    testWidgets('the top bar keeps the period, the search, the bug report '
        'and «⋮»; «‹ ›» and the help are items of «⋮»; nothing is cut', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: WindowSize.phone,
      );
      final shell = app.shell;
      final bar = shell.topBar;
      expect(bar.rect.right, WindowSize.phone.width);
      for (final part in [bar.navMenu, bar.period, bar.paletteButton]) {
        expect(part, isShown);
        expect(part.rect.right, lessThanOrEqualTo(WindowSize.phone.width));
      }
      expect(bar.appMenu.rect.right, closeTo(WindowSize.phone.width - 12, 1));
      expect(bar.bugReportButton, isShown);
      expect(bar.organization, isNotShown);
      expect(bar.baseButton, isNotShown);
      expect(
        bar.buttonNames,
        isNot(anyOf(contains('Тема'), contains('Можливості програми (F1)'))),
      );
      expect(shell.periodLabel, 'Березень 2026');

      var menu = await shell.openAppMenu();
      expect(
        menu.labels,
        containsAll([
          'Попередній місяць',
          'Наступний місяць',
          'Тема',
          'Можливості програми (F1)',
          'База: demo.db',
          'Ця база',
          'Налаштування',
        ]),
      );
      await menu.choose(const Key('app-menu-period-next'));
      expect(shell.periodLabel, 'Квітень 2026');
      expect(app.store.getString(StoreKeys.period), '2026-04');

      // The month itself opens the month picker, as on the desktop.
      final picker = await shell.openPeriod();
      await picker.choose(1);
      expect(shell.periodLabel, 'Січень 2026');

      menu = await shell.openAppMenu();
      await menu.choose(const Key('app-menu-help'));
      expect(app.location, startsWith('/help'));
    });

    testWidgets('the keys of the shell are the same at a phone width', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: WindowSize.phone,
      );
      final shell = app.shell;
      await shell.sectionByKey(4);
      expect(app.location, '/section/inventory');
      // Alt+0 is free: the program has no «Бази»
      await shell.sectionByKey(0);
      expect(app.location, '/section/inventory');
      final palette = await shell.openPalette();
      expect(palette, isShown);
    });

    testWidgets('a finger drops the keys from the items and tooltips of the '
        'shell; the mouse brings them back', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: WindowSize.phone,
      );
      final shell = app.shell;
      await shell.navMenuButton.touch();
      await shell.navDrawer.keys.escape();
      expect(shell.topBar.bugReportButton.tooltip, 'Повідомити про проблему');
      expect(shell.topBar.paletteButton.tooltip, 'Пошук і команди');
      var menu = await shell.openAppMenu();
      expect(menu.labels, containsAll(['Можливості програми', 'Ця база']));
      await menu.keys.escape();

      await shell.topBar.paletteButton.click();
      await shell.palette.keys.escape();
      expect(
        shell.topBar.bugReportButton.tooltip,
        'Повідомити про проблему (Ctrl+Shift+B)',
      );
      menu = await shell.openAppMenu();
      expect(menu.labels, contains('Можливості програми (F1)'));
    });
  });

  testWidgets('the journal on a phone: one line of buttons, «Створити» '
      'seen, the rest in «⋯»; held landscape the buttons stand beside the '
      'title', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/documents',
      window: WindowSize.phone,
    );
    var frame = app.screen.first(PageFrameHarness.kind);
    // The journal's six buttons must not take 3–4 lines on a phone. The test
    // font's glyphs are 1 em square, wider than the real ones, so «⋯», «Друк»,
    // «Оновити» and «Створити (Ins)» may wrap once here.
    expect(frame.actionLines, lessThanOrEqualTo(2));
    expect(frame.moreActions, isShown);
    expect(app.journal.createButton.label, 'Створити (Ins)');
    final menu = await frame.openMoreActions();
    expect(menu.labels, contains('Провести (Ctrl+Enter)'));
    await menu.keys.escape();

    tester.view.physicalSize = WindowSize.phoneLandscape;
    await tester.pumpAndSettle();
    frame = app.screen.first(PageFrameHarness.kind);
    expect(frame.actionLines, 1);
    expect(frame.actionsUnderTitle, isFalse);
  });

  testWidgets('a phone held landscape: the menu under «☰», the whole width '
      'for the page; the base and the search are icons', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.phoneLandscape,
    );
    final shell = app.shell;
    final bar = shell.topBar;
    expect(shell.navMenuButton, isShown);
    expect(shell.sideMenuBesidePage, isFalse);
    expect(bar.baseButton.tooltip, 'База: demo.db');
    expect(bar.baseButton.label, isEmpty);
    expect(bar.paletteButton.tooltip, 'Пошук і команди (Ctrl+K)');
    expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    expect(bar.period, showsText('Березень 2026'));
    // «Тема» and «Можливості програми» are items of «⋮» at any width
    expect(
      bar.buttonNames,
      isNot(anyOf(contains('Тема'), contains('Можливості програми (F1)'))),
    );
    expect(
      bar.appMenu.rect.right,
      closeTo(WindowSize.phoneLandscape.width - 12, 1),
    );
    await shell.openSection('reporting');
    expect(app.location, '/section/reporting');
  });

  testWidgets('a tablet held upright: the panel of icons beside the page, '
      'the organization and the period whole, the search an icon', (
    tester,
  ) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.tablet);
    final shell = app.shell;
    final bar = shell.topBar;
    expect(shell.navMenuButton, isNotShown);
    expect(shell.sideMenuBesidePage, isTrue);
    expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    expect(bar.period, showsText('Березень 2026'));
    expect(bar.paletteButton.label, isEmpty);
    expect(bar.appMenu.rect.right, closeTo(WindowSize.tablet.width - 12, 1));
    expect(
      bar.organization.rect.right,
      lessThanOrEqualTo(bar.period.rect.left),
    );
  });

  // A touch near the top left corner of a tablet (100, 85) must not open
  // «Бази». The side strip takes touches only where it is visible: its entries
  // end at its 76 px, and the page and the bar begin after its line. In a live
  // run, the touch that opens «Бази» is the first quick finger tap after the
  // driver signed in with the mouse, and it presses the database button of the
  // top bar, not the strip.
  testWidgets('a tablet: the side strip takes a finger only within its '
      'width; (100, 85) is the page, not «Бази» and not a section', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/section/sales',
      window: WindowSize.tablet,
    );
    final shell = app.shell;
    final strip = shell.sideNavigation.rect;
    expect(strip.width, SideNavigation.railWidth);
    final main = shell.navEntry('main').rect;
    expect(main.right, lessThanOrEqualTo(strip.right));
    await shell.touchAt(const Offset(100, 85));
    expect(app.location, '/section/sales');
    // Just past the line of the strip, at the height of «Головне».
    await shell.touchAt(Offset(strip.right + 2, main.center.dy));
    expect(app.location, '/section/sales');
    await shell.touchAt(Offset(strip.right - 12, main.center.dy));
    expect(app.location, '/');
  });

  testWidgets('the desktop keeps its bar: the base and the search with '
      'their words, no «☰»', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 700),
    );
    final bar = app.shell.topBar;
    expect(bar.navMenu, isNotShown);
    expect(app.shell.sideMenuBesidePage, isTrue);
    expect(bar.baseButton, showsText('База: demo.db'));
    expect(bar.paletteButton, showsText('Пошук і команди'));
    // The keys stand apart, as a key cap at the end of the button.
    expect(bar.paletteButton.first(KeyCapHarness.kind).label, 'Ctrl+K');
    final menu = await app.shell.openAppMenu();
    expect(
      menu.labels,
      containsAll(['Тема', 'Можливості програми (F1)', 'Налаштування']),
    );
    // The database is in the bar: the database menu («Ця база») belongs to its
    // button.
    expect(menu.labels, isNot(contains('База: demo.db')));
    expect(menu.labels, isNot(contains('Ця база')));
  });
}
