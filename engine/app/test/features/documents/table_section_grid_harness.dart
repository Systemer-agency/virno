// Drives `TableSectionGrid`, the editable grid of a tabular section of a
// document or of a table part of a catalog item. Cells are addressed by row
// (from 0) and column label («Кількість» or «Кількість *»). The harness also
// gives the buttons of the current cell by kind, the row data the form holds
// and the editor's value, and types the way a browser delivers keys (a key
// event first, then the character through the text input connection).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/data_display.dart';
import 'package:oblik/core/ui/ds/ds.dart'
    show DsGridSize, GridCellMarks, GridHeaderLabel, GridStyle, RowCard;
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart'
    show browserFocusedFieldId, browserTextFieldHasFocus;
import 'package:oblik/core/ui/lazy_column/lazy_column.dart';
import 'package:oblik/features/documents/table_section_grid.dart';

import '../../core/ui/ds/grid/cell_marks/cell_marks_harness.dart';
import '../../core/ui/ds/grid/row_card_motion/row_card_motion_harness.dart';
import '../../core/ui/table_selection/table_selection_harness.dart';
import '../../harness_core/harness.dart';

class TableSectionGridHarness extends Harness {
  TableSectionGridHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TableSectionGridHarness>(
    'таблична частина',
    _isGrid,
    TableSectionGridHarness.new,
  );

  static bool _isGrid(Widget w) => w is TableSectionGrid;

  /// The key of the cell editor (a `TextField`).
  static const editorKey = Key('grid-cell-editor');

  TableSectionGridState get _state => stateAs<TableSectionGridState>();

  /// The name of the table shown (`goods`, `materials`).
  String get tableName => widgetAs<TableSectionGrid>().table.name;

  bool get isReadOnly => widgetAs<TableSectionGrid>().readOnly;

  /// The sizes of a grid row in the theme the table is drawn in.
  DsGridSize get gridSize => DsGridSize.of(element);

  List<FieldMeta> get _fields => _state.fields;

  /// The column headers as shown (required ones with « *»: by the metadata
  /// or by the server's state of the object).
  List<String> get columns => [
    for (var c = 0; c < _fields.length; c++) _state.columnLabel(c),
  ];

  /// The field names of the columns shown.
  List<String> get columnNames => [for (final f in _fields) f.name];

  /// The index of the column [label] (with or without « *», or the field
  /// name).
  int columnIndex(String label) {
    final f = _fields;
    for (var i = 0; i < f.length; i++) {
      if (f[i].label == label ||
          '${f[i].label} *' == label ||
          f[i].name == label) {
        return i;
      }
    }
    throw HarnessFailure(
      '$description: немає колонки «$label». Є: ${shortList(columns)}.',
    );
  }

  /// Where the hint of an empty table («Рядків немає. Натисніть Ins…») is on
  /// the screen; `null` if the table has rows.
  Rect? get emptyHintRect {
    final f = inside(find.byKey(const Key('table-empty-hint')));
    return f.evaluate().isEmpty ? null : tester.getRect(f.first);
  }

  /// How many rows the table has.
  int get rowCount => _state.rows.length;

  bool get isEmpty => rowCount == 0;

  /// The current cell: (row, column index).
  (int, int) get currentCell => _state.selection;

  /// The label of the current column.
  String get currentColumn => columns[_state.selection.$2];

  /// Whether a cell is being edited.
  bool get isEditing => _state.isEditing;

  /// The editor of the cell being edited.
  TextFieldHarness get editor => byKey(TextFieldHarness.kind, editorKey);

  /// Whether a text field has the page's text input now: with it the editor
  /// shows the caret and takes Backspace, a paste, an arrow. An editor with the
  /// focus but no input only types bare characters.
  bool get editorHasInput => tester.testTextInput.hasAnyClients;

  /// The text typed in the cell editor.
  String get editorText => editor.text;

  /// The list under the reference cell being edited (in the overlay).
  RefSuggestListHarness get suggest =>
      refSuggest(_fields[_state.selection.$2].name);

  /// Whether the list under a reference cell is open.
  bool get isSuggesting => hasRefSuggest;

