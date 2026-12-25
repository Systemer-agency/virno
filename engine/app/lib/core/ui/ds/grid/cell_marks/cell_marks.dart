import 'package:material_ui/material_ui.dart';

import '../../explanation/explain_mark/explain_mark.dart';
import '../../icons/ds_icons.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../../feedback/changed_mark/changed_mark.dart';
import '../grid_style.dart';

/// The marks of one cell of an editable grid (`TableSectionGrid`). A table cell
/// and the matching field in the expanded card of its row share one set, so the
/// cards show what the table shows.
///
/// * [cursor]: the cell is under the cursor of a grid that has the keyboard; it
///   gets the focus frame.
/// * [error]: the message of the last document check for this cell
///   (`fieldErrors`); the cell gets the error frame with the message as its
///   tooltip. [invalid]: the text typed into its editor is not a value; only
///   the error frame is shown (the editor explains why itself).
/// * [requiredEmpty]: the cell is editable, required and empty; it gets the
///   frame of the role `fieldRequiredEmpty`, the same as an empty required
///   header field (`DsFieldStyle.requiredEmpty`), before saving asks for the
///   value.
/// * [explained]: the saved value has an explanation of its calculation, shown
///   by the corner mark ([ExplainMark]); the «?» beside the current cell
///   belongs to the grid (a separate node).
/// * [readOnly]: the cell cannot be changed (a calculated column, a field the
///   server locks); its value is muted.
/// * [assisted]: a module put this value into the open form and it is not saved
///   yet; the cell gets the fill of the steady «changed here» mark
///   ([DsChangedMark]: the accent at [DsChangedMark.level] of the «just
///   changed» mark).
///
/// The frame has one width in each state and is transparent without a mark, so
/// the text never moves when a mark appears or disappears. The error takes
/// precedence over the cursor, and the cursor over «заповніть».
@immutable
class GridCellMarks {
  const GridCellMarks({
    this.cursor = false,
    this.error,
    this.note,
    this.invalid = false,
    this.requiredEmpty = false,
    this.explained = false,
    this.readOnly = false,
    this.assisted = false,
  });

  /// No mark at all.
  static const none = GridCellMarks();

  final bool cursor;
  final String? error;
  final String? note;
  final bool invalid;
  final bool requiredEmpty;
  final bool explained;
  final bool readOnly;
  final bool assisted;

  /// The fill of the cell: the steady mark of a value put by a module
  /// ([assisted]). `null` keeps the row's own fill.
  Color? fill(GridStyle style) =>
      assisted ? style.markColor(DsChangedMark.level) : null;

  /// The cell is framed as an error ([error] or [invalid]).
  bool get hasError => error != null || invalid;

  /// The frame of the cell in [style].
  Border border(GridStyle style) {
    if (hasError || cursor) {
      return style.cellBorder(cursor: cursor, error: hasError);
    }
    return Border.all(
      color: requiredEmpty
          ? style.colors.fieldRequiredEmpty
          : Colors.transparent,
    );
  }

  /// The colour of the cell value: muted when the cell is [readOnly], otherwise
  /// `null` (the colour of the surrounding text).
  Color? valueColor(GridStyle style) =>
      readOnly ? style.scheme.onSurfaceVariant : null;

  /// The status of a whole row on its collapsed card (`RowCard.status`), drawn
  /// as a list draws the icon of a status column on its cards (`DenseTable`).
  /// It shows an error of the last check in one of the row's cells or in the
  /// row itself; `null` if there is nothing to report.
  static Widget? rowStatus(BuildContext context, {required bool error}) => error
      ? Icon(
          DsIcons.error,
          key: rowErrorKey,
          size: DsSize.iconSm,
          color: Theme.of(context).colorScheme.error,
        )
      : null;

  /// The error text under a field in a row's expanded card, shown as a header
  /// field shows its error, because a finger cannot hover for a cell tooltip.
  /// Without an error it is the server [note], muted, as a header field shows
  /// its state hint; `null` if there is neither. A table cell keeps the tooltip
  /// instead, since a table row has no room under a cell.
  Widget? message(BuildContext context) {
    if (error case final text?) {
      final scheme = Theme.of(context).colorScheme;
      return Padding(
        key: messageKey,
        padding: const EdgeInsets.only(top: DsSpace.xxs),
        child: Text(
          text,
          style: DsText.caption(context).copyWith(color: scheme.error),
        ),
      );
    }
    if (note case final text?) {
      return Padding(
        key: noteKey,
        padding: const EdgeInsets.only(top: DsSpace.xxs),
        child: Text(text, style: DsText.captionMuted(context)),
      );
    }
    return null;
  }

  /// The tooltip of the cell: its error, else the [note] of the server.
  String? get tooltip => error ?? note;

  /// Key of the error text under a card field ([message]).
  static const messageKey = Key('cell-marks-message');

  /// Key of the [note] under a field of a card ([message]).
  static const noteKey = Key('cell-marks-note');

  /// Key of the error mark of a row ([rowStatus]).
  static const rowErrorKey = Key('cell-marks-row-error');

  @override
  bool operator ==(Object other) =>
      other is GridCellMarks &&
      other.cursor == cursor &&
      other.error == error &&
      other.note == note &&
      other.invalid == invalid &&
      other.requiredEmpty == requiredEmpty &&
      other.explained == explained &&
      other.readOnly == readOnly;

  @override
  int get hashCode => Object.hash(
    cursor,
    error,
    note,
    invalid,
    requiredEmpty,
    explained,
    readOnly,
  );

  @override
  String toString() =>
      'GridCellMarks(${[if (cursor) 'cursor', if (error != null) 'error: $error', if (note != null) 'note: $note', if (invalid) 'invalid', if (requiredEmpty) 'requiredEmpty', if (explained) 'explained', if (readOnly) 'readOnly'].join(', ')})';
}

/// Draws the marks over [child], the cell box framed by [GridCellMarks.border]:
/// the corner mark of an explained value, and the error (or, without one, the
/// server note) as the cell tooltip.
///
/// Where the tree shape matters to the editor in the cell, it stays the same
/// when a mark appears or disappears:
/// * [explainable]: the cell may at some point get the corner mark (the grid
///   explains values), so the wrapper is always there;
/// * [editing]: the cell holds an editor, so it never gains or loses a tooltip.
///   The wrapper would rebuild the text field, which drops the focus and the
///   digits typed next (for example when a recalculation clears a posting error
///   while the quantity is being typed). The frame shows its error.
class GridCellMarked extends StatelessWidget {
  const GridCellMarked({
    super.key,
    required this.marks,
    required this.child,
    this.explainable = false,
    this.editing = false,
  });

  final GridCellMarks marks;
  final Widget child;
  final bool explainable;
  final bool editing;

  @override
  Widget build(BuildContext context) {
    final marked = explainable || marks.explained
        ? ExplainMark(marked: marks.explained, child: child)
        : child;
    final tip = marks.tooltip;
    if (editing || tip == null) return marked;
    return Tooltip(message: tip, child: marked);
  }
}
