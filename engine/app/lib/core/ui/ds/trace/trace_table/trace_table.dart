/// The table of a calculation trace («Пояснення розрахунку»).
library;

import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../format/plural.dart';
import '../../../../models/trace.dart';
import '../../grid/grid_style.dart';
import '../../page/section_title/section_title.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_text.dart';
import '../trace_format.dart';
import '../trace_style.dart';

/// A table of a calculation trace (the months of an average, the consumer price
/// indices, the batches of a write-off) with its totals line and a note if the
/// server cut the table. It looks like every grid of the client ([GridStyle])
/// and is `grid:explanation.<code>` in the semantics tree, with its rows as
/// `…/<n>`.
///
/// Every place that shows a calculation table (the breakdown of a closing step
/// in its diagnostic; the card of an explanation of another edition) draws it
/// the same way: [gridId] is its identifier in the semantics tree
/// (`grid:explanation.<code>`).
///
/// No cell is cut: a column is as wide as its widest value, and its header
/// wraps between words. A table wider than the card scrolls sideways inside its
/// own box; one longer than [DsTrace.tableMaxRows] rows scrolls down under a
/// fixed header. Such a table takes the keyboard focus, and the arrows, PgUp /
/// PgDn, Home and End scroll it.
class DsTraceTable extends StatefulWidget {
  const DsTraceTable({super.key, required this.table, required this.gridId});

  final TraceTable table;
  final String gridId;

  @override
  State<DsTraceTable> createState() => _DsTraceTableState();
}

class _DsTraceTableState extends State<DsTraceTable> {
  final _horizontal = ScrollController();
  final _vertical = ScrollController();
  final _focus = FocusNode(debugLabel: 'DsTraceTable');

  /// What the columns need, measured once per table and text style: the width
  /// of the widest cell or the longest word of the header (the narrowest the
  /// column can be) and the width of the whole header on one line (as wide as
  /// the column wants to be).
  List<({double min, double wish})>? _measured;
  Object? _measuredFor;

