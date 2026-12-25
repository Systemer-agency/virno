import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../format/search_text.dart';
import '../dense_table/dense_table.dart';
import '../ds/ds.dart';
import '../overflow_text/overflow_text.dart';

/// A [TreeTable] node as currently shown: the node, its level, its parent and
/// whether its children are shown.
@immutable
class TreeRow<T> {
  const TreeRow({
    required this.node,
    required this.key,
    required this.depth,
    required this.parent,
    required this.hasChildren,
    required this.open,
  });

  final T node;

  /// The identity of the node ([TreeTable.keyOf]).
  final Object key;

  /// 0 is a root.
  final int depth;

  /// The [key] of the parent; `null` for a root.
  final Object? parent;
  final bool hasChildren;

  /// The children are shown under it.
  final bool open;
}

/// A tree shown as a table, the client's only tree with columns
/// («Дерево-таблиця», «Дерево»): today it shows «Пов'язані документи» of a
/// document form. Groups, link kinds and the trees of other screens are to be
/// added as columns and nodes of this tree rather than as another tree.
///
/// - **The look of a table** ([DenseTable]): the header, rows, cursor, stripes,
///   copying (Ctrl+C, Shift+arrows), row menu (Shift+F10) and semantics
///   `grid:<id>/<position>`; every table rule applies. The first of [columns]
///   is the tree column: the indentation of the level ([DsSchema.indent]) and
///   the arrow of a node with children come before its text; a click on the
///   arrow opens or closes the node. A tree is not a list of rows to reorder,
///   so no column sorts.
/// - **Keys** (the standard of a tree): ↑ ↓ PgUp PgDn Home End move the cursor;
///   → opens a node or goes to its first child, ← closes it or goes to its
///   parent; Space opens and closes; `+` opens, `*` opens everything under the
///   cursor, `-` closes it (and the keys of the numeric keypad). Enter and a
///   double click call [onActivate] (a document opens); without it Enter opens
///   and closes, like Space. A leaf (or a root) passes ← → to the table: a
///   table wider than its space scrolls its columns. [onKey] handles the keys
///   of the host before those of the tree (Ins). A letter or a digit moves to
///   the next row whose [findText] has it (letters typed one after another make
///   one query).
/// - **Open at first.** Every node shows its children; what the user closed
///   stays closed when the nodes are reloaded (the same [keyOf]).
/// - **The cursor follows the node**, not the position: opening and closing
///   above it keep it where it was; [initialCursor] puts it on a node at first
///   (the document of the form), and [onCursorChanged] tells the host where it
///   is, so the host can put it back after «Назад».
class TreeTable<T> extends StatefulWidget {
  const TreeTable({
    super.key,
    required this.roots,
    required this.childrenOf,
    required this.keyOf,
    required this.columns,
    this.onActivate,
    this.onKey,
    this.findText,
    this.rowTextStyle,
    this.initialCursor,
    this.onCursorChanged,
    this.focusNode,
    this.autofocus = false,
    this.semanticsId,
    this.emptyText = 'Немає даних',
  });

  final List<T> roots;
  final List<T> Function(T node) childrenOf;

  /// A node's identity: the cursor and the closed state follow it.
  final Object Function(T node) keyOf;

  /// The columns; the first one is the column of the tree. Their
  /// [GridColumn.sortable] is not used: a tree does not sort.
  final List<GridColumn<T>> columns;

  /// Enter, F2 and a double click on a row.
  final void Function(T node)? onActivate;

  /// Handles the keys of the host before those of the tree (Ins: «Створити на
  /// підставі…» for the row). [row] is the row under the cursor, `null` in an
  /// empty tree. Keys with Ctrl, Alt or ⌘ do not come here: they belong to the
  /// page.
  final KeyEventResult Function(KeyEvent event, TreeRow<T>? row)? onKey;

  /// The text that typed letters search rows by (a document number): a letter
  /// or a digit typed in the tree moves the cursor to the next shown row whose
  /// text has what was typed ([searchFold]: case and apostrophes do not
  /// matter). Characters typed less than [TreeTableState.findPause] apart make
  /// one query, searched from the row under the cursor. `null` means no search.
  final String Function(T node)? findText;
  final TextStyle? Function(BuildContext context, T node)? rowTextStyle;

