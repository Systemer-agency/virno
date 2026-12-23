// `CreateButton`: «Створити (Ins)» with the plus icon, filled by default.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the standard label, a filled look and the key it is given', (
    tester,
  ) async {
    var pressed = 0;
    final screen = await pumpComponent(
      tester,
      CreateButton(key: const Key('create'), onPressed: () => pressed++),
    );
    final create = screen.byKey(CreateButtonHarness.kind, const Key('create'));
    expect(create.label, 'Створити (Ins)');
    expect(create.look, ButtonLook.filled);
    expect(create.isEnabled, isTrue);
    await create.tap();
    expect(pressed, 1);
  });

  testWidgets('an outlined kind, an own label; no action — disabled', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      const CreateButton(
        onPressed: null,
        label: 'Новий рядок',
        kind: DsButtonKind.outlined,
      ),
    );
    final create = screen.first(CreateButtonHarness.kind);
    expect(create.label, 'Новий рядок (Ins)');
    expect(create.look, ButtonLook.outlined);
    expect(create.isEnabled, isFalse);
  });

  testWidgets('a finger reads the label without the key', (tester) async {
    var pressed = 0;
    final screen = await pumpComponent(
      tester,
      InputModeScope(child: CreateButton(onPressed: () => pressed++)),
    );
    final create = screen.first(CreateButtonHarness.kind);
    expect(create.label, 'Створити (Ins)');
    await create.touch();
    expect(pressed, 1);
    expect(create.label, 'Створити');
    await create.click();
    expect(create.label, 'Створити (Ins)');
  });

  testWidgets('a place without a key: the label alone', (tester) async {
    final screen = await pumpComponent(
      tester,
      CreateButton(onPressed: () {}, label: 'Додати', shortcut: null),
    );
    expect(screen.first(CreateButtonHarness.kind).label, 'Додати');
  });
}
