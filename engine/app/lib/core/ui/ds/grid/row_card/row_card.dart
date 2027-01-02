import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../../input_mode/finger_long_press/finger_long_press.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../icons/glass_icon/glass_icon.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_tokens.dart';
import '../cell_marks/cell_marks.dart';
import '../grid_style.dart';
import 'row_card_spec.dart';

export 'grid_layout.dart';
export 'row_card_spec.dart';

/// A row command in the header of an expanded [RowCard]: «Копіювати»,
/// «Видалити», «Вгору», «Вниз», the same commands as on the grid panel, with
/// the same shortcuts in the [tooltip] (`AppCommands.withKey`).
class RowCardAction {
  const RowCardAction({
    required this.id,
    required this.tooltip,
    required this.icon,
    required this.onPressed,
  });

  /// `action:<id>` in the semantics tree; also the key of the button.
  final String id;
  final String tooltip;
  final IconData icon;

  /// `null` if the command is not available now.
  final VoidCallback? onPressed;
}

/// A grid row drawn as a card: the cards layout of `DenseTable` and
/// `TableSectionGrid`.
///
/// **Collapsed** (a list, a journal, a row of a tabular section other than the
/// current one): a low two-line card of fixed height ([collapsedHeight]) with
/// the row number on the left, the state icon and the title, the amount on the
/// right and the second line below them. [spec] decides what goes where
/// ([RowCardSpec.of], from the columns); the texts are [valueOf]`(column)`.
///
/// **Expanded** ([expanded], the current row of a tabular section): a framed
/// card whose header holds the number, the state, the title and the row
/// commands ([actions]). Under the header is the [body], the row form that the
/// engine builds (the editors of its cells).
///
/// The look comes from `GridStyle`, as for a grid row: the stripe and the
/// selection colour ([position], [selected], [focused]), the bar of a selected
/// row, the error frame ([error]) and the row number style. The card draws
/// itself and reports gestures; the engine decides what a tap, a double tap or
/// a long press does.
///
/// Semantics: the card is the node [semanticsId] (`grid:<id>/<p>` in a list,
/// the row in a table). The part that shows a column with a [RowCardColumn.id]
/// is the node [cellId]`(column)`, by default `<semanticsId>/<id>`, the same
/// address that the cell has in the table layout.
class RowCard extends StatelessWidget {
  const RowCard({
    super.key,
    required this.spec,
    required this.valueOf,
    this.number,
    this.picture,
    this.status,
    this.position = 0,
    this.selected = false,
    this.focused = true,
    this.error = false,
    this.expanded = false,
    this.actions = const [],
    this.body,
    this.textStyle,
    this.onTap,
    this.onDoubleTap,
    this.onLongPressStart,
    this.semanticsId,
    this.cellId,
  });

  /// Which columns make the card.
  final RowCardSpec spec;

  /// The text of column `i` (an index into [RowCardSpec.columns]) of this
  /// row, as the table layout shows it in its cell.
  final String Function(int column) valueOf;

  /// The row number shown on the left (from 1); `null` shows none.
  final int? number;

  /// The picture of what the row is, at the start of the card (the section a
  /// document belongs to). Its text says the same. The state of such a card is at
  /// the end of its second line: beside the title a word of a state would leave no
  /// room for the title.
  final GlassIconData? picture;

  /// The side of [picture].
  static const double pictureSize = 34;

  /// The row state (the icon of a state column, an error or warning mark:
  /// `GridCellMarks.rowStatus`), drawn before the title at the size of a small
  /// icon.
  final Widget? status;

  /// The displayed position of the row: odd positions get the stripe of a
  /// theme with stripes.
  final int position;

  /// Whether this is the current row; [focused] is whether the grid has the
  /// keyboard focus.
  final bool selected;
  final bool focused;

  /// The row has an error: the card is framed in the error colour.
  final bool error;

  /// The expanded card of the current row with [body].
  final bool expanded;

  /// Row commands in the header of the expanded card.
  final List<RowCardAction> actions;

  /// The form of the row inside the expanded card.
  final Widget? body;

  /// Merged into the texts of the card: a row marked for deletion
  /// (`GridStyle.deletedRowText`), the style of a row of a list.
  final TextStyle? textStyle;

  /// Gestures on the collapsed card, or on the header of the expanded one.
  final VoidCallback? onTap;
  final VoidCallback? onDoubleTap;

  /// A long press with a finger or a pen, with its position (the row menu opens
  /// there). The mouse never produces one ([FingerLongPress]): a slow click is
  /// still a click and expands the card.
  final GestureLongPressStartCallback? onLongPressStart;