  /// Whether the semantics tree has the node `table:<name>` and, for each
  /// shown cell, `table:<name>/<row>/field:<name>` — each exactly once
  /// (the test turns semantics on).
  bool get hasUniqueSemanticIds {
    bool once(String id) =>
        find.bySemanticsIdentifier(id).evaluate().length == 1;
    if (!once('table:$tableName')) return false;
    for (var r = 0; r < rowCount; r++) {
      for (final f in _fields) {
        if (!once('table:$tableName/$r/field:${f.name}')) return false;
      }
    }
    return true;
  }

  /// The list of rows: a `ListView` (the table, or the cards in their own box)
  /// or the [LazyColumn] of the cards in the single scroll of a phone form.
  Finder get _list => firstOf(
    inside(
      find.byWidgetPredicate(
        (w) => w is ListView || w is LazyColumn,
        description: 'список рядків',
      ),
    ),
  );

  /// The cards lie in the scroll of the form ([LazyColumn]): only those
  /// near the part in view are built.
  bool get _cardsInFormScroll =>
      _list.evaluate().any((e) => e.widget is LazyColumn);

  /// The rows built at the moment: of the cards in the scroll of a phone form,
  /// only those near the part in view ([LazyColumn]); otherwise the rows that
  /// the list has built.
  Iterable<int> get builtRows {
    final lazy = _list
        .evaluate()
        .map((e) => e is StatefulElement ? e.state : null)
        .whereType<LazyColumnState>()
        .firstOrNull;
    return lazy?.built ??
        [
          for (var r = 0; r < rowCount; r++)
            if (row(r).exists) r,
        ];
  }

  /// The row [row] (from 0) as shown.
  WidgetHarness row(int row) {
    final finder = rowOfList(_list, row);
    setAbsentHint(
      finder,
      () => '(Рядків у таблиці: ${exists ? rowCount : 0}.)',
    );
    return child(WidgetHarness.kind, finder, '№${row + 1}');
  }

  /// Whether the rows are drawn as cards (`GridLayout.cards`).
  bool get showsCards => _state.showsCards;

  /// The row whose card is expanded, or -1 if none (in a just-opened document
  /// all cards are collapsed).
  int get expandedRow => _state.cardOpen ? _state.selection.$1 : -1;

  /// The card of the row [row] (`RowCardHarness`: its title, amount,
  /// second line, whether it is expanded).
  RowCardHarness card(int row) => this.row(row).first(RowCardHarness.kind);

  /// The margin right of the columns of a table wider than its place
  /// ([GridStyle.margin]); `null` when the table fits.
  Rect? get marginRect {
    final margin = inside(find.byKey(GridStyle.marginKey));
    return margin.evaluate().isEmpty ? null : tester.getRect(margin);
  }

  /// The «Таблиця / Картки» switch: in the corner of the table header, or at
  /// the end of the bar under the cards.
  GridLayoutToggleHarness get layoutToggle =>
      first(GridLayoutToggleHarness.kind);

  /// The header label of the column [label] (with or without « *», or the field
  /// name) as laid out: its text and whether it is cut.
  GridHeaderLabelHarness headerLabel(String label) {
    final shown = columns[columnIndex(label)];
    return child(
      GridHeaderLabelHarness.kind,
      firstOf(
        inside(
          find.byWidgetPredicate(
            (w) => w is GridHeaderLabel && w.label == shown,
          ),
        ),
      ),
      'підпис заголовка «$shown»',
    );
  }

  /// Height of the header as drawn now: one line, or two when a label
  /// does not fit its column in one.
  double get headerHeight => _state.headerHeight;

  /// Whether the table is wider than its place and scrolls sideways (the
  /// grid has the horizontal scroll whether it fits or not: one tree).
  bool get scrollsHorizontally {
    final views = inside(
      find.byWidgetPredicate(
        (w) =>
            w is SingleChildScrollView && w.scrollDirection == Axis.horizontal,
      ),
    ).evaluate();
    if (views.isEmpty) return false;
    final c = (views.first.widget as SingleChildScrollView).controller;
    return c != null && c.hasClients && c.position.maxScrollExtent > 0.5;
  }

