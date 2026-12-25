import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/async_view/async_view.dart';
import 'package:oblik/core/ui/dense_table/dense_table.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';

import '../../../harness_core/harness.dart';

/// The row at display [position] of a lazily built list ([ListView.builder]
/// marks each item with its `IndexedSemantics`).
Finder rowOfList(Finder list, int position) => find.descendant(
  of: list,
  matching: find.byWidgetPredicate(
    (w) => w is IndexedSemantics && w.index == position,
    description: 'рядок №${position + 1}',
  ),
);

/// The first `Row` widget under [rowElement] and its child elements: the
/// cells of a grid row.
List<Element> cellsOfRow(Element rowElement) {
  for (final d in descendantsOf(rowElement)) {
    if (d.widget is Row) return childrenOf(d);
  }
  return const [];
}

/// Drives a cell of a grid row: the text it shows, its tooltip, a click.
class GridCellHarness extends Harness {
  GridCellHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<GridCellHarness>(
    'клітинка',
    _never,
    GridCellHarness.new,
  );

  static bool _never(Widget _) => false;

  /// Any widget as a cell: for a cell found by its key (`cell-…` of a
  /// report).
  static const anyKind = HarnessKind<GridCellHarness>(
    'клітинка',
    _any,
    GridCellHarness.new,
  );

  static bool _any(Widget _) => true;

  /// Whether the cell has the corner mark of an explained value (`ExplainMark`;
  /// the mark has no separate identifier).
  bool get isExplained => descendantsOf(element)
      .any((d) => d.widget is ExplainMark && (d.widget as ExplainMark).marked);

  /// Whether the yes/no cell shows its box (or its radio button) checked.
  bool get isChecked => _hasIcon({DsIcons.boxOn, DsIcons.circleOn});

  /// Whether the yes/no cell is a radio button, set in at most one row
  /// (`exclusive`: «Основний» among the kinds of activity).
  bool get isRadio => _hasIcon({DsIcons.circleOn, DsIcons.circle});

  bool _hasIcon(Set<IconData> icons) => descendantsOf(element)
      .any((d) => d.widget is Icon && icons.contains((d.widget as Icon).icon));

  /// The tooltip of the cell (an error, a cut-off value), `null` if none.
  String? get tooltip {
    final e = element;
    if (e.widget is Tooltip) return (e.widget as Tooltip).message;
    for (final d in descendantsOf(e)) {
      if (d.widget is Tooltip) return (d.widget as Tooltip).message;
    }
    String? around;
    e.visitAncestorElements((a) {
      if (a.widget is Tooltip) around = (a.widget as Tooltip).message;
      return false;
    });
    return around;
  }
}

/// A cell of a row drawn as a card (`GridLayout.cards`): the part of the card
/// that shows the column, if the card has it (otherwise the card itself, where
/// a click is a click on the row), and the text of the column as the table
/// shows it in its cell. A collapsed card shows only a few columns, but the
/// scenarios read them all.
class CardCellHarness extends GridCellHarness {
  CardCellHarness(super.tester, super.root, super.description, this._text);

  final String Function() _text;

  @override
  List<String> get texts => [_text()];

  @override
  bool get isExplained => false;

  @override
  bool get isChecked => false;

  @override
  String? get tooltip => null;
}

/// Drives a row of a [DenseTableHarness]: a row of the table or its card.
class DenseRowHarness extends Harness {
  DenseRowHarness(
    super.tester,
    super.root,
    super.description,
    this.table, {
    this.position = 0,
  });

  final DenseTableHarness table;

  /// The position of the row in the order shown.
  final int position;

  /// The shown cells as texts (for a card, the texts of every column, in the
  /// order of the table).
  List<String> get cellTexts {
    if (table.showsCards) {
      return [for (final c in table.shownColumns) table.textAt(position, c)];
    }
    return [for (final c in cellsOfRow(element)) textsUnder(c).join(' ')];
  }

  /// The cell of [column] (its label), wherever the table draws it.
  GridCellHarness cell(String column) {
    if (table.showsCards) return _cardCell(column);
    final c = table.shownIndex(column);
    return child(
      GridCellHarness.kind,
      ComputedFinder(() {
        final rows = root.evaluate();
        if (rows.isEmpty) return const [];
        final cells = cellsOfRow(rows.first);
        return c < cells.length ? [cells[c]] : const [];
      }, 'клітинка «$column»'),
      '«$column»',
    );
  }

