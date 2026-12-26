// Tests `PageTools`: a wide window has the buttons of the shell on the line of
// the page's title, and the title leaves them room; a narrow one has them on the
// bar. The page keeps its state when the window changes its width.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import '../../../support/test_panel_module.dart';
import 'page_tools_harness.dart';

void main() {
  testWidgets('the buttons lie on the line of the title and the title of the '
      'page leaves them room, also with the button of a dock', (tester) async {
    for (final modules in [null, withTestPanel()]) {
      final app = await pumpApp(
        tester,
        standardRpc(),
        location: '/catalogs/counterparty',
        modules: modules,
        pinnedMenu: true,
      );
      final tools = app.screen.first(PageToolsHarness.kind);
      expect(tools.isShown, isTrue);
      final row = tools.tools.rect;
      expect(row.top, tools.rect.top);
      expect(row.right, tools.rect.right);
      expect(row.height, DsPage.titleBarHeight);
      // Nothing of the page lies under the buttons.
      final frame = app.screen.first(PageFrameHarness.kind);
      for (final button in frame.all(ButtonHarness.kind)) {
        expect(button.rect.overlaps(row), isFalse, reason: '$button');
      }
      expect(frame.titleText.rect.right, lessThanOrEqualTo(row.left));
    }
  });

  testWidgets('a narrow window has the buttons on the bar, and the page keeps '
      'its state on the way there and back', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      location: '/catalogs/counterparty',
      pinnedMenu: true,
    );
    final tools = app.screen.first(PageToolsHarness.kind);
    await app.catalogList.search('Бета');
    tester.view.physicalSize = const Size(900, 700);
    await tester.pumpAndSettle();
    expect(tools.isShown, isFalse);
    expect(tools.tools.exists, isFalse);
    expect(app.shell.topBar.isInPanel, isFalse);
    expect(app.shell.topBar.appMenu, isShown);
    expect(app.catalogList.searchField.text, 'Бета');
    tester.view.physicalSize = const Size(1280, 700);
    await tester.pumpAndSettle();
    expect(tools.isShown, isTrue);
    expect(app.catalogList.searchField.text, 'Бета');
  });
}