  /// Where the header cell of the column [label] is on the screen (the whole
  /// width of the column).
  Rect headerCellRect(String label) {
    final cell = headerLabel(label).element;
    Element? box;
    cell.visitAncestorElements((e) {
      if (e.widget is SizedBox) box = e;
      return e.widget is! SizedBox;
    });
    final r = (box ?? cell).renderObject! as RenderBox;
    return r.localToGlobal(Offset.zero) & r.size;
  }

  /// «+ Рядок» under the cards.
  ButtonHarness get cardsAddButton =>
      byKey(ButtonHarness.kind, TableSectionGridState.cardsAddKeyOf(tableName));

  /// The command [id] in the header of the expanded card (`row-card-copy`,
  /// `row-card-up`, `row-card-down`, `row-card-remove`): its button, keyed
  /// with the id of this table (`row-card-copy.table.goods`).
  ButtonHarness cardAction(String id) => byKey(
    ButtonHarness.kind,
    Key(TableSectionGridState.cardActionId(id, tableName)),
  );

  /// The semantics node of the command [id] of the cards of this table
  /// (`action:row-card-add.table.goods`).
  String cardActionNodeId(String id) =>
      'action:${TableSectionGridState.cardActionId(id, tableName)}';

  /// The node of the cell of [row], [column] in the semantics tree.
  String cellNodeId(int row, String column) =>
      'table:$tableName/$row/field:${_fields[columnIndex(column)].name}';

  /// A finger goes down on the cell of [row], [column] and moves [by] before
  /// lifting: this scrolls the rows (or the form that holds the cards) and does
  /// not touch the cell.
  Future<void> swipeOver(int row, String column, Offset by) async {
    final from = cell(row, column).center;
    await HarnessFinger.press(() => tester.dragFrom(from, by));
    await settle();
  }

  /// The texts of the errors shown under the fields of the expanded card
  /// of [row] (`GridCellMarks.message`).
  List<String> cardErrorTexts(int row) => [
    for (final d in descendantsOf(this.row(row).element))
      if (d.widget.key == GridCellMarks.messageKey)
        for (final t in descendantsOf(d))
          if (t.widget is Text) (t.widget as Text).data ?? '',
  ];

  /// The server notes shown under the fields of the expanded card of [row]
  /// (`GridCellMarks.message` without an error: the hint from the state of the
  /// cell, «Змінено вручну…»).
  List<String> cardNoteTexts(int row) => [
    for (final d in descendantsOf(this.row(row).element))
      if (d.widget.key == GridCellMarks.noteKey)
        for (final t in descendantsOf(d))
          if (t.widget is Text) (t.widget as Text).data ?? '',
  ];

  /// Leads to the cell of [row], [column] with `focusCell`, as the form does
  /// for an error after a failed save; [reveal] scrolls there smoothly. It does
  /// not settle, so the scroll is still in motion afterwards.
  Future<void> focusCell(int row, String column, {bool reveal = false}) async {
    _state.focusCell(row, _fields[columnIndex(column)].name, reveal: reveal);
    await tester.pump();
  }

  /// The top of the row [row] within the box of rows, at the current scroll
  /// position.
  double rowTopInView(int row) => this.row(row).rect.top - rect.top;

  /// The card of the row just removed, while it folds away.
  RowCardMotionHarness get leavingCard =>
      byKey(RowCardMotionHarness.kind, TableSectionGridState.leavingKey);

  /// The motion of the card at the visual position [place] (when no card is
  /// leaving, that of row [place]).
  RowCardMotionHarness cardMotion(int place) =>
      row(place).first(RowCardMotionHarness.kind);

  /// Whether the card of [row] is drawn expanded now, also in the middle of a
  /// motion, when the cards are at other positions.
  bool cardExpandedNow(int row) => _state.cardExpandedNow(row);

