// The top bar takes its narrow form when it has less room than its words need
// (`TopBar.labelledWidth`): the search is an icon, so the name of the organization
// keeps its room. A still narrower bar (`TopBar.roomyWidth`) has smaller tiles and the
// arrows of the month in «⋮». A module dock beside the page takes room too. A widget
// test fails on an overflow, so every width here also checks that nothing overflows.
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
      expect(bar.appMenu.rect.right, lessThanOrEqualTo(bar.rect.right));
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
    expect(bar.appMenu.rect.right, lessThanOrEqualTo(bar.rect.right));
  });

  testWidgets('620 px: the months are items of «⋮», as on a phone', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(620, 800),
    );
    final shell = app.shell;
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
    expect(menu.labels, containsAll(['Попередній місяць', 'Наступний місяць']));
    await menu.choose(const Key('app-menu-help'));
    expect(app.location, startsWith('/help'));
  });

  testWidgets('with room for them the arrows of the month stand beside it, and '
      '«⋮» has none', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(839, 800),
    );
    final bar = app.shell.topBar;
    expect(bar.organization.size.width, greaterThan(80));
    await bar.buttonWithTooltip('Наступний місяць').tap();
    expect(app.shell.periodLabel, 'Квітень 2026');
    final menu = await app.shell.openAppMenu();
    expect(menu.labels, isNot(contains('Попередній місяць')));
  });

  for (final width in const [850.0, 900.0, 1000.0, 1100.0, 1170.0]) {
    testWidgets('$width px: the icons, nothing overflows', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.paletteButton.label, isEmpty);
      expect(bar.paletteButton.tooltip, startsWith('Пошук і команди'));
      expect(bar.organization, showsText('ТОВ «Приклад Трейд»'));
    });
  }

  for (final width in const [1099.0, 1280.0, 1440.0, 1920.0]) {
    testWidgets('$width px: the search with its words', (tester) async {
      final app = await pumpApp(
        tester,
        standardRpc(),
        window: Size(width, 800),
      );
      final TopBarHarness bar = app.screen.first(TopBarHarness.kind);
      expect(bar.paletteButton.label, contains('Пошук і команди'));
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

  for (final (width, labelled) in const [(1170.0, false), (1280.0, true)]) {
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
    });
  }
}
