import 'dart:async';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../typed_ahead.dart';
import '../actions/action_buttons/action_buttons.dart';
import '../actions/action_host/action_host.dart';
import '../actions/action_menu/action_menu.dart';
import '../actions/app_action.dart';
import '../actions/app_commands.dart';
import '../async_view/async_view.dart';
import '../dense_table/dense_table.dart';
import '../ds/ds.dart';

/// A list screen: its actions (an [ActionHost] with the keys and a row of
/// [ActionButtons] followed by [filters]) above the rows of [value] in a
/// [DenseTable] on a [GridSheet] that fills the rest of the space.
///
/// It handles the following:
/// * builds [actions] again for the selected row whenever the selection moves
///   (the buttons follow the row);
/// * Enter, F2 and a double click on a row run the action whose key is
///   [AppCommands.open], if there is one and it is available; in the touch mode
///   a single touch does;
/// * a right click on a row, or a long press of a finger, selects it and opens
///   the menu of its actions ([showActionMenu]);
/// * keeps the old rows on screen while [value] reloads, with a quiet line
///   under the table header (`DenseTable.reloading`), and shows an error with
///   «Повторити» ([onRetry]) or [emptyText] when there are no rows;
/// * sorts by the columns and keeps the sort under [id];
/// * a row the user returns to after its form (saved, created) is shown by
///   `DenseTableState.reveal` through [tableKey]: it glides into view and
///   carries the «just changed» mark for a moment;
/// * lays the rows out as a table or as cards (`GridLayout`: cards in a phone
///   window). The «Таблиця / Картки» switch belongs to the table, in the corner
///   of its header or above its cards; the choice is kept on the device under
///   [id].
class ListBuilder<T> extends StatefulWidget {
  const ListBuilder({
    super.key,
    required this.id,
    required this.value,
    required this.columns,
    required this.rowKey,
    this.actions,
    this.buttons,
    this.filters,
    this.onRetry,
    this.emptyText = 'Немає даних',
    this.rowTextStyle,
    this.tableKey,
    this.focusNode,
    this.sort,
    this.onSortChanged,
    this.footer,
    this.onKey,
    this.reloading,
    this.inset = true,
  });

  /// The list's id: the key of its stored sort (`DenseTable.sortPrefsId`),
  /// which also gives the table its semantics `grid:<id>`.
  final String id;

  /// The rows: a `FutureProvider` / `AsyncNotifier` the screen watches.
  final AsyncValue<List<T>> value;

  final List<GridColumn<T>> columns;

  /// Identity of a row (`DenseTable.rowKey`).
  final Object? Function(T row) rowKey;

  /// The list's actions for the selected row (`null` if the list is empty or
  /// not loaded yet).
  final List<AppAction> Function(T? selected)? actions;

  /// The ids of the actions that are buttons over the rows; the others are
  /// entries of «⋮» (and of the menu of a row). With `null` every action is a
  /// button.
  final List<String> Function(T? selected)? buttons;

  /// Widgets after the buttons: a check box, a filter, a search field.
  final Widget? filters;

  /// «Повторити» of the error.
  final VoidCallback? onRetry;

  /// The text shown when the list has no rows.
  final String emptyText;

  /// The text style of a row (a disabled user is muted).
  final TextStyle? Function(BuildContext context, T row)? rowTextStyle;

  /// The table key, when a screen already has one.
  final Key? tableKey;

  /// The focus of the table: the search of the list (`DsSearchField.list`)
  /// sends ↓ and Enter there.
  final FocusNode? focusNode;

  /// The sort the server applied and the reaction to a header click, as in
  /// [DenseTable], for a list that the server sorts and pages. Without them the
  /// table sorts its rows itself and remembers the sort by [id].
  final GridSort? sort;
  final ValueChanged<GridSort?>? onSortChanged;

  /// The footer of the table, as in [DenseTable] («Завантажити ще»).
  final Widget? footer;

  /// The screen's keys that the actions do not cover, as in [DenseTable]
  /// (Backspace goes a level up in a hierarchy).
  final KeyEventResult Function(KeyEvent event, int selected)? onKey;

  /// Whether the rows on screen are being read again (the line under the table
  /// header). With `null`, [value] tells: it is loading and still has the
  /// previous rows. A screen that keeps its rows itself while the next query
  /// loads (it passes them as data) says so here.
  final bool? reloading;

  /// The list is the body of a page and keeps its gutter ([DsPage.gutter]);
  /// `false` in a body with a padding of its own and in a dialog.
  final bool inset;

  @override
  State<ListBuilder<T>> createState() => _ListBuilderState<T>();
}

class _ListBuilderState<T> extends State<ListBuilder<T>> {
  final _host = GlobalKey<ActionHostState>();

  /// The selected row as the table has it: an index into the rows
  /// (`DenseTable.initialSelected` until the selection moves).
  int _index = 0;

