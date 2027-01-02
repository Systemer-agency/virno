// A floating dock (`ShellDock.floating`): a window over the bottom right corner
// of the page, which stays in use; on a phone a sheet with a handle. The module
// is «Тестова панель» (test/support/test_panel_module.dart) made to float.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/shell/app_shell/shell_dock_area/shell_dock_area.dart';
import 'package:oblik/shell/app_shell/shell_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';

final _floating = ShellDock(
  id: testPanel.id,
  label: testPanel.label,
  activator: testPanelKey,
  build: testPanel.build,
  mark: testPanel.mark,
  floating: true,
);

void main() {
  late FakeRpc rpc;

  Future<(TestApp, ShellDockAreaHarness)> open(
    WidgetTester tester, {
    Size window = const Size(1440, 900),
  }) async {
    rpc = standardRpc()
      ..onValue('ui.prefs.set', {'values': <String, Object?>{}});
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents',
      window: window,
      modules: withTestPanel(dock: _floating),
    );
    await app.shell.keys.activator(testPanelKey);
    return (app, app.shell.docks);
  }

  setUp(testPanelText.clear);

  testWidgets('a window over the corner: the page keeps all its room and stays '
      'in use; Esc closes it', (tester) async {
    final (app, docks) = await open(tester);
    expect(docks.shownDock, testPanel.id);
    expect(docks.isOverlay, isFalse);
    expect(docks.panelHasFocus, isTrue);
    final panel = docks.panel(testPanel.id);
    expect(panel.size.width, ShellDockArea.floatingSize.width);
    expect(docks.rect.right - panel.rect.right, ShellDockArea.floatingMargin);
    expect(docks.rect.bottom - panel.rect.bottom, ShellDockArea.floatingMargin);
    expect(app.shell.roomRect.right, docks.rect.right);

    // A press on the page is the page's: the window stays.
    await app.journal.searchField.focus();
    expect(docks.shownDock, testPanel.id);
    expect(docks.panelHasFocus, isFalse);

    await app.shell.keys.activator(testPanelKey);
    await app.shell.keys.escape();
    expect(docks.shownDock, isNull);
    // It is never kept for the next start: a window opens by a press.
    expect(rpc.count('ui.prefs.set'), 0);
  });

  testWidgets('in a low window it leaves the top of the page in sight', (
    tester,
  ) async {
    final (_, docks) = await open(tester, window: const Size(1280, 640));
    final panel = docks.panel(testPanel.id);
    expect(
      panel.size.height,
      docks.size.height - 4 * ShellDockArea.floatingMargin,
    );
  });

  testWidgets('on a phone it is a sheet with a handle, which a tap or a pull '
      'down closes', (tester) async {
    final (app, docks) = await open(tester, window: const Size(390, 844));
    expect(docks.isOverlay, isTrue);
    final panel = docks.panel(testPanel.id);
    expect(panel.size.width, 390);
    expect(
      panel.size.height,
      closeTo(docks.size.height * ShellDockArea.sheetShare, 1),
    );
    await docks.grip.tap();
    expect(docks.shownDock, isNull);

    await app.shell.keys.activator(testPanelKey);
    await docks.pullDown();
    expect(docks.shownDock, isNull);
  });
}
