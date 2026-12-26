// The top bar takes its narrow-window form (the database and search as icons)
// when it has less room than its labelled form needs (`TopBar.labelledWidth`).
// Between 840 and 1100 px of the window the labelled bar would overflow beside the
// panel of icons and «☰», which slides the whole menu out. The database fits
// beside the organization from 680 px, and the arrows of the period from 636. From
// 1100 px the whole side panel can be pinned: then there is no bar, and the panel
// holds the same with the labels at every width, also beside a module dock. A widget test fails on an overflow, so every width here also
// checks that nothing overflows.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

void main() {
  // A 600–640 px window is not a phone (the icon side panel is beside the
  // page), and the narrow bar must neither overflow there, as it could by up to
  // 41 px, nor shrink the organization selector to nothing.
  for (final width in const [600.0, 610.0, 620.0, 640.0, 700.0, 839.0]) {
    testWidgets('$width px: nothing overflows, the organization is seen', (
      tester,
    ) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.appMenu.rect.right, closeTo(width - 12, 1));
      expect(bar.organization, isShown);
      expect(bar.organization.size.width, greaterThan(40));
      expect(bar.period, isShown);
      expect(bar.paletteButton, isShown);
    });
  }

  testWidgets('600 px with the button of a dock: nothing overflows', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(600, 800),
      modules: withTestPanel(),
    );
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.button(const Key('top-bar-test_panel')), isShown);
    expect(bar.organization, isShown);
    expect(bar.appMenu.rect.right, closeTo(600 - 12, 1));
  });

  testWidgets(
    '620 px: the base and the months are items of «⋮», as on a phone',
    (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: const Size(620, 800),
      );
      final shell = app.shell;
      expect(shell.topBar.baseButton, isNotShown);
      final menu = await shell.openAppMenu();
      expect(
        menu.labels,
        containsAll([
          'Тема',
          'Можливості програми (F1)',
          'База: demo.db',
          'Ця база',
        ]),
      );
      expect(
        menu.labels,
        containsAll(['Попередній місяць', 'Наступний місяць']),
      );
      await menu.choose(const Key('app-menu-help'));
      expect(app.location, startsWith('/help'));
    },
  );

  for (final width in const [680.0, 700.0, 839.0]) {
    testWidgets('$width px: the base stays on the bar beside the named '
        'organization', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.baseButton, isShown);
      expect(bar.baseButton.label, isEmpty);
      expect(bar.organization.size.width, greaterThan(80));
      final menu = await app.shell.openAppMenu();
      expect(menu.labels, isNot(contains('База: demo.db')));
      expect(menu.labels, isNot(contains('Попередній місяць')));
    });
  }

  testWidgets('720 px with the button of a dock: the base stays on the bar', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(720, 800),
      modules: withTestPanel(),
    );
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.button(const Key('top-bar-test_panel')), isShown);
    expect(bar.baseButton, isShown);
    expect(bar.organization.size.width, greaterThan(80));
  });

  for (final width in const [850.0, 900.0, 1000.0, 1040.0, 1099.0]) {
    testWidgets('$width px: the icons, nothing overflows', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.paletteButton.label, isEmpty);
      expect(bar.paletteButton.tooltip, startsWith('Пошук і команди'));
      expect(bar.baseButton.label, isEmpty);
      expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    });
  }

  // From 1100 px the pinned side panel has them, always with their labels.
  for (final width in const [1100.0, 1170.0, 1280.0, 1440.0, 1920.0]) {
    testWidgets('$width px: the labels', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
        pinnedMenu: true,
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.paletteButton.label, contains('Пошук і команди'));
      expect(bar.baseButton.label, 'База: demo.db');
      expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    });
  }

  testWidgets('an action of a module counts in the room of the labels', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1280, 800),
      modules: withTestPanel(),
    );
    final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
    expect(bar.paletteButton.label, contains('Пошук і команди'));
    expect(bar.button(const Key('top-bar-test_panel')).exists, isTrue);
  });

  for (final (width, labelled) in const [(1099.0, false), (1170.0, true)]) {
    testWidgets('$width px with the button of a dock: '
        '${labelled ? 'the labels' : 'the icons'}', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
        modules: withTestPanel(),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.button(const Key('top-bar-test_panel')), isShown);
      expect(bar.paletteButton.label.isNotEmpty, labelled);
      expect(bar.baseButton.label.isNotEmpty, labelled);
    });
  }
}