  /// The rows the table shows now; `null` while there is no table (the
  /// first load, an error).
  List<T>? get _rows {
    final value = widget.value;
    return value.hasError || !value.hasValue ? null : value.requireValue;
  }

  T? _selectedIn(List<T>? rows) {
    if (rows == null || rows.isEmpty) return null;
    return rows[_index.clamp(0, rows.length - 1)];
  }

  /// Called when the cursor moves to [index]: the host gets the actions of that
  /// row immediately (so that a key pressed in the same frame as the arrow
  /// reaches them), and the buttons with the next build.
  void _moveTo(int index) {
    if (index == _index) return;
    _index = index;
    _host.currentState?.update(
      widget.actions?.call(_selectedIn(_rows)) ?? const [],
    );
    setState(() {});
  }

  void _onSelectionChanged(int index, T _) => _moveTo(index);

  void _activate(int index, T _) {
    _moveTo(index);
    _open();
  }

  /// The menu of row [index]: the actions of that exact row (the host has them
  /// immediately, [_moveTo]).
  void _menu(
    int index,
    T _,
    Offset position,
    List<ActionMenuEntry> copy, // the copying of the table
  ) {
    _moveTo(index);
    final host = _host.currentState;
    if (host == null) return;
    unawaited(
      showActionMenu(context, host: host, position: position, extra: copy),
    );
  }

  void _open() {
    final host = _host.currentState;
    final open = host == null ? null : _openOf(host.actions);
    if (open == null) return;
    // Enter / F2 on an unavailable «open» says why, as the key of any
    // unavailable action does (`ActionHost`)
    final reason = open.disabledReason;
    if (!open.enabled && reason != null && reason.isNotEmpty) {
      showSnack(context, reason, tone: StatusTone.warning, replace: true);
      return;
    }
    unawaited(host!.run(open.id));
  }

  static AppAction? _openOf(List<AppAction> actions) {
    for (final a in actions) {
      if (_isOpen(a.shortcut)) return a;
    }
    return null;
  }

  static bool _isOpen(SingleActivator? key) =>
      key != null &&
      key.trigger == AppCommands.open.trigger &&
      !key.control &&
      !key.alt &&
      !key.shift &&
      !key.meta;

  @override
  Widget build(BuildContext context) {
    final rows = _rows;
    // A new table starts at its first row.
    if (rows == null) _index = 0;
    final actions = widget.actions?.call(_selectedIn(rows)) ?? const [];
    final opens = _openOf(actions) != null;
    final filters = widget.filters;
    // «Таблиця / Картки» belongs to the table, in its header or above its
    // cards; the list's bar holds the actions and the filters.
    final bar = actions.isNotEmpty || filters != null;
    return ActionHost(
      key: _host,
      actions: actions,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (bar)
            Padding(
              padding: EdgeInsets.symmetric(
                horizontal: widget.inset ? DsPage.gutter : 0,
                vertical: DsSpace.md,
              ),
              child: Wrap(
                spacing: ActionBar.spacing,
                runSpacing: DsSpace.md,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  // A destructive action is in «⋮». On a phone the rows are
                  // the page: the main button stays, the others are in «⋮»
                  // (and in the menu of a row).
                  if (actions.isNotEmpty)
                    ActionFold(
                      child: ActionButtons(
                        only: widget.buttons?.call(_selectedIn(rows)),
                      ),
                    ),
                  ?filters,
                  // What has no button; the search stands before it.
                  if (actions.isNotEmpty && widget.buttons != null)
                    const ActionMoreButton(),
                ],
              ),
            ),
          Expanded(
            child: GridSheet(
              margin: !widget.inset
                  ? EdgeInsets.zero
                  : bar
                  ? GridSheet.underToolbar
                  : DsPage.body,
              child: AsyncView<List<T>>(
                value: widget.value,
                onRetry: widget.onRetry,
                data: (rows) => DenseTable<T>(
                  key: widget.tableKey,
                  focusNode: widget.focusNode,
                  rows: rows,
                  columns: widget.columns,
                  rowKey: widget.rowKey,
                  sortPrefsId: widget.id,
                  sort: widget.sort,
                  onSortChanged: widget.onSortChanged,
                  footer: widget.footer,
                  onKey: widget.onKey,
                  reloading:
                      widget.reloading ??
                      (widget.value.isLoading && widget.value.hasValue),
                  // The table does not take the focus while the user is typing in
                  // a panel of a module (`PageKeyboard`).
                  autofocus: PageKeyboard.isWithPages(context),
                  emptyText: widget.emptyText,
                  rowTextStyle: widget.rowTextStyle,
                  onSelectionChanged: _onSelectionChanged,
                  onContextMenu: _menu,
                  // The table takes Enter and F2 itself when it can activate
                  // a row; without «open» they stay with the host.
                  onActivate: opens ? _activate : null,
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