  /// The marks of the cell of [row], [column] as drawn (`GridCellMarks`). In
  /// the cards layout the card of [row] is expanded first, because the fields
  /// of its form carry the marks.
  Future<GridCellMarks> marksOf(int row, String column) async {
    if (showsCards) await expandCard(row);
    return cell(row, column).first(GridCellMarkedHarness.kind).marks;
  }

  /// The marked box of the cell of [row], [column]: its frame, its corner,
  /// its tooltip.
  GridCellMarkedHarness markedCell(int row, String column) =>
      cell(row, column).first(GridCellMarkedHarness.kind);

  /// The text of the cell of [row], [column] as the table shows it.
  String cellTextOf(int row, String column) {
    final f = _fields[columnIndex(column)];
    final data = _state.rows;
    if (row >= data.length) return '';
    return f.kind == FieldKind.bool_ ? '' : displayFieldValue(f, data[row]);
  }

  /// Scrolls the list of cards so that [target] (a card or a field of the
  /// card of [row]) is in view; a card out of view is built first.
  Future<void> bringIntoView(int row, Finder target) async {
    final card = this.row(row).root;
    if (card.evaluate().isEmpty) {
      await tester.scrollUntilVisible(
        card,
        (row > currentCell.$1 ? 6 : -6) * RowCard.collapsedHeight,
        maxScrolls: 200,
        // The cards in the scroll of a phone form: that scroll moves.
        scrollable: _cardsInFormScroll
            ? find.ancestor(of: _list, matching: find.byType(Scrollable)).first
            : find
                  .descendant(of: _list, matching: find.byType(Scrollable))
                  .first,
      );
    }
    if (target.evaluate().isNotEmpty) await tester.ensureVisible(target);
    await settle();
  }

  /// A click on the collapsed card of [row]: it becomes the current row
  /// and expands (the cards layout).
  Future<void> expandCard(int row) async {
    if (!showsCards || expandedRow == row) return;
    final card = this.row(row).root;
    await bringIntoView(row, card);
    await tester.tap(card);
    await settle();
  }

  /// The cell of [row] and [column].
  GridCellHarness cell(int row, String column) {
    if (showsCards) return _cardCell(row, column);
    final c = columnIndex(column);
    final rowFinder = rowOfList(_list, row);
    final finder = ComputedFinder(() {
      final rows = rowFinder.evaluate();
      if (rows.isEmpty) return const [];
      final cells = cellsOfRow(rows.first);
      // The first cell is «№».
      return c + 1 < cells.length ? [cells[c + 1]] : const [];
    }, 'клітинка ${row + 1}:«$column»');
    setAbsentHint(
      finder,
      () => '(Рядків у таблиці: ${exists ? rowCount : 0}.)',
    );
    return child(GridCellHarness.kind, finder, '${row + 1}:«$column»');
  }

  GridCellHarness _cardCell(int row, String column) {
    final node = cellNodeId(row, column);
    final rowFinder = rowOfList(_list, row);
    final finder = ComputedFinder(() {
      final rows = rowFinder.evaluate();
      if (rows.isEmpty) return const [];
      for (final d in descendantsOf(rows.first)) {
        final w = d.widget;
        if (w is Semantics && w.properties.identifier == node) return [d];
      }
      // A collapsed card without the column: the card itself.
      return expandedRow == row ? const [] : [rows.first];
    }, 'картка ${row + 1}:«$column»');
    setAbsentHint(
      finder,
      () => '(Рядків у таблиці: ${exists ? rowCount : 0}.)',
    );
    return TableCardCellHarness(
      tester,
      finder,
      '${row + 1}:«$column»',
      this,
      row,
      column,
    );
  }

  /// The texts of the row [row], column by column.
  List<String> rowTexts(int row) => [
    for (final c in columns) cell(row, c).text,
  ];

  /// The texts of [column], row by row (the rows shown).
  List<String> columnTexts(String column) => [
    for (var r = 0; r < rowCount; r++)
      if (row(r).exists) cell(r, column).text,
  ];

  /// The error of the cell (its tooltip), `null` if none.
  String? cellError(int row, String column) => cell(row, column).tooltip;

  /// «?» of the current cell: its value has an explanation
  /// (`action:explain`).
  ExplainButtonHarness get explainButton =>
      byKey(ExplainButtonHarness.kind, const Key('grid-cell-explain'));

