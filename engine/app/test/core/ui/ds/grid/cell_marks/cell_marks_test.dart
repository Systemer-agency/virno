// Tests `GridCellMarks` / `GridCellMarked`, the marks of a cell in an editable
// grid, one set for a table cell and for a field of the expanded card:
// * the frame: the error takes priority over the cursor, and the cursor over
//   «заповніть»; transparent without a mark, one width per state;
// * the tooltip of the error (else of the server's note), never around a cell
//   being edited; the note under the field of a card;
// * the corner of an explained value, whose wrapper is kept when the grid
//   explains values;
// * a read-only value is muted; the row status on a collapsed card.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../gallery_harness.dart';
import 'cell_marks_harness.dart';

Widget _cell(
  GridCellMarks marks, {
  bool explainable = false,
  bool editing = false,
}) => Builder(
  builder: (context) => GridCellMarked(
    marks: marks,
    explainable: explainable,
    editing: editing,
    child: Container(
      width: 120,
      height: DsGrid.rowHeight,
      decoration: BoxDecoration(border: marks.border(GridStyle.of(context))),
      child: Text(
        '12,00',
        style: TextStyle(color: marks.valueColor(GridStyle.of(context))),
      ),
    ),
  ),
);

Future<GridCellMarkedHarness> _pump(
  WidgetTester tester,
  GridCellMarks marks, {
  bool explainable = false,
  bool editing = false,
}) async {
  final screen = await pumpComponent(
    tester,
    _cell(marks, explainable: explainable, editing: editing),
  );
  return screen.first(GridCellMarkedHarness.kind);
}

void main() {
  testWidgets('the frame: the error over the cursor over «заповніть»; '
      'transparent without a mark', (tester) async {
    var cell = await _pump(tester, GridCellMarks.none);
    expect(cell.frameColor, Colors.transparent);

    cell = await _pump(tester, const GridCellMarks(requiredEmpty: true));
    expect(cell.frameColor, cell.requiredEmptyColor);

    cell = await _pump(
      tester,
      const GridCellMarks(requiredEmpty: true, cursor: true),
    );
    expect(cell.frameColor, isNot(cell.requiredEmptyColor));
    expect(cell.frameColor, isNot(Colors.transparent));

    cell = await _pump(
      tester,
      const GridCellMarks(cursor: true, error: 'Недостатньо залишку'),
    );
    expect(cell.frameColor, cell.errorColor);
    cell = await _pump(tester, const GridCellMarks(invalid: true));
    expect(cell.frameColor, cell.errorColor);
    expect(cell.tooltip, isNull, reason: 'the editor says why itself');
  });

  testWidgets('the error is the tooltip of the cell, never of a cell being '
      'edited', (tester) async {
    const marks = GridCellMarks(error: 'Недостатньо залишку');
    var cell = await _pump(tester, marks);
    expect(cell.tooltip, 'Недостатньо залишку');
    cell = await _pump(tester, marks, editing: true);
    expect(cell.tooltip, isNull);
    expect(cell.frameColor, cell.errorColor);
  });

  // The note says why the cell has its state, in the server's words
  // (`fieldStates.<table>/<row>/<field>.hint`, «Змінено вручну…»).
  testWidgets('the note of the server is the tooltip of a cell without an '
      'error and the line under the field of a card; the error wins', (
    tester,
  ) async {
    const manual =
        'Змінено вручну. Очистіть поле, щоб програма знову заповнила '
        'його сама';
    var cell = await _pump(tester, const GridCellMarks(note: manual));
    expect(cell.tooltip, manual);
    expect(cell.frameColor, Colors.transparent);
    cell = await _pump(
      tester,
      const GridCellMarks(note: manual),
      editing: true,
    );
    expect(cell.tooltip, isNull);
    cell = await _pump(
      tester,
      const GridCellMarks(error: 'Недостатньо залишку', note: manual),
    );
    expect(cell.tooltip, 'Недостатньо залишку');

    Widget card(GridCellMarks marks) => Builder(
      builder: (context) => Column(
        mainAxisSize: MainAxisSize.min,
        children: [_cell(marks), ?marks.message(context)],
      ),
    );
    var screen = await pumpComponent(
      tester,
      card(const GridCellMarks(note: manual)),
    );
    expect(screen.hasText(manual), isTrue);
    screen = await pumpComponent(
      tester,
      card(const GridCellMarks(error: 'Недостатньо залишку', note: manual)),
    );
    expect(screen.hasText('Недостатньо залишку'), isTrue);
    expect(screen.hasText(manual), isFalse);
  });

  testWidgets('the corner of an explained value; its wrapper stays while '
      'the grid explains values', (tester) async {
    var cell = await _pump(tester, const GridCellMarks(explained: true));
    expect(cell.hasCorner, isTrue);
    cell = await _pump(tester, GridCellMarks.none, explainable: true);
    expect(cell.hasCorner, isFalse);
    expect(cell.hasCornerWrapper, isTrue);
    cell = await _pump(tester, GridCellMarks.none);
    expect(cell.hasCornerWrapper, isFalse);
  });

  testWidgets('a read-only value is muted; the status of a row with an error '
      'on its collapsed card', (tester) async {
    final cell = await _pump(tester, const GridCellMarks(readOnly: true));
    expect(cell.marks.readOnly, isTrue);
    expect(cell.valueColor, cell.mutedColor);
    final plain = await _pump(tester, GridCellMarks.none);
    expect(plain.valueColor, isNull);
    expect(plain.rowStatus(error: false), isNull);
    expect(plain.rowStatus(error: true), isA<Icon>());
  });
}
