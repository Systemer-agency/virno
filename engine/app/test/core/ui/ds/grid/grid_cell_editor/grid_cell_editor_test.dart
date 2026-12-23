// Tests `GridCellEditor`, the one-line editor over the current cell of a grid:
// the grid gets the keys first, the typed text stays in its controller, and a
// number is aligned to the right.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';
import 'grid_cell_editor_harness.dart';

void main() {
  testWidgets('the grid hears its keys; the text is typed into the cell', (
    tester,
  ) async {
    final controller = TextEditingController();
    final focus = GridEditorFocus();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    final keys = <LogicalKeyboardKey>[];
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 200,
        child: GridCellEditor(
          fieldKey: const Key('cell'),
          controller: controller,
          focusNode: focus,
          numeric: true,
          hint: '0,00',
          onKey: (_, event) {
            if (event is KeyDownEvent &&
                event.logicalKey == LogicalKeyboardKey.enter) {
              keys.add(event.logicalKey);
              return KeyEventResult.handled;
            }
            return KeyEventResult.ignored;
          },
        ),
      ),
    );
    final editor = screen.first(GridCellEditorHarness.kind);
    expect(editor.alignedRight, isTrue);
    await editor.field.enterText('125');
    expect(editor.typed, '125');
    focus.requestFocus();
    await tester.pump();
    await screen.keys.press(LogicalKeyboardKey.enter);
    expect(keys, [LogicalKeyboardKey.enter]);
  });

  testWidgets('the grid goes from cell to cell with the focus held: the field '
      'of the new cell has the input of the page and its caret', (
    tester,
  ) async {
    final controller = TextEditingController();
    final focus = GridEditorFocus();
    final cell = ValueNotifier(0);
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);
    addTearDown(cell.dispose);
    final screen = await pumpComponent(
      tester,
      ValueListenableBuilder(
        valueListenable: cell,
        builder: (context, at, _) => Row(
          children: [
            for (var i = 0; i < 2; i++)
              SizedBox(
                width: 120,
                child: i == at
                    ? GridCellEditor(
                        fieldKey: const Key('cell'),
                        controller: controller,
                        focusNode: focus,
                        onKey: (_, _) => KeyEventResult.ignored,
                      )
                    : null,
              ),
          ],
        ),
      ),
    );
    focus.requestFocus();
    await tester.pump();
    expect(screen.first(GridCellEditorHarness.kind).takesTyping, isTrue);
    for (final next in [1, 0]) {
      cell.value = next;
      await tester.pump();
      expect(focus.hasFocus, isTrue);
      expect(
        screen.first(GridCellEditorHarness.kind).takesTyping,
        isTrue,
        reason: 'cell $next',
      );
    }
  });
}