  /// The [keyOf] of the node the cursor starts on; `null` or a node that is not
  /// shown means the first row.
  final Object? initialCursor;
  final ValueChanged<T>? onCursorChanged;
  final FocusNode? focusNode;
  final bool autofocus;

  /// The tree is `grid:<id>`, and its row at position `p` is `grid:<id>/<p>`.
  final String? semanticsId;
  final String emptyText;

  @override
  State<TreeTable<T>> createState() => TreeTableState<T>();
}

class TreeTableState<T> extends State<TreeTable<T>> {
  final _table = GlobalKey<DenseTableState<TreeRow<T>>>();

  /// The keys of the nodes the user closed ([TreeTable.keyOf]).
  final _closed = <Object>{};
  List<TreeRow<T>> _rows = const [];
  Object? _cursorKey;

  /// The characters typed less than this apart make one query of
  /// [TreeTable.findText].
  static const findPause = Duration(seconds: 1);
  String _query = '';
  DateTime _typedAt = DateTime.fromMillisecondsSinceEpoch(0);

  /// The rows shown now, top to bottom.
  List<TreeRow<T>> get rows => _rows;

  /// The position of the row under the cursor; -1 in an empty tree.
  int get cursor {
    final at = _rows.indexWhere((r) => r.key == _cursorKey);
    return at < 0 && _rows.isNotEmpty ? 0 : at;
  }

  /// The row under the cursor.
  TreeRow<T>? get current => switch (cursor) {
    -1 => null,
    final i => _rows[i],
  };

  @override
  void initState() {
    super.initState();
    _layoutRows();
    final first = widget.initialCursor;
    _cursorKey = first != null && _rows.any((r) => r.key == first)
        ? first
        : _rows.firstOrNull?.key;
  }

  @override
  void didUpdateWidget(TreeTable<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    _layoutRows();
    if (!_rows.any((r) => r.key == _cursorKey)) {
      _cursorKey = _rows.firstOrNull?.key;
    }
  }

  void _layoutRows() {
    final rows = <TreeRow<T>>[];
    void walk(Iterable<T> nodes, int depth, Object? parent) {
      for (final n in nodes) {
        final key = widget.keyOf(n);
        final children = widget.childrenOf(n);
        final open = children.isNotEmpty && !_closed.contains(key);
        rows.add(
          TreeRow(
            node: n,
            key: key,
            depth: depth,
            parent: parent,
            hasChildren: children.isNotEmpty,
            open: open,
          ),
        );
        if (open) walk(children, depth + 1, key);
      }
    }

    walk(widget.roots, 0, null);
    _rows = rows;
  }

  // ---- cursor ------------------------------------------------------------

  /// Puts the cursor on the row at [position] (clamped); the host hears
  /// of it ([TreeTable.onCursorChanged]).
  void moveTo(int position) {
    if (_rows.isEmpty) return;
    final at = position.clamp(0, _rows.length - 1);
    final row = _rows[at];
    final moved = row.key != _cursorKey;
    _cursorKey = row.key;
    _table.currentState?.select(at);
    if (moved) widget.onCursorChanged?.call(row.node);
  }

  /// Puts the cursor on the node with [key] wherever it is, opening the nodes
  /// above it. A key of no node does nothing.
  void reveal(Object key) {
    List<Object>? pathTo(Iterable<T> nodes, List<Object> above) {
      for (final n in nodes) {
        final k = widget.keyOf(n);
        if (k == key) return above;
        final path = pathTo(widget.childrenOf(n), [...above, k]);
        if (path != null) return path;
      }
      return null;
    }

    final path = pathTo(widget.roots, const []);
    if (path == null) return;
    _setOpen(path.toSet(), open: true, cursor: key, tell: true);
  }

  /// Where the menu of the row under the cursor opens (global): under
  /// the row, as Shift+F10 opens it.
  Offset menuPlace() =>
      _table.currentState?.menuPlaceOfRow(cursor) ?? Offset.zero;