  GridCellHarness _cardCell(String column) {
    final node = table.cardPartId(position, column);
    final finder = ComputedFinder(() {
      final rows = root.evaluate();
      if (rows.isEmpty) return const [];
      if (node != null) {
        for (final d in descendantsOf(rows.first)) {
          final w = d.widget;
          if (w is Semantics && w.properties.identifier == node) return [d];
        }
      }
      return [rows.first];
    }, 'картка: «$column»');
    return CardCellHarness(
      tester,
      finder,
      '$description: «$column»',
      () => table.textAt(position, column),
    );
  }

  /// The fill of the row as currently painted (the selection, a stripe, with
  /// the «just changed» mark over them); `null` if none. A card has its own
  /// fill under the mark; use [markColor] then.
  Color? get fill {
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is Container && w.decoration is GridPaint) {
        return (w.decoration! as GridPaint).fill;
      }
    }
    return null;
  }

  /// The color of the «just changed» mark currently painted over the row or its
  /// card; `null` if there is no mark (or a mark that has faded to nothing).
  Color? get markColor {
    if (!table.showsCards) {
      final f = fill;
      return table.isMarkedAt(position) ? f : null;
    }
    for (final d in descendantsOf(element)) {
      final w = d.widget;
      if (w is DecoratedBox &&
          w.position == DecorationPosition.foreground &&
          w.decoration is BoxDecoration) {
        final c = (w.decoration as BoxDecoration).color;
        return c == null || c.a == 0 ? null : c;
      }
    }
    return null;
  }

  /// A click selects the row (and focuses the table).
  Future<void> select() => tap();

  /// A double click opens it (`onActivate`).
  Future<void> open() => doubleTap();

  /// The right button: the menu of the row (`onContextMenu`).
  Future<void> openMenu() => rightClick();

  /// A finger that rests on the row for [hold] before it lifts: frames go
  /// by under it (the app rebuilds for the touch mode at the press), as a
  /// real touch does.
  Future<void> touchSlowly({
    Duration hold = const Duration(milliseconds: 200),
  }) async {
    await HarnessFinger.press(() async {
      final finger = await tester.startGesture(center);
      await tester.pump(hold);
      await finger.up();
    });
    await settle();
  }

  /// Swipes: a finger goes down on the row, moves [by] and lifts, which scrolls
  /// the table without touching the row.
  Future<void> swipe(Offset by) async {
    await HarnessFinger.press(() => tester.dragFrom(center, by));
    await settle();
  }

  /// A double click as quick as a browser may send it: the second press
  /// [gap] after the first, sooner than `kDoubleTapMinTime` (the double
  /// click of the driver, live-probe вада 3).
  Future<void> quickDoubleClick({
    Duration gap = const Duration(milliseconds: 5),
  }) async {
    await tester.tap(root);
    await tester.pump(gap);
    await tester.tap(root);
    await settle();
  }
}

/// `DenseTable`: the list grid of journals, catalogs, pickers and panels.
class DenseTableHarness extends Harness {
  DenseTableHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DenseTableHarness>(
    'таблиця',
    _isTable,
    DenseTableHarness.new,
  );

  static bool _isTable(Widget w) => w is DenseTable;

  DenseTable<Object?> get _table => widgetAs<DenseTable<Object?>>();
  DenseTableState<Object?> get _state => stateAs<DenseTableState<Object?>>();

  /// Whether the rows are drawn as cards (`GridLayout.cards`).
  bool get showsCards => _state.showsCards;

  /// The layout shown: `GridLayout.cards` or `GridLayout.table`.
  GridLayout get rowsLayout => showsCards ? GridLayout.cards : GridLayout.table;

  /// The text of [column] in the row at [position], as its cell shows it.
  String textAt(int position, String column) {
    final c = _table.columns[columnIndex(column)];
    return c.textOf(_table.rows[_state.displayOrder[position]]);
  }

  /// The id of the column with the label [column] (`GridColumn.id`).
  String columnId(String column) =>
      widgetAs<DenseTable<Object?>>().columns[columnIndex(column)].id;

