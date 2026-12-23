// The card layout of `DenseTable` is a mode of the same table, not another one:
// the scenarios of `dense_table_test.dart` and `dense_table_sort_test.dart` run
// here word for word with every grid laid out as cards
// (`GridLayoutChoice.debugForced`). Their harness reads a row, a cell, the
// selection and the sort of a table the same way in both layouts.
//
// The scenarios about the geometry of the table itself (the horizontal scroll,
// the widths of the columns and their handles, the essential columns first)
// have nothing to lay out as cards; their files mark them
// `skip: tableLayoutOnly`.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import 'dense_table_sort_test.dart' as sort;
import 'dense_table_test.dart' as table;

void main() {
  // Already while the scenarios are declared: `skip: tableLayoutOnly`.
  GridLayoutChoice.debugForced = GridLayout.cards;
  setUp(() => GridLayoutChoice.debugForced = GridLayout.cards);
  tearDown(() => GridLayoutChoice.debugForced = null);

  group('cards: dense_table_test', table.main);
  group('cards: dense_table_sort_test', sort.main);
}
