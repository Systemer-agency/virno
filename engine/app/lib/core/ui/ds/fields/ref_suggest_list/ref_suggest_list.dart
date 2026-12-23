import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../../input_mode/input_mode.dart';
import '../../grid/grid_style.dart';
import '../../page/busy_bar/busy_bar.dart';
import '../../text/match_text/match_text.dart';
import '../../tokens/ds_colors.dart';
import '../../tokens/ds_text.dart';
import '../../tokens/ds_shape.dart';
import '../../tokens/ds_tokens.dart';

/// One row of [RefSuggestList]: a value a reference field may take.
class RefSuggestion {
  const RefSuggestion({
    required this.id,
    required this.display,
    String? title,
    this.detail = '',
    this.selectable = true,
  }) : title = title ?? display;

  /// The value of the field (an id, an account code).
  final String id;

  /// The representation the field shows once chosen.
  final String display;

  /// The row's text («361 Розрахунки з вітчизняними покупцями»).
  final String title;

  /// What tells the row from its namesakes: the code, ЄДРПОУ.
  final String detail;

  /// `false` if the row is shown but cannot be chosen (a parent account).
  final bool selectable;
}

/// The list shown under a reference field while the user types («набір тексту
/// одразу показує підказки»): up to [maxRows] matches from the server's search,
/// each with its code and `summary` fields on the right, and two permanent
/// rows: «Створити „текст“ — Ins» (when the catalog can create) and «Відкрити
/// список — F4», the full picker.
///
/// The list never takes the focus: the field keeps it and moves the [cursor]
/// with ↑ ↓, and a click on a row invokes its callback and leaves the focus
/// where it was. Cursor positions run over the matches first, then the create
/// row ([createIndex]), then «Відкрити список» ([openListIndex]).
///
/// With [maxHeight] (the space between the field and the edge of the window or
/// the on-screen keyboard) the matches scroll, the row under the cursor stays
/// in view, and the two permanent rows stay at the bottom, so «Створити» and
/// «Відкрити список» are always reachable. In touch mode the permanent rows
/// show no keys.
class RefSuggestList extends StatelessWidget {
  const RefSuggestList({
    super.key,
    required this.rows,
    required this.cursor,
    required this.query,
    required this.loading,
    required this.canCreate,
    required this.onRow,
    required this.onOpenList,
    this.onCreate,
    this.createRefused,
    this.total,
    this.error,
    this.maxHeight,
  });

  /// How many matches the list shows.
  static const maxRows = 8;

  /// Height of a row.
  static const double rowHeight = DsSize.gridRow + DsSpace.xxs;

  /// The list is at least this wide, even under a narrow field, except on a
  /// phone, where it is as wide as the screen (`RefSuggestController`).
  static const double minWidth = 360;

  /// The least height of a list kept inside [maxHeight]: a match and the
  /// two permanent rows.
  static double get minHeight => heightOf(1);

  /// The share of a row the detail (the code and the summary fields) may
  /// take; a longer one is cut.
  static const double detailShare = 0.6;

  /// The height of a list with [rows] matches (a status line without
  /// any), its two permanent rows and its border.
  static double heightOf(int rows) =>
      (rows.clamp(1, maxRows) + 2) * rowHeight + DsSpace.sm;

  final List<RefSuggestion> rows;

  /// The cursor position, or `-1` if none (a list opened without typed text,
  /// before ↑ ↓).
  final int cursor;

  /// The typed text: named in the create row.
  final String query;

  /// The list for [query] is on its way.
  final bool loading;
  final bool canCreate;

  /// Why the create row is unavailable (a missing right): the row stays, muted,
  /// and its hint gives the reason. `null` if it is available.
  final String? createRefused;

  /// How many items match on the server (more than [rows] shows).
  final int? total;
  final String? error;
  final ValueChanged<int> onRow;
  final VoidCallback? onCreate;
  final VoidCallback onOpenList;

  /// The maximum height of the list; `null` means as tall as its rows.
  final double? maxHeight;

  /// Cursor position of the create row; `-1` without it.
  int get createIndex => canCreate ? rows.length : -1;

  /// Cursor position of «Відкрити список».
  int get openListIndex => rows.length + (canCreate ? 1 : 0);

  /// Positions the cursor can take.
  int get length => openListIndex + 1;

  /// The label of the create row.
  String get createLabel {
    final q = query.trim();
    return q.isEmpty ? 'Створити' : 'Створити «$q»';
  }

  /// The label of «Відкрити список», with the number of matches when not
  /// all of them fit.
  String get openListLabel {
    final total = this.total;
    return total != null && total > rows.length
        ? 'Відкрити список · $total'
        : 'Відкрити список';
  }