  /// The node of the card part at [position] that shows [column]
  /// (`grid:<id>/<p>/<column>`); `null` if the table has no id.
  String? cardPartId(int position, String column) {
    final id = _table.columns[columnIndex(column)].id;
    final grid = _table.sortPrefsId ?? _table.semanticsId;
    if (grid == null) return null;
    final table = grid.startsWith('grid:') ? grid : 'grid:$grid';
    return '$table/$position/$id';
  }

  /// The texts of the card at [position]: its title, its amount, its
  /// second line (`RowCardHarness`).
  RowCardHarness card(int position) => row(position).first(RowCardHarness.kind);

  /// The margin right of the columns of a table wider than its place
  /// ([GridStyle.margin]); `null` when the table fits.
  Rect? get marginRect {
    final margin = inside(find.byKey(GridStyle.marginKey));
    return margin.evaluate().isEmpty ? null : tester.getRect(margin);
  }

  /// The switch «Таблиця / Картки» of the table: in the corner of its
  /// header, at the end of the bar over its cards.
  GridLayoutToggleHarness get layoutToggle =>
      first(GridLayoutToggleHarness.kind);

  /// «Сортувати за…» over the cards.
  ButtonHarness get cardsSortButton =>
      byKey(ButtonHarness.kind, DenseTableState.cardsSortKey);

  /// The labels of the columns, as in the header.
  List<String> get columns => [for (final c in _table.columns) c.label];

  /// The columns of a table whose columns the user chooses
  /// (`DenseTable.columnsPrefsId`), in the chosen order, each shown or not.
  List<ColumnChoice> get columnChoices => _state.columnChoices;

  /// The names of the columns drawn now, in order (an icon column by its
  /// `title`).
  List<String> get shownNames => [
    for (final c in _state.shownColumns) c.displayName,
  ];

  /// Shift+F10: the menu of the row under the cursor, or of the header in an
  /// empty table.
  Future<void> openMenuByKeys() => shift(LogicalKeyboardKey.f10);

  /// The menu key (≣): the same as Shift+F10.
  Future<void> openMenuByMenuKey() => press(LogicalKeyboardKey.contextMenu);

  /// The right button on the header of [column] (any column): «Колонки…»,
  /// «Сортувати за…», «Типові налаштування».
  Future<void> openHeaderMenu([String? column]) =>
      header(column ?? shownColumns.firstWhere((n) => n.isNotEmpty))
          .rightClick();

  /// Height of the header as drawn now: one line, or two when a label does not
  /// fit its column on one line.
  double get headerHeight => _state.headerHeight;

  /// The width of the column [label] as drawn now.
  double widthOf(String label) => _state.columnWidthOf(shownIndex(label));

  /// The index of the column [label] (or of its `title` for an icon
  /// column); fails with the columns there are.
  int columnIndex(String label) {
    final cols = _table.columns;
    for (var i = 0; i < cols.length; i++) {
      if (cols[i].label == label || cols[i].displayName == label) return i;
    }
    throw HarnessFailure(
      '$description: немає колонки «$label». Є: ${shortList(columns)}.',
    );
  }

  /// The labels of the columns in the drawn order: in a table wider than its
  /// space, the essential ones come first (`GridColumn.essential`).
  List<String> get shownColumns => [
    for (final c in _state.shownColumns) c.label,
  ];

  /// The position of the column [label] among the drawn ones.
  int shownIndex(String label) {
    final cols = _state.shownColumns;
    for (var i = 0; i < cols.length; i++) {
      if (cols[i].label == label || cols[i].displayName == label) return i;
    }
    throw HarnessFailure(
      '$description: немає колонки «$label». Є: ${shortList(columns)}.',
    );
  }

  /// Where the right edge of the column [label] is, measured from the left edge
  /// of the visible part of the table: if it exceeds [visibleWidth], the column
  /// is past the right edge.
  double rightEdgeOf(String label) {
    final header = inside(
      find.byWidgetPredicate((w) => w is GridHeaderLabel && w.label == label),
    ).evaluate();
    if (header.isEmpty) {
      throw HarnessFailure('$description: заголовка «$label» немає.');
    }
    // The header cell: the SizedBox of the column around the label.
    Element? cell;
    header.first.visitAncestorElements((e) {
      if (e.widget is SizedBox) cell = e;
      return e.widget is! SizedBox;
    });
    final box = (cell ?? header.first).renderObject! as RenderBox;
    final table = element.renderObject! as RenderBox;
    return box.localToGlobal(Offset(box.size.width, 0)).dx -
        table.localToGlobal(Offset.zero).dx;
  }

