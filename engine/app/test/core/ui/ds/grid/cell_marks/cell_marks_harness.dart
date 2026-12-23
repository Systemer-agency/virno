import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `GridCellMarked`, a cell with its marks: the frame of its box, the
/// corner of an explained value, the tooltip of its error.
class GridCellMarkedHarness extends Harness {
  GridCellMarkedHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridCellMarkedHarness>(
    'позначки клітинки',
    _isMarked,
    GridCellMarkedHarness.new,
  );

  static bool _isMarked(Widget w) => w is GridCellMarked;

  /// The marks the cell is drawn with.
  GridCellMarks get marks => widgetAs<GridCellMarked>().marks;

  /// Whether the corner mark of an explained value is drawn.
  bool get hasCorner => descendantsOf(element)
      .any((d) => d.widget is ExplainMark && (d.widget as ExplainMark).marked);

  /// The corner wrapper is there (drawn or not): the shape of the tree.
  bool get hasCornerWrapper =>
      descendantsOf(element).any((d) => d.widget is ExplainMark);

  /// The cell's tooltip (its error), `null` if none.
  String? get tooltip {
    for (final d in descendantsOf(element)) {
      if (d.widget is Tooltip) return (d.widget as Tooltip).message;
    }
    return null;
  }

  /// The colour of the top side of the cell box's frame.
  Color? get frameColor {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is Container && w.decoration is BoxDecoration) {
        final border = (w.decoration! as BoxDecoration).border;
        if (border is Border) return border.top.color;
      }
    }
    return null;
  }

  /// The error frame colour in the cell's theme.
  Color get errorColor => Theme.of(element).colorScheme.error;

  /// The frame colour of an empty required cell in the cell's theme (the
  /// `fieldRequiredEmpty` role).
  Color get requiredEmptyColor => DsColors.of(element).fieldRequiredEmpty;

  /// The colour of a muted (read-only) value in the cell's theme.
  Color get mutedColor => Theme.of(element).colorScheme.onSurfaceVariant;

  /// The colour requested by the first text in the cell.
  Color? get valueColor {
    for (final d in descendantsOf(element)) {
      if (d.widget is Text) return (d.widget as Text).style?.color;
    }
    return null;
  }

  /// The status [GridCellMarks.rowStatus] draws for a row in the context of
  /// this cell.
  Widget? rowStatus({required bool error}) =>
      GridCellMarks.rowStatus(element, error: error);
}
