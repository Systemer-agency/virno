import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../actions/app_commands.dart';
import '../../buttons/key_label/key_label.dart';
import '../../buttons/toolbar_icon_button/toolbar_icon_button.dart';
import '../../dialogs/confirm_dialog/confirm_dialog.dart';
import '../../icons/ds_icons.dart';
import '../../semantics_id.dart';
import '../../tokens/ds_tokens.dart';

/// The row of named [DsFieldRows] that a field is in; the field's semantics
/// identifier is built from it.
class DsFieldRowScope extends InheritedWidget {
  const DsFieldRowScope({
    super.key,
    required this.table,
    required this.row,
    required super.child,
  });

  /// [DsFieldRows.name].
  final String table;

  /// The position of the row, from 0.
  final int row;

  /// `table:<name>/<row>/field:<field>` for the field [field] of a row of named
  /// rows: the address of a cell of a table part; `null` outside such a row.
  static String? fieldIdOf(BuildContext context, String field) {
    final scope = context.dependOnInheritedWidgetOfExactType<DsFieldRowScope>();
    return scope == null
        ? null
        : 'table:${scope.table}/${scope.row}/field:$field';
  }

  @override
  bool updateShouldNotify(DsFieldRowScope old) =>
      old.table != table || old.row != row;
}

/// A field in a row of [DsFieldRows] that is not a `FieldEditor` (a text box, a
/// list or a flag of the design system): it is
/// `table:<name>/<row>/field:<field>` in the semantics tree when the rows have
/// a name. A `FieldEditor` in a row sets the same identifier itself.
class DsRowField extends StatelessWidget {
  const DsRowField({super.key, required this.field, required this.child});

  /// The name of the field in the row (`amount`).
  final String field;
  final Widget child;

  @override
  Widget build(BuildContext context) =>
      withSemanticsId(DsFieldRowScope.fieldIdOf(context, field), child);
}

/// Rows of fields edited in place: the balances and custom subaccounts in the
/// setup wizard, the marks of a timesheet day. There is one row of fields per
/// item, with «Додати рядок» under the rows. The keyboard works as in a table
/// part:
///
/// * Enter and Tab go through the fields of a row, on to the first field of the
///   next row, and then to «Додати рядок». The delete button of a row is for
///   the mouse only and is not an Enter or Tab stop, so Enter never lands on
///   it;
/// * Del on a row deletes it after a confirmation dialog with the focus on
///   «Скасувати» (a dangerous action). In a text field Del first deletes the
///   text after the cursor: the row is deleted only when nothing is left to
///   delete there (the cursor at the end, nothing selected), or from a list or
///   a flag;
/// * Ins anywhere in the rows adds a row and focuses its first field, as
///   «Додати рядок» does.
///
/// Semantics. Rows with a [name] form a table part: the rows are
/// `table:<name>`, a field of a row is `table:<name>/<row>/field:<field>` (a
/// `FieldEditor` or a [DsRowField] among the [cells]), the delete button of a
/// row is `action:<name>-remove-<row>`; «Додати рядок» with a text [addKey] is
/// `action:<addKey>`.
class DsFieldRows extends StatefulWidget {
  const DsFieldRows({
    super.key,
    required this.rowCount,
    required this.cells,
    required this.rowKey,
    this.onAdd,
    this.onRemove,
    this.addLabel = 'Додати рядок',
    this.addKey,
    this.expandCells = false,
    this.name,
    this.below,
  });

  /// A line under the fields of a row: a warning about the row that says what
  /// to do (in the setup wizard, a balance in a currency with no rate). `null`
  /// means nothing under the row.
  final Widget? Function(BuildContext context, int index)? below;

  /// The name of the rows in the semantics tree (`cash`, `subaccounts`). If
  /// `null`, the rows and their fields have no identifiers.
  final String? name;

  final int rowCount;

  /// The fields of row [index], left to right.
  final List<Widget> Function(BuildContext context, int index) cells;

