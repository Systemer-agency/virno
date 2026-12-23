import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';

import '../../../harness_core/harness.dart';

/// Harness of `TableRangeMark`, a grid cell: whether it is in the selected
/// range (shown by the see-through fill over it).
class TableRangeMarkHarness extends Harness {
  TableRangeMarkHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TableRangeMarkHarness>(
    'клітинка діапазону',
    _isMark,
    TableRangeMarkHarness.new,
  );

  static bool _isMark(Widget w) => w is TableRangeMark;

  /// Whether the cell is in the selected range.
  bool get isSelected => widgetAs<TableRangeMark>().selected;

  /// The fill painted over the cell, or `null` if there is none.
  Color? get fill {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is DecoratedBox &&
          w.position == DecorationPosition.foreground &&
          w.decoration is BoxDecoration) {
        return (w.decoration as BoxDecoration).color;
      }
    }
    return null;
  }
}

/// The range marks of every grid cell under [root], in tree order (rows, then
/// the cells of a row).
List<TableRangeMarkHarness> rangeMarksOf(Harness root) =>
    root.all(TableRangeMarkHarness.kind);

/// The clipboard of a test: what the program put on it
/// (`Clipboard.setData`), in order.
class CopiedText {
  CopiedText(WidgetTester tester) {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        texts.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
  }

  final texts = <String>[];

  /// The last text copied, or `null` if nothing was.
  String? get last => texts.isEmpty ? null : texts.last;

  /// The last text as the cells a spreadsheet pastes: lines of fields.
  List<List<String>> get cells => [
    for (final line in (last ?? '').split('\n')) line.split('\t'),
  ];
}