  /// The card's node in the semantics tree; `null` for none.
  final String? semanticsId;

  /// The node of the part that shows column `i`; by default
  /// `<semanticsId>/<id>` for a column with a [RowCardColumn.id] and none
  /// otherwise. A tabular section passes `table:<name>/<row>/field:<name>`.
  final String? Function(int column)? cellId;

  /// Vertical padding of a collapsed card and of the header of an expanded
  /// one.
  static const double paddingY = DsSpace.xs;

  /// Height of a line of a card.
  static const double lineHeight = DsLineHeight.body;

  /// Gap between the two lines.
  static const double lineGap = DsSpace.xxs;

  /// The single height of every collapsed card: two lines plus padding. A lazy
  /// list of cards lays them out by it (`itemExtent`), as a table does by its
  /// row height.
  static const double collapsedHeight = 2 * paddingY + 2 * lineHeight + lineGap;

  /// Height of the header line of an expanded card, with room for the dense
  /// buttons of the row commands.
  static const double expandedHeaderHeight = DsSize.iconButtonDense;

  /// Width of the row number.
  static const double numberWidth = DsSize.control;

  /// Gap between the parts of a line (the title and the amount, the state
  /// and the title).
  static const double gap = DsSpace.md;

  /// The widths of the parts of a line [room] wide whose texts are [natural]
  /// wide. If all parts fit, each gets its natural width; otherwise the parts
  /// narrower than an even share keep their width and the others split what is
  /// left evenly. Never below zero.
  static List<double> shareLine(List<double> natural, double room) {
    final total = natural.fold<double>(0, (a, b) => a + b);
    if (total <= room) return natural;
    final out = List<double?>.filled(natural.length, null);
    var budget = room < 0 ? 0.0 : room;
    var open = natural.length;
    var changed = true;
    while (changed && open > 0) {
      changed = false;
      final share = budget / open;
      for (var i = 0; i < natural.length; i++) {
        if (out[i] == null && natural[i] <= share) {
          out[i] = natural[i];
          budget -= natural[i];
          open--;
          changed = true;
        }
      }
    }
    final share = open == 0 ? 0.0 : budget / open;
    return [for (final w in out) w ?? share];
  }

  /// The texts this card shows ([RowCardSpec.contentOf]).
  RowCardContent get content => spec.contentOf(valueOf);

  String? _cellId(int column) {
    if (cellId case final f?) return f(column);
    final id = spec.columns[column].id;
    return (semanticsId == null || id == null) ? null : '$semanticsId/$id';
  }