  /// Shift+F1 on the current cell.
  Future<void> explain() => keys.explain();

  /// The picker button of the current cell (date, month, code).
  ButtonHarness get cellButton {
    final calendar = keyed(const Key('grid-cell-calendar'));
    final pick = keyed(const Key('grid-cell-pick'));
    return child(
      ButtonHarness.kind,
      ComputedFinder(
        () => [...calendar.evaluate(), ...pick.evaluate()].take(1),
        'кнопка клітинки',
      ),
      'кнопка поточної клітинки',
    );
  }

  // ---- actions ----------------------------------------------------------

  /// Focuses the grid without a click.
  @override
  Future<void> focus() async {
    _state.focusGrid();
    await settle();
  }

  /// Clicks the cell (selects it and focuses the grid) the way a page with the
  /// semantics tree also receives the click ([Harness.pageTap]). The driver and
  /// a screen reader click the node of the cell, so a «tap» on it that does not
  /// select would be caught here.
  Future<void> select(int row, String column) => cell(row, column).pageTap();

  /// F2: starts editing the current cell.
  Future<void> edit() => keys.edit();

  /// Whether the cell of [row] and [column] is in the selected range of
  /// the copying.
  bool cellInRange(int row, String column) =>
      cell(row, column).first(TableRangeMarkHarness.kind).isSelected;

  /// The current cell: F2, [text] typed, Enter (commits and moves to the
  /// next cell). Fails when the cell does not open an editor.
  Future<void> typeCell(String text) async {
    if (!isEditing) await keys.edit();
    if (!editor.exists) {
      throw HarnessFailure(
        '$description: клітинка «$currentColumn» рядка '
        '${currentCell.$1 + 1} не відкрила редактор (F2).',
      );
    }
    await editor.enterText(text);
    await keys.enter();
  }

  /// Selects the cell, then [typeCell].
  Future<void> typeInto(int row, String column, String text) async {
    await select(row, column);
    await typeCell(text);
  }

  /// Ins: a new row (the cursor in its first column).
  Future<void> insertRow() => keys.insertRow();

  /// Del: removes the current row (not while editing).
  Future<void> deleteRow() => keys.deleteRow();

  /// F9: copies the current row.
  Future<void> copyRow() => keys.copyRow();

  /// Ctrl+↑ / Ctrl+↓: moves the row.
  Future<void> moveRowUp() => keys.moveRowUp();
  Future<void> moveRowDown() => keys.moveRowDown();

  /// F4: the picker, calendar or month of the current cell.
  Future<void> openPicker() => keys.openPicker();

  /// Ctrl+Shift+F4: the chosen item of the current reference cell in its
  /// card (a document in its form), as in a field of the header.
  Future<void> openItem() => keys.openItem();

  /// Esc: cancels editing the cell.
  Future<void> cancelEdit() => keys.escape();

  /// Enter: commits the cell being edited (or starts editing).
  Future<void> enter() => keys.enter();

  /// Chooses the variant [value] in the menu of an enum cell (opened with
  /// Enter).
  Future<void> chooseEnum(String value) =>
      screen.byKey(DrillMenuEntryHarness.kind, Key('enum-option-$value')).tap();

  /// Whether the open menu of an enum cell has the variant [value] (`''` is
  /// «—», no value).
  bool hasEnumOption(String value) =>
      screen.keyed(Key('enum-option-$value')).evaluate().isNotEmpty;

  /// Whether the menu of an enum cell is open.
  bool get isEnumMenuOpen =>
      screen.keyed(const Key('enum-menu')).evaluate().isNotEmpty;

  // ---- the buttons of the cell, the data, typing like a browser --------

  TableSectionGridState get _gridState => stateAs<TableSectionGridState>();

  /// «Календар (F4)» / «Вибрати місяць (F4)» of the current date or month
  /// cell.
  ButtonHarness get calendarButton =>
      byKey(ButtonHarness.kind, const Key('grid-cell-calendar'));

