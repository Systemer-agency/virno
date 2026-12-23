import 'dart:async';

import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../actions/app_commands.dart';
import '../app_dialog/app_dialog.dart';
import '../dense_table/dense_table.dart';
import '../ds/ds.dart';

/// The result of [ColumnsDialog]: the columns in the chosen order, each shown
/// or hidden. [reset] means the user chose «Типові налаштування» (column widths
/// go back to their defaults too).
typedef ColumnsDialogResult = ({List<ColumnChoice> columns, bool reset});

/// A table's «Колонки…»: which columns it shows and in what order, like
/// «Змінити форму» in BAS. Returns `null` if the user closes it without a
/// change («Скасувати», Esc).
Future<ColumnsDialogResult?> showColumnsDialog(
  BuildContext context, {
  required List<ColumnChoice> columns,
  required List<ColumnChoice> defaults,
}) => showAppDialog<ColumnsDialogResult>(
  context,
  builder: (_) => ColumnsDialog(columns: columns, defaults: defaults),
);

/// The list of a table's columns, each with a «показувати» checkbox and a name.
/// Everything works from the keyboard: ↑ ↓ move between columns, Пробіл shows
/// or hides the current one, Ctrl+↑ / Ctrl+↓ (⌘↑ / ⌘↓ on a Mac; Alt+↑ / ↓ too)
/// move it, Enter and Ctrl+Enter apply, Esc closes without a change. «Вище»,
/// «Нижче» and «Типові налаштування» are the matching buttons. The last shown
/// column cannot be hidden, since a table without columns shows nothing.
class ColumnsDialog extends StatefulWidget {
  const ColumnsDialog({
    super.key,
    required this.columns,
    required this.defaults,
  });

  /// The columns as the table shows them now (its view).
  final List<ColumnChoice> columns;

  /// The table's default columns: their order and visibility.
  final List<ColumnChoice> defaults;

  /// Keys of the buttons (`action:<key>` in the semantics tree).
  static const upKey = Key('columns-up');
  static const downKey = Key('columns-down');
  static const defaultsKey = Key('columns-defaults');
  static const applyKey = Key('columns-apply');

  /// How many columns the list shows at once; more scroll inside it.
  static const mostRows = 12;

  /// The id of the list: `grid:columns-dialog`.
  static const gridId = 'columns-dialog';

  @override
  State<ColumnsDialog> createState() => ColumnsDialogState();
}

class ColumnsDialogState extends State<ColumnsDialog> {
  final _table = GlobalKey<DenseTableState<ColumnChoice>>();
  late List<ColumnChoice> _items = [...widget.columns];
  bool _reset = false;

  /// The columns as they are in the dialog now.
  List<ColumnChoice> get items => _items;

  int get _selected => _table.currentState?.selected ?? 0;

  int get _shownCount => _items.where((c) => c.shown).length;

  /// Whether the checkbox of the column at [i] can be toggled: the last shown
  /// column stays shown.
  bool _canToggle(int i) => !_items[i].shown || _shownCount > 1;

  void _toggle(int i) {
    if (i < 0 || i >= _items.length || !_canToggle(i)) return;
    final c = _items[i];
    setState(() {
      _items = [..._items]..[i] = (key: c.key, label: c.label, shown: !c.shown);
    });
  }

  void _move(int delta) {
    final i = _selected;
    final to = i + delta;
    if (i < 0 || to < 0 || to >= _items.length) return;
    setState(() {
      final next = [..._items];
      final c = next.removeAt(i);
      next.insert(to, c);
      _items = next;
    });
    // The cursor goes with the column.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _table.currentState?.select(to);
    });
  }

  void _defaults() {
    setState(() {
      _items = [...widget.defaults];
      _reset = true;
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _table.currentState?.select(0);
    });
  }

  void _apply() => Navigator.of(context).pop((columns: _items, reset: _reset));

  KeyEventResult _onKey(KeyEvent event, int selected) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    final hw = HardwareKeyboard.instance;
    if ((hw.isAltPressed || hw.isControlPressed || AppCommands.primaryHeld) &&
        (key == LogicalKeyboardKey.arrowUp ||
            key == LogicalKeyboardKey.arrowDown)) {
      _move(key == LogicalKeyboardKey.arrowUp ? -1 : 1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.space && event is KeyDownEvent) {
      _toggle(selected);
      return KeyEventResult.handled;
    }
    if ((key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter) &&
        event is KeyDownEvent) {
      _apply();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final up = AppCommands.withKey(context, 'Вище', AppCommands.moveRowUp);
    final down = AppCommands.withKey(context, 'Нижче', AppCommands.moveRowDown);
    return AppDialog(
      semanticsId: 'columns',
      title: 'Колонки',
      size: DialogSize.small,
      // ↑ ↓ move through the columns right away
      dismissAutofocus: false,
      actions: [
        keyedAction(
          OutlinedButton(
            key: ColumnsDialog.upKey,
            onPressed: () => _move(-1),
            child: Text(up),
          ),
        ),
        keyedAction(
          OutlinedButton(
            key: ColumnsDialog.downKey,
            onPressed: () => _move(1),
            child: Text(down),
          ),
        ),
        keyedAction(
          TextButton(
            key: ColumnsDialog.defaultsKey,
            onPressed: _defaults,
            child: const Text('Типові налаштування'),
          ),
        ),
      ],
      primary: DialogPrimary.button(
        key: ColumnsDialog.applyKey,
        onPressed: _apply,
        label: const Text('Застосувати'),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            AppCommands.byInput(
              context,
              keys:
                  'Пробіл — показати чи сховати колонку, '
                  '${AppCommands.hint(AppCommands.moveRowUp)} і '
                  '${AppCommands.hint(AppCommands.moveRowDown)} — '
                  'перемістити, Enter — застосувати.',
              touch: '',
            ),
            style: DsText.captionMuted(context),
          ),
          const SizedBox(height: DsSpace.sm),
          DenseTable<ColumnChoice>(
            key: _table,
            semanticsId: ColumnsDialog.gridId,
            autofocus: true,
            rows: _items,
            rowKey: (c) => c.key,
            // A long list scrolls inside, the cursor stays in view.
            maxVisibleRows: ColumnsDialog.mostRows,
            layout: GridLayout.table,
            fixedLayout: true,
            onKey: _onKey,
            columns: [
              GridColumn(
                role: ColumnRole.mark,
                id: 'shown',
                label: '',
                title: 'Показувати',
                value: (c) => c.shown ? 'так' : 'ні',
                sortable: false,
                builder: (context, c) {
                  final i = _items.indexWhere((o) => o.key == c.key);
                  return Checkbox(
                    value: c.shown,
                    onChanged: i >= 0 && _canToggle(i)
                        ? (_) => _toggle(i)
                        : null,
                  );
                },
              ),
              GridColumn(
                id: 'label',
                label: 'Колонка',
                value: (c) => c.label,
                sortable: false,
              ),
            ],
          ),
        ],
      ),
    );
  }
}
