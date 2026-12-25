// Tests `InkCell`: a click and Enter open it, the keyboard on it is told by a
// thick line of ink that takes no room, and a cell that opens nothing is no stop
// of Tab.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('opens by a click and by Enter; the keyboard on it is a line '
      'inside its edge', (tester) async {
    var opened = 0;
    final screen = await pumpComponent(
      tester,
      Column(
        children: [
          const InkCell(key: Key('text'), child: Text('Лише текст')),
          InkCell(
            key: const Key('open'),
            onTap: () => opened++,
            child: const Text('Листопад'),
          ),
        ],
      ),
    );
    final text = screen.byKey(InkCellHarness.kind, const Key('text'));
    final open = screen.byKey(InkCellHarness.kind, const Key('open'));
    expect(open.focusLine, isNull);
    final place = open.rect;
    await open.tap();
    expect(opened, 1);

    await screen.keys.press(LogicalKeyboardKey.tab);
    // The cell that opens nothing is passed over.
    expect(text.focusLine, isNull);
    expect(
      open.focusLine,
      BorderSide(color: DsThemes.virno.scheme.onSurface, width: DsLine.block),
    );
    expect(open.rect, place);
    await screen.keys.press(LogicalKeyboardKey.enter);
    expect(opened, 2);
  });
}