  /// «Вибрати (F4)» of the current code cell (`codeOf`); in the touch mode
  /// also «…» of the current reference cell (`action:cell-pick`).
  ButtonHarness get pickButton =>
      byKey(ButtonHarness.kind, const Key('grid-cell-pick'));

  // ---- a finger (the touch mode) ---------

  /// The «№» of the row [row] (from 0); for a card, the card itself (its header
  /// when expanded). A tap makes the row current.
  GridCellHarness rowNumber(int row) {
    if (showsCards) {
      return TableCardCellHarness(
        tester,
        rowOfList(_list, row),
        'картка №${row + 1}',
        this,
        row,
        columns.first,
        number: true,
      );
    }
    final rowFinder = rowOfList(_list, row);
    final finder = ComputedFinder(() {
      final rows = rowFinder.evaluate();
      if (rows.isEmpty) return const [];
      final cells = cellsOfRow(rows.first);
      return cells.isEmpty ? const [] : [cells.first];
    }, '«№» рядка ${row + 1}');
    setAbsentHint(
      finder,
      () => '(Рядків у таблиці: ${exists ? rowCount : 0}.)',
    );
    return child(GridCellHarness.kind, finder, '№${row + 1}');
  }

  /// A finger taps the cell of [row] and [column]: the app switches to touch
  /// mode, and the tap opens the editor of the cell.
  Future<void> touchCell(int row, String column) => cell(row, column).touch();

  /// A finger taps «№» of the row [row]: the row becomes current.
  Future<void> touchRowNumber(int row) => rowNumber(row).touch();

  /// The screen keyboard the cell editor asks for.
  TextInputType get editorKeyboard => editor.widgetAs<TextField>().keyboardType;

  /// The action of the «Enter» key on the screen keyboard for the editor;
  /// `null` means the default one.
  TextInputAction? get editorKeyboardAction =>
      editor.widgetAs<TextField>().textInputAction;

  /// A screen keyboard «next» that arrives only as a text input action, without
  /// the Enter key (the keyboard of an app build).
  Future<void> screenKeyboardNext() async {
    await tester.testTextInput.receiveAction(TextInputAction.next);
    await settle();
  }

  /// A screen keyboard «next» in a browser: the Enter key and, in the same task
  /// and before any frame, the text input action.
  Future<void> screenKeyboardEnter() async {
    await keys.down(LogicalKeyboardKey.enter);
    await tester.testTextInput.receiveAction(TextInputAction.next);
    await keys.up(LogicalKeyboardKey.enter);
    await settle();
  }

  /// The rows the form holds (API values: ids, decimal strings).
  List<DocRow> get rowData => _gridState.rows;

  /// The field errors of the last check, by path (`goods[2].qty`).
  Map<String, String> get errorsOf =>
      widgetAs<TableSectionGrid>().editor.fieldErrors;

  /// The value of the cell editor (text and selection).
  TextEditingValue get editorValue =>
      editor.widgetAs<TextField>().controller!.value;

  /// Presses the key of [ch] with its character, without a frame (a fast
  /// typist: keys within one frame).
  Future<void> sendChar(String ch) async {
    final key = _keyOf(ch);
    await keys.down(key, character: ch);
    await keys.up(key);
  }

  /// Presses the key of [ch] with its character and lets the frame settle.
  Future<void> pressChar(String ch) async {
    await sendChar(ch);
    await settle();
  }

  /// Types [text] the way a browser delivers it: for each character the key
  /// event goes through the focus tree; when a cell editor is open, the
  /// character then reaches the text field through the text input
  /// connection. One frame after each step, no settling.
  Future<void> typeLikeBrowser(String text, {bool withCharacter = true}) async {
    for (final ch in text.split('')) {
      final editing = editor.exists;
      final key = _keyOf(ch);
      if (withCharacter) {
        await keys.down(key, character: ch);
        await keys.up(key);
      } else {
        await keys.send(key);
      }
      await tester.pump();
      if (editing) {
        tester.testTextInput.updateEditingValue(typedInto(editorValue, ch));
        await tester.pump();
      }
    }
  }
}