  @override
  Widget build(BuildContext context) {
    final style = GridStyle.of(context);
    final content = this.content;
    final base = DefaultTextStyle.of(context).style
        .merge(DsText.body(context))
        .merge(textStyle);
    final titleStyle = base.copyWith(fontWeight: DsFontWeight.strong);
    final detailStyle = DsText.captionMuted(context).merge(textStyle);
    final amountStyle = base.merge(
      style.cellText(numeric: true, emphasis: true),
    );

    final state = status == null
        ? null
        : IconTheme.merge(
            data: const IconThemeData(size: DsSize.iconSm),
            child: status!,
          );
    final header = SizedBox(
      height: expanded ? expandedHeaderHeight : lineHeight,
      child: Row(
        children: [
          if (picture == null && state != null)
            Padding(
              padding: const EdgeInsetsDirectional.only(end: DsSpace.xs),
              child: state,
            ),
          Expanded(
            child: _PartsLine(
              parts: content.title,
              style: titleStyle,
              nodeOf: _cellId,
            ),
          ),
          if (!expanded && content.amount != null)
            Padding(
              padding: const EdgeInsetsDirectional.only(start: gap),
              child: withSemanticsId(
                _cellId(content.amount!.column),
                Text(
                  content.amountText,
                  maxLines: 1,
                  softWrap: false,
                  style: amountStyle,
                ),
              ),
            ),
          if (expanded)
            for (final a in actions)
              ToolbarIconButton(
                key: Key(a.id),
                icon: a.icon,
                tooltip: a.tooltip,
                dense: true,
                onPressed: a.onPressed,
              ),
        ],
      ),
    );
    final detail = SizedBox(
      height: lineHeight,
      child: Row(
        children: [
          Expanded(
            child: _PartsLine(
              parts: content.detail,
              style: detailStyle,
              nodeOf: _cellId,
            ),
          ),
          if (picture != null && state != null)
            Padding(
              padding: const EdgeInsetsDirectional.only(start: gap),
              child: state,
            ),
        ],
      ),
    );
    final lines = Row(
      children: [
        if (spec.rowNumber)
          SizedBox(
            width: numberWidth,
            child: Text(
              number == null ? '' : '$number',
              textAlign: TextAlign.center,
              style: style.rowNumberText,
            ),
          ),
        if (picture case final picture?)
          Padding(
            padding: const EdgeInsetsDirectional.only(end: DsSpace.lg),
            child: GlassIcon(picture, size: pictureSize),
          ),
        Expanded(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              header,
              if (!expanded) ...[const SizedBox(height: lineGap), detail],
            ],
          ),
        ),
      ],
    );
    final head = GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: onTap,
      onDoubleTap: onDoubleTap,
      child: FingerLongPress(
        onLongPressStart: onLongPressStart,
        child: Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: DsGrid.cellPaddingX,
            vertical: paddingY,
          ),
          child: lines,
        ),
      ),
    );

    final Widget card;
    if (expanded) {
      final shape = DsShape.of(context);
      card = DecoratedBox(
        decoration: BoxDecoration(
          color: style.scheme.surface,
          borderRadius: BorderRadius.circular(shape.radiusCard),
          border: Border.all(
            color: error ? style.scheme.error : style.colors.focusRing,
            width: DsGrid.cursorWidth,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.all(DsGrid.cursorWidth),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // The corners of the frame around it.
              ClipRRect(
                borderRadius: BorderRadius.vertical(
                  top: Radius.circular(
                    math.max(0, shape.radiusCard - DsGrid.cursorWidth),
                  ),
                ),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: style.selectionColor(focused: focused),
                    border: Border(bottom: style.divider),
                  ),
                  child: head,
                ),
              ),
              if (body case final b?)
                Padding(padding: const EdgeInsets.all(DsSpace.md), child: b),
            ],
          ),
        ),
      );
    } else {
      card = SizedBox(
        height: collapsedHeight,
        child: DecoratedBox(
          decoration: style.rowBackground(
            color: style.rowColor(selected: selected, focused: focused),
          ),
          // This decoration is painted over the card and takes no room in the
          // layout: the line between two cards (in every theme, since cards
          // have no header to rely on) or the error frame, then the bar of the
          // selected row.
          child: DecoratedBox(
            position: DecorationPosition.foreground,
            decoration: BoxDecoration(
              // The error frame of a cell (`GridCellMarks`): the same mark in
              // the table and on the card.
              border: error
                  ? const GridCellMarks(invalid: true).border(style)
                  : Border(bottom: style.divider),
            ),
            child: DecoratedBox(
              position: DecorationPosition.foreground,
              decoration: style.rowForeground(
                selected: selected,
                focused: focused,
              ),
              child: head,
            ),
          ),
        ),
      );
    }
    return withSemanticsId(semanticsId, card);
  }
}

/// One line of a card: its parts side by side, each cut with «…» only when the
/// line is too short for all of them. Short parts keep their width and long
/// ones share the rest, so «2 × 150,00» is not cut just because a long contract
/// name sits next to it. The part of a column that has a node ([nodeOf]) is
/// that node.
class _PartsLine extends StatelessWidget {
  const _PartsLine({
    required this.parts,
    required this.style,
    required this.nodeOf,
  });

  final List<RowCardPart> parts;
  final TextStyle style;
  final String? Function(int column) nodeOf;

  @override
  Widget build(BuildContext context) {
    if (parts.isEmpty) return const SizedBox.shrink();
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    double measure(String text) {
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final width = painter.width.ceilToDouble();
      painter.dispose();
      return width;
    }

    final natural = [for (final p in parts) measure(p.text)];
    final separators = [for (final p in parts) measure(p.separator)];
    return LayoutBuilder(
      builder: (context, box) {
        final room = box.maxWidth - separators.fold<double>(0, (a, b) => a + b);
        final widths = RowCard.shareLine(natural, room);
        return Row(
          children: [
            for (var i = 0; i < parts.length; i++) ...[
              if (parts[i].separator.isNotEmpty)
                Text(parts[i].separator, style: style, maxLines: 1),
              SizedBox(
                width: widths[i],
                child: withSemanticsId(
                  nodeOf(parts[i].column),
                  Text(
                    parts[i].text,
                    style: style,
                    maxLines: 1,
                    softWrap: false,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
              ),
            ],
          ],
        );
      },
    );
  }
}
