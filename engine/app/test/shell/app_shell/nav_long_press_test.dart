// A long press of a finger on a side menu entry opens no section. A page busy
// with a frame delivers such a press to the app late, with the press and the
// lift together, and gestures that time it with timers would take it for a tap.
// So the entry asks how long the finger was held by the clock of the events
// (`InputModeScope.heldLong`).
import 'package:flutter_test/flutter_test.dart';

import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  testWidgets('1180×820: a late long press of a finger on «Банк і каса» '
      'leaves the page; a tap opens the section', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.tabletLandscape,
      pinnedMenu: true,
    );
    final shell = app.shell;
    final before = app.location;
    await longPressDeliveredLate(shell.section('cash'));
    expect(app.location, before);

    await shell.section('cash').touch();
    expect(app.location, '/section/cash');
  });

  testWidgets('a quick tap delivered late is still a tap', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: WindowSize.tabletLandscape,
      pinnedMenu: true,
    );
    await longPressDeliveredLate(
      app.shell.section('cash'),
      held: const Duration(milliseconds: 120),
    );
    expect(app.location, '/section/cash');
  });

  testWidgets('the mouse held down on an entry still opens it', (tester) async {
    final app = await pumpApp(tester, standardRpc(), pinnedMenu: true);
    await app.shell
        .section('cash')
        .click(hold: const Duration(milliseconds: 900));
    expect(app.location, '/section/cash');
  });
}