/// Types as a typist faster than a busy page: the keys of [text] arrive one
/// after another before the page runs its next task (no frame or timer between
/// them), as the browser delivers them to a cell that has just started editing
/// with the semantics tree on. The keys at the positions [keyOnly] arrive while
/// no text field of the page has the DOM focus (the node of the cell still has
/// it), so their text never arrives. With [inputOf], their text goes instead to
/// the text input of that cell (`table:<name>/<row>/field:…`), which still has
/// the DOM focus after Enter left it, and never arrives either. The other keys
/// reach the open editor through the text input connection and are typed into
/// what it shows then. Pumps one frame at the end.
Future<void> typeBeforeTheNextTask(
  TableSectionGridHarness grid,
  String text, {
  Set<int> keyOnly = const {},
  String? inputOf,
}) async {
  final keeps = browserTextFieldHasFocus;
  final keepsField = browserFocusedFieldId;
  try {
    for (final (i, ch) in text.split('').indexed) {
      final lost = keyOnly.contains(i);
      browserTextFieldHasFocus = () => !lost || inputOf != null;
      browserFocusedFieldId = () => lost ? inputOf : null;
      await grid.sendChar(ch);
      if (!lost && grid.editor.exists) {
        grid.tester.testTextInput.updateEditingValue(
          typedInto(grid.editorValue, ch),
        );
      }
    }
  } finally {
    browserTextFieldHasFocus = keeps;
    browserFocusedFieldId = keepsField;
  }
  await grid.tester.pump();
}

/// The key of [ch] as the grid tests type it: the numpad «+» (quick entry of
/// amounts), and [keyOfCharacter] for any other character.
LogicalKeyboardKey _keyOf(String ch) =>
    ch == '+' ? LogicalKeyboardKey.numpadAdd : keyOfCharacter(ch);

/// A cell of a tabular section drawn as cards. In the expanded card of the
/// current row it is the cell itself under its label; in a collapsed card it is
/// the part that shows the column (or the card), with its text from the row as
/// the table would show it. A click, double click or touch on a cell of a
/// collapsed card first expands the card (a click on it) and then acts on the
/// cell, as a user does.
class TableCardCellHarness extends GridCellHarness {
  TableCardCellHarness(
    super.tester,
    super.root,
    super.description,
    this._grid,
    this._row,
    this._column, {
    this.number = false,
  });

  final TableSectionGridHarness _grid;
  final int _row;
  final String _column;

  /// «№» of the row: a tap of the card only makes the row current.
  final bool number;

  bool get _expanded => _grid.expandedRow == _row;

  /// The card expanded and [root] in view.
  Future<void> _reach() async {
    await _grid.bringIntoView(_row, root);
    await _grid.expandCard(_row);
    await _grid.bringIntoView(_row, root);
  }

  @override
  List<String> get texts =>
      _expanded ? super.texts : [_grid.cellTextOf(_row, _column)];

  @override
  bool get isChecked {
    if (_expanded) return super.isChecked;
    final f = _grid.columnNames[_grid.columnIndex(_column)];
    return _grid.rowData[_row][f] == true;
  }

  @override
  bool get isExplained => _expanded && super.isExplained;

  @override
  String? get tooltip {
    if (_expanded) return super.tooltip;
    final f = _grid.columnNames[_grid.columnIndex(_column)];
    return _grid.errorsOf['${_grid.tableName}[$_row].$f'];
  }

  @override
  Future<void> tap() async {
    await _reach();
    if (!number) await super.tap();
  }

  @override
  Future<void> pageTap() async {
    await _reach();
    if (!number) await super.pageTap();
  }

  @override
  Future<void> click({Duration hold = const Duration(milliseconds: 80)}) async {
    await _reach();
    if (!number) await super.click(hold: hold);
  }

  @override
  Future<void> doubleTap() async {
    await _reach();
    if (!number) await super.doubleTap();
  }

  @override
  Future<void> touch() async {
    await _reach();
    if (!number) await super.touch();
  }

  @override
  Future<void> touchAndHold() async {
    await _reach();
    if (!number) await super.touchAndHold();
  }
}