  void _moveToKey(Object key) {
    final at = _rows.indexWhere((r) => r.key == key);
    if (at >= 0) moveTo(at);
  }

  void _onSelection(int index, TreeRow<T> row) {
    if (row.key == _cursorKey) return;
    _cursorKey = row.key;
    widget.onCursorChanged?.call(row.node);
  }

  // ---- open / close --------------------------------------------------------

  /// Opens or closes the node at [position] and moves the cursor to it.
  void toggle(int position) {
    final row = _rows[position];
    if (!row.hasChildren) return;
    _setOpen({row.key}, open: !row.open, cursor: row.key);
  }

  /// Opens the node at [position] and every node under it.
  void expandAll(int position) {
    final row = _rows[position];
    final keys = <Object>{};
    void walk(T node) {
      final children = widget.childrenOf(node);
      if (children.isEmpty) return;
      keys.add(widget.keyOf(node));
      children.forEach(walk);
    }

    walk(row.node);
    _setOpen(keys, open: true, cursor: row.key);
  }

  /// Closes the node at [position] and every node under it.
  void collapseAll(int position) {
    final row = _rows[position];
    final keys = <Object>{};
    void walk(T node) {
      final children = widget.childrenOf(node);
      if (children.isEmpty) return;
      keys.add(widget.keyOf(node));
      children.forEach(walk);
    }

    walk(row.node);
    _setOpen(keys, open: false, cursor: row.key);
  }

  /// Whether the node of [key] shows its children.
  bool isOpen(Object key) => _rows.any((r) => r.key == key && r.open);

