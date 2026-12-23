// The harness reads what the sorting tests of `DenseTable`
// (dense_table_sort_test.dart) need beyond the library's `DenseTableHarness`:
// the texts of a column as the rows are laid out on the screen (top to bottom),
// the value of the selected row, the label of a header and its resize handle.
import 'package:material_ui/material_ui.dart';

import '../../../harness_core/harness.dart';

extension DenseTableSortReading on DenseTableHarness {
  /// The texts of [column] in the rows built on the screen, ordered by
  /// their vertical position (what the user reads top to bottom).
  List<String> shownTexts(String column) {
    final rows = [
      for (var p = 0; p < rowsShown; p++)
        (row(p).cell(column).text, row(p).rect.top),
    ]..sort((a, b) => a.$2.compareTo(b.$2));
    return [for (final r in rows) r.$1];
  }

  /// The value of [column] in the selected row.
  String selectedText(String column) => columnTexts(column)[selectedPosition];

  /// The text of the header of [column] (its label).
  WidgetHarness headerLabel(String column) =>
      header(column).first(WidgetHarness.ofType<Text>());

  /// The handle on the right edge of the header of [column] (its label):
  /// drag resizes, a double click restores the default width. The handle is
  /// keyed by the id of the column.
  WidgetHarness resizeHandle(String column) =>
      byKey(WidgetHarness.kind, ValueKey('colResize.${columnId(column)}'));
}
