// `BarButton`: an entry of a bar or of a menu of the shell. The bar says how high it
// is, what it shows and how the open one is marked; the press, the focus and the
// keyboard are those of every button.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';
import 'bar_button_harness.dart';

void main() {
  testWidgets('an entry is as high as the bar says and as wide as it gives; a '
      'click and Enter press it', (tester) async {
    var pressed = 0;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 90,
        child: BarButton(
          key: const Key('desk'),
          onPressed: () => pressed++,
          height: 52,
          child: const Text('Головне'),
        ),
      ),
    );
    final entry = screen.first(BarButtonHarness.kind);
    expect(entry.groundSize, const Size(90, 52));
    expect(entry.look, ButtonLook.text);
    expect(entry.label, 'Головне');
    await entry.tap();
    await entry.focus();
    await entry.keys.enter();
    expect(pressed, 2);
    expect(screen.semanticsIds, contains('action:desk'));
  });

  testWidgets('the entry that is open now has the mark and the ink it is '
      'given', (tester) async {
    final screen = await pumpComponent(
      tester,
      BarButton(
        key: const Key('open'),
        onPressed: () {},
        height: 52,
        fill: const Color(0xFFFFB57A),
        ink: const Color(0xFF17201A),
        radius: 12,
        child: const Text('Продаж'),
      ),
    );
    final entry = screen.first(BarButtonHarness.kind);
    expect(entry.fill, const Color(0xFFFFB57A));
    expect(entry.ink, const Color(0xFF17201A));
    expect(entry.radius, 12);
  });

  testWidgets('the main action of a bar is filled and has its own width', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      BarButton.main(
        key: const Key('create'),
        onPressed: () {},
        height: 52,
        width: 64,
        child: const Icon(DsIcons.add),
      ),
    );
    final create = screen.first(BarButtonHarness.kind);
    expect(create.look, ButtonLook.filled);
    expect(create.groundSize, const Size(64, 52));
    expect(create.fill, create.colorScheme.primary);
  });

  testWidgets('without an action it cannot be pressed', (tester) async {
    final screen = await pumpComponent(
      tester,
      const BarButton(
        key: Key('journal'),
        onPressed: null,
        height: 52,
        child: Text('Журнал'),
      ),
    );
    expect(screen.first(BarButtonHarness.kind).isEnabled, isFalse);
  });
}