  /// The message shown instead of rows; `null` when there are rows.
  String? get status {
    if (rows.isNotEmpty) return null;
    if (error != null) return error;
    return loading ? 'Пошук…' : 'Нічого не знайдено';
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final grid = GridStyle.of(context);
    final status = this.status;
    final keys = InputModeScope.of(context) != InputMode.touch;
    final bounded = maxHeight != null;
    final matches = [
      for (final (i, row) in rows.indexed)
        _Row(
          selected: i == cursor,
          reveal: bounded,
          color: grid.selectionColor(focused: true),
          onTap: row.selectable ? () => onRow(i) : null,
          // The detail takes at most its share of the row and is cut
          // with «…»; the title has the rest.
          child: LayoutBuilder(
            builder: (context, box) => Row(
              children: [
                Expanded(
                  // What the search found in the title is highlighted;
                  // the server finds by parts of words, so the
                  // loose ranks are not shown.
                  child: MatchText.query(
                    row.title,
                    query,
                    fuzzy: false,
                    selected: i == cursor,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: row.selectable
                        ? DsText.body(context)
                        : DsText.muted(context),
                  ),
                ),
                if (row.detail.isNotEmpty) ...[
                  const SizedBox(width: DsSpace.lg),
                  ConstrainedBox(
                    constraints: BoxConstraints(
                      maxWidth: box.maxWidth * RefSuggestList.detailShare,
                    ),
                    child: Text(
                      row.detail,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: DsText.captionMuted(context).tabular,
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
    ];
    final list = Material(
      elevation: DsShape.of(context).elevationMenu,
      color: DsColors.of(context).overlay,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(DsShape.of(context).radiusCard),
        side: BorderSide(color: scheme.outlineVariant),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          BusyBar(busy: loading),
          if (status != null)
            _Line(
              child: Text(
                status,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: error != null
                    ? DsText.body(context).copyWith(color: scheme.error)
                    : DsText.muted(context),
              ),
            ),
          if (bounded)
            Flexible(
              child: SingleChildScrollView(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: matches,
                ),
              ),
            )
          else
            ...matches,
          Divider(height: 1, color: scheme.outlineVariant),
          if (canCreate)
            Tooltip(
              message: createRefused ?? '',
              child: _Row(
                key: const Key('ref-suggest-create'),
                selected: cursor == createIndex,
                color: grid.selectionColor(focused: true),
                onTap: onCreate,
                child: _Command(
                  icon: createRefused == null ? Icons.add : Icons.lock_outline,
                  label: createLabel,
                  keyHint: keys ? AppCommands.hint(AppCommands.create) : null,
                  accent: createRefused == null,
                ),
              ),
            ),
          _Row(
            key: const Key('ref-suggest-open-list'),
            selected: cursor == openListIndex,
            color: grid.selectionColor(focused: true),
            onTap: onOpenList,
            child: _Command(
              icon: Icons.more_horiz,
              label: openListLabel,
              keyHint: keys
                  ? AppCommands.hint(
                      const SingleActivator(LogicalKeyboardKey.f4),
                    )
                  : null,
            ),
          ),
        ],
      ),
    );
    final most = maxHeight;
    return most == null
        ? list
        : ConstrainedBox(
            constraints: BoxConstraints(maxHeight: most),
            child: list,
          );
  }
}

class _Line extends StatelessWidget {
  const _Line({required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Container(
    height: RefSuggestList.rowHeight,
    alignment: AlignmentDirectional.centerStart,
    padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
    child: child,
  );
}

/// A row of the list, under the cursor or not; a click leaves the focus in the
/// field. With [reveal] (when the matches scroll), the row that gets the cursor
/// scrolls into view, but only within the scroll of the matches. The list is
/// drawn in the overlay, but in the widget tree it sits under the field, so
/// `Scrollable.ensureVisible` would go on to the scroll views around the field
/// and move them to the row's position in the overlay: a table wider than its
/// space would slide sideways and hide «№» as soon as the list under a cell put
/// a row under the cursor.
class _Row extends StatefulWidget {
  const _Row({
    super.key,
    required this.selected,
    required this.color,
    required this.onTap,
    required this.child,
    this.reveal = false,
  });

  final bool selected;
  final bool reveal;
  final Color color;
  final VoidCallback? onTap;
  final Widget child;

  @override
  State<_Row> createState() => _RowState();
}

class _RowState extends State<_Row> {
  @override
  void initState() {
    super.initState();
    if (widget.selected) _reveal();
  }

  @override
  void didUpdateWidget(_Row old) {
    super.didUpdateWidget(old);
    if (widget.selected && !old.selected) _reveal();
  }

  void _reveal() {
    if (!widget.reveal) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !widget.selected) return;
      final box = context.findRenderObject();
      final matches = Scrollable.maybeOf(context)?.position;
      if (box != null && matches != null) unawaited(matches.ensureVisible(box));
    });
  }

  @override
  Widget build(BuildContext context) => InkWell(
    canRequestFocus: false,
    onTap: widget.onTap,
    child: Container(
      height: RefSuggestList.rowHeight,
      color: widget.selected ? widget.color : null,
      alignment: AlignmentDirectional.centerStart,
      padding: const EdgeInsets.symmetric(horizontal: DsSpace.lg),
      child: widget.child,
    ),
  );
}

/// «＋ Створити „…“  Ins», «… Відкрити список  F4».
class _Command extends StatelessWidget {
  const _Command({
    required this.icon,
    required this.label,
    required this.keyHint,
    this.accent = false,
  });

  final IconData icon;
  final String label;

  /// The key hint of the row; `null` if none is shown (touch mode).
  final String? keyHint;
  final bool accent;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final color = accent ? scheme.primary : scheme.onSurfaceVariant;
    return Row(
      children: [
        Icon(icon, size: DsSize.iconSm, color: color),
        const SizedBox(width: DsSpace.md),
        Expanded(
          child: Text(
            label,
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: accent
                ? DsText.body(context).copyWith(color: color)
                : DsText.body(context),
          ),
        ),
        if (keyHint case final key?) ...[
          const SizedBox(width: DsSpace.lg),
          Text(key, style: DsText.captionMuted(context)),
        ],
      ],
    );
  }
}
