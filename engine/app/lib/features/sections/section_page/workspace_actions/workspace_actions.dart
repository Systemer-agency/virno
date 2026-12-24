import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../../../core/models/sections.dart';
import '../../../../core/models/target.dart';
import '../../../../core/ui/actions/action_menu/action_menu.dart';
import '../../../../core/ui/ds/ds.dart';
import '../../../../core/ui/input_mode/input_mode.dart';
import '../workspace_focus.dart';

/// How many actions «Створити» have a key: 1…5.
const workspaceActionKeys = 5;

/// The icon of a «Створити» action, chosen by what it opens: a button, a row of
/// a phone's sheet.
IconData workspaceActionIcon(Target target) => switch (target) {
  NewDocumentTarget() => Icons.note_add_outlined,
  ReportTarget() => Icons.table_chart_outlined,
  ProcessorTarget() => Icons.play_circle_outline,
  CatalogTarget() => Icons.menu_book_outlined,
  _ => Icons.open_in_new,
};

/// What the block of [actions] does, as its title says: «Створити», or
/// «Відкрити» in a section whose actions make no document («Довідники» with its
/// lists, «Звітність» with its reports).
String workspaceActionsVerb(List<WorkspaceAction> actions) =>
    actions.isEmpty || actions.any((a) => a.target is NewDocumentTarget)
    ? 'Створити'
    : 'Відкрити';

/// The «Створити» block of a section's workplace: a title above a grid of
/// compact cells ([ActionTile], at least [DsWorkspace.actionHeight] high), the
/// first one tonal and the first five with keys 1…5. The grid takes as many
/// columns as the width holds at [DsWorkspace.actionTileMinWidth] (`auto-fill`,
/// like the «Потребує уваги» tiles), with all cells equally wide, and fewer
/// columns if a displayed name would not fit whole in
/// [DsWorkspace.actionGridLines] lines (a third line is taken when it keeps
/// every cell in one row). At most [DsWorkspace.actionRows] rows:
/// the rest are behind «Ще N ▾» in the last cell, a menu with the same keys
/// (keys 1…5 work whether or not a cell is visible). The block is one Tab stop;
/// the arrows move through the grid in both directions and, past its edge, to
/// the block above or below.
class WorkspaceActions extends StatefulWidget {
  const WorkspaceActions({
    super.key,
    required this.actions,
    required this.onRun,
    this.onLeave,
    this.grid = false,
    this.onMore,
  });

  /// A phone: a two-column grid directly under the search, with finger-height
  /// buttons and names of up to two lines, at most
  /// [DsWorkspace.actionGridShown], then «Ще N». A width that holds fewer than
  /// two cells of a wider window is laid out the same way.
  final bool grid;

  /// The grid's «Ще»: opens the sheet with every action and type of the
  /// section; if `null` (a section that makes no documents), «Ще» is the menu of
  /// the actions that did not fit, and one action too many is simply shown.
  final VoidCallback? onMore;

  final List<WorkspaceAction> actions;
  final ValueChanged<WorkspaceAction> onRun;

  /// An arrow past the edge of the buttons: to the block above or below.
  final void Function({required bool up})? onLeave;

  @override
  State<WorkspaceActions> createState() => WorkspaceActionsState();
}

class WorkspaceActionsState extends State<WorkspaceActions> {
  final _focus = RovingFocus('workspace-actions');

  /// Moves keyboard focus to the button where Tab stops; `false` if there is
  /// none.
  bool focus({bool last = false}) => _focus.focus(last: last);

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  /// The «Ще ▾» key used in tests.
  static const moreKey = Key('ws-actions-more');