  /// Whether the tooltips of the cells and the headers show (the mouse);
  /// in the touch mode they are off.
  bool get tooltipsShown {
    final rows = _list.evaluate();
    return TooltipVisibility.of(rows.isEmpty ? element : rows.first);
  }

  /// The width of the visible part of the table.
  double get visibleWidth => (element.renderObject! as RenderBox).size.width;

  /// How many rows the table has (not only those built on the screen).
  int get rowCount => _table.rows.length;

  bool get isEmpty => rowCount == 0;

  /// The message of the empty table.
  String get emptyText {
    final found = inside(find.byType(EmptyState));
    if (found.evaluate().isEmpty) return '';
    return (found.evaluate().first.widget as EmptyState).message;
  }

  /// Where the message of the empty table is, relative to the top left corner
  /// of the visible part of the table; `null` if there is no message.
  Rect? get emptyStateRect {
    final found = inside(find.byType(EmptyState)).evaluate();
    if (found.isEmpty) return null;
    final box = found.first.renderObject! as RenderBox;
    final table = element.renderObject! as RenderBox;
    final origin = table.localToGlobal(Offset.zero);
    return (box.localToGlobal(Offset.zero) - origin) & box.size;
  }

  /// The values of [column] in the displayed order, from the data of every row
  /// (including those scrolled out of view).
  List<String> columnTexts(String column) {
    final c = _table.columns[columnIndex(column)];
    final rows = _table.rows;
    return [for (final i in _state.displayOrder) c.textOf(rows[i])];
  }

  Finder get _list => firstOf(inside(find.byType(ListView)));

  /// The horizontal scroll of a table wider than its space; `null` if the table
  /// fits (no horizontal scroll).
  ScrollPosition? get _hPosition {
    final views = inside(
      find.byWidgetPredicate(
        (w) =>
            w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
      ),
    ).evaluate();
    if (views.isEmpty) return null;
    final c = (views.first.widget as SingleChildScrollView).controller;
    return c != null && c.hasClients ? c.position : null;
  }

  /// Whether the table is wider than its place and scrolls horizontally.
  bool get scrollsHorizontally => (_hPosition?.maxScrollExtent ?? 0) > 0;

  /// How far the table is scrolled to the right, px.
  double get horizontalOffset => _hPosition?.pixels ?? 0;

  /// How far the rows (or the cards) are scrolled down, px.
  double get verticalOffset {
    final lists = _list.evaluate();
    if (lists.isEmpty) return 0;
    final c = (lists.first.widget as ListView).controller;
    return c != null && c.hasClients ? c.position.pixels : 0;
  }

  /// Scrolls a table wider than its place [px] from its left edge (as a
  /// thumb dragged there).
  Future<void> scrollHorizontallyTo(double px) async {
    final p = _hPosition;
    if (p == null) {
      throw HarnessFailure('$description: таблиця не гортається вбік.');
    }
    p.jumpTo(px.clamp(0.0, p.maxScrollExtent));
    await settle();
  }

  /// Whether the thumb of the horizontal scroll is always shown.
  bool get showsHorizontalThumb => inside(
    find.byWidgetPredicate((w) => w is Scrollbar && w.thumbVisibility == true),
  ).evaluate().isNotEmpty;

  /// The row at [position] in the order shown (from 0).
  DenseRowHarness row(int position) {
    final finder = rowOfList(_list, position);
    final h = DenseRowHarness(
      tester,
      finder,
      '«рядок» №${position + 1} під $description',
      this,
      position: position,
    );
    setAbsentHint(finder, () {
      if (!exists) return '(Немає й $description.)';
      return '(У таблиці рядків: $rowCount; показано лише видимі.)';
    });
    return h;
  }

