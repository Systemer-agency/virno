// Tests `ExplainMark` and `ExplainButton`: the corner of a number that has an
// explanation and the «?» that opens it, a mouse helper for Shift+F1 outside
// the focus order, with `action:explain` / `action:explain-<field>` in the
// semantics tree.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';
import '../../gallery_harness.dart';

void main() {
  testWidgets('the corner stands in the top right of the cell and takes no '
      'clicks', (tester) async {
    var taps = 0;
    final screen = await pumpComponent(
      tester,
      SizedBox(
        width: 120,
        height: DsGrid.rowHeight,
        child: ExplainMark(
          child: TextButton(
            key: const Key('cell'),
            onPressed: () => taps++,
            child: const Text('510,48'),
          ),
        ),
      ),
    );
    final mark = screen.first(ExplainMarkHarness.kind);
    expect(mark.isMarked, isTrue);
    final corner = mark.cornerRect!;
    expect(corner.topRight, mark.rect.topRight);
    expect(corner.size, const Size.square(DsTrace.mark));
    expect(mark, showsText('510,48'));
    // The mark has no identifier of its own: nothing but the cell is in
    // the semantics tree.
    expect(screen.semanticsIds, isEmpty);

    // A click on the corner goes to the cell under it.
    await screen.box(const Key('cell')).tap();
    expect(taps, 1);
  });

  testWidgets('without the mark the cell is as it was', (tester) async {
    final screen = await pumpComponent(
      tester,
      const SizedBox(
        width: 120,
        height: DsGrid.rowHeight,
        child: ExplainMark(marked: false, child: Text('510,48')),
      ),
    );
    final mark = screen.first(ExplainMarkHarness.kind);
    expect(mark.isMarked, isFalse);
    expect(mark.cornerRect, isNull);
    expect(mark, showsText('510,48'));
  });

  testWidgets('«?» of the current cell: `action:explain`, no Tab stop, fits '
      'a grid row; its name is the one given over it', (tester) async {
    var opened = 0;
    final screen = await pumpComponent(
      tester,
      ExplainLabel(
        label: 'Як пораховано',
        child: ExplainButton.cell(
          key: const Key('cell-explain'),
          onPressed: () => opened++,
        ),
      ),
    );
    final button = screen.first(ExplainButtonHarness.kind);
    expect(button.field, isNull);
    expect(button.tooltip, 'Як пораховано (Shift+F1)');
    expect(button.excludedFromFocus, isTrue);
    expect(button.size.height, lessThanOrEqualTo(DsGrid.rowHeight));
    expect(screen.semanticsIds, ['action:explain']);
    // The same locator finds the button as a button.
    expect(screen.byId(ButtonHarness.kind, 'action:explain').exists, isTrue);
    expect(screen.button(const Key('cell-explain')).exists, isTrue);
    await button.tap();
    expect(opened, 1);
  });

  testWidgets('«?» of a field: `action:explain-<field>`, the size of a '
      'field button', (tester) async {
    var opened = 0;
    final screen = await pumpComponent(
      tester,
      Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          ExplainButton.field(field: 'avgDaily', onPressed: () => opened++),
          ExplainButton.field(field: 'employerAmount', onPressed: null),
        ],
      ),
    );
    final [average, amount] = screen.all(ExplainButtonHarness.kind);
    expect(average.field, 'avgDaily');
    expect(average.buttonSize, const Size.square(DsSize.fieldButton));
    expect(average.excludedFromFocus, isTrue);
    expect(screen.semanticsIds, [
      'action:explain-avgDaily',
      'action:explain-employerAmount',
    ]);
    await average.tap();
    expect(opened, 1);
    expect(amount.isEnabled, isFalse);
  });
}
