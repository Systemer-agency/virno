import '../grid/grid_style.dart';
import '../tokens/ds_tokens.dart';

/// Sizes beyond the shared tokens for the table of a trace (`DsTraceTable`),
/// the mark of an explained cell (`ExplainMark`) and the frame of a value
/// («Пояснення розрахунку»).
abstract final class DsTrace {
  /// Gap between the title of a section and its content, and between the
  /// rows of a section (the caption of a table and the table).
  static const double rowGap = DsSpace.xs;

  /// Rows a table shows before it scrolls inside: the twelve months of an
  /// average fit whole.
  static const int tableMaxRows = 12;

  /// How far an arrow key scrolls a table.
  static const double scrollStep = DsGrid.rowHeight;

  /// Side of the corner mark of an explained cell (`ExplainMark`).
  static const double mark = DsSpace.sm;

  /// Width of the frame of a value: the focus ring, the outline of an openable
  /// value and of a value taken for a reason. Always reserved, so nothing moves
  /// when the focus arrives.
  static const double frameWidth = DsGrid.cursorWidth;
}
