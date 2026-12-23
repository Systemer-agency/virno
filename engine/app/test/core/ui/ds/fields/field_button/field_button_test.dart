// `DsFieldButton` and `DsFieldActions`: the in-field buttons of a field,
// one size, named by their tooltips.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter/services.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('several buttons are one suffix; each runs its action', (
    tester,
  ) async {
    final pressed = <String>[];
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 300,
        child: TextField(
          decoration: InputDecoration(
            labelText: 'Контрагент',
            suffixIcon: DsFieldActions(
              children: [
                DsFieldButton(
                  id: 'test-1',
                  icon: Icons.more_horiz,
                  tooltip: 'Вибрати (F4)',
                  onPressed: () => pressed.add('choose'),
                ),
                DsFieldButton(
                  id: 'test-2',
                  icon: Icons.clear,
                  tooltip: 'Очистити',
                  onPressed: () => pressed.add('clear'),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    final actions = screen.first(DsFieldActionsHarness.kind);
    final [choose, clear] = actions.buttons;
    expect([choose.tooltip, clear.tooltip], ['Вибрати (F4)', 'Очистити']);
    expect(choose.icon, Icons.more_horiz);
    expect(choose.buttonSize, const Size.square(DsSize.fieldButton));
    expect(clear.buttonSize, choose.buttonSize);
    await clear.tap();
    await choose.tap();
    expect(pressed, ['clear', 'choose']);
  });

  testWidgets('without onPressed the button is disabled', (tester) async {
    final screen = await pumpComponent(
      tester,
      const DsFieldButton(
        id: 'test-3',
        icon: Icons.more_horiz,
        tooltip: 'Вибрати (F4)',
        onPressed: null,
      ),
    );
    expect(screen.first(DsFieldButtonHarness.kind).isEnabled, isFalse);
  });

  testWidgets('the key of a button is named for the mouse, not for a finger', (
    tester,
  ) async {
    final screen = await pumpComponent(
      tester,
      InputModeScope(
        child: DsFieldButton(
          id: 'test-4',
          icon: Icons.more_horiz,
          tooltip: 'Вибрати',
          shortcut: const SingleActivator(LogicalKeyboardKey.f4),
          onPressed: () {},
        ),
      ),
    );
    final button = screen.first(DsFieldButtonHarness.kind);
    expect((button.tooltip, button.action), ('Вибрати (F4)', 'Вибрати'));
    await button.touch();
    expect(button.tooltip, 'Вибрати');
  });

  testWidgets('«ⓘ» shows its whole text at a tap until the next touch', (
    tester,
  ) async {
    const text = 'Текст для банку: номер і дата рахунку, сума ПДВ';
    final screen = await pumpComponent(
      tester,
      const Column(
        children: [
          DsFieldInfoButton(message: text),
          SizedBox(height: 200),
          SizedBox(key: Key('elsewhere'), width: 100, height: 100),
        ],
      ),
    );
    final info = screen.first(DsFieldInfoButtonHarness.kind);
    expect((info.message, info.isShowing), (text, false));
    await info.touch();
    expect(info.isShowing, isTrue);
    await screen
        .byKey(WidgetHarness.ofType<SizedBox>(), const Key('elsewhere'))
        .touch();
    await tester.pump(const Duration(seconds: 1));
    expect(info.isShowing, isFalse);
  });
}