  void _setOpen(
    Set<Object> keys, {
    required bool open,
    required Object cursor,
    bool tell = false,
  }) {
    setState(() {
      if (open) {
        _closed.removeAll(keys);
      } else {
        _closed.addAll(keys);
      }
      _layoutRows();
      _cursorKey = cursor;
    });
    // The table selects by the index of its rows: the new rows are its after
    // this frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _moveToKey(cursor);
      if (!tell) return;
      for (final r in _rows) {
        if (r.key == cursor) widget.onCursorChanged?.call(r.node);
      }
    });
  }

  // ---- keys ----------------------------------------------------------------

  KeyEventResult _onKey(KeyEvent event, int selected) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isAltPressed ||
        keyboard.isControlPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final inside = selected >= 0 && selected < _rows.length;
    if (widget.onKey?.call(event, inside ? _rows[selected] : null) ==
        KeyEventResult.handled) {
      return KeyEventResult.handled;
    }
    if (!inside) return KeyEventResult.ignored;
    final row = _rows[selected];
    switch (event.logicalKey) {
      case LogicalKeyboardKey.arrowRight:
        if (!row.hasChildren) return KeyEventResult.ignored;
        if (row.open) {
          moveTo(selected + 1);
        } else {
          toggle(selected);
        }
      case LogicalKeyboardKey.arrowLeft:
        if (row.open) {
          toggle(selected);
        } else if (row.parent case final parent?) {
          _moveToKey(parent);
        } else {
          return KeyEventResult.ignored;
        }
      case LogicalKeyboardKey.space:
        toggle(selected);
      // Enter in a tree that opens nothing (no [TreeTable.onActivate]): the
      // table passes it here
      case LogicalKeyboardKey.enter || LogicalKeyboardKey.numpadEnter:
        toggle(selected);
      case LogicalKeyboardKey.numpadAdd:
        if (row.hasChildren && !row.open) toggle(selected);
      case LogicalKeyboardKey.numpadMultiply:
        expandAll(selected);
      case LogicalKeyboardKey.numpadSubtract:
        collapseAll(selected);
      default:
        switch (event.character) {
          case '+':
            if (row.hasChildren && !row.open) toggle(selected);
          case '*':
            expandAll(selected);
          case '-':
            collapseAll(selected);
          case final typed? when _find(typed, selected):
            break;
          default:
            return KeyEventResult.ignored;
        }
    }
    return KeyEventResult.handled;
  }

  /// Handles a letter or a digit [typed] on the row at [selected]: the cursor
  /// moves to the next row whose [TreeTable.findText] has the query. Returns
  /// `false` for a character that is not part of a search (no search, a space,
  /// a control character), so the key goes on.
  bool _find(String typed, int selected) {
    final text = widget.findText;
    if (text == null || typed.trim().isEmpty) return false;
    if (typed.runes.any((r) => r < 0x20 || r == 0x7f)) return false;
    final now = DateTime.now();
    final fresh = now.difference(_typedAt) > findPause;
    _typedAt = now;
    _query = fresh ? typed : '$_query$typed';
    final query = searchFold(_query);
    final n = _rows.length;
    // A new query looks from the next row (the next match), a longer one from
    // this row (it may still match).
    final from = fresh ? selected + 1 : selected;
    for (var i = 0; i < n; i++) {
      final at = (from + i) % n;
      if (searchFold(text(_rows[at].node)).contains(query)) {
        moveTo(at);
        break;
      }
    }
    return true;
  }

  // ---- build ---------------------------------------------------------------

  GridColumn<TreeRow<T>> _lift(GridColumn<T> c, {required bool tree}) {
    final builder = c.builder;
    // The text of a cell drawn by the tree: in the style of a cell of the table
    // and of its row (the table styles only the cells it draws).
    final rowStyle = widget.rowTextStyle;
    Widget cell(BuildContext context, TreeRow<T> r) =>
        builder?.call(context, r.node) ??
        OverflowText(
          c.value(r.node),
          tooltip: c.tooltip?.call(r.node),
          style: GridStyle.of(context)
              .cellText(numeric: c.numeric)
              .merge(rowStyle?.call(context, r.node)),
        );
    return GridColumn<TreeRow<T>>(
      role: c.role,
      sample: c.sample,
      strong: c.strong,
      label: c.label,
      value: (r) => c.value(r.node),
      builder: tree
          ? (context, r) => _TreeCell(
              row: r,
              onToggle: () {
                final at = _rows.indexWhere((x) => x.key == r.key);
                if (at >= 0) toggle(at);
              },
              child: cell(context, r),
            )
          : (builder == null ? null : (context, r) => cell(context, r)),
      flex: c.flex,
      sortable: false,
      tooltip: c.tooltip == null ? null : (r) => c.tooltip!(r.node),
      title: c.title,
      id: c.id,
      hiddenByDefault: c.hiddenByDefault,
      card: c.card,
    );
  }

  @override
  Widget build(BuildContext context) {
    final activate = widget.onActivate;
    final style = widget.rowTextStyle;
    return DenseTable<TreeRow<T>>(
      key: _table,
      columns: [
        for (final (i, c) in widget.columns.indexed) _lift(c, tree: i == 0),
      ],
      rows: _rows,
      rowKey: (r) => r.key,
      initialSelected: cursor < 0 ? 0 : cursor,
      onSelectionChanged: _onSelection,
      onActivate: activate == null ? null : (_, r) => activate(r.node),
      onKey: _onKey,
      rowTextStyle: style == null
          ? null
          : (context, r) => style(context, r.node),
      focusNode: widget.focusNode,
      autofocus: widget.autofocus,
      semanticsId: widget.semanticsId,
      emptyText: widget.emptyText,
      layout: GridLayout.table,
      fixedLayout: true,
    );
  }
}

/// A cell of the tree column: the level indentation, the arrow of a node with
/// children (a click opens or closes it), and the content.
class _TreeCell<T> extends StatelessWidget {
  const _TreeCell({
    required this.row,
    required this.onToggle,
    required this.child,
  });

  final TreeRow<T> row;
  final VoidCallback onToggle;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final arrow = row.hasChildren
        ? MouseRegion(
            cursor: SystemMouseCursors.click,
            child: GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: onToggle,
              child: Icon(
                row.open ? DsIcons.chevronDown : DsIcons.chevronRight,
                size: DsSchema.toggle,
                color: scheme.onSurfaceVariant,
              ),
            ),
          )
        : const SizedBox(width: DsSchema.toggle);
    return Row(
      children: [
        SizedBox(width: row.depth * DsSchema.indent),
        arrow,
        const SizedBox(width: DsSpace.xs),
        Expanded(child: child),
      ],
    );
  }
}