  TraceTable get _table => widget.table;

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
  }

  @override
  void dispose() {
    _focus.dispose();
    _horizontal.dispose();
    _vertical.dispose();
    super.dispose();
  }

  void _onFocus() => setState(() {});

  bool _numeric(int column) =>
      TraceFormat.isNumeric(_table.columns[column].unit);

  /// The text of a cell: the unit is in the header, so a cell is a bare
  /// number.
  String _cell(int row, int column) => switch (_table.cell(row, column)) {
    final v? => TraceFormat.value(v, unit: false),
    null => '',
  };

  /// The totals row text under [column]. The first column shows «Разом» if it
  /// has no total.
  String _total(int column) {
    final total = _table.total(_table.columns[column].key);
    if (total != null) return TraceFormat.value(total, unit: false);
    return column == 0 ? 'Разом' : '';
  }

  List<({double min, double wish})> _measure(BuildContext context) {
    final base = DefaultTextStyle.of(context).style;
    final grid = GridStyle.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final direction = Directionality.of(context);
    final token = (_table, base, scaler);
    if (_measured case final known? when _measuredFor == token) return known;
    double width(String text, TextStyle style) {
      if (text.isEmpty) return 0;
      final painter = TextPainter(
        text: TextSpan(text: text, style: style),
        textDirection: direction,
        textScaler: scaler,
        maxLines: 1,
      )..layout();
      final w = painter.width;
      painter.dispose();
      return w;
    }

    final header = base.merge(grid.headerText());
    final total = base.merge(grid.totalText);
    const padding = 2 * DsGrid.cellPaddingX;
    final out = [
      for (final (c, column) in _table.columns.indexed)
        () {
          final cell = base.merge(grid.cellText(numeric: _numeric(c)));
          var min = 0.0;
          for (final word in column.label.split(RegExp(r'\s+'))) {
            min = math.max(min, width(word, header));
          }
          for (var r = 0; r < _table.rows.length; r++) {
            min = math.max(min, width(_cell(r, c), cell));
          }
          if (_table.totals.isNotEmpty) {
            min = math.max(min, width(_total(c), total));
          }
          // A pixel for the rounding of the text layout.
          return (
            min: (min + padding + 1).ceilToDouble(),
            wish: (math.max(min, width(column.label, header)) + padding + 1)
                .ceilToDouble(),
          );
        }(),
    ];
    _measured = out;
    _measuredFor = token;
    return out;
  }

  /// Column widths for the [available] width. No column gets less than it
  /// needs; the spare space first unwraps the headers, and the rest is shared
  /// evenly.
  List<double> _widths(BuildContext context, double available) {
    final measured = _measure(context);
    if (measured.isEmpty) return const [];
    final needed = measured.fold(0.0, (sum, m) => sum + m.min);
    var spare = available - needed;
    if (spare <= 0) return [for (final m in measured) m.min];
    final wishes = measured.fold(0.0, (sum, m) => sum + (m.wish - m.min));
    final share = wishes <= 0 ? 0.0 : math.min(1.0, spare / wishes);
    spare -= wishes * share;
    final even = math.max(0.0, spare) / measured.length;
    return [for (final m in measured) m.min + (m.wish - m.min) * share + even];
  }

  bool get _scrollsDown => _table.rows.length > DsTrace.tableMaxRows;

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    bool move(ScrollController controller, double Function(ScrollPosition) to) {
      if (!controller.hasClients) return false;
      final position = controller.position;
      final target = to(position)
          .clamp(position.minScrollExtent, position.maxScrollExtent);
      if (target == position.pixels) return false;
      controller.jumpTo(target);
      return true;
    }

    const step = DsTrace.scrollStep;
    // A key the table can no longer act on passes to the card: the arrows leave
    // the table, PgDn scrolls the card.
    final moved = switch (key) {
      LogicalKeyboardKey.arrowDown => move(_vertical, (p) => p.pixels + step),
      LogicalKeyboardKey.arrowUp => move(_vertical, (p) => p.pixels - step),
      LogicalKeyboardKey.arrowRight => move(
        _horizontal,
        (p) => p.pixels + 2 * step,
      ),
      LogicalKeyboardKey.arrowLeft => move(
        _horizontal,
        (p) => p.pixels - 2 * step,
      ),
      LogicalKeyboardKey.pageDown => move(
        _vertical,
        (p) => p.pixels + p.viewportDimension,
      ),
      LogicalKeyboardKey.pageUp => move(
        _vertical,
        (p) => p.pixels - p.viewportDimension,
      ),
      LogicalKeyboardKey.home =>
        move(_vertical, (p) => p.minScrollExtent) |
            move(_horizontal, (p) => p.minScrollExtent),
      LogicalKeyboardKey.end =>
        move(_vertical, (p) => p.maxScrollExtent) |
            move(_horizontal, (p) => p.maxScrollExtent),
      _ => false,
    };
    return moved ? KeyEventResult.handled : KeyEventResult.ignored;
  }

  Widget _cells(
    List<double> widths,
    Widget Function(int column) cell, {
    EdgeInsets padding = DsGrid.cellPadding,
  }) => Row(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      for (var c = 0; c < widths.length; c++)
        SizedBox(
          width: widths[c],
          child: Padding(
            padding: padding,
            child: Align(
              alignment: _numeric(c)
                  ? Alignment.centerRight
                  : Alignment.centerLeft,
              child: cell(c),
            ),
          ),
        ),
    ],
  );

  Widget _row(GridStyle style, List<double> widths, int row) => withSemanticsId(
    '${widget.gridId}/$row',
    Container(
      height: DsGrid.rowHeight,
      // Opaque, like `SimpleTable` rows, so the stripes look the same on a card
      // and on a page.
      color: style.rowColor(row) ?? style.scheme.surface,
      child: _cells(
        widths,
        (c) => Text(
          _cell(row, c),
          maxLines: 1,
          softWrap: false,
          style: style.cellText(numeric: _numeric(c)),
        ),
      ),
    ),
  );

  @override
  Widget build(BuildContext context) {
    final style = GridStyle.of(context);
    final scheme = Theme.of(context).colorScheme;
    final rows = _table.rows.length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        if (_table.label.isNotEmpty) ...[
          SectionTitle.minor(_table.label, maxLines: 3),
          const SizedBox(height: DsTrace.rowGap),
        ],
        LayoutBuilder(
          builder: (context, constraints) {
            // The frame takes one pixel on each side.
            final available = constraints.maxWidth - 2;
            final widths = _widths(context, available);
            final total = widths.fold(0.0, (sum, w) => sum + w);
            final sideways = total > available + 0.5;
            final scrolls = sideways || _scrollsDown;
            final body = _scrollsDown
                ? SizedBox(
                    height: DsTrace.tableMaxRows * DsGrid.rowHeight,
                    child: ListView.builder(
                      controller: _vertical,
                      itemExtent: DsGrid.rowHeight,
                      itemCount: rows,
                      itemBuilder: (context, r) => _row(style, widths, r),
                    ),
                  )
                : Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      for (var r = 0; r < rows; r++) _row(style, widths, r),
                    ],
                  );
            final grid = SizedBox(
              width: total,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                mainAxisSize: MainAxisSize.min,
                children: [
                  DecoratedBox(
                    decoration: style.headerDecoration,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        minHeight: DsGrid.headerHeight,
                      ),
                      child: IntrinsicHeight(
                        child: _cells(
                          widths,
                          (c) => Text(
                            _table.columns[c].label,
                            textAlign: _numeric(c)
                                ? TextAlign.right
                                : TextAlign.left,
                            style: style.headerText(),
                          ),
                          padding: DsGrid.headerPadding,
                        ),
                      ),
                    ),
                  ),
                  body,
                  if (_table.totals.isNotEmpty)
                    Container(
                      key: ValueKey('${widget.gridId}:totals'),
                      height: DsGrid.footerHeight,
                      decoration: style.footerDecoration,
                      child: _cells(
                        widths,
                        (c) => Text(
                          _total(c),
                          maxLines: 1,
                          softWrap: false,
                          style: style.totalText,
                        ),
                      ),
                    ),
                ],
              ),
            );
            return withSemanticsId(
              widget.gridId,
              Focus(
                focusNode: _focus,
                canRequestFocus: scrolls,
                skipTraversal: !scrolls,
                onKeyEvent: _onKey,
                child: DecoratedBox(
                  position: DecorationPosition.foreground,
                  decoration: BoxDecoration(
                    border: Border.all(
                      color: _focus.hasFocus
                          ? scheme.primary
                          : scheme.outlineVariant,
                    ),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.all(1),
                    child: sideways
                        ? Scrollbar(
                            controller: _horizontal,
                            thumbVisibility: true,
                            child: SingleChildScrollView(
                              controller: _horizontal,
                              scrollDirection: Axis.horizontal,
                              child: grid,
                            ),
                          )
                        : grid,
                  ),
                ),
              ),
            );
          },
        ),
        if (_table.truncated)
          Padding(
            padding: const EdgeInsets.only(top: DsTrace.rowGap),
            child: Text(
              switch (_table.rowCount) {
                final total? when total > _table.rows.length =>
                  'Показано ${_table.rows.length} з '
                      '${counted(total, 'рядка', 'рядків', 'рядків')}; '
                      'підсумки — за всіма рядками.',
                _ =>
                  'Таблицю скорочено: показано перші '
                      '${counted(rows, 'рядок', 'рядки', 'рядків')}.',
              },
              key: const Key('explanation-table-cut'),
              style: DsText.captionMuted(context),
            ),
          ),
      ],
    );
  }
}