  /// The first row shown that has a cell with exactly [text].
  DenseRowHarness rowWithText(String text) {
    final shown = rowsShown;
    for (var p = 0; p < shown; p++) {
      final r = row(p);
      if (r.cellTexts.contains(text)) return r;
    }
    throw HarnessFailure(
      '$description: немає рядка з клітинкою «$text». '
      'Рядки: ${shortList([for (var p = 0; p < shown; p++) row(p).cellTexts.join(' | ')], max: 10)}.',
    );
  }

  /// How many rows are built on the screen.
  int get rowsShown => _list.evaluate().isEmpty
      ? 0
      : find
            .descendant(
              of: _list,
              matching: find.byWidgetPredicate((w) => w is IndexedSemantics),
            )
            .evaluate()
            .length;

  /// The cell of [column] in the row at [position].
  GridCellHarness cell(int position, String column) =>
      row(position).cell(column);

  /// The index (into the rows given to the table) of the selected row; -1
  /// for an empty table.
  int get selectedIndex => _state.selected;

  /// The positions (in the order shown) of the rows that carry the «just
  /// changed» mark now.
  List<int> get markedPositions {
    final order = _state.displayOrder;
    return [
      for (var p = 0; p < order.length; p++)
        if (_state.isMarked(order[p])) p,
    ];
  }

  /// Whether the row at [position] carries the mark «just changed».
  bool isMarkedAt(int position) {
    final order = _state.displayOrder;
    return position >= 0 &&
        position < order.length &&
        _state.isMarked(order[position]);
  }

  /// How strong the «just changed» mark is now: 1 at its peak, 0 if there is
  /// none.
  double get markLevel => _state.markLevel;

  /// Whether the line of a reload under the header shows: the rows are
  /// being read again (`DenseTable.reloading`).
  bool get reloading =>
      inside(find.byKey(DenseTableState.reloadLineKey))
          .evaluate()
          .any((e) => (e.widget as BusyBar).busy);

  /// How much of the reload line is showing now (0…1): it fades in and out
  /// softly.
  double get reloadLineOpacity {
    final lines = inside(find.byKey(BusyBar.lineKey)).evaluate();
    for (final e in lines) {
      double opacity = 1;
      e.visitAncestorElements((a) {
        final w = a.widget;
        if (w is FadeTransition) opacity *= w.opacity.value;
        return w is! BusyBar;
      });
      return opacity;
    }
    return 0;
  }

  /// Shows the row with index [index] (into the rows given to the table) that
  /// the user has just come back to, as a page does after a form
  /// (`DenseTableState.reveal`); one frame.
  Future<void> reveal(int index, {bool mark = true}) async {
    _state.reveal(index, mark: mark);
    await tester.pump();
  }

  /// The column of the cursor (its position among the shown columns; ← → move
  /// it).
  int get currentColumn => _state.currentColumn;

  /// The range selected beyond the cursor; `null` if there is none.
  TableSelection? get range => _state.selection;

  /// The position of the selected row in the order shown.
  int get selectedPosition => _state.displayOrder.indexOf(_state.selected);

  /// The current sort (`null`: the default order).
  GridSort? get sort => _state.sort;

  /// The header cell of [column].
  WidgetHarness header(String column) => child(
    WidgetHarness.kind,
    firstOf(
      inside(
        find.byWidgetPredicate(
          (w) => w is GridHeaderLabel && w.label == column,
        ),
      ),
    ),
    'заголовок «$column»',
  );

  /// The label of the header of [column] as laid out: its text, whether
  /// it is cut.
  GridHeaderLabelHarness headerLabel(String column) => child(
    GridHeaderLabelHarness.kind,
    firstOf(
      inside(
        find.byWidgetPredicate(
          (w) => w is GridHeaderLabel && w.label == column,
        ),
      ),
    ),
    'підпис заголовка «$column»',
  );

  /// Where the header cell of [column] is on the screen (the whole width of the
  /// column).
  Rect headerCellRect(String column) {
    final label = headerLabel(column).element;
    Element? cell;
    label.visitAncestorElements((e) {
      if (e.widget is SizedBox) cell = e;
      return e.widget is! SizedBox;
    });
    final box = (cell ?? label).renderObject! as RenderBox;
    return box.localToGlobal(Offset.zero) & box.size;
  }

