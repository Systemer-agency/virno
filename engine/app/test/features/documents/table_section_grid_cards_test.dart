// The cards layout of `TableSectionGrid` is a mode of the same grid, not a
// different one: the scenarios of the grid's test files run here word for word,
// with every grid laid out as cards (`GridLayoutChoice.debugForced`). Their
// harness finds a cell, types, picks and reads the same way in both layouts: a
// cell of the current row is the very cell of the table in the form of the
// expanded card, and a cell of another row expands its card first.
//
// The scenarios about the geometry of the table itself (the horizontal scroll
// to the current column, every cell of every row as a node of the semantics
// tree) are marked `skip: tableLayoutOnly` in their files.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import 'table_section_grid_date_test.dart' as date;
import 'table_section_grid_empty_test.dart' as empty;
import 'table_section_grid_enter_test.dart' as enter;
import 'table_section_grid_marks_test.dart' as marks;
import 'table_section_grid_pickers_test.dart' as pickers;
import 'table_section_grid_ref_test.dart' as ref;
import 'table_section_grid_scroll_test.dart' as scroll;
import 'table_section_grid_session_test.dart' as session;
import 'table_section_grid_touch_test.dart' as touch;
import 'table_section_grid_typing_test.dart' as typing;

void main() {
  // Already while the scenarios are declared: `skip: tableLayoutOnly`.
  GridLayoutChoice.debugForced = GridLayout.cards;
  setUp(() => GridLayoutChoice.debugForced = GridLayout.cards);
  tearDown(() => GridLayoutChoice.debugForced = null);

  group('cards: date', date.main);
  group('cards: empty', empty.main);
  group('cards: enter', enter.main);
  group('cards: marks', marks.main);
  group('cards: pickers', pickers.main);
  group('cards: ref', ref.main);
  group('cards: scroll', scroll.main);
  group('cards: session', session.main);
  group('cards: touch', touch.main);
  group('cards: typing', typing.main);
}
