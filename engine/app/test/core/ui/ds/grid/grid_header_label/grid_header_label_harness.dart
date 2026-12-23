import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// `GridHeaderLabel`: the label of a header cell with the sort arrow of
/// a sorted column.
class GridHeaderLabelHarness extends Harness {
  GridHeaderLabelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridHeaderLabelHarness>(
    'підпис заголовка',
    _isLabel,
    GridHeaderLabelHarness.new,
  );

  static bool _isLabel(Widget w) => w is GridHeaderLabel;

  GridHeaderLabel get _label => widgetAs<GridHeaderLabel>();

  String get label => _label.label;

  /// `true` if sorted ascending, `false` if descending, `null` if unsorted.
  bool? get ascending => _label.ascending;

  /// Whether the label shows a sort arrow.
  bool get hasArrow => count(GridSortArrowHarness.kind) > 0;

  /// The arrow of the sorted column.
  GridSortArrowHarness get arrow => first(GridSortArrowHarness.kind);

  /// The sort key number next to the arrow (`GridSortArrow.rank`), `null` if
  /// there is none (the table sorts by one column, or not by this one).
  int? get rank => hasArrow ? arrow.rank : null;

  /// The `Text` of the label as laid out (not the number of the key).
  WidgetHarness get labelText => child(
    WidgetHarness.kind,
    firstOf(
      inside(find.byWidgetPredicate((w) => w is Text && w.data == label)),
    ),
    'текст підпису «$label»',
  );

  /// Whether the label is cut with «…» because it holds more text than its cell
  /// («Ме…» of a narrow last column).
  bool get isCut {
    for (final d in descendantsOf(element)) {
      final r = d.renderObject;
      if (d.widget is RichText && r is RenderParagraph) {
        if (r.text.toPlainText() == label) return r.didExceedMaxLines;
      }
    }
    return false;
  }

  /// Whether the arrow is before the label (a numeric column).
  bool get arrowBeforeLabel => arrow.rect.left < labelText.rect.left;
}