  @override
  Widget build(BuildContext context) {
    final actions = widget.actions;
    final touch = InputModeScope.of(context) == InputMode.touch;
    if (widget.grid) return _grid(actions);
    return LayoutBuilder(
      builder: (context, box) {
        final width = box.maxWidth;
        final (:columns, :lines) = _layout(context, width, touch: touch);
        // A width that holds fewer than two cells gets the phone grid.
        if (columns < 2 && actions.length > 1) return _grid(actions);
        final capacity = columns * DsWorkspace.actionRows;
        final over = actions.length > capacity;
        final shown = over ? capacity - 1 : actions.length;
        final cells = <Widget>[
          for (final (i, a) in actions.take(shown).indexed)
            _tile(a, i, lines: lines),
          if (over)
            Builder(
              builder: (context) => ActionTile.more(
                key: moreKey,
                count: actions.length - shown,
                verb: _verb,
                focusNode: _focus.node(shown),
                semanticsId: 'action:ws-actions-more',
                onPressed: () {
                  final box = context.findRenderObject() as RenderBox?;
                  if (box == null) return;
                  unawaited(
                    _more(
                      context,
                      box.localToGlobal(box.size.bottomLeft(Offset.zero)),
                      from: shown,
                    ),
                  );
                },
              ),
            ),
        ];
        _focus.keep(cells.length);
        final cell = _cellWidth(width, columns);
        return Focus(
          canRequestFocus: false,
          skipTraversal: true,
          onKeyEvent: (_, e) => _focus.onKey(
            e,
            count: cells.length,
            columns: columns,
            onLeave: widget.onLeave,
          ),
          child: Column(
            key: const Key('ws-actions-cells'),
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SectionTitle(_verb, key: const Key('ws-actions-title')),
              const SizedBox(height: DsWorkspace.titleGap),
              // Grid rows: the cells in a row are as tall as its tallest one
              // (with larger text), and all cells are equally wide; in an
              // incomplete row the cells stay in their columns.
              for (var r = 0; r * columns < cells.length; r++) ...[
                if (r > 0) const SizedBox(height: _gap),
                IntrinsicHeight(
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      for (
                        var i = r * columns;
                        i < cells.length && i < (r + 1) * columns;
                        i++
                      ) ...[
                        if (i > r * columns) const SizedBox(width: _gap),
                        SizedBox(width: cell, child: cells[i]),
                      ],
                    ],
                  ),
                ),
              ],
            ],
          ),
        );
      },
    );
  }

  /// The two-column grid (a phone, or a width that holds fewer than two cells
  /// of a wider window): at most [DsWorkspace.actionGridShown] finger-height
  /// buttons (a two-line name makes its button taller), then «Ще N» in the next
  /// cell.
  Widget _grid(List<WorkspaceAction> actions) {
    // «Ще 1» would take the very cell of the action it hides.
    final spare = widget.onMore == null ? 1 : 0;
    final over = actions.length > DsWorkspace.actionGridShown + spare;
    final shown = over ? DsWorkspace.actionGridShown : actions.length;
    final more = over || widget.onMore != null;
    final cells = <Widget>[
      for (final (i, a) in actions.take(shown).indexed) _tile(a, i, tall: true),
      if (more)
        Builder(
          builder: (context) => ActionTile.more(
            key: moreKey,
            count: actions.length - shown,
            verb: _verb,
            tall: true,
            focusNode: _focus.node(shown),
            semanticsId: 'action:ws-actions-more',
            onPressed: () {
              if (widget.onMore case final open?) return open();
              final box = context.findRenderObject() as RenderBox?;
              if (box == null) return;
              unawaited(
                _more(
                  context,
                  box.localToGlobal(box.size.bottomLeft(Offset.zero)),
                  from: shown,
                ),
              );
            },
          ),
        ),
    ];
    _focus.keep(cells.length);
    const columns = 2;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: (_, e) => _focus.onKey(
        e,
        count: cells.length,
        columns: columns,
        onLeave: widget.onLeave,
      ),
      child: Column(
        key: const Key('ws-actions-grid'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SectionTitle(_verb, key: const Key('ws-actions-title')),
          const SizedBox(height: DsWorkspace.titleGap),
          for (var r = 0; r * columns < cells.length; r++) ...[
            if (r > 0) const SizedBox(height: _gap),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                for (var c = 0; c < columns; c++) ...[
                  if (c > 0) const SizedBox(width: _gap),
                  Expanded(
                    child: r * columns + c < cells.length
                        ? cells[r * columns + c]
                        : const SizedBox.shrink(),
                  ),
                ],
              ],
            ),
          ],
        ],
      ),
    );
  }

  Widget _tile(
    WorkspaceAction a,
    int i, {
    bool tall = false,
    int lines = DsWorkspace.actionGridLines,
  }) => ActionTile(
    tall: tall,
    lines: lines,
    verb: _verb,
    key: Key('ws-action-${a.code}'),
    label: a.label,
    hint: a.hint,
    icon: workspaceActionIcon(a.target),
    primary: i == 0,
    // The icon on the main button alone: more names fit.
    showIcon: i == 0,
    shortcut: _keyOf(i),
    focusNode: _focus.node(i),
    semanticsId: 'tile:create.${a.code}',
    onPressed: () => widget.onRun(a),
  );

  static const double _gap = DsSpace.md;

  String get _verb => workspaceActionsVerb(widget.actions);

  String? _keyOf(int i) => i < workspaceActionKeys ? '${i + 1}' : null;

  /// The width of one cell when [width] is split into [columns] columns.
  static double _cellWidth(double width, int columns) =>
      (width - _gap * (columns - 1)) / columns;

  /// The columns of a grid [width] wide and the most lines of a name in them:
  /// as many columns as hold cells of [DsWorkspace.actionTileMinWidth], fewer
  /// while a name shown in them would not fit whole in
  /// [DsWorkspace.actionGridLines] lines (a word is never broken across lines).
  /// If [DsWorkspace.actionRowLines] lines put every action in one row, the
  /// names take them. For a name too long for any column count, the maximum
  /// number of columns is kept and the name ends with «…» (shown whole in its
  /// tooltip).
  ({int columns, int lines}) _layout(
    BuildContext context,
    double width, {
    required bool touch,
  }) {
    final most = ((width + _gap) / (DsWorkspace.actionTileMinWidth + _gap))
        .floor();
    final actions = widget.actions;
    const usual = DsWorkspace.actionGridLines;
    if (most < 2 || actions.isEmpty) {
      return (columns: most < 1 ? 1 : most, lines: usual);
    }
    final direction = Directionality.of(context);
    final scaler = MediaQuery.textScalerOf(context);
    final style = DsText.strong(context);
    TextPainter paint(String s, {int? lines, double? room}) => TextPainter(
      text: TextSpan(text: s, style: style),
      textDirection: direction,
      textScaler: scaler,
      maxLines: lines,
    )..layout(maxWidth: room ?? double.infinity);
    // The widest word of each name: a cell narrower than it would break the
    // word.
    final words = [
      for (final a in actions)
        a.label.split(' ').fold<double>(0, (w, word) {
          final p = paint(word);
          final width = p.width;
          p.dispose();
          return width > w ? width : w;
        }),
    ];
    bool fits(int i, double cell, int lines) {
      final room =
          cell -
          ActionTile.chrome(
            context,
            key: touch ? null : _keyOf(i),
            hasIcon: i == 0,
          );
      if (words[i] > room) return false;
      final p = paint(actions[i].label, lines: lines, room: room);
      final whole = !p.didExceedMaxLines;
      p.dispose();
      return whole;
    }

    int columns(int lines) {
      for (var c = most; c >= 2; c--) {
        final capacity = c * DsWorkspace.actionRows;
        final shown = actions.length > capacity ? capacity - 1 : actions.length;
        final cell = _cellWidth(width, c);
        var all = true;
        for (var i = 0; i < shown && all; i++) {
          all = fits(i, cell, lines);
        }
        if (all) return c;
      }
      return most;
    }

    final grid = columns(usual);
    if (grid < actions.length) {
      const dense = DsWorkspace.actionRowLines;
      final row = columns(dense);
      if (row >= actions.length) return (columns: row, lines: dense);
    }
    return (columns: grid, lines: usual);
  }

  /// «Ще ▾»: the actions that did not fit, with their keys.
  Future<void> _more(
    BuildContext context,
    Offset position, {
    required int from,
  }) => showEntryMenu(
    context,
    position: position,
    entries: [
      for (final (i, a) in widget.actions.indexed)
        if (i >= from)
          ActionMenuEntry(
            id: 'ws-action-${a.code}',
            label: a.label,
            icon: workspaceActionIcon(a.target),
            hint: a.hint,
            keys: _keyOf(i),
            onPressed: () => widget.onRun(a),
          ),
    ],
  );
}