  /// Clicks the header of [column]: ascending → descending → none. It clicks
  /// the label's `Text`, because the center of the whole header cell of a wide
  /// column is in the empty part of its row, outside the label. Over cards, the
  /// same goes through «Сортувати за…»: the column, the column again
  /// (descending), then «Типовий порядок».
  Future<void> sortBy(String column) async {
    if (!showsCards) return headerLabel(column).labelText.tap();
    final c = _table.columns[columnIndex(column)];
    final current = sort;
    final key = c.sortKey ?? c.label;
    final reset = current != null && current.key == key && !current.ascending;
    // The third click drops the first key: if it is the only one, this means
    // «Типовий порядок»; with more keys, it is Shift on the column (Shift drops
    // a descending key).
    if (reset && current.then.isNotEmpty) {
      return _cardsSortMenuPick(c.displayName, shift: true);
    }
    return _cardsSortMenuPick(reset ? 'Типовий порядок' : c.displayName);
  }

  /// Shift+click on the header of [column] (client mode): the column is added
  /// as the next sort key, reversed or dropped. Over cards, it is Shift with
  /// the column in «Сортувати за…».
  Future<void> sortByAdding(String column) async {
    if (!showsCards) return headerLabel(column).labelText.shiftTap();
    final c = _table.columns[columnIndex(column)];
    return _cardsSortMenuPick(c.displayName, shift: true);
  }

  /// The sort key number by the arrow of [column] (1, 2, 3), or `null` if there
  /// is none: the table is not sorted by it, or is sorted by only one column.
  /// Cards have no headers, so this is the key number the sort gives the
  /// column.
  int? sortRank(String column) {
    if (!showsCards) return headerLabel(column).rank;
    final c = _table.columns[columnIndex(column)];
    return sort?.rankOf(c.sortKey ?? c.label);
  }

  /// «Сортувати» over the cards, then the entry [text] (with [shift]).
  Future<void> _cardsSortMenuPick(String text, {bool shift = false}) async {
    // No column sorts: the bar has no «Сортувати», as a header is inert.
    if (!cardsSortButton.exists) return;
    await cardsSortButton.tap();
    final item = find.descendant(
      of: find.byWidgetPredicate((w) => w is PopupMenuItem),
      matching: find.text(text),
    );
    if (item.evaluate().isEmpty) {
      // A column that does not sort is not in the menu, so the menu is closed.
      await keys.escape();
      return;
    }
    if (shift) await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.tap(item.last);
    if (shift) await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await settle();
  }

  /// The footer under the rows (`GridFooter`), if any.
  GridFooterHarness get footer => first(GridFooterHarness.kind);

  @override
  bool get hasFocus => exists && _state.focusNode.hasFocus;

  /// Focuses the table without a click.
  @override
  Future<void> focus() async {
    _state.focusNode.requestFocus();
    await settle();
  }

  /// Selects the row at [position] with a click.
  Future<void> select(int position) => row(position).tap();

  /// Enter on the selected row (focusing the table first).
  Future<void> openSelected() async {
    await focus();
    await keys.enter();
  }

  /// Ins in the table.
  Future<void> insert() async {
    await focus();
    await keys.insertRow();
  }

  /// F9 in the table.
  Future<void> copySelected() async {
    await focus();
    await keys.copyRow();
  }

  /// Del in the table.
  Future<void> deleteSelected() async {
    await focus();
    await keys.deleteRow();
  }
}

/// The `skip:` value of a scenario about the geometry of a table itself (its
/// horizontal scroll, the widths of its columns, every cell as a node): it has
/// nothing to lay out as cards, so the runs of the same scenarios in the card
/// layout (`*_cards_test.dart`, `GridLayoutChoice.debugForced`) skip it.
bool get tableLayoutOnly => GridLayoutChoice.debugForced == GridLayout.cards;

/// Lookups of tables by their id, in any harness.
extension GridLookup on Harness {
  /// The `DenseTable` with the id [id] (its `sortPrefsId` or
  /// `semanticsId`): by its semantics identifier `grid:<id>`, without
  /// semantics by the id itself.
  DenseTableHarness grid(String id) => byId(
    DenseTableHarness.kind,
    'grid:$id',
    fallback: inside(
      find.byWidgetPredicate(
        (w) => w is DenseTable && (w.sortPrefsId ?? w.semanticsId) == id,
        description: 'таблиця «$id»',
      ),
    ),
  );
}