  /// The identity of row [index] (its uid): the focus of a row survives the
  /// deletion of a row above it.
  final Object Function(int index) rowKey;

  /// Adds a row at the end; `null` if rows cannot be added here.
  final VoidCallback? onAdd;

  /// Deletes row [index]; `null` if rows cannot be deleted here.
  final ValueChanged<int>? onRemove;
  final String addLabel;
  final Key? addKey;

  /// Lays the cells out in a `Row`, where they may be `Expanded` (a dialog as
  /// wide as its fields); by default they wrap at their own widths.
  final bool expandCells;

  @override
  State<DsFieldRows> createState() => DsFieldRowsState();
}

class DsFieldRowsState extends State<DsFieldRows> {
  final _rowNodes = <Object, FocusNode>{};
  final _addFocus = FocusNode(debugLabel: 'field-rows-add');
  bool _asking = false;

  @override
  void dispose() {
    for (final n in _rowNodes.values) {
      n.dispose();
    }
    _addFocus.dispose();
    super.dispose();
  }

  FocusNode _nodeOf(Object key) => _rowNodes.putIfAbsent(
    key,
    () => FocusNode(
      debugLabel: 'field-row $key',
      canRequestFocus: false,
      skipTraversal: true,
    ),
  );

  /// Moves the focus to the first field of row [index] (or to «Додати
  /// рядок» when there is no such row), after the frame that builds it.
  void focusRow(int index) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final node = index >= 0 && index < widget.rowCount
          ? _rowNodes[widget.rowKey(index)]
          : null;
      final first = node?.traversalDescendants.firstOrNull;
      if (first != null) {
        first.requestFocus();
      } else if (widget.onAdd != null) {
        _addFocus.requestFocus();
      }
    });
  }

  /// Adds a row and focuses its first field, for Ins pressed outside the rows
  /// (on the tab bar or on the buttons of the step that holds them).
  void add() => _add();

  void _add() {
    final add = widget.onAdd;
    if (add == null) return;
    final index = widget.rowCount;
    add();
    focusRow(index);
  }

  Future<void> _askRemove(int index) async {
    final remove = widget.onRemove;
    if (remove == null || _asking) return;
    _asking = true;
    final bool ok;
    try {
      ok = await showConfirmDialog(
        context,
        key: const Key('field-rows-remove-dialog'),
        title: 'Видалити рядок?',
        message: 'Рядок ${index + 1} і його значення буде видалено.',
        confirmLabel: 'Видалити',
        destructive: true,
      );
    } finally {
      _asking = false;
    }
    if (!mounted) return;
    if (!ok) {
      focusRow(index);
      return;
    }
    remove(index);
    // The row that took its place, else the one above, else «Додати».
    focusRow(index < widget.rowCount - 1 ? index : index - 1);
  }

  /// Whether Del has something to delete in the focused field: text after
  /// the cursor or a selection of a text field.
  static bool _fieldTakesDelete() {
    final context = FocusManager.instance.primaryFocus?.context;
    if (context == null || !context.mounted) return false;
    // The node of a text field is the `Focus` inside its `EditableText`.
    final editable = context.findAncestorStateOfType<EditableTextState>();
    if (editable == null) return false;
    final value = editable.textEditingValue;
    final selection = value.selection;
    if (!selection.isValid) return value.text.isNotEmpty;
    return !selection.isCollapsed || selection.end < value.text.length;
  }

  static bool get _plain {
    final hw = HardwareKeyboard.instance;
    return !hw.isControlPressed &&
        !hw.isAltPressed &&
        !hw.isShiftPressed &&
        !hw.isMetaPressed;
  }

  KeyEventResult _onRowKey(int index, KeyEvent event) {
    if (event is! KeyDownEvent ||
        widget.onRemove == null ||
        event.logicalKey != LogicalKeyboardKey.delete ||
        !_plain ||
        _fieldTakesDelete()) {
      return KeyEventResult.ignored;
    }
    unawaited(_askRemove(index));
    return KeyEventResult.handled;
  }

  KeyEventResult _onAreaKey(FocusNode _, KeyEvent event) {
    if (event is! KeyDownEvent ||
        widget.onAdd == null ||
        !AppCommands.isCreate(event)) {
      return KeyEventResult.ignored;
    }
    _add();
    return KeyEventResult.handled;
  }

  Widget _row(BuildContext context, int index) {
    final key = widget.rowKey(index);
    final remove = widget.onRemove;
    final name = widget.name;
    final children = [
      // Enter and Tab follow the declared order in the row (see below)
      for (final (i, cell) in widget.cells(context, index).indexed)
        FocusTraversalOrder(
          order: NumericFocusOrder(i.toDouble()),
          child: cell,
        ),
      if (remove != null)
        // For the mouse: Del deletes from the keyboard, Enter and Tab pass
        // the button by.
        ToolbarIconButton(
          // `action:<name>-remove-<row>`: one identifier per row
          key: name == null ? null : Key('$name-remove-$index'),
          tooltip: AppCommands.withKey(
            context,
            'Видалити рядок',
            const SingleActivator(LogicalKeyboardKey.delete),
          ),
          icon: DsIcons.delete,
          inTabOrder: false,
          onPressed: () => remove(index),
        ),
    ];
    final note = widget.below?.call(context, index);
    // Enter and Tab go through the fields of a row in the order they are
    // declared (each cell has its number), not by their position. A field with
    // a long error under it grows, the row centres it, and its top rises above
    // its neighbours, so reading order would skip it (Enter after «Сума» of 471
    // would go to «Додати рядок», past «у т. ч. ЄСВ» with its error). The order
    // of the focus nodes does not work either: a field that appears after a
    // choice (the bank account after «Вид») is attached last.
    final Widget fields = FocusTraversalGroup(
      policy: OrderedTraversalPolicy(),
      child: widget.expandCells
          ? Row(spacing: DsSpace.md, children: children)
          : Wrap(
              spacing: DsSpace.md,
              runSpacing: DsSpace.sm,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: children,
            ),
    );
    // Rows with [DsFieldRows.below] are always wrapped in a column, so a note
    // that appears or disappears while the user types leaves the fields in
    // place: they keep their focus and the digits typed next.
    final Widget cells = widget.below == null
        ? fields
        : Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            spacing: DsSpace.xs,
            children: [fields, ?note],
          );
    return Focus(
      key: ValueKey(key),
      focusNode: _nodeOf(key),
      onKeyEvent: (_, event) => _onRowKey(index, event),
      child: Padding(
        padding: const EdgeInsets.only(bottom: DsSpace.md),
        child: name == null
            ? cells
            : DsFieldRowScope(table: name, row: index, child: cells),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final keys = {for (var i = 0; i < widget.rowCount; i++) widget.rowKey(i)};
    for (final gone
        in _rowNodes.keys.where((k) => !keys.contains(k)).toList()) {
      // Disposed after the frame that no longer builds its row.
      final node = _rowNodes.remove(gone)!;
      WidgetsBinding.instance.addPostFrameCallback((_) => node.dispose());
    }
    final rows = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      onKeyEvent: _onAreaKey,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (var i = 0; i < widget.rowCount; i++) _row(context, i),
          if (widget.onAdd != null)
            Align(
              alignment: Alignment.centerLeft,
              child: keyedAction(
                OutlinedButton.icon(
                  key: widget.addKey,
                  focusNode: _addFocus,
                  onPressed: _add,
                  icon: const Icon(DsIcons.add),
                  label: KeyLabel(
                    AppCommands.withKey(
                      context,
                      widget.addLabel,
                      AppCommands.create,
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    final name = widget.name;
    if (name == null) return rows;
    return Semantics(
      identifier: 'table:$name',
      container: true,
      explicitChildNodes: true,
      child: rows,
    );
  }
}
