import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart' show ProviderScope;
import 'package:material_ui/material_ui.dart';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/gestures.dart' show kTouchSlop;
import 'package:flutter/rendering.dart' show RenderAbstractViewport;

import '../../core/format/digit_code.dart';
import '../../core/format/formatters.dart';
import '../../core/format/period.dart';
import '../../core/models/models.dart';
import '../../core/providers.dart';
import '../../core/storage/key_value_store.dart';
import '../../core/ui/actions/app_commands.dart';
import '../../core/ui/async_view/async_view.dart';
import '../../core/ui/catalog_columns.dart' show columnSampleOf, roleOfField;
import '../../core/ui/data_display.dart';
import '../../core/ui/dense_table/dense_table.dart';
import '../../core/ui/ds/ds.dart';
import '../../core/ui/editor_pause.dart';
import '../../core/ui/error_view/error_view.dart';
import '../../core/ui/fields/field_editor/field_editor.dart';
import '../../core/ui/input_mode/finger_long_press/finger_long_press.dart';
import '../../core/ui/input_mode/menu_click/menu_click.dart';
import '../../core/ui/input_mode/finger_tap/finger_tap.dart';
import '../../core/ui/input_mode/input_mode.dart';
import '../../core/ui/lazy_column/lazy_column.dart';
import '../../core/ui/pickers/pickers.dart';
import '../../core/ui/actions/action_menu/action_menu.dart';
import '../../core/ui/table_selection/table_selection.dart';
import 'table_grid_source.dart';

/// [value] after [text] is typed into it the way a text field does: the text
/// replaces the selection (or is added at the end if there is no valid
/// selection), and the cursor ends up after it.
TextEditingValue typedInto(TextEditingValue value, String text) {
  final sel = value.selection.isValid
      ? value.selection
      : TextSelection.collapsed(offset: value.text.length);
  final next = value.text.replaceRange(sel.start, sel.end, text);
  return TextEditingValue(
    text: next,
    selection: TextSelection.collapsed(offset: sel.start + text.length),
  );
}

/// A dense editable grid for one tabular section of a document or one table
/// part of a catalog item ([TableGridSource]).
///
/// Navigation: arrows, Tab/Shift+Tab, Home/End. Editing: Enter/F2 or start
/// typing; Enter/Tab commit and move right, Esc cancels. A reference cell
/// behaves the same whether empty or filled, as a header field does: typing,
/// Enter, F2, Alt+↓, a double click or a tap opens the list under the cell
/// ([RefSuggestController]), with the value of a filled cell under the cursor.
/// «Відкрити список» there and F4 open the full picker, and Shift+F4 clears the
/// cell (as in any reference field in a grid). Catalog codes (`codeOf`) open a
/// picker (F4, Enter or typing); F4 in a date or month cell opens the calendar,
/// and `+` / `-` / `т` change a date as in a header field. Rows: Ins adds, F9
/// copies, Del removes, Ctrl+↑/↓ moves the row.
///
/// Touch mode (`InputModeScope`): tapping a cell starts its editor immediately
/// (the list under a reference cell with «…» beside it for the picker, the menu
/// of an enum, the calendar button of a date); tapping «№» only makes the row
/// current for the row buttons of the form. The «next» key of the screen
/// keyboard commits the cell and opens the next one. The behaviour of the mouse
/// and the keys is unchanged.
///
/// Explanations ([onExplain]): a cell whose value the server marks as explained
/// ([FieldStates.isCellExplained]: in the saved version, not changed since) has
/// a corner mark. The current cell shows «?» at its edge (a helper for the
/// mouse, `action:explain`), and Shift+F1 explains it.
///
/// Semantics: `table:<name>` on the grid, `table:<name>/<row>/field:<name>` on
/// every cell (rows from 0).
///
/// **Cards** ([layout]): a mode of the same grid; the rows, the cursor, the
/// editing, the keys, the editors and the semantics of the cells stay. Each row
/// is a collapsed [RowCard] ([cardSpecOf]: the title, the amount on the right,
/// «кількість × ціна», the number, an error mark). The current row expands into
/// a form: the same cells as in the table, each under its label, one below
/// another (two side by side on a wide card), with the row commands in the card
/// header. «Рядок» under the cards adds a row. [GridLayout.auto] shows cards in
/// a phone window; the user's choice is kept on the device ([layoutChoice]).
/// The grid owns the «Таблиця / Картки» switch ([GridLayoutToggle]) and keeps
/// it in one place on every screen: in the table, the right corner of the
/// column header, in its own space to the right of the last column
/// ([TableSectionGridState.layoutGutter]: the columns share the rest); with
/// cards, the end of the bar under the cards.
class TableSectionGrid extends StatefulWidget {
  const TableSectionGrid({
    super.key,
    required this.editor,
    required this.table,
    this.org,
    this.readOnly = false,
    this.accounts = const {},
    this.subcontoKinds = const {},
    this.onExplain,
    this.layout = GridLayout.auto,
    this.layoutChoice,
    this.marked = const {},
    this.onHeaderHeight,
  });

  /// The default layout of the rows ([GridLayout.auto]: cards in a phone
  /// window); a choice the user made for the table overrides it.
  final GridLayout layout;

  /// Called with the laid-out height of the grid header when it changes (a
  /// label that takes two lines): the host uses it to keep the table rows in
  /// view (`DsForm.tableInSightFor`).
  final ValueChanged<double>? onHeaderHeight;

  /// The layout chosen for this grid, passed by a host whose own layout depends
  /// on it (a phone form puts the cards into its single scroll). If `null`, the
  /// grid keeps its own choice under the name of its table ([layoutPrefsIdOf]).
  /// Either way the «Таблиця / Картки» switch belongs to the grid.
  final GridLayoutChoice? layoutChoice;

  /// The id under which the device keeps the layout of the tabular section
  /// [table]: shared by the table of the same name in every document.
  static String layoutPrefsIdOf(String table) => 'table.$table';

  /// The rows being edited: a `DocumentEditor` or a `CatalogTableSource`.
  final TableGridSource editor;
  final TableMeta table;

  /// The cells marked «changed here, not saved yet» by their paths
  /// (`goods[1].qty`; [GridCellMarks.assisted]): the values a module put
  /// into an open form, until it is saved.
  final Set<String> marked;
  final String? org;
  final bool readOnly;

  /// Chart of accounts for subconto columns whose type follows an account.
  final Map<String, AccountMeta> accounts;

  /// Analytics kinds (`meta.subcontoKinds`) resolving subconto codes to
  /// catalog types.
  final Map<String, SubcontoKind> subcontoKinds;

  /// Opens «Пояснення розрахунку» for the value of [field] in row [row]
  /// (Shift+F1, «?»); offered only in the cells the server marks as explained.
  /// `null` if the grid explains nothing (a table part of a catalog item).
  final void Function(int row, String field)? onExplain;

  @override
  State<TableSectionGrid> createState() => TableSectionGridState();
}

class TableSectionGridState extends State<TableSectionGrid> {
  final _gridFocus = FocusNode(debugLabel: 'table-grid');
  final _editFocus = GridEditorFocus(debugLabel: 'table-cell-editor');
  final _editController = TextEditingController();
  final _vScroll = ScrollController();
  final _hScroll = ScrollController();

  int _row = 0;
  int _col = 0;
  bool _editing = false;
  String? _editError;
  bool _picking = false;

  /// The sequence number of the current cell edit: an action of the screen
  /// keyboard applies only to the edit whose editor sent it
  /// ([_onScreenKeyboardNext]).
  int _editSession = 0;

  /// The edit whose editor is on screen. Before its first frame, the editor's
  /// focus node still belongs to the field of the cell just left.
  int _shownSession = 0;

  /// The reference field of the cell being edited: its editor holds the search
  /// text of the list under the cell, not a value.
  FieldMeta? _refField;

  /// The list under a reference cell.
  late final _suggest = RefSuggestController(
    text: _editController,
    onChoose: _chooseSuggestion,
    onCreate: (name) => unawaited(_createFromCell(name)),
    onOpenPicker: _pickFromList,
    onClosed: _onSuggestClosed,
    // Enter in a list opened without typing leaves the cell as it is and the
    // cursor moves on, as Enter does in a cell with the list closed.
    onPass: () {
      if (mounted && _editing) _commitEdit(move: (0, 1));
    },
  );

  /// The grid columns: the fields of the table, except service fields
  /// (`hidden`) and those whose `visibleWhen` reads a header field and does not
  /// hold at the moment. A `visibleWhen` on a field of the same row is checked
  /// per row ([_fieldAt]).
  List<FieldMeta> get fields {
    final header = widget.editor.formValues;
    final cached = _fields;
    if (cached != null &&
        identical(_fieldsHeader, header) &&
        identical(_fieldsTable, widget.table)) {
      return cached;
    }
    _fieldsHeader = header;
    _fieldsTable = widget.table;
    return _fields = [
      for (final f in widget.table.fields)
        if (!f.hidden &&
            (f.visibleWhen == null ||
                _isRowCondition(f.visibleWhen!) ||
                f.visibleWhen!.holdsIn(header)))
          f,
    ];
  }

  // Caches [fields] for the current header and table; the form values are
  // immutable, so every edit yields a new object.
  List<FieldMeta>? _fields;
  Object? _fieldsHeader;
  TableMeta? _fieldsTable;

  bool _isRowCondition(Condition c) =>
      c.fields.any((name) => widget.table.fields.any((f) => f.name == name));

  /// What the form does with [f] in row [index]: the server's state of the
  /// cell (`fieldStates`: hidden, required, read-only) and the conditions of
  /// the field over [row] and the header.
  FieldView _viewAt(FieldMeta f, int index, DocRow row) => widget
      .editor
      .fieldStates
      .viewOfCell(widget.table, index, f, widget.editor.formValues, row);

  /// Whether [f] applies to [row]. A field hidden by a condition on the row or
  /// by the server is shown blank and cannot be edited.
  bool _visibleInRow(FieldMeta f, int index, DocRow row) =>
      _viewAt(f, index, row).visible;

  List<DocRow> get rows => widget.editor.rows(widget.table.name);
  String get tableName => widget.table.name;

  /// Whether the cell of row [r], column [c] has an explanation to open.
  bool isExplained(int r, int c) =>
      widget.onExplain != null &&
      c >= 0 &&
      c < fields.length &&
      r >= 0 &&
      r < rows.length &&
      widget.editor.fieldStates.isCellExplained(tableName, r, fields[c].name);

  /// Shift+F1 / «?» on the current cell: its explanation, when it has one.
  bool explainCurrent() {
    final explain = widget.onExplain;
    if (explain == null || !isExplained(_row, _col)) return false;
    explain(_row, fields[_col].name);
    return true;
  }

  /// The node of the cell in the semantics tree:
  /// `table:<name>/<row>/field:<name>`.
  String _cellId(int r, int c) =>
      'table:$tableName/$r/field:${c < fields.length ? fields[c].name : c}';

  /// Current cell (row, column) — exposed for tests and the form toolbar.
  (int, int) get selection => (_row, _col);
  bool get isEditing => _editing;

  /// The cell being typed (`goods[1].qty`), including one that stepped aside
  /// while the keyboard is in a panel, or `null` if none is. Its text belongs
  /// to the grid until committed, and a module's change does not overwrite it.
  String? get editingPath => _editing && _col < fields.length
      ? '$tableName[$_row].${fields[_col].name}'
      : null;

  @override
  void initState() {
    super.initState();
    _editFocus.addListener(() {
      if (!_editFocus.hasFocus && _editing && !_paused) {
        _commitEdit(refocus: false);
      }
    });
    EditorPause.register(_gridFocus, _stepAside);
    EditorPause.register(_editFocus, _stepAside);
  }

  /// The keyboard is temporarily in a module's panel
  /// (`core/ui/editor_pause.dart`). A cell being typed (a value, or a reference
  /// search with its list) stays in its edit, uncommitted, and comes back as it
  /// was («12», the panel, Esc, «3» gives «123»). An edit that the first digit
  /// has just started also stays, although its editor takes focus only after
  /// its frame and the panel's key arrived in between.
  bool _paused = false;

  PausedEditor _stepAside() {
    final editing = _editing;
    final kept = _editController.value;
    _paused = editing;
    return PausedEditor(
      comeBack: () {
        _paused = false;
        if (!mounted) return;
        if (!_editing) {
          _gridFocus.requestFocus();
          return;
        }
        _editFocus.requestFocus();
        // After the editor has taken the focus (and selected all of itself).
        scheduleMicrotask(() {
          if (!mounted || !_editFocus.hasFocus) return;
          if (_editController.text == kept.text && kept.selection.isValid) {
            _editController.selection = kept.selection;
          }
        });
      },
      giveUp: () {
        if (!_paused) return;
        _paused = false;
        if (mounted && _editing && !_editFocus.hasFocus) {
          _commitEdit(refocus: false);
        }
      },
    );
  }

  // --- layout ---------------------------------------------------------------

  GridLayoutChoice? _ownChoice;

  /// The layout chosen for the grid: the host's
  /// ([TableSectionGrid.layoutChoice]) or the grid's own, kept on the device.
  GridLayoutChoice get layoutChoice =>
      widget.layoutChoice ??
      (_ownChoice ??= GridLayoutChoice(
        prefsId: TableSectionGrid.layoutPrefsIdOf(widget.table.name),
        store: _store,
        initial: widget.layout,
      ));

  KeyValueStore? get _store {
    try {
      return ProviderScope.containerOf(
        context,
        listen: false,
      ).read(keyValueStoreProvider);
    } on Object {
      return null; // a bare widget test: the choice lives with the grid
    }
  }

  /// Whether the rows are drawn as cards now.
  bool get showsCards => _cards;
  bool _cards = false;
  bool _laidOut = false;
  bool _listening = false;

  /// Whether the cards have their own box to scroll in. `false` if they sit in
  /// the page scroll at full height (the single scroll of a phone form,
  /// `FormBody.restGrows`).
  bool _cardsBounded = true;

  /// Whether the card of the current row is expanded. It is not until the user
  /// goes to the rows (a tap on a card, a key, an edit, a new row, the first
  /// error), so on a phone a document opens as a short list of cards. Tapping
  /// the header of the expanded card collapses it.
  bool get cardOpen => _cardOpen;
  bool _cardOpen = false;

  /// Handles a tap on the header of the expanded card: the card collapses and
  /// an open edit is written.
  void _collapseCard() {
    if (_editing) _commitEdit(refocus: false);
    setState(() => _cardOpen = false);
    _gridFocus.requestFocus();
  }

  /// The user picked a layout: an open edit is written first, as before a row
  /// command, because the cell is redrawn in the other layout.
  void _onLayoutChosen() => _commitBeforeRowAction();

  /// Determines the current layout from the choice and the window width. A
  /// switch keeps the current cell in view.
  void _resolveLayout(BuildContext context) {
    if (!_listening) {
      _listening = true;
      layoutChoice.addListener(_onLayoutChosen);
    }
    final cards =
        layoutChoice.resolve(MediaQuery.sizeOf(context).width) ==
        GridLayout.cards;
    if (cards != _cards && _laidOut) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        _ensureVisible(_row);
        _ensureColumnVisible(_col);
      });
    }
    _cards = cards;
    _laidOut = true;
  }

  @override
  void dispose() {
    _openTimer?.cancel();
    _settleTimer?.cancel();
    if (_listening) layoutChoice.removeListener(_onLayoutChosen);
    _ownChoice?.dispose();
    EditorPause.unregister(_gridFocus, _stepAside);
    EditorPause.unregister(_editFocus, _stepAside);
    _gridFocus.dispose();
    _editFocus.dispose();
    _suggest.dispose();
    _editController.dispose();
    _vScroll.dispose();
    _hScroll.dispose();
    super.dispose();
  }

  /// Field of [col] resolved for [row] (subconto types follow the account;
  /// a field the row's condition hides is read-only).
  FieldMeta _fieldAt(int row, int col) {
    final f = fields[col];
    if (row < 0 || row >= rows.length) return f;
    final r = rows[row];
    final view = _viewAt(f, row, r);
    if (!view.visible) return view.meta.copyWith(readOnly: true);
    if (f.subcontoOf == null) return view.meta;
    return view.meta.resolveFor(r, widget.accounts, widget.subcontoKinds);
  }

  /// Context of the choice parameters of the cell (row [row], field
  /// [field]): the server filters the picker by the header and this row.
  ChoiceRequest _choiceFor(int row, String field) =>
      widget.editor.choiceFor(tableName, row, field);

  bool _editableAt(int row, int col) =>
      !widget.readOnly &&
      col >= 0 &&
      col < fields.length &&
      !_fieldAt(row, col).readOnly &&
      // A block left whole, such as «Розподіл» of a split row, is edited
      // through the fields of its types or the row's «Розподілити…» dialog, not
      // the cell, so Tab and Enter do not stop at it.
      !_fieldAt(row, col).kind.isShownOnly;

  bool _editable(int col) => _editableAt(_row, col);

  void focusGrid() => _gridFocus.requestFocus();

  /// The row and column of the cell under the cursor while the grid or a cell
  /// editor has the keyboard; `null` when the keyboard is elsewhere. When a
  /// document's first save opens it at its own address, the form returns the
  /// keyboard to that cell ([focusCell]).
  (int, String)? get focusedCell {
    final columns = fields;
    if (columns.isEmpty || !(_gridFocus.hasFocus || _editFocus.hasFocus)) {
      return null;
    }
    return (_row, columns[_col.clamp(0, columns.length - 1)].name);
  }

  /// Focuses the cell of [row] in column [field] (the first column if the error
  /// is about the whole row), for the first error after a failed save. With
  /// [reveal], the rows scroll to it smoothly ([DsDuration.scroll]; immediately
  /// if system animations are off; request u6-cell-attention п. 1); a cursor
  /// moved by keys stays instant. The keyboard is in the grid immediately
  /// either way.
  void focusCell(int row, String? field, {bool reveal = false}) {
    final col = fields.indexWhere((f) => f.name == field);
    _select(row, col < 0 ? 0 : col, smooth: reveal);
    focusGrid();
  }

  /// With [smooth], the rows scroll to the cell smoothly (the way to an error).
  void _select(int row, int col, {bool smooth = false}) {
    final r = rows.isEmpty ? 0 : row.clamp(0, rows.length - 1);
    final c = fields.isEmpty ? 0 : col.clamp(0, fields.length - 1);
    setState(() {
      _row = r;
      _col = c;
      _cardOpen = true;
    });
    _ensureVisible(r, smooth: smooth);
    _ensureColumnVisible(c);
  }

  /// The left edge of each column in the grid's width (the «№» column
  /// first) and its width, as the last layout placed them.
  List<double> _colLefts = const [];
  List<double> _colWidths = const [];

  /// Scrolls the columns sideways so that column [c] is fully visible: in a
  /// table part wider than the window the cursor can land on a partly shown
  /// column. The first column brings «№» into view with it.
  void _ensureColumnVisible(int c) {
    if (!_hScroll.hasClients || c < 0 || c >= _colWidths.length) return;
    final pos = _hScroll.position;
    final left = c == 0 ? 0.0 : _colLefts[c];
    final right = _colLefts[c] + _colWidths[c];
    final view = pos.viewportDimension;
    double? to;
    if (left < pos.pixels || right - left > view) {
      to = left;
    } else if (right > pos.pixels + view) {
      to = right - view;
    }
    if (to != null) {
      _hScroll.jumpTo(to.clamp(0.0, pos.maxScrollExtent));
    }
  }

  void _ensureVisible(int r, {bool smooth = false}) {
    if (_cards) return _revealCard(r, smooth: smooth);
    if (!_vScroll.hasClients) return;
    final top = r * DsGridSize.of(context).row;
    final pos = _vScroll.position;
    double? to;
    if (top < pos.pixels) {
      to = top;
    } else if (top + DsGridSize.of(context).row >
        pos.pixels + pos.viewportDimension) {
      to = math.min(
        pos.maxScrollExtent,
        top + DsGridSize.of(context).row - pos.viewportDimension,
      );
    }
    if (to == null) return;
    final duration = smooth ? RowCardMotion.scrollTime(context) : Duration.zero;
    if (duration == Duration.zero) {
      _vScroll.jumpTo(to);
    } else {
      unawaited(
        _vScroll.animateTo(
          to,
          duration: duration,
          curve: RowCardMotion.scrollCurve,
        ),
      );
    }
  }

  /// Whether Tab / Enter stop at the cell: it must be editable and not a
  /// calculated column that the metadata marks `skipOnTab` («Номенклатура →
  /// Кількість → Ціна → наступний рядок»).
  bool _stopAt(int row, int col) =>
      _editableAt(row, col) && !fields[col].skipOnTab;

  /// Next cell after (row, col) in reading order where Tab stops, or
  /// `null`.
  (int, int)? _nextEditable(int row, int col, {bool backwards = false}) {
    var r = row;
    var c = col;
    for (
      var guard = 0;
      guard < (rows.length + 1) * (fields.length + 1);
      guard++
    ) {
      c += backwards ? -1 : 1;
      if (c >= fields.length) {
        c = 0;
        r++;
      } else if (c < 0) {
        c = fields.length - 1;
        r--;
      }
      if (r < 0 || r >= rows.length) return null;
      if (_stopAt(r, c)) return (r, c);
    }
    return null;
  }

  // --- row operations ----------------------------------------------------------

  /// When a row button of the form is pressed while a cell is edited (a tap
  /// keeps the editor open, whereas a mouse click closes it), the typed value
  /// goes into its row first, so the row that is copied, removed or moved is
  /// the one the editor was in.
  void _commitBeforeRowAction() {
    if (_editing) _commitEdit(refocus: false);
  }

  // --- the motion of the cards ---------------------------------------------
  //
  // The card layout shows what happens to the rows: a removed card folds away,
  // a new one grows in its place, and only then does the newly current card
  // open, with a smooth scroll to it ([RowCardMotion]: its durations and
  // curves). The rows, the cursor and the keys change immediately: Ins, Del and
  // typing never wait for an animation, and a key that edits the current row
  // opens its card immediately.

  /// A stable id for every row of the table, so that a card keeps its element
  /// (and its animation) as the rows around it come and go; the ids are renewed
  /// when the rows change by other means (a reload).
  List<int> _rowIds = const [];
  int _nextId = 0;

  /// [_rowIds] for the current rows, as a mutable list.
  List<int> get _ids {
    if (_rowIds.length != rows.length) {
      _rowIds = [for (var i = 0; i < rows.length; i++) ++_nextId];
    }
    return List.of(_rowIds);
  }

  /// The card of a just-removed row, which folds away at its position [at].
  ({int at, DocRow row, int id})? _leaving;

  /// The id of the just-added row, whose card grows in at its position.
  int? _arrived;

  /// The current card stays folded while a card comes or goes.
  bool _openHeld = false;
  Timer? _openTimer;

  /// Handles a row added at [index] ([ids] are the ids before it): its card
  /// grows in, then the current card opens.
  void _arrive(List<int> ids, int index) {
    final id = ++_nextId;
    ids.insert(index.clamp(0, ids.length), id);
    _rowIds = ids;
    if (!_cards) return;
    _arrived = id;
    _holdOpen(RowCardMotion.arriveTime(context));
  }

  /// Keeps the current card folded for [wait], then opens it and scrolls to it
  /// smoothly. A key that edits it opens it immediately ([_releaseOpen]).
  void _holdOpen(Duration wait) {
    _openTimer?.cancel();
    if (wait == Duration.zero) {
      _openHeld = false;
      return;
    }
    _openHeld = true;
    _openTimer = Timer(wait, () {
      if (!mounted || !_openHeld) return;
      setState(() => _openHeld = false);
      _revealCard(_row, smooth: true);
    });
  }

  /// Opens the current card immediately because an edit has started in it.
  void _releaseOpen() {
    _openTimer?.cancel();
    _openHeld = false;
  }

  /// Whether the card of row [r] is currently drawn expanded (for tests and
  /// harnesses: during an animation the cards are at other positions).
  bool cardExpandedNow(int r) => _expandedNow(r);

  /// Whether the card of row [r] is drawn expanded now.
  bool _expandedNow(int r) =>
      r == _row && _cardOpen && (!_openHeld || _editing);

  void addRow() {
    if (widget.readOnly) return;
    _commitBeforeRowAction();
    final at = rows.isEmpty ? 0 : _row + 1;
    final ids = _ids;
    final index = widget.editor.addRow(tableName, at: at);
    _arrive(ids, index);
    final firstEditable = List.generate(
      fields.length,
      (i) => i,
    ).firstWhere((c) => _stopAt(index, c), orElse: () => 0);
    _select(index, firstEditable);
    _gridFocus.requestFocus();
  }

  /// F9: copies the current row right below it and puts the cursor on the copy
  /// in the same column (as in BAS).
  void copyRow() {
    if (widget.readOnly || rows.isEmpty) return;
    _commitBeforeRowAction();
    final ids = _ids;
    final index = widget.editor.copyRow(tableName, _row);
    if (index < 0) return;
    _arrive(ids, index);
    _select(index, _col);
    _gridFocus.requestFocus();
  }

  void removeRow() {
    if (widget.readOnly || rows.isEmpty) return;
    _commitBeforeRowAction();
    final ids = _ids;
    final at = _row;
    final gone = _cards ? Map<String, Object?>.of(rows[at]) : null;
    widget.editor.removeRow(tableName, at);
    if (ids.length > at) ids.removeAt(at);
    _rowIds = ids;
    if (gone != null) {
      // The card of the removed row folds away at its place; the card that took
      // its place opens only then.
      _leaving = (at: at, row: gone, id: ++_nextId);
      _holdOpen(RowCardMotion.leaveTime(context));
    }
    _select(_row, _col);
  }

  void moveRow(int delta) {
    if (widget.readOnly) return;
    _commitBeforeRowAction();
    final to = _row + delta;
    if (to < 0 || to >= rows.length) return;
    final ids = _ids;
    widget.editor.moveRow(tableName, _row, to);
    ids.insert(to, ids.removeAt(_row));
    _rowIds = ids;
    _select(to, _col);
  }

  // --- editing -------------------------------------------------------------------

  /// [picker]: F4 opens the full reference picker instead of the list.
  Future<void> _startEdit({String? initialText, bool picker = false}) async {
    if (!_editable(_col) || rows.isEmpty) return;
    final f = _fieldAt(_row, _col);
    final row = rows[_row];
    switch (f.kind) {
      case FieldKind.ref:
      case FieldKind.account:
        // Typing, Enter, F2, a double click: the list under the cell, empty
        // or filled alike (a filled one on its value). F4: the picker.
        if (picker) {
          await _pickReference(f, initialText ?? '');
        } else {
          _startRefEdit(f, initialText ?? '');
        }
      case FieldKind.string when f.codeOf != null:
        await _pickCode(f, initialText ?? '');
      case FieldKind.enum_:
        await _pickEnum(f);
      case FieldKind.bool_:
        _setBool(f, _row, !(row[f.name] == true));
      // An analytics block is edited through the fields of its types, which the
      // form shows as columns (`AnalyticsBlocks.expandColumns`). A block left
      // whole only shows the names of its values; «Розподіл» is edited in the
      // row's dialog.
      case FieldKind.analytics ||
          FieldKind.costAddress ||
          FieldKind.analyticsSplit:
        return;
      case FieldKind.string ||
          FieldKind.text ||
          FieldKind.int_ ||
          FieldKind.decimal ||
          FieldKind.amount ||
          FieldKind.qty ||
          FieldKind.price ||
          FieldKind.rate ||
          FieldKind.date ||
          FieldKind.period ||
          FieldKind.composite:
        final current = row[f.name];
        // A letter that starts editing a code of digits is not typed.
        final code = DigitCode.of(f);
        if (initialText != null &&
            code != null &&
            !code.accepts('', initialText)) {
          return;
        }
        _editController.text =
            initialText ??
            (f.kind.isNumeric
                ? Fmt.numberForEditing(current)
                : switch (f.kind) {
                    FieldKind.date => Fmt.date(current?.toString()),
                    FieldKind.period => Fmt.period(current?.toString()),
                    FieldKind.string ||
                    FieldKind.text ||
                    FieldKind.int_ ||
                    FieldKind.decimal ||
                    FieldKind.amount ||
                    FieldKind.qty ||
                    FieldKind.price ||
                    FieldKind.rate ||
                    FieldKind.bool_ ||
                    FieldKind.enum_ ||
                    FieldKind.ref ||
                    FieldKind.account ||
                    FieldKind.composite ||
                    FieldKind.analytics ||
                    FieldKind.costAddress ||
                    FieldKind.analyticsSplit => current?.toString() ?? '',
                  });
        _editController.selection = initialText != null
            ? TextSelection.collapsed(offset: _editController.text.length)
            : TextSelection(
                baseOffset: 0,
                extentOffset: _editController.text.length,
              );
        _releaseOpen();
        setState(() {
          _editing = true;
          _cardOpen = true;
          _editSession++;
          _editError = null;
        });
        _focusEditorOnceShown();
    }
  }

  /// Gives the keyboard to the editor of the edit just started once its frame
  /// has built it; until then the grid has it and types into the editor
  /// ([_onKeyWhileEditing]).
  void _focusEditorOnceShown() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _shownSession = _editSession;
      // Not while the keyboard is in a panel ([_paused]).
      if (mounted && _editing && !_paused) _editFocus.requestFocus();
    });
  }

  // --- the list under a reference cell --------------------------------------

  /// Edits the reference cell as a search: the editor shows [text] and the list
  /// under the cell opens for it. If nothing is typed and the value of the cell
  /// is among the rows, the cursor is on it.
  void _startRefEdit(FieldMeta f, String text) {
    final row = _row;
    final current = row < rows.length ? rows[row][f.name] : null;
    _releaseOpen();
    _editController.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    setState(() {
      _editing = true;
      _cardOpen = true;
      _editSession++;
      _editError = null;
      _refField = f;
    });
    _suggest.open(
      context,
      (
        meta: f,
        org: widget.org,
        // Uses the same conditions as the picker of the cell: the header and
        // the row as they are right now.
        choice: () => _choiceFor(row, f.name),
        dataIn: null,
      ),
      text,
      current: current,
    );
    _focusEditorOnceShown();
  }

  /// The text typed after Esc closed the list: it opens again.
  void _onRefTextChanged(String text) {
    final f = _refField;
    if (f == null || _suggest.isOpen || !_editing) return;
    _startRefEdit(f, text);
  }

  /// The list closed without a choice (Esc): the cell stays in edit mode and
  /// shows its old value, fully selected, so the next letter starts a new
  /// search and a second Esc leaves the cell.
  void _onSuggestClosed() {
    final f = _refField;
    if (f == null || !_editing || rows.isEmpty) return;
    final shown = displayFieldValue(f, rows[_row]);
    _editController.value = TextEditingValue(
      text: shown,
      selection: TextSelection(baseOffset: 0, extentOffset: shown.length),
    );
  }

  /// Ends the editing of a reference cell; the value is not touched.
  void _endRefEdit() {
    _refField = null;
    if (_suggest.isOpen) _suggest.close();
    setState(() {
      _editing = false;
      _editError = null;
    });
  }

  /// Puts a chosen list row into the cell; Enter or a click ([advance]) moves
  /// on to the next cell, as after the picker.
  void _chooseSuggestion(RefSuggestion choice, {required bool advance}) {
    final f = _refField;
    if (f == null) return;
    final row = _row;
    _endRefEdit();
    if (!isSameChoice(choice.id, rows[row][f.name])) {
      widget.editor.setCell(
        tableName,
        row,
        f.name,
        choice.id,
        repr: choice.display,
      );
    }
    if (advance) _advanceAfterCommit();
    _gridFocus.requestFocus();
  }

  /// «Створити „текст“» (Ins in the list) opens the quick card of a new item.
  /// What is saved there goes into the cell and the cursor moves on. Esc in the
  /// card returns to the cell.
  Future<void> _createFromCell(String name) async {
    final f = _refField;
    if (f == null || _picking) return;
    final row = _row;
    _endRefEdit();
    _picking = true;
    try {
      final saved = await _suggest.createItem(context, name);
      if (saved != null && mounted) {
        widget.editor.setCell(
          tableName,
          row,
          f.name,
          saved.id,
          repr: saved.display,
        );
        _advanceAfterCommit();
      }
    } finally {
      _picking = false;
      if (mounted) _refocusAfterPicker();
    }
  }

  /// F4 or «Відкрити список» of the list: the full picker with the typed
  /// text.
  void _pickFromList(String query) {
    final f = _refField;
    if (f == null) return;
    _endRefEdit();
    unawaited(_pickReference(f, query));
  }

  /// Shift+F4 in the current reference cell clears it, as Shift+F4 clears a
  /// header field, even while it is being searched; the cursor stays on it.
  /// Returns `false` if it is not a reference cell that can be changed.
  bool _clearRefCell() {
    if (rows.isEmpty || !_editable(_col)) return false;
    final f = _fieldAt(_row, _col);
    // A list (enum) that may be empty is cleared too, as «—» does in a list
    // field of the header (keyboard.md §4): a derived rate typed by hand is
    // cleared this way, and the server fills it again («Змінено вручну.
    // Очистіть поле…»).
    final clearableEnum = f.kind == FieldKind.enum_ && !f.required;
    if (f.kind != FieldKind.ref &&
        f.kind != FieldKind.account &&
        !clearableEnum) {
      return false;
    }
    if (_editing) {
      if (_refField == null) return false; // a text being typed keeps it
      _endRefEdit();
    }
    final value = rows[_row][f.name];
    if (value != null && '$value'.isNotEmpty) {
      widget.editor.setCell(tableName, _row, f.name, null);
    }
    _gridFocus.requestFocus();
    return true;
  }

  /// Alt+Enter (⌥↵ on a Mac) without Ctrl or ⌘: a module's action next to
  /// «Провести» (`PlaceSlotKeys.post`), which the cell lets through.
  static bool _isAltEnter(LogicalKeyboardKey key) {
    final hw = HardwareKeyboard.instance;
    return (key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter) &&
        hw.isAltPressed &&
        !hw.isControlPressed &&
        !hw.isMetaPressed;
  }

  static bool _isOpenChosenKey(KeyEvent event) {
    final hw = HardwareKeyboard.instance;
    return event.logicalKey == LogicalKeyboardKey.f4 &&
        hw.isControlPressed &&
        hw.isShiftPressed &&
        !hw.isAltPressed &&
        !hw.isMetaPressed;
  }

  /// Opens the chosen value of the current reference cell ([openChosen]), also
  /// in a read-only cell, for viewing. What is saved in the card (a new name)
  /// goes into the cell, and the keyboard returns to the cell. Returns `false`
  /// if the cell holds nothing that can be opened.
  bool _openChosenCell() {
    if (_picking || rows.isEmpty) return false;
    final row = _row;
    final f = _fieldAt(row, _col);
    final id = rows[row][f.name];
    if (!opensChosen(context, f, id)) return false;
    _picking = true;
    unawaited(() async {
      try {
        final saved = await openChosen(context, f, '$id', org: widget.org);
        if (saved != null &&
            mounted &&
            !widget.readOnly &&
            !f.readOnly &&
            saved.id == '$id' &&
            row < rows.length &&
            rows[row][f.name] == id) {
          final shown = chosenPresentation(context, f.refType!, saved);
          if (shown != displayFieldValue(f, rows[row])) {
            widget.editor.setCell(tableName, row, f.name, id, repr: shown);
          }
        }
      } finally {
        _picking = false;
        if (mounted) _refocusAfterPicker();
      }
    }());
    return true;
  }

  static bool _isClearKey(KeyEvent event) {
    final hw = HardwareKeyboard.instance;
    return event.logicalKey == LogicalKeyboardKey.f4 &&
        hw.isShiftPressed &&
        !hw.isControlPressed &&
        !hw.isAltPressed &&
        !hw.isMetaPressed;
  }

  /// Handles keys in a reference cell being edited. An open list takes its own
  /// keys first ([RefSuggestController.handleKey]). With the list closed (after
  /// Esc), Enter, Tab and ↑ ↓ leave the cell unchanged, Esc leaves it, F4 opens
  /// the picker and Alt+↓ opens the list again. Shift+F4 clears the cell
  /// whether or not the list is open.
  KeyEventResult _onRefEditorKey(KeyEvent event) {
    final key = event.logicalKey;
    final hw = HardwareKeyboard.instance;
    final back = hw.isShiftPressed;
    if (event is KeyDownEvent && _isClearKey(event) && _clearRefCell()) {
      return KeyEventResult.handled;
    }
    if (_suggest.isOpen) {
      final result = _suggest.handleKey(event);
      if (key == LogicalKeyboardKey.tab && result != null) {
        if (_editing) {
          // No match taken: the list is closed, the cell is left as is.
          _commitEdit(move: (0, back ? -1 : 1));
        } else {
          final next = _nextEditable(_row, _col, backwards: back);
          if (next != null) _select(next.$1, next.$2);
          _gridFocus.requestFocus();
        }
        return KeyEventResult.handled;
      }
      if (result != null) return result;
      return KeyEventResult.ignored;
    }
    final modified = hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed;
    if (key == LogicalKeyboardKey.arrowDown && hw.isAltPressed) {
      _startRefEdit(_refField!, '');
      return KeyEventResult.handled;
    }
    if (modified) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.escape) {
      _cancelEdit();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.f4 && !back) {
      final f = _refField!;
      final typed = _editController.text.trim();
      final shown = displayFieldValue(f, rows[_row]);
      _pickFromList(typed == shown ? '' : typed);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      _commitByEnter();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      _commitEdit(move: (0, back ? -1 : 1));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      _commitEdit(move: (1, 0));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      _commitEdit(move: (-1, 0));
      return KeyEventResult.handled;
    }
    // Ins belongs to the cell being edited: it adds no row.
    if (AppCommands.isCreate(event)) return KeyEventResult.handled;
    return KeyEventResult.ignored;
  }

  Future<void> _pickReference(FieldMeta f, String initialSearch) async {
    if (_picking) return;
    _picking = true;
    final row = _row;
    // Opened without typing: on the value of the cell; Enter on it keeps
    // the value and the row is not recalculated.
    final value = rows[row][f.name];
    final current = initialSearch.isEmpty && value != null && '$value' != ''
        ? '$value'
        : null;
    try {
      if (f.kind == FieldKind.account) {
        final acc = await pickAccount(
          context,
          initialSearch: initialSearch,
          choice: _choiceFor(row, f.name),
          current: current,
        );
        if (acc != null && mounted) {
          if (!isSameChoice(acc.code, value)) {
            widget.editor.setCell(
              tableName,
              row,
              f.name,
              acc.code,
              repr: acc.name,
            );
          }
          _advanceAfterCommit();
        }
      } else if (f.refType != null) {
        final choice = await pickReference(
          context,
          refType: f.refType!,
          refKind: f.refKind,
          org: widget.org,
          initialSearch: initialSearch,
          choice: _choiceFor(row, f.name),
          current: current,
          openRefused: RefAccessScope.peek(context).openRefusal(f.refType),
          withGroups: f.choosesGroups,
        );
        if (choice != null && mounted) {
          if (!isSameChoice(choice.id, value)) {
            widget.editor.setCell(
              tableName,
              row,
              f.name,
              choice.id,
              repr: choice.display,
            );
          }
          _advanceAfterCommit();
        }
      }
    } finally {
      _picking = false;
      if (mounted) _refocusAfterPicker();
    }
  }

  /// After a cell's picker (a reference, a code, a date, a month, an enum)
  /// closes, the keyboard returns to the grid: to the next cell after a choice
  /// (quick entry «Номенклатура → Кількість») or to the same cell after Esc, so
  /// Tab / Shift+Tab continue from cell to cell. Focus is requested again after
  /// the frame, because the closing route gives focus back to the page then,
  /// and it must land here, not on the table area around the grid.
  void _refocusAfterPicker() {
    _gridFocus.requestFocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && !_editing && !_gridFocus.hasPrimaryFocus) {
        final route = ModalRoute.of(context);
        if (route == null || route.isCurrent) _gridFocus.requestFocus();
      }
    });
  }

  /// Sets a yes/no cell to [value]. An `exclusive` column is set in at most one
  /// row, like a radio button: setting it in [row] first clears it in the rows
  /// that have it («Основний» of the kinds of activity: one main КВЕД; the
  /// server would reject two).
  void _setBool(FieldMeta f, int row, bool value) {
    if (f.exclusive && value) {
      final all = rows;
      for (var i = 0; i < all.length; i++) {
        if (i != row && all[i][f.name] == true) {
          widget.editor.setCell(tableName, i, f.name, false);
        }
      }
    }
    widget.editor.setCell(tableName, row, f.name, value);
  }

  /// Picks the code of a catalog item (`codeOf`, such as the timesheet letter
  /// code): opens the catalog picker with the typed text as the search; Enter
  /// takes the item whose code is typed exactly («РН» ⏎).
  Future<void> _pickCode(FieldMeta f, String initialSearch) async {
    final type = f.codeOf;
    if (_picking || type == null) return;
    _picking = true;
    final row = _row;
    final value = rows[row][f.name]?.toString() ?? '';
    try {
      final item = await pickCatalogItem(
        context,
        type: type,
        org: widget.org,
        initialSearch: initialSearch,
        currentCode: initialSearch.isEmpty && value.isNotEmpty ? value : null,
      );
      if (item != null && mounted) {
        if (item.code != value) {
          widget.editor.setCell(tableName, row, f.name, item.code);
        }
        _advanceAfterCommit();
      }
    } finally {
      _picking = false;
      if (mounted) _refocusAfterPicker();
    }
  }

  /// F4 in a date or month cell (or the cell button): the calendar or the
  /// month picker, from the text being typed when the cell is edited.
  Future<void> _pickDateCell() async {
    if (_picking || !_editable(_col) || rows.isEmpty) return;
    final f = _fieldAt(_row, _col);
    if (f.kind != FieldKind.date && f.kind != FieldKind.period) return;
    final row = _row;
    Object? current = rows[row][f.name];
    if (_editing) {
      final (ok, typed, _) = _parse(f, _editController.text);
      if (ok && typed != null) current = typed;
      setState(() {
        _editing = false;
        _editError = null;
      });
    }
    _picking = true;
    try {
      final String? picked;
      if (f.kind == FieldKind.date) {
        final day = await showAppDatePicker(
          context: context,
          initialDate:
              Fmt.parseIso(current?.toString()) ?? businessTodayOf(context),
          builder: (_, child) => ClosesWithPage(child: child!),
        );
        picked = day == null ? null : Fmt.iso(day);
      } else {
        final month = await showMonthPicker(
          context,
          Period.tryParse(current?.toString()) ??
              Period.ofDate(businessTodayOf(context)),
        );
        picked = month?.toString();
      }
      if (picked != null && mounted) {
        if (rows[row][f.name]?.toString() != picked) {
          widget.editor.setCell(tableName, row, f.name, picked);
        }
        _advanceAfterCommit();
      }
    } finally {
      _picking = false;
      if (mounted) _refocusAfterPicker();
    }
  }

  /// `+`, `-`, `т` on a date cell ([Fmt.dateKeyInput]): while editing they
  /// change the typed text, otherwise they change the value of the cell
  /// immediately.
  bool _dateKey(String? ch) {
    if (ch == null || !_editable(_col) || rows.isEmpty) return false;
    final f = _fieldAt(_row, _col);
    if (f.kind != FieldKind.date) return false;
    final today = businessTodayOf(context);
    if (_editing) {
      final next = Fmt.dateKeyInput(_editController.text, ch, today: today);
      if (next == null) return false;
      _editController.value = TextEditingValue(
        text: next,
        selection: TextSelection.collapsed(offset: next.length),
      );
      setState(() => _editError = null);
      return true;
    }
    final shown = Fmt.date(rows[_row][f.name]?.toString());
    final next = Fmt.dateKeyInput(shown, ch, today: today);
    if (next == null) return false;
    final iso = Fmt.parseDateInput(next, reference: today);
    if (iso != null && iso != rows[_row][f.name]?.toString()) {
      widget.editor.setCell(tableName, _row, f.name, iso);
    }
    return true;
  }

  /// The choice of an enum value; the current one is marked ✓ and focused, so
  /// Enter keeps it. Letters typed on an enum cell choose its value as in BAS,
  /// picking the variant whose label starts with them («7» — «7 %», «зим» —
  /// «Зимовий»), and the cursor stays. If no label starts so, the user is told
  /// rather than left guessing (no typed character is lost).
  final _enumTyping = TypeAhead();

  void _typeEnum(FieldMeta f, String ch) {
    final row = _row;
    final values = f.enumValues;
    final current = rows[row][f.name]?.toString();
    final i = _enumTyping.match(ch, [
      for (final v in values) v.label,
    ], current: values.indexWhere((v) => v.value == current));
    if (i == null) {
      final typed = _enumTyping.typed;
      showSnack(
        context,
        '«${f.label}»: немає значення на «${typed.isEmpty ? ch : typed}» — '
        '${AppCommands.hint(_pickerKey)} відкриває перелік',
        tone: StatusTone.warning,
        replace: true,
      );
      return;
    }
    final value = values[i].value;
    if (value != current) widget.editor.setCell(tableName, row, f.name, value);
  }

  Future<void> _pickEnum(FieldMeta f) async {
    // A second Enter before the menu took the focus opens no second menu.
    if (_picking) return;
    _picking = true;
    final row = _row;
    final current = rows[row][f.name]?.toString();
    final String? value;
    try {
      value = await showAppDialog<String>(
        context,
        builder: (context) => DrillMenuDialog<String>(
          key: const Key('enum-menu'),
          title: f.label,
          options: [
            // Offers «—» for a list that may be empty, as a list field of the
            // header does: choosing it removes the value, and a derived value
            // comes back.
            if (!f.required)
              DrillMenuOption(
                key: const Key('enum-option-'),
                value: _noEnumValue,
                label: '—',
                selected: current == null || current.isEmpty,
              ),
            for (final v in f.enumValues)
              DrillMenuOption(
                key: Key('enum-option-${v.value}'),
                value: v.value,
                label: v.label,
                selected: v.value == current,
              ),
          ],
        ),
      );
    } finally {
      _picking = false;
    }
    if (value != null && mounted) {
      final next = value == _noEnumValue ? null : value;
      if (next != current && !(next == null && (current ?? '').isEmpty)) {
        widget.editor.setCell(tableName, row, f.name, next);
      }
      _advanceAfterCommit();
    }
    if (mounted) _refocusAfterPicker();
  }

  /// The «—» option of the menu of an enum cell ([_pickEnum]): no value.
  static const _noEnumValue = '';

  /// Handles Enter on a cell that cannot be edited: moves to the next cell
  /// where Enter stops or, in a table where it stops nowhere (read-only), to
  /// the next cell in reading order. Returns `false` on the last cell, so the
  /// form moves on.
  bool _enterPast() {
    final next = _nextEditable(_row, _col);
    if (next != null) {
      _select(next.$1, next.$2);
      return true;
    }
    if (_col + 1 < fields.length) {
      _select(_row, _col + 1);
      return true;
    }
    if (_row + 1 < rows.length) {
      _select(_row + 1, 0);
      return true;
    }
    return false;
  }

  void _advanceAfterCommit() {
    final next = _nextEditable(_row, _col);
    if (next != null && next.$1 == _row) _select(next.$1, next.$2);
  }

  /// Parses the inline editor text; returns (ok, wireValue, errorMessage).
  (bool, Object?, String?) _parse(FieldMeta f, String text) {
    if (f.kind.isNumeric) {
      try {
        final n = Fmt.normalizeNumberInput(text, f.kind);
        if (n == null) return (true, null, null);
        return (true, f.kind == FieldKind.int_ ? int.parse(n) : n, null);
      } on FormatException catch (e) {
        return (false, null, e.message);
      }
    }
    if (f.kind == FieldKind.date) {
      if (text.trim().isEmpty) return (true, null, null);
      final reference = inputReferenceOf(context);
      final iso = Fmt.parseDateInput(text, reference: reference);
      return iso == null
          ? (
              false,
              null,
              Fmt.dateInputNoSuchDay(text, reference: reference) ??
                  'Формат дати: ДД.ММ.РРРР',
            )
          : (true, iso, null);
    }
    if (f.kind == FieldKind.period) {
      if (text.trim().isEmpty) return (true, null, null);
      final reference = inputReferenceOf(context);
      final wire = Fmt.parsePeriodInput(text, reference: reference);
      return wire == null
          ? (
              false,
              null,
              Fmt.periodInputIsDay(text, reference: reference) ??
                  'Формат місяця: ММ.РРРР',
            )
          : (true, wire, null);
    }
    return (true, text, null);
  }

  /// Writes an open cell edit into the document before a form action
  /// (save, post, close). Returns `false` when the typed text is invalid:
  /// the editor then stays open with the error, and the action must not
  /// proceed with the old value.
  bool commitPendingEdit() {
    if (!_editing) return true;
    final ok = _commitEdit(refocus: false, keepInvalid: true);
    if (!ok) {
      showErrorSnack(
        context,
        UserError(
          '${_editError ?? 'Некоректне значення'}. '
          'Виправте значення клітинки або '
          '${AppCommands.withKey(context, 'скасуйте редагування', AppCommands.back)}.',
        ),
      );
      _editFocus.requestFocus();
    }
    return ok;
  }

  /// [move]: `null` means stay, otherwise it is a (dRow, dCol) direction; dCol = ±1 moves to the next/previous editable cell. Returns `false` when the text could not be parsed; the edit stays open when [move] is given or [keepInvalid] is set, otherwise (focus left) it is dropped.
  bool _commitEdit({
    (int, int)? move,
    bool refocus = true,
    bool keepInvalid = false,
  }) {
    if (!_editing) return true;
    if (_refField != null) {
      // The editor of a reference holds a search, not a value: leaving it
      // without a choice keeps the value.
      _endRefEdit();
      if (move != null) {
        final (dr, dc) = move;
        if (dc != 0) {
          final next = _nextEditable(_row, _col, backwards: dc < 0);
          if (next != null) _select(next.$1, next.$2);
        } else {
          _select(_row + dr, _col);
        }
      }
      if (refocus) _gridFocus.requestFocus();
      return true;
    }
    final f = _fieldAt(_row, _col);
    final (ok, value, error) = _parse(f, _editController.text);
    if (!ok) {
      setState(() => _editError = error);
      if (move != null) {
        // On Enter / Tab / ↑↓ with text that is not a value, the editor stays
        // open and says why.
        showErrorSnack(context, UserError(error ?? 'Некоректне значення'));
      }
      if (move == null && !keepInvalid) {
        // Focus left with invalid text: drop the edit, keep the old value.
        setState(() {
          _editing = false;
          _editError = null;
        });
        showErrorSnack(context, UserError(error ?? 'Некоректне значення'));
      }
      return false;
    }
    final old = rows[_row][f.name];
    setState(() {
      _editing = false;
      _editError = null;
    });
    if (old?.toString() != value?.toString()) {
      widget.editor.setCell(tableName, _row, f.name, value);
    }
    if (move != null) {
      final (dr, dc) = move;
      if (dc != 0) {
        final next = _nextEditable(_row, _col, backwards: dc < 0);
        if (next != null) _select(next.$1, next.$2);
      } else {
        _select(_row + dr, _col);
      }
    }
    if (refocus) _gridFocus.requestFocus();
    return true;
  }

  /// Drops an open cell edit (the form re-reads the document).
  void cancelPendingEdit() {
    if (_editing) _cancelEdit();
  }

  void _cancelEdit() {
    if (_refField != null) {
      _endRefEdit();
    } else {
      setState(() {
        _editing = false;
        _editError = null;
      });
    }
    _gridFocus.requestFocus();
  }

  // --- touch --------------------------------------------------------------
  //
  // What a finger does, independent of where the cells are: a row layout (the
  // table, a card of the row) calls these from its [FingerTap]s.

  /// Whether the user is currently working with a finger. In a callback, this
  /// is the mode of the press that called it.
  bool _byTouch(BuildContext context) =>
      InputModeScope.of(context) == InputMode.touch;

  /// Handles a finger lifted from the cell of row [r], column [c]. The press
  /// made the cell current, and its editor opens immediately, as on a double
  /// click with the mouse or on Enter or F2 with the keys. A reference shows
  /// the list under the cell with an empty search, filled or not (its «…» opens
  /// the picker); an enum shows its menu and a code its picker; a check box
  /// flips; the rest open the text editor with the value selected. A cell that
  /// cannot be edited only becomes current.
  void _touchCell(int r, int c) {
    if (rows.isEmpty || r >= rows.length || c >= fields.length) return;
    if (_editing && r == _row && c == _col) return; // its editor has it
    if (_picking) return;
    if (_editing) _commitEdit(refocus: false);
    if (r != _row || c != _col) _select(r, c);
    _gridFocus.requestFocus();
    if (_editableAt(r, c)) _openByTouch(_fieldAt(r, c));
  }

  /// The editor of the current cell of [f] for a finger: the list under a
  /// reference, what Enter opens for the rest.
  void _openByTouch(FieldMeta f) {
    if (f.kind == FieldKind.ref || f.kind == FieldKind.account) {
      _startRefEdit(f, '');
    } else {
      unawaited(_startEdit());
    }
  }

  /// Handles a finger lifted from «№» of row [r]: the row becomes current in
  /// the same column, without an editor (or screen keyboard), for the row
  /// buttons of the form (copy, remove, up, down).
  void _touchRowNumber(int r) {
    if (r >= rows.length) return;
    if (_editing) _commitEdit(refocus: false);
    _select(r, _col);
    _gridFocus.requestFocus();
  }

  /// «…» of a reference cell for a finger opens the picker: with the text typed
  /// in the cell if its list is open (as F4 does there), otherwise on the value
  /// of the cell.
  void _pickByTouch() {
    final f = _refField;
    if (f != null && _editing && rows.isNotEmpty) {
      final typed = _editController.text.trim();
      final shown = displayFieldValue(f, rows[_row]);
      _pickFromList(typed == shown ? '' : typed);
      return;
    }
    if (_editing) _commitEdit(refocus: false);
    unawaited(_startEdit(picker: true));
  }

  /// Whether after the «next» key of the screen keyboard a finger goes straight
  /// into the editor of the cell of [f], the one moved to: the kinds the
  /// keyboard types into (a text, a number, a date, the search of a reference).
  /// An enum (its menu), a code (its picker) and a check box (a tap flips it)
  /// wait for their own tap.
  static bool _typedByKeyboard(FieldMeta f) => switch (f.kind) {
    FieldKind.enum_ ||
    FieldKind.bool_ ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => false,
    FieldKind.string => f.codeOf == null,
    FieldKind.text ||
    FieldKind.int_ ||
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate ||
    FieldKind.date ||
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.period ||
    FieldKind.composite => true,
  };

  /// Enter in the cell editor: the cell is committed and the cursor moves on.
  /// With a finger (the screen keyboard's «next», which a browser sends as the
  /// key Enter), the editor of the new cell opens too, so the screen keyboard
  /// stays up from cell to cell («Номенклатура → Кількість → Ціна»). The
  /// keyboard focus stays in the editor meanwhile and never goes to the grid
  /// between the two edits.
  void _commitByEnter() {
    if (!_byTouch(context)) {
      _commitEdit(move: (0, 1));
      return;
    }
    final from = (_row, _col);
    if (!_commitEdit(move: (0, 1), refocus: false)) return;
    final f = (_row, _col) != from && _editable(_col)
        ? _fieldAt(_row, _col)
        : null;
    if (f != null && _typedByKeyboard(f)) {
      _openByTouch(f);
    } else {
      _gridFocus.requestFocus();
    }
  }

  /// Handles the screen keyboard's «next» sent as a text input action by the
  /// editor of the edit [session]. It does the same as Enter, a frame later,
  /// for a keyboard that sends no key (an app build). A browser also sends the
  /// key Enter in the same task: whichever of the two came first, that key has
  /// already moved on to the next cell (a new edit) by then, so the action does
  /// nothing.
  void _onScreenKeyboardNext(int session) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_editing || _editSession != session) return;
      if (_refField != null && _suggest.isOpen) return; // a finger chooses
      _commitByEnter();
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  // --- keyboard ------------------------------------------------------------------

  KeyEventResult _onEditorKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    // On the web, a character typed while the browser moves its text input to
    // the editor arrives without its text, so it is typed here
    // (`keepTypedKey`). This does not apply to the grid's own node, where
    // [_onKeyWhileEditing] types it.
    if (node == _editFocus || _editFocus.hasFocus) {
      keepTypedKey(
        event,
        controller: _editController,
        typing: () => mounted && _editing && _editFocus.hasFocus,
        onText: _refField != null ? _onRefTextChanged : null,
        // Immediately types here the text of a key that the browser typed into
        // the input of the cell just left (Enter in a date cell).
        fieldId: _cellId(_row, _col),
      );
    }
    if (_refField != null) return _onRefEditorKey(event);
    final key = event.logicalKey;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    if (key == LogicalKeyboardKey.escape) {
      _cancelEdit();
      return KeyEventResult.handled;
    }
    final keyboard = HardwareKeyboard.instance;
    final modified =
        keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed;
    if (key == LogicalKeyboardKey.f4 && !modified && _isDateCell) {
      unawaited(_pickDateCell());
      return KeyEventResult.handled;
    }
    if (!modified && _dateKey(event.character)) return KeyEventResult.handled;
    if (AppCommands.primaryHeld &&
        (key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter ||
            key == LogicalKeyboardKey.keyS)) {
      // Ctrl+Enter / Ctrl+S belong to the form: it commits the pending
      // edit (or stops on an invalid value) before saving or posting.
      return KeyEventResult.ignored;
    }
    if (_isAltEnter(key)) {
      // Alt+Enter (⌥↵ on a Mac) is the action beside «Провести»
      // (`PlaceSlotKeys.post`), not an Enter of the cell. The typed value is
      // committed (the action runs on a copy of the document) and the key
      // passes on; an invalid value stops it here.
      return commitPendingEdit()
          ? KeyEventResult.ignored
          : KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      _commitByEnter();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      _commitEdit(move: (0, shift ? -1 : 1));
      return KeyEventResult.handled;
    }
    if ((key == LogicalKeyboardKey.arrowDown ||
            key == LogicalKeyboardKey.arrowUp) &&
        AppCommands.commandKey &&
        keyboard.isMetaPressed) {
      // ⌘↑ / ⌘↓ in the field of a Mac: the start / the end of its text.
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      _commitEdit(move: (1, 0));
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      _commitEdit(move: (-1, 0));
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  KeyEventResult _onGridKey(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (_editing) {
      // Ins belongs to the text being typed, not to the table area around the
      // grid ([TableAreaKeys]), so it adds no row in the middle of an edit. The
      // open list under a reference cell takes it for «Створити».
      if (AppCommands.isCreate(event) && _refField == null) {
        return KeyEventResult.handled;
      }
      return _onKeyWhileEditing(event);
    }
    // The copying: Ctrl+C, Ctrl+Shift+C, Ctrl+A, Shift+arrows; a
    // move without Shift drops the range. An edited cell keeps its keys.
    if (_selectionKey(node, event) case final result?) return result;
    final ctrl = HardwareKeyboard.instance.isControlPressed;
    final shift = HardwareKeyboard.instance.isShiftPressed;
    // Shift+F1: the explanation of the current cell; a cell without one
    // lets the key go on to the form.
    if (AppCommands.isExplain(event) && explainCurrent()) {
      return KeyEventResult.handled;
    }
    // Ctrl+↑ / Ctrl+↓, ⌘↑ / ⌘↓ on a Mac (AppCommands.moveRowUp).
    final primary = AppCommands.primaryHeld;
    if (primary && key == LogicalKeyboardKey.arrowUp) {
      moveRow(-1);
      return KeyEventResult.handled;
    }
    if (primary && key == LogicalKeyboardKey.arrowDown) {
      moveRow(1);
      return KeyEventResult.handled;
    }
    // Ctrl+Shift+F4: the chosen item of a reference cell in its card (a
    // document in its form), as in a field of the header.
    if (_isOpenChosenKey(event) && _openChosenCell()) {
      return KeyEventResult.handled;
    }
    if (ctrl || primary) {
      // Ctrl+S / Ctrl+Enter (⌘S / ⌘↵ on a Mac) belong to the form
      return KeyEventResult.ignored;
    }
    // Alt+Enter is the action beside «Провести», not the edit of a cell.
    if (_isAltEnter(key)) return KeyEventResult.ignored;
    if (AppCommands.isCreate(event)) {
      addRow();
      return KeyEventResult.handled;
    }
    if (rows.isEmpty) return KeyEventResult.ignored;
    if (key == LogicalKeyboardKey.arrowDown &&
        HardwareKeyboard.instance.isAltPressed &&
        _editable(_col)) {
      // Alt+↓: the list under a reference cell.
      final f = _fieldAt(_row, _col);
      if (f.kind == FieldKind.ref || f.kind == FieldKind.account) {
        _startRefEdit(f, '');
        return KeyEventResult.handled;
      }
    }
    if (key == LogicalKeyboardKey.arrowDown) {
      _select(_row + 1, _col);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      _select(_row - 1, _col);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowLeft) {
      _select(_row, _col - 1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowRight) {
      _select(_row, _col + 1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.home) {
      _select(_row, 0);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.end) {
      _select(_row, fields.length - 1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      final next = _nextEditable(_row, _col, backwards: shift);
      if (next == null) return KeyEventResult.ignored; // leave the grid
      _select(next.$1, next.$2);
      return KeyEventResult.handled;
    }
    if (key == AppCommands.markDeletion.trigger) {
      removeRow();
      return KeyEventResult.handled;
    }
    if (key == AppCommands.copy.trigger && !shift) {
      copyRow();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.f4 && _isDateCell) {
      unawaited(_pickDateCell());
      return KeyEventResult.handled;
    }
    // Shift+F4 clears a reference cell and a list that may be empty
    // (keyboard.md §4, §5); F4 below opens its picker.
    if (_isClearKey(event) && _clearRefCell()) return KeyEventResult.handled;
    if ((key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter) &&
        !_editable(_col)) {
      // On a cell without an editor (a calculated column, a read-only table),
      // Enter moves on, as it does through the read-only fields of a form; from
      // the last cell the form takes it.
      return _enterPast() ? KeyEventResult.handled : KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter ||
        key == AppCommands.open.trigger ||
        key == LogicalKeyboardKey.f4) {
      unawaited(_startEdit(picker: key == LogicalKeyboardKey.f4));
      return KeyEventResult.handled;
    }
    if (!HardwareKeyboard.instance.isAltPressed && _dateKey(event.character)) {
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.space &&
        _editable(_col) &&
        fields[_col].kind == FieldKind.bool_) {
      unawaited(_startEdit());
      return KeyEventResult.handled;
    }
    final ch = event.character;
    if (!HardwareKeyboard.instance.isAltPressed &&
        _printable(ch) &&
        _editable(_col) &&
        fields[_col].kind == FieldKind.enum_ &&
        rows.isNotEmpty) {
      _typeEnum(fields[_col], ch!);
      return KeyEventResult.handled;
    }
    if (!HardwareKeyboard.instance.isAltPressed &&
        _printable(ch) &&
        _editable(_col) &&
        fields[_col].kind != FieldKind.bool_ &&
        fields[_col].kind != FieldKind.enum_) {
      unawaited(_startEdit(initialText: ch));
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// The picker button of the current cell, or `null` for kinds without
  /// one here (references open their picker on Enter or typing already).
  Widget? _cellButton(FieldMeta f) => switch (f.kind) {
    FieldKind.date => DsGridCellButton(
      key: const Key('grid-cell-calendar'),
      tooltip: AppCommands.withKey(context, 'Календар', _pickerKey),
      icon: DsIcons.calendarMonth,
      onPressed: () => unawaited(_pickDateCell()),
    ),
    FieldKind.period => DsGridCellButton(
      key: const Key('grid-cell-calendar'),
      tooltip: AppCommands.withKey(context, 'Вибрати місяць', _pickerKey),
      icon: DsIcons.calendarRange,
      onPressed: () => unawaited(_pickDateCell()),
    ),
    FieldKind.string when f.codeOf != null => DsGridCellButton(
      key: const Key('grid-cell-pick'),
      tooltip: AppCommands.withKey(context, 'Вибрати', _pickerKey),
      icon: DsIcons.more,
      onPressed: () => unawaited(_startEdit()),
    ),
    FieldKind.string ||
    FieldKind.text ||
    FieldKind.int_ ||
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate ||
    FieldKind.bool_ ||
    FieldKind.enum_ ||
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit => null,
  };

  /// F4 opens the picker of the cell.
  static const _pickerKey = SingleActivator(LogicalKeyboardKey.f4);

  /// «…» of the current reference cell in the touch mode opens the picker
  /// ([_pickByTouch]); it is `action:cell-pick` in the semantics tree. It sits
  /// beside the node of the cell, as «?» does, so the cell still reports only
  /// its value. While the list under the cell is open, pressing it does not
  /// count as a tap outside the editor: the typed search goes to the picker.
  Widget _refPickButton() {
    final button = withSemanticsId(
      'action:cell-pick',
      DsGridCellButton(
        key: const Key('grid-cell-pick'),
        tooltip: 'Вибрати',
        icon: DsIcons.more,
        onPressed: _pickByTouch,
      ),
    );
    return _refField == null
        ? button
        : TapRegion(groupId: _suggest.tapGroup, child: button);
  }

  /// The current cell is an editable date or month: F4 opens its picker.
  bool get _isDateCell {
    if (rows.isEmpty || !_editable(_col)) return false;
    final kind = _fieldAt(_row, _col).kind;
    return kind == FieldKind.date || kind == FieldKind.period;
  }

  /// A typed character that starts a cell edit. Esc, Backspace and the like
  /// carry control characters on some platforms (GTK: Esc → «\x1b»). They must
  /// not open an editor, and Esc goes on to the form and closes it.
  static bool _printable(String? ch) {
    if (ch == null || ch.runes.length != 1 || ch.trim().isEmpty) return false;
    final code = ch.runes.single;
    return code >= 0x20 && code != 0x7f && (code < 0x80 || code > 0x9f);
  }

  /// While a cell is edited, the key events of its text field bubble up to the
  /// grid, but they belong to the text field: a typed character must not
  /// restart the edit (that would keep only the last digit of «125»), Delete
  /// deletes a character and not the row, and ←/→/Home/End move the text
  /// cursor. The editor's own keys (Enter, Tab, Esc, ↑/↓) are handled in
  /// [_onEditorKey] before the event gets here; Ctrl shortcuts go on to the
  /// form.
  KeyEventResult _onKeyWhileEditing(KeyEvent event) {
    if (!_gridFocus.hasPrimaryFocus) return KeyEventResult.ignored;
    // The editor may not have taken the focus yet (a fast second key right
    // after the one that opened it, «3⏎» within one frame). Its keys then act
    // as in the editor, and a character is kept instead of being lost.
    final editorKey = _onEditorKey(_gridFocus, event);
    if (editorKey == KeyEventResult.handled) return editorKey;
    final ch = event.character;
    final keyboard = HardwareKeyboard.instance;
    if (!_printable(ch) ||
        keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    _editController.value = typedInto(_editController.value, ch!);
    // Not before the frame of the editor: on a slow computer «3721» typed after
    // Enter in a date can arrive within one frame, the second digit gives the
    // keyboard back to the date, and the browser types the rest there.
    if (_shownSession == _editSession) _editFocus.requestFocus();
    return KeyEventResult.handled;
  }

  // --- layout ----------------------------------------------------------------------

  /// The width of a column of numbers, which gives up none of it.
  static double _leastOf(({double? width, int flex, double minWidth}) spec) =>
      spec.width ?? spec.minWidth;

  /// The width the layout gives the column of [f] ([roleOfField]). A value
  /// column (an amount, a quantity, a date, an account) fits its widest value
  /// in the rows (or [columnSampleOf] its kind) and its label in two lines, and
  /// is never cut off with «…». Text columns (an item, a counterparty, a
  /// comment) share the rest, with references getting the most.
  ({double? width, int flex, double minWidth}) _colSpec(int c) {
    final f = fields[c];
    // The label whole in two lines, however long.
    final label = _labelWidths[columnLabel(c)] ??= GridStyle.labelWidth(
      context,
      columnLabel(c),
    );
    final role = _roleOf(c);
    // Text that turns out short in every row (the code «14.1» of a line of a
    // return) gets exactly its own width, not a share of the rest; the same
    // goes for the first column, unless the user types there.
    if (!role.measured &&
        f.kind != FieldKind.ref &&
        rows.isNotEmpty &&
        (role != ColumnRole.name || widget.readOnly || f.readOnly)) {
      final short = GridStyle.cellWidth(context, [
        for (final r in rows) displayFieldValue(f, r),
      ]);
      if (short > 0 && short <= DsGrid.textColumnMinWidth) {
        final w = math.max(math.max(short, label), _measured[c] ?? 0);
        _measured[c] = w;
        return _words
            ? (width: w, flex: 0, minWidth: w)
            : (width: null, flex: 1, minWidth: w);
      }
    }
    if (role == ColumnRole.name) {
      // The words a row is known by (the individual, the item) stay whole up to
      // the readable width of a name; the other text columns give way first.
      final values = GridStyle.cellWidth(context, [
        for (final r in rows) displayFieldValue(f, r),
      ]);
      final readable = _labelWidths['\u0000${DsGrid.readableName}'] ??=
          GridStyle.cellWidth(context, [DsGrid.readableName]);
      final w = math.max(math.min(values, readable), _measured[c] ?? 0);
      _measured[c] = w;
      return (width: null, flex: 3, minWidth: math.max(w, label));
    }
    if (!role.measured) {
      return (
        width: null,
        flex: f.kind == FieldKind.ref
            ? 3
            : _isRepeated(c)
            ? 1
            : 2,
        minWidth: math.max(DsGrid.textColumnMinWidth, label),
      );
    }
    var values = GridStyle.cellWidth(context, [
      ?columnSampleOf(f),
      for (final r in rows) displayFieldValue(f, r),
    ], numeric: f.kind.isNumeric);
    // The editor of a date, a month or a code shares its cell with the picker
    // button ([_cellButton]), so the typed value stays whole beside it (in a
    // column only as wide as the date, «01.11.2026» would show as «1.11.2026»).
    if (!widget.readOnly && !f.readOnly && _cellButton(f) != null) {
      values += DsGridCellButton.width;
    }
    // A measured width only grows while the table lives, so typing a shorter
    // value does not move the columns ([DenseTable] does the same).
    final w = math.max(math.max(values, label), _measured[c] ?? 0);
    _measured[c] = w;
    // In a table with value columns only, they share the remaining space,
    // leaving no empty strip on the right (a waybill's routes at 1920×1080).
    return _words
        ? (width: w, flex: 0, minWidth: w)
        : (width: null, flex: 1, minWidth: w);
  }

  /// The table has a column of words to take the room left.
  bool get _words => fields.any((f) => !roleOfField(f).measured);

  /// The role of column [c] ([roleOfField]). The words that title the card of a
  /// row ([cardSpec]: the first required reference, such as the individual or
  /// the item) are the words the row is known by, [ColumnRole.name]. The
  /// property is shared with the card, so a table and its cards name a row
  /// alike. When these words only repeat a reference of the row
  /// ([_isRepeated]), the reference names the row instead.
  ColumnRole _roleOf(int c) {
    final role = roleOfField(fields[c]);
    if (!role.words) return role;
    final title = cardSpec.title.where((t) => t < fields.length);
    return title.contains(c)
        ? (_isRepeated(c) ? role : ColumnRole.name)
        : title.any((t) => _repeats(c, t))
        ? ColumnRole.name
        : role;
  }

  /// Whether the column [c] of typed words says in every row what a reference
  /// in the row says («Опис товару» of a tax invoice, filled from the item
  /// name). It adds nothing to read, so it takes the smallest share of the
  /// width and leaves the rest to the name.
  bool _isRepeated(int c) =>
      fields[c].kind != FieldKind.ref &&
      [for (var r = 0; r < fields.length; r++) r].any((r) => _repeats(r, c));

  /// Whether the reference [ref] shows in every row the same as the words of
  /// column [c].
  bool _repeats(int ref, int c) {
    if (ref == c ||
        fields[ref].kind != FieldKind.ref ||
        fields[c].kind == FieldKind.ref) {
      return false;
    }
    var repeats = false;
    for (final r in rows) {
      final text = displayFieldValue(fields[c], r);
      if (text.isEmpty) continue;
      if (text != displayFieldValue(fields[ref], r)) return false;
      repeats = true;
    }
    return repeats;
  }

  /// The smallest width that the measured column [c], empty in every row, may
  /// shrink to when giving up room: its label in two lines ([giveEmptyRoom]).
  /// `null` if a row has a value (a typed number keeps the column as wide as
  /// its sample again).
  double? _emptyFloor(int c) {
    final f = fields[c];
    if (!roleOfField(f).measured) return null;
    // The column under an open editor keeps its width while a value is typed
    // into it, not its label's.
    if (_editing && c == _col) return null;
    for (final r in rows) {
      if (displayFieldValue(f, r).isNotEmpty) return null;
    }
    return _labelWidths[columnLabel(c)] ??= GridStyle.labelWidth(
      context,
      columnLabel(c),
    );
  }

  /// The measured widths and the label widths of the columns, by index;
  /// cleared when the fields or the scale of the text change.
  final Map<int, double> _measured = {};
  final Map<String, double> _labelWidths = {};
  final Map<String, double> _oneLineWidths = {};
  Object? _measuredFor;

  void _keepMeasures() {
    final scope = (
      Object.hashAll([for (final f in fields) f.name]),
      MediaQuery.textScalerOf(context),
    );
    if (_measuredFor == scope) return;
    _measuredFor = scope;
    _measured.clear();
    _labelWidths.clear();
    _oneLineWidths.clear();
  }

  /// Current height of the header: its labels on one line, or two when one does
  /// not fit its column ([GridStyle.headerHeightOf]).
  double _headerHeight = DsSize.gridHeader;

  /// Current height of the header: one line or two.
  double get headerHeight => _headerHeight;

  @override
  Widget build(BuildContext context) {
    final gridStyle = GridStyle.of(context);
    final errors = widget.editor.fieldErrors;
    _drawRange();
    // One focus node and one state for both layouts: switching them keeps
    // the cursor, the edit and the keyboard.
    final grid = Focus(
      focusNode: _gridFocus,
      onKeyEvent: _onGridKey,
      child: ListenableBuilder(
        listenable: layoutChoice,
        builder: (context, _) => ListenableBuilder(
          listenable: _gridFocus,
          builder: (context, _) {
            _resolveLayout(context);
            if (_cards) return _cardsView(context, errors);
            return _tableView(gridStyle, errors);
          },
        ),
      ),
    );
    return Semantics(
      identifier: 'table:$tableName',
      container: true,
      explicitChildNodes: true,
      child: grid,
    );
  }

  Widget _tableView(GridStyle gridStyle, Map<String, String> errors) =>
      LayoutBuilder(
        builder: (context, constraints) {
          const numWidth = DsGrid.rowNumberWidth;
          // The «Таблиця / Картки» switch has its own space right of the last
          // column ([layoutGutter]): the columns share what is left, so a
          // narrow last column keeps its width and its header.
          const gutter = layoutGutter;
          _keepMeasures();
          final place = math.max(0.0, constraints.maxWidth - numWidth);
          final widths = layoutColumnsWithGutter(
            widenToLabels(
              giveEmptyRoom(
                [for (var c = 0; c < fields.length; c++) _colSpec(c)],
                [for (var c = 0; c < fields.length; c++) _emptyFloor(c)],
                math.max(0.0, place - gutter),
              ),
              [
                for (var c = 0; c < fields.length; c++)
                  _oneLineWidths[columnLabel(c)] ??= GridStyle.labelWidth(
                    context,
                    columnLabel(c),
                    oneLine: true,
                  ),
              ],
              math.max(0.0, place - gutter),
            ),
            place,
            gutter,
            names: {
              for (var c = 0; c < fields.length; c++)
                if (_roleOf(c) == ColumnRole.name) c,
            },
            labels: {
              for (var c = 0; c < fields.length; c++)
                // A number is never cut.
                c: ?_roleOf(c) == ColumnRole.amount
                    ? _leastOf(_colSpec(c))
                    : _labelWidths[columnLabel(c)],
            },
          );
          final header = GridStyle.headerHeightOf(
            context,
            GridStyle.headerLines(context, [
              for (var c = 0; c < fields.length; c++) columnLabel(c),
            ], widths),
          );
          if (header != _headerHeight) {
            _headerHeight = header;
            if (widget.onHeaderHeight case final tell?) {
              WidgetsBinding.instance.addPostFrameCallback((_) => tell(header));
            }
          }
          final total = numWidth + widths.fold<double>(0, (a, b) => a + b);
          // A value typed into a column that is empty in every row widens it
          // back from its label width ([giveEmptyRoom]), so the cell under the
          // cursor, shown whole before, is shown whole again after the new
          // layout.
          if ((_gridFocus.hasFocus || _editing) &&
              _colWidths.length == widths.length &&
              !listEquals(_colWidths, widths)) {
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (mounted && !_cards) _ensureColumnVisible(_col);
            });
          }
          _colWidths = widths;
          final lefts = <double>[];
          var x = numWidth;
          for (final w in widths) {
            lefts.add(x);
            x += w;
          }
          _colLefts = lefts;
          // The grid scrolls sideways only if it is wider than the available
          // space by more than the rounding of the stretching columns' shares.
          final wider = total + gutter > constraints.maxWidth + 0.5;
          final width = wider ? total : constraints.maxWidth;
          final viewWidth = wider
              ? math.max(0.0, constraints.maxWidth - gutter)
              : constraints.maxWidth;
          final active = _gridFocus.hasFocus || _editing;
          final grid = SizedBox(
            width: width,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                _header(gridStyle, widths, numWidth),
                Expanded(
                  child: rows.isEmpty
                      ? GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onTap: _gridFocus.requestFocus,
                          // Centred in the visible width, not in the width of
                          // the columns: a table wider than the window
                          // (Нарахування зарплати) cut the hint off at the
                          // right edge.
                          child: Align(
                            alignment: Alignment.topLeft,
                            child: SizedBox(
                              key: const Key('table-empty-hint'),
                              width: viewWidth,
                              child: EmptyState(
                                message: _emptyText(context),
                                dense: true,
                              ),
                            ),
                          ),
                        )
                      : ListView.builder(
                          controller: _vScroll,
                          itemExtent: DsGridSize.of(context).row,
                          itemCount: rows.length,
                          itemBuilder: (context, r) => _rowWidget(
                            context,
                            r,
                            widths,
                            numWidth,
                            active,
                            errors,
                          ),
                        ),
                ),
              ],
            ),
          );
          // Builds the same tree whether the grid fits or not (a grid that fits
          // is as wide as its space and has nothing to scroll). So a window
          // that narrows while a cell is edited (a panel opened beside the
          // page) keeps the editor and its list of matches. The columns are as
          // wide as their values, so a grid that fitted may not fit the
          // narrower space.
          final Widget table = Padding(
            padding: EdgeInsetsDirectional.only(end: wider ? gutter : 0),
            child: Scrollbar(
              controller: _hScroll,
              child: SingleChildScrollView(
                controller: _hScroll,
                scrollDirection: Axis.horizontal,
                child: grid,
              ),
            ),
          );
          // The «Таблиця / Картки» switch is in the right corner of the header,
          // in its own space to the right of the columns, both for a grid that
          // fits and for one that scrolls: it covers no header and stays in
          // view.
          return Stack(
            fit: StackFit.passthrough,
            children: [
              table,
              if (wider)
                PositionedDirectional(
                  top: 0,
                  bottom: 0,
                  end: 0,
                  width: gutter,
                  child: gridStyle.margin,
                ),
              PositionedDirectional(
                top: 0,
                end: 0,
                width: gutter,
                height: _headerHeight,
                child: DecoratedBox(
                  decoration: gridStyle.headerDecoration,
                  child: Center(child: _layoutToggle(context)),
                ),
              ),
            ],
          );
        },
      );

  /// The space for the «Таблиця / Картки» switch right of the last column of
  /// the table: a button-sized square, not taken from any column.
  static const layoutGutter = DsSize.control;

  /// The layout switch of this grid ([GridLayoutToggle]).
  Widget _layoutToggle(BuildContext context) => GridLayoutToggle(
    choice: layoutChoice,
    width: MediaQuery.sizeOf(context).width,
  );

  /// The header of column [c] as shown, with « *» if the column is required by
  /// the metadata or by the server's state of the object
  /// (`fieldStates.<table>/<row>/<field>.required`); a table that cannot be
  /// changed asks for nothing.
  String columnLabel(int c) {
    final f = fields[c];
    final required = widget.editor.fieldStates.isColumnRequired(
      widget.table,
      f,
      widget.editor.formValues,
    );
    return required && !widget.readOnly ? '${f.label} *' : f.label;
  }

  /// Shows the hint of the column's field over its header: a short header names
  /// the column, and the hint spells it out («Ставка 15 %» — «Дохід за ставкою
  /// 15 %…»), as report headers do.
  Widget _headerTip(FieldMeta f, Widget header) {
    final hint = f.hint?.trim() ?? '';
    return hint.isEmpty ? header : Tooltip(message: hint, child: header);
  }

  Widget _header(GridStyle grid, List<double> widths, double numWidth) {
    return Container(
      height: _headerHeight,
      decoration: grid.headerDecoration,
      foregroundDecoration: grid.headerForeground(
        columns: GridStyle.columnEdges([numWidth, ...widths]),
      ),
      child: Row(
        children: [
          SizedBox(
            width: numWidth,
            child: const GridHeaderLabel('№', centered: true),
          ),
          for (var c = 0; c < fields.length; c++)
            SizedBox(
              width: widths[c],
              child: _headerTip(
                fields[c],
                GridHeaderLabel(
                  columnLabel(c),
                  numeric: fields[c].kind.isNumeric,
                  maxLines: DsGrid.headerMaxLines,
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _rowWidget(
    BuildContext context,
    int r,
    List<double> widths,
    double numWidth,
    bool active,
    Map<String, String> errors,
  ) {
    final grid = GridStyle.of(context);
    final row = rows[r];
    return Container(
      decoration: grid.rowBackground(
        color: grid.rowColor(selected: r == _row, focused: active),
        columns: GridStyle.columnEdges([numWidth, ...widths]),
      ),
      foregroundDecoration: grid.rowForeground(
        selected: r == _row,
        focused: active,
      ),
      child: Row(
        children: [
          _rowNumberPress(
            r,
            FingerTap(
              onTap: () => _touchRowNumber(r),
              child: FingerLongPress(
                // A long press on «№» opens the copy menu of the row, as on its
                // cells.
                onLongPressStart: (d) => _copyMenu(r, _col, d.globalPosition),
                child: SizedBox(
                  width: numWidth,
                  child: Center(
                    child: Text('${r + 1}', style: grid.rowNumberText),
                  ),
                ),
              ),
            ),
          ),
          for (var c = 0; c < fields.length; c++)
            _cell(context, r, c, row, widths[c], active, errors),
        ],
      ),
    );
  }

  /// A finger down on a cell, not yet lifted: the cell is pressed at its
  /// lift, unless the finger moves further than a tap may first.
  ({int pointer, Offset where})? _finger;

  /// Handles a press on the cell of row [r], column [c] (a mouse press
  /// immediately, a finger when it lifts): an open edit elsewhere is written
  /// and the cell becomes current. A finger tap also edits it ([_touchCell],
  /// which runs first).
  void _pressCell(int r, int c) {
    if (_editing && (r == _row && c == _col)) return;
    if (_editing) _commitEdit();
    _select(r, c);
    _gridFocus.requestFocus();
  }

  /// The marks of the cell of row [r], column [c] ([GridCellMarks]), one set
  /// for the table cell and the field of the expanded card; «заповніть» appears
  /// only on the current row. [active]: the grid has the keyboard (the cursor
  /// frame); [errors]: the errors of the last check (by default, `fieldErrors`
  /// of the source).
  GridCellMarks marksOf(
    int r,
    int c, {
    required bool active,
    Map<String, String>? errors,
  }) {
    if (r < 0 || r >= rows.length || c < 0 || c >= fields.length) {
      return GridCellMarks.none;
    }
    final row = rows[r];
    final f = _fieldAt(r, c);
    final isCurrent = r == _row && c == _col;
    final editing = isCurrent && _editing;
    final editable = _editableAt(r, c);
    final value = row[f.name];
    return GridCellMarks(
      cursor: isCurrent && active,
      error: (errors ?? widget.editor.fieldErrors)['$tableName[$r].${f.name}'],
      // Says why the cell has its state, in the server's words (`fieldStates`:
      // «Змінено вручну…» of a derived value typed by hand).
      note: editing ? null : _viewAt(fields[c], r, row).hint,
      invalid: isCurrent && _editError != null,
      // Shows «заповніть» on the current row only: the row being filled says
      // what it still needs, and the other rows stay calm (framing every cell
      // of a few new rows would turn the table into a patchwork). The cards do
      // the same, as only the expanded card of the current row shows its
      // fields. A failed save frames every empty cell anyway.
      requiredEmpty:
          r == _row &&
          editable &&
          !editing &&
          f.required &&
          f.kind != FieldKind.bool_ &&
          (value == null || '$value'.isEmpty),
      explained: !editing && isExplained(r, c),
      readOnly: f.readOnly,
      assisted: widget.marked.contains('$tableName[$r].${f.name}'),
    );
  }

  Widget _cell(
    BuildContext context,
    int r,
    int c,
    DocRow row,
    double width,
    bool active,
    Map<String, String> errors,
  ) {
    final grid = GridStyle.of(context);
    final scheme = grid.scheme;
    final f = _fieldAt(r, c);
    final isCurrent = r == _row && c == _col;
    final numeric = f.kind.isNumeric;
    final touch = _byTouch(context);
    Widget content;
    // The current editable cell of a date, month or code shows its picker
    // button for the mouse (F4 from the keyboard).
    final editableHere = isCurrent && !widget.readOnly && _editable(c);
    final button = editableHere ? _cellButton(f) : null;
    // A reference for a finger: «…», the picker (F4 of the keys).
    final pick =
        editableHere &&
            touch &&
            (f.kind == FieldKind.ref || f.kind == FieldKind.account)
        ? _refPickButton()
        : null;
    // A value with an explanation gets the corner mark; on the current cell it
    // also gets «?» for the mouse (Shift+F1 from the keyboard).
    final explained = !(isCurrent && _editing) && isExplained(r, c);
    final marks = marksOf(r, c, active: active, errors: errors);
    final explain = explained && isCurrent
        ? ExplainButton.cell(
            key: const Key('grid-cell-explain'),
            onPressed: () {
              _select(r, c);
              _gridFocus.requestFocus();
              explainCurrent();
            },
          )
        : null;
    if (isCurrent && _editing) {
      final searching = _refField != null;
      final session = _editSession;
      final editor = GridCellEditor(
        fieldKey: const Key('grid-cell-editor'),
        controller: _editController,
        focusNode: _editFocus,
        onKey: _onEditorKey,
        // A click on the list under a reference cell keeps the editor.
        groupId: searching ? _suggest.tapGroup : EditableText,
        onChanged: searching ? _onRefTextChanged : null,
        // A digits-only code does not accept letters (`DigitCode`).
        formatters: [?DigitCode.of(f)?.formatter],
        numeric: numeric,
        // The screen keyboard of a finger: digits for a number or a date,
        // «next» from cell to cell (the keys of the desktop are as they
        // were: Enter is handled in [_onEditorKey]).
        keyboardType: touch ? _screenKeyboardOf(f) : null,
        textInputAction: touch ? TextInputAction.next : null,
        onSubmitted: touch ? (_) => _onScreenKeyboardNext(session) : null,
        // And «next» moves no focus by itself: the grid moves the cell.
        onEditingComplete: touch ? () {} : null,
        hint: switch (f.kind) {
          FieldKind.date => 'ДД.ММ.РРРР',
          FieldKind.period => 'ММ.РРРР',
          FieldKind.string ||
          FieldKind.text ||
          FieldKind.int_ ||
          FieldKind.decimal ||
          FieldKind.amount ||
          FieldKind.qty ||
          FieldKind.price ||
          FieldKind.rate ||
          FieldKind.bool_ ||
          FieldKind.enum_ ||
          FieldKind.ref ||
          FieldKind.account ||
          FieldKind.composite ||
          FieldKind.analytics ||
          FieldKind.costAddress ||
          FieldKind.analyticsSplit => null,
        },
      );
      content = searching ? _suggest.anchor(child: editor) : editor;
    } else if (!_visibleInRow(f, r, row)) {
      content = const SizedBox.shrink();
    } else if (f.kind == FieldKind.bool_) {
      final on = row[f.name] == true;
      // An `exclusive` column is set in one row at most: a radio button.
      content = Icon(
        f.exclusive
            ? (on ? DsIcons.circleOn : DsIcons.circle)
            : (on ? DsIcons.boxOn : DsIcons.boxOff),
        size: DsSize.iconSm,
        color: scheme.onSurfaceVariant,
      );
    } else {
      content = Text(
        _valueText(f, row),
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        textAlign: numeric ? TextAlign.right : TextAlign.left,
        // Uses the same text style as the cell editor, so nothing jumps when
        // editing starts.
        style: DsFieldStyle.textOf(context)
            .merge(grid.cellText(numeric: numeric))
            .copyWith(color: marks.valueColor(grid)),
      );
    }
    final side = [?pick, ?explain];
    // The mouse selects on press (without waiting for the double-tap timeout),
    // and a double click starts editing. A finger selects when it lifts; a
    // finger that moves farther than a tap may (scrolling the rows or the form
    // the cards are in) selects nothing (as `DenseTable`).
    final cell = Listener(
      behavior: HitTestBehavior.opaque,
      onPointerDown: (event) {
        // The kind of the press, not the mode: the scope above learns of the
        // press after the cell does.
        if (InputMode.ofPointer(event.kind) == InputMode.touch) {
          _finger = (pointer: event.pointer, where: event.position);
          // Writes an edit of another cell immediately: its editor loses focus
          // to this press, and that focus loss must find the edit already
          // written, not the edit the lift opens here.
          if (_editing && !(r == _row && c == _col)) _commitEdit();
          return;
        }
        _finger = null;
        if (_rangePress(event, r, c)) return;
        _pressCell(r, c);
      },
      onPointerMove: (event) {
        final f = _finger;
        if (f != null &&
            f.pointer == event.pointer &&
            (event.position - f.where).distance > kTouchSlop) {
          _finger = null; // a scroll, not a touch
        }
      },
      onPointerUp: (event) {
        _range.endDrag();
        final f = _finger;
        _finger = null;
        if (f != null && f.pointer == event.pointer) _pressCell(r, c);
      },
      onPointerCancel: (_) {
        _finger = null;
        _range.endDrag();
      },
      child: Container(
        width: width,
        height: DsGridSize.of(context).row,
        decoration: BoxDecoration(
          color: marks.fill(grid),
          border: marks.border(grid),
        ),
        child: Row(
          children: [
            Expanded(
              // A finger: one tap edits ([_touchCell]); the mouse: a double
              // click.
              child: FingerTap(
                onTap: () => _touchCell(r, c),
                child: GestureDetector(
                  behavior: HitTestBehavior.opaque,
                  onDoubleTap: () {
                    _select(r, c);
                    unawaited(_startEdit());
                  },
                  child: Container(
                    padding: DsGrid.cellPadding,
                    alignment: numeric
                        ? Alignment.centerRight
                        : Alignment.centerLeft,
                    child: content,
                  ),
                ),
              ),
            ),
            // Outside the double tap: a click on the button is not held
            // back by the double-tap timeout.
            ?button,
            // Leaves room for «…» and «?», which sit over the cell (below).
            if (side.isNotEmpty)
              SizedBox(width: _sideButtonWidth * side.length),
          ],
        ),
      ),
    );
    // Applies the cell marks, the same as in a field of the expanded card. The
    // corner mark can appear and disappear (a save adds it, an edit removes it)
    // without changing the shape of the cell's tree, and the cell being edited
    // never gains or loses the tooltip of its error.
    final shown = GridCellMarked(
      marks: marks,
      explainable: widget.onExplain != null,
      editing: isCurrent && _editing,
      child: _rangeCell(r, c, active, cell),
    );
    // Creates a new semantics node when the cell starts or ends its edit.
    // Otherwise the web engine of Flutter 3.47.7 keeps the old node without its
    // label once the editor (a child node) goes away, so after a choice the
    // cell says nothing in the page although it shows the value. A new node
    // gets all its fields at once.
    final node = Semantics(
      identifier: _cellId(r, c),
      container: true,
      child: shown,
    );
    return KeyedSubtree(
      key: ValueKey(('cell', r, c, isCurrent && _editing)),
      // «…» and «?» are nodes beside the cell's node, not inside it, so the
      // cell still reports only its value. A node with a child takes the
      // child's text, so a script reading the current cell would get «Пояснення
      // розрахунку».
      child: side.isEmpty
          ? node
          : Stack(
              children: [
                node,
                Positioned(
                  top: 0,
                  bottom: 0,
                  right: 0,
                  width: _sideButtonWidth * side.length,
                  child: Row(
                    children: [
                      for (final b in side)
                        SizedBox(
                          width: _sideButtonWidth,
                          child: Center(child: b),
                        ),
                    ],
                  ),
                ),
              ],
            ),
    );
  }

  // --- copying ------------------------------------------------------

  /// The range selected beyond the cursor (Shift+arrows, Shift+click, a
  /// drag of the mouse, «№», Ctrl+A): what Ctrl+C copies.
  final _range = TableSelectionModel();

  /// The selected range; `null` if only the cell under the cursor is selected.
  TableSelection? get range => _range.value;

  /// Tells the range selection which rows are drawn now; over different rows
  /// (one moved, added or deleted, the table filled anew) it is dropped
  /// ([TableSelectionModel.draw]). A row is the same while it keeps its
  /// position and its non-numeric values: the server recalculates its numbers
  /// after every edit, and that must not take the range away from the user.
  void _drawRange() {
    final rows = this.rows;
    final ids = _ids;
    final words = [
      for (final f in fields)
        if (!f.kind.isNumeric) f.name,
    ];
    _range.draw(
      rowCount: rows.length,
      columns: [for (final f in fields) f.name],
      rowAt: (r) => (ids[r], rows[r]),
      same: (a, b) => switch ((a, b)) {
        ((final int i, final DocRow x), (final int j, final DocRow y)) =>
          i == j &&
              (identical(x, y) || words.every((w) => '${x[w]}' == '${y[w]}')),
        _ => false,
      },
    );
  }

  TablePos get _cursor => (row: _row, col: _col);

  /// The text of the cell of row [r], column [c] for a spreadsheet: as the
  /// table shows it, with numbers without thousands separators, and a check box
  /// as «Так» or nothing.
  String _copyText(int r, int c) {
    if (r < 0 || r >= rows.length || c < 0 || c >= fields.length) return '';
    final row = rows[r];
    final f = _fieldAt(r, c);
    if (!_visibleInRow(fields[c], r, row)) return '';
    if (f.kind == FieldKind.bool_) return row[f.name] == true ? 'Так' : '';
    return copyCellText(
      displayFieldValue(f, row),
      kind: f.kind.isNumeric ? CopyKind.number : CopyKind.text,
    );
  }

  /// Ctrl+C (with [headers], Ctrl+Shift+C): copies the range or the current
  /// cell to the clipboard as TSV.
  Future<void> copySelection({bool headers = false}) async {
    final range = _range.rangeOr(_cursor, rows.length, fields.length);
    if (range == null) return;
    await _copy(
      range.rows,
      range.columns,
      headers: headers,
      wholeRows: _range.value?.wholeRows ?? false,
    );
  }

  /// Every column of a row.
  List<int> get _allColumns => [for (var c = 0; c < fields.length; c++) c];

  /// «Копіювати рядок»: copies the row [r] with every column, and with
  /// [headers] the header line above it (the menu of a card, which has no
  /// range).
  Future<void> copyRowCells(int r, {bool headers = false}) =>
      _copy([r], _allColumns, headers: headers, wholeRows: true);

  /// «Копіювати таблицю»: copies every row with every column and the header
  /// line, the same as Ctrl+A and Ctrl+Shift+C give; the selection and the
  /// cursor stay.
  Future<void> copyTable() async {
    if (rows.isEmpty) return;
    await _copy(
      [for (var r = 0; r < rows.length; r++) r],
      _allColumns,
      headers: true,
      wholeRows: true,
    );
  }

  Future<void> _copy(
    List<int> rows,
    List<int> columns, {
    bool headers = false,
    bool wholeRows = false,
  }) => copyTableText(
    context,
    tableTsv(
      rows: rows,
      columns: columns,
      cell: _copyText,
      // Uses the column name without the « *» of a required column, which is a
      // mark of the form, not part of the data header.
      header: headers ? (c) => fields[c].label : null,
    ),
    rows: rows.length,
    columns: columns.length,
    wholeRows: wholeRows,
  );

  /// Handles Ctrl+C, Ctrl+Shift+C, Ctrl+A and Shift+arrows in the grid (when no
  /// edit is under way); a move without Shift drops the range. Returns `null`
  /// if the key passes on.
  KeyEventResult? _selectionKey(FocusNode node, KeyEvent event) {
    final command = TableKeys.commandOf(event, context: context);
    if (command != null && node.hasPrimaryFocus) {
      if (rows.isEmpty) return KeyEventResult.ignored;
      switch (command) {
        case TableKeyCommand.copy:
          unawaited(copySelection());
        case TableKeyCommand.copyWithHeaders:
          unawaited(copySelection(headers: true));
        case TableKeyCommand.selectAll:
          if (!_cards) setState(() => _range.all(rows.length));
      }
      return KeyEventResult.handled;
    }
    if (TableKeys.isExtend(event) && !_cards && rows.isNotEmpty) {
      final at = _range.value?.extent ?? _cursor;
      final last = rows.length - 1;
      final page = _vScroll.hasClients
          ? math.max(
              1,
              (_vScroll.position.viewportDimension / DsGridSize.of(context).row)
                      .floor() -
                  1,
            )
          : 10;
      final to = switch (event.logicalKey) {
        LogicalKeyboardKey.arrowDown => (row: at.row + 1, col: at.col),
        LogicalKeyboardKey.arrowUp => (row: at.row - 1, col: at.col),
        LogicalKeyboardKey.arrowLeft => (row: at.row, col: at.col - 1),
        LogicalKeyboardKey.arrowRight => (row: at.row, col: at.col + 1),
        LogicalKeyboardKey.home => (row: at.row, col: 0),
        LogicalKeyboardKey.end => (row: at.row, col: fields.length - 1),
        LogicalKeyboardKey.pageDown => (row: at.row + page, col: at.col),
        _ => (row: at.row - page, col: at.col),
      };
      final cell = (
        row: to.row.clamp(0, last),
        col: to.col.clamp(0, math.max<int>(0, fields.length - 1)),
      );
      setState(() => _range.extend(_cursor, cell));
      _ensureVisible(cell.row);
      _ensureColumnVisible(cell.col);
      return KeyEventResult.handled;
    }
    if (TableKeys.isMove(event) && _range.clear()) setState(() {});
    return null;
  }

  /// Handles a mouse press on the cell of row [r], column [c]. With Shift, it
  /// extends the range to the cell (the cursor stays) and returns `true`: the
  /// press is done. Without Shift, the old range is dropped, a drag may start
  /// here, and it returns `false`: the press goes on ([_pressCell]).
  bool _rangePress(PointerDownEvent event, int r, int c) {
    if (!TableKeys.isMousePress(event) || _cards) return false;
    if (TableKeys.shift && !_editing && rows.isNotEmpty) {
      setState(() => _range.extend(_cursor, (row: r, col: c)));
      _gridFocus.requestFocus();
      return true;
    }
    final had = _range.hasRange;
    _range.startDrag((row: r, col: c));
    if (had) setState(() {});
    return false;
  }

  /// The cell [child] of row [r], column [c] with the range fill, mouse drag
  /// over it and the copy menu on the right button and on a finger long press
  /// (the edited cell keeps its long press, by which the text field selects a
  /// word; a held mouse button is still a click, [FingerLongPress]).
  // The cell must have no «tap» in the semantics tree: any tap gesture gives
  // its node one, and with semantics on, the web turns a click on such a node
  // into that action and drops the press. A click on a cell would then select
  // nothing for the driver or a screen reader
  // (`test/architecture/semantics_tap_test.dart`). The menu opens on the right
  // button press; the edited cell leaves it to its text field (Вирізати /
  // Копіювати / Вставити).
  Widget _rangeCell(int r, int c, bool active, Widget child) => MenuClick(
    onMenu: _editing && r == _row && c == _col
        ? null
        : (at) => _copyMenu(r, c, at),
    child: FingerLongPress(
      onLongPressStart: _editing && r == _row && c == _col
          ? null
          : (d) => _copyMenu(r, c, d.globalPosition),
      child: TableRangeMark(
        selected: !_cards && _range.contains(r, c, fields.length),
        focused: active,
        onDragOver: () {
          if (_range.dragTo((row: r, col: c))) setState(() {});
        },
        child: child,
      ),
    ),
  );

  /// A mouse press on «№» of row [r] selects the whole row; with Shift, the
  /// rows from the anchor of the range to it. Without Shift the row becomes
  /// current, as a finger tap makes it ([_touchRowNumber]).
  Widget _rowNumberPress(int r, Widget child) => Listener(
    behavior: HitTestBehavior.translucent,
    onPointerDown: (event) {
      if (!TableKeys.isMousePress(event) || r >= rows.length) return;
      final shift = TableKeys.shift;
      if (_editing) _commitEdit(refocus: false);
      setState(() => _range.rows(r, extend: shift, cursorRow: _row));
      if (!shift) _select(r, _col);
      _gridFocus.requestFocus();
    },
    child: child,
  );

  /// Shows the copy menu on the cell of row [r], column [c] (right button or
  /// finger long press): «Копіювати в буфер», «Копіювати з заголовками»,
  /// «Копіювати рядок», «Копіювати таблицю». A cell outside the range becomes
  /// current first.
  void _copyMenu(int r, int c, Offset position) {
    if (r >= rows.length) return;
    if (!_range.contains(r, c, fields.length)) {
      if (_editing) _commitEdit(refocus: false);
      _range.clear();
      _select(r, c);
    }
    _gridFocus.requestFocus();
    _showCopyMenu(
      position,
      TableCopyActions(
        copy: () => unawaited(copySelection()),
        copyWithHeaders: () => unawaited(copySelection(headers: true)),
        copyRow: () => unawaited(copyRowCells(r)),
        copyTable: () => unawaited(copyTable()),
      ),
    );
  }

  /// Shows the same menu on the card of row [r] (a finger long press on a card
  /// or on the header of the expanded one). A card has no range and no cell
  /// under a cursor, so the first two entries copy the row too. The cards stay
  /// as they are: no card expands or folds under the finger.
  void _cardCopyMenu(int r, Offset position) {
    if (r >= rows.length) return;
    _showCopyMenu(
      position,
      TableCopyActions(
        copy: () => unawaited(copyRowCells(r)),
        copyWithHeaders: () => unawaited(copyRowCells(r, headers: true)),
        copyRow: () => unawaited(copyRowCells(r)),
        copyTable: () => unawaited(copyTable()),
      ),
    );
  }

  void _showCopyMenu(Offset position, TableCopyActions actions) => unawaited(
    showEntryMenu(
      context,
      position: position,
      entries: tableCopyEntries(context, actions),
    ),
  );

  // --- cards ----------------------------------------------------------------

  /// The text of an empty table: how a row is added here (Ins for the keys, the
  /// «+» of the panel for a finger, «+ Рядок» under the cards).
  String _emptyText(BuildContext context) {
    if (widget.readOnly) return 'Рядків немає';
    if (_cards) return 'Рядків немає. Додайте рядок кнопкою «+ Рядок».';
    return AppCommands.byInput(
      context,
      keys:
          'Рядків немає. Натисніть ${AppCommands.createKey}, щоб додати рядок.',
      touch: 'Рядків немає. Додайте рядок кнопкою «+».',
    );
  }

  /// What a card shows, for the current columns and header.
  RowCardSpec get cardSpec {
    final columns = fields;
    final header = widget.editor.formValues;
    if (_spec == null ||
        !identical(_specFields, columns) ||
        !identical(_specHeader, header)) {
      _specFields = columns;
      _specHeader = header;
      _spec = RowCardSpec.of([
        for (final f in columns) _cardColumnOf(f),
      ], rowNumber: true);
    }
    return _spec!;
  }

  RowCardSpec? _spec;
  List<FieldMeta>? _specFields;
  Object? _specHeader;

  /// A table column as a card sees it, from its metadata alone: the kind of its
  /// value, whether it is required (by the metadata or the state of the object)
  /// and `summary`. What a user types into a row (its numbers that the server
  /// does not compute) also describes the row: «кількість × ціна» on the second
  /// line.
  RowCardColumn _cardColumnOf(FieldMeta f) => RowCardColumn(
    label: f.label,
    id: f.name,
    kind: switch (f.kind) {
      FieldKind.ref || FieldKind.account => RowCardKind.reference,
      FieldKind.amount || FieldKind.price => RowCardKind.money,
      FieldKind.int_ ||
      FieldKind.decimal ||
      FieldKind.qty ||
      FieldKind.rate => RowCardKind.number,
      FieldKind.date || FieldKind.period => RowCardKind.date,
      FieldKind.string ||
      FieldKind.text ||
      FieldKind.bool_ ||
      FieldKind.enum_ ||
      FieldKind.composite ||
      FieldKind.analytics ||
      FieldKind.costAddress ||
      FieldKind.analyticsSplit => RowCardKind.text,
    },
    required: widget.editor.fieldStates.isColumnRequired(
      widget.table,
      f,
      widget.editor.formValues,
    ),
    summary: f.summary || (f.kind.isNumeric && !f.computed && !f.readOnly),
  );

  /// The text of the cell of row [r], column [c] on a collapsed card: as the
  /// table shows it, except that a checked check box shows its label.
  String _cardText(int r, int c, DocRow row) {
    final f = _fieldAt(r, c);
    if (!_visibleInRow(fields[c], r, row)) return '';
    if (f.kind == FieldKind.bool_) return row[f.name] == true ? f.label : '';
    return _valueText(f, row);
  }

  /// The text of a value as a cell or a card shows it: in the read view a
  /// quantity has no zeros that say nothing.
  String _valueText(FieldMeta f, DocRow row) => DsReadView.of(context)
      ? displayReadValue(f, row)
      : displayFieldValue(f, row);

  /// Whether the row [r] has an error of the last check (a cell or the
  /// whole row).
  bool _rowHasError(int r, Map<String, String> errors) {
    final prefix = '$tableName[$r]';
    return errors.keys.any((k) => k == prefix || k.startsWith('$prefix.'));
  }

  /// Handles a tap on a collapsed card: its row becomes current and expands,
  /// and the cursor stays in the column it was in. No editor opens, so the
  /// screen keyboard does not come up by itself.
  void _openCard(int r) {
    if (r >= rows.length || _picking) return;
    if (r == _row && _cardOpen) return;
    if (_editing) _commitEdit(refocus: false);
    _select(r, _col);
    _gridFocus.requestFocus();
  }

  /// Keys of the field blocks of the expanded card, one per column, never moved
  /// to another field (a key that followed the cursor would rebuild the field
  /// between the two clicks of a double click). The current block is kept in
  /// view as the cursor moves (Enter, Tab, ← →).
  final _fieldKeys = <int, GlobalKey>{};

  GlobalKey _fieldKey(int c) =>
      _fieldKeys[c] ??= GlobalKey(debugLabel: 'table-card-field-$c');

  /// Keeps the card of row [r] and its current field in view. The cards above
  /// the current one are collapsed, so its card starts at [r] ×
  /// [RowCard.collapsedHeight]. The field is revealed once it is laid out, in
  /// the box of the cards or, when the cards are in the page scroll (a phone
  /// form), in that scroll. With [smooth], the scroll animates there (a card
  /// that appeared or opened); otherwise it jumps (the keys). While the card is
  /// still unfolding, the field is revealed again, smoothly, once it has
  /// unfolded.
  void _revealCard(int r, {bool smooth = false, bool settle = true}) {
    if (_cardsBounded && _vScroll.hasClients) {
      final pos = _vScroll.position;
      final top = r * RowCard.collapsedHeight;
      if (top < pos.pixels || top > pos.pixels + pos.viewportDimension) {
        // Far away: the card must be built first.
        _vScroll.jumpTo(math.min(top, pos.maxScrollExtent));
      }
    }
    final duration = smooth ? RowCardMotion.scrollTime(context) : Duration.zero;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_cards) return;
      final ctx = _fieldKeys[_col]?.currentContext;
      final box = ctx?.findRenderObject();
      if (ctx == null || box == null || !box.attached) return;
      final viewport = RenderAbstractViewport.maybeOf(box);
      final p = _cardsBounded
          ? (_vScroll.hasClients ? _vScroll.position : null)
          : Scrollable.maybeOf(ctx)?.position;
      if (viewport == null || p == null) return;
      final fieldTop = viewport.getOffsetToReveal(box, 0).offset;
      // The first field brings the header of its card (the commands of the row)
      // with it.
      final atTop = _col == 0 && _cardsBounded
          ? math.min(fieldTop, _row * RowCard.collapsedHeight)
          : fieldTop;
      final atBottom = viewport.getOffsetToReveal(box, 1).offset;
      final double? to = p.pixels > atTop
          ? atTop
          : (p.pixels < atBottom ? atBottom : null);
      if (to != null) {
        final target = to.clamp(p.minScrollExtent, p.maxScrollExtent);
        if (duration == Duration.zero) {
          p.jumpTo(target);
        } else {
          unawaited(
            p.animateTo(
              target,
              duration: duration,
              curve: RowCardMotion.scrollCurve,
            ),
          );
        }
      }
    });
    final unfold = RowCardMotion.unfoldTime(context);
    if (settle && unfold > Duration.zero) {
      _settleTimer?.cancel();
      _settleTimer = Timer(unfold, () {
        if (mounted && _cards && _row == r) {
          _revealCard(r, smooth: true, settle: false);
        }
      });
    }
  }

  /// The second look of [_revealCard] once the card has unfolded.
  Timer? _settleTimer;

  /// The id of card command [what] for table [table] (`row-card-add`,
  /// `row-card-copy` …): the key of its button and `action:<id>` in the
  /// semantics tree. It includes the id of the grid, as
  /// `action:grid-layout.<id>` does, because a phone form with two table parts
  /// has two sets of these commands: `row-card-copy.table.goods`.
  static String cardActionId(String what, String table) =>
      '$what.${TableSectionGrid.layoutPrefsIdOf(table)}';

  /// Key of «+ Рядок» under the cards of the table [table].
  static Key cardsAddKeyOf(String table) =>
      Key(cardActionId('row-card-add', table));

  Widget _cardsView(BuildContext context, Map<String, String> errors) {
    final active = _gridFocus.hasFocus || _editing;
    final style = GridStyle.of(context);
    return LayoutBuilder(
      builder: (context, box) {
        final bounded = box.hasBoundedHeight;
        _cardsBounded = bounded;
        _ids; // the ids of the rows of now
        // The card of a removed row folds away at its place, between the cards
        // of the rows (visual positions: the rows and that card).
        final leaving = _leaving;
        final ghostAt = leaving == null
            ? null
            : math.min(leaving.at, rows.length);
        final count = rows.length + (ghostAt == null ? 0 : 1);
        int? rowAt(int v) => ghostAt == null
            ? v
            : (v == ghostAt ? null : (v > ghostAt ? v - 1 : v));
        int placeOf(int r) => ghostAt != null && r >= ghostAt ? r + 1 : r;
        Key keyAt(int v) {
          final r = rowAt(v);
          return r == null
              ? ValueKey(('gone', leaving!.id))
              : ValueKey(('row', _rowIds[r]));
        }

        Widget itemAt(BuildContext context, int v) {
          final r = rowAt(v);
          return r == null
              ? _leavingCard(context, leaving!)
              : _movingCard(context, r, active, errors);
        }

        final arrivedRow = _arrived == null ? -1 : _rowIds.indexOf(_arrived!);
        final Widget list = rows.isEmpty && leaving == null
            ? GestureDetector(
                behavior: HitTestBehavior.opaque,
                onTap: _gridFocus.requestFocus,
                child: Align(
                  alignment: Alignment.topLeft,
                  child: EmptyState(
                    key: const Key('table-empty-hint'),
                    message: _emptyText(context),
                    dense: true,
                  ),
                ),
              )
            : bounded
            ? ListView.builder(
                controller: _vScroll,
                itemCount: count,
                itemBuilder: (context, v) =>
                    KeyedSubtree(key: keyAt(v), child: itemAt(context, v)),
                // A card keeps its element when the cards around it move.
                findChildIndexCallback: (key) {
                  for (var v = 0; v < count; v++) {
                    if (keyAt(v) == key) return v;
                  }
                  return null;
                },
              )
            // In the single scroll of a phone form, only the cards near the
            // visible part are built (building 200 cards at once takes ≈ 2,4
            // s). The expanded card is always built, so its editors keep the
            // focus.
            : LazyColumn(
                itemCount: count,
                itemExtent: RowCard.collapsedHeight,
                keep: {
                  if (_cardOpen && _row < rows.length) placeOf(_row),
                  ?ghostAt,
                  if (arrivedRow >= 0) placeOf(arrivedRow),
                },
                itemKey: keyAt,
                itemBuilder: itemAt,
              );
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: bounded ? MainAxisSize.max : MainAxisSize.min,
          children: [
            if (bounded) Expanded(child: list) else list,
            _cardsBar(context, style),
          ],
        );
      },
    );
  }

  /// Under the cards: «+ Рядок» (Ins) and, at the end, «Таблиця / Картки»
  /// (also when the host owns the choice: the form lays its box out by it).
  Widget _cardsBar(BuildContext context, GridStyle style) => Container(
    decoration: BoxDecoration(border: Border(top: style.divider)),
    padding: const EdgeInsets.symmetric(
      horizontal: DsGrid.cellPaddingX,
      vertical: DsSpace.xxs,
    ),
    child: Row(
      children: [
        if (!widget.readOnly)
          withSemanticsId(
            'action:${cardActionId('row-card-add', tableName)}',
            Tooltip(
              message: AppCommands.withKey(
                context,
                'Додати рядок',
                AppCommands.create,
              ),
              excludeFromSemantics: true,
              child: TextButton.icon(
                key: cardsAddKeyOf(tableName),
                onPressed: addRow,
                icon: const Icon(DsIcons.add, size: DsSize.iconSm),
                label: const Text('Рядок'),
              ),
            ),
          ),
        const Spacer(),
        _layoutToggle(context),
      ],
    ),
  );

  /// The commands of the current row in the header of its card: the same as on
  /// the panel of the form, with the same keys.
  List<RowCardAction> _cardActions(BuildContext context) {
    if (widget.readOnly) return const [];
    String tip(String label, SingleActivator key) =>
        AppCommands.withKey(context, label, key);
    return [
      RowCardAction(
        id: cardActionId('row-card-copy', tableName),
        tooltip: tip('Скопіювати рядок', AppCommands.copy),
        icon: DsIcons.copy,
        onPressed: copyRow,
      ),
      RowCardAction(
        id: cardActionId('row-card-up', tableName),
        tooltip: tip('Перемістити вгору', _moveUpKey),
        icon: DsIcons.arrowUp,
        onPressed: _row > 0 ? () => moveRow(-1) : null,
      ),
      RowCardAction(
        id: cardActionId('row-card-down', tableName),
        tooltip: tip('Перемістити вниз', _moveDownKey),
        icon: DsIcons.arrowDown,
        onPressed: _row < rows.length - 1 ? () => moveRow(1) : null,
      ),
      RowCardAction(
        id: cardActionId('row-card-remove', tableName),
        tooltip: tip('Видалити рядок', AppCommands.markDeletion),
        icon: DsIcons.remove,
        onPressed: removeRow,
      ),
    ];
  }

  static const _moveUpKey = AppCommands.moveRowUp;
  static const _moveDownKey = AppCommands.moveRowDown;

  /// The card of row [r] with its motion: it grows in when the row was just
  /// added, its height follows its expanding and folding.
  Widget _movingCard(
    BuildContext context,
    int r,
    bool active,
    Map<String, String> errors,
  ) {
    final id = _rowIds[r];
    return RowCardMotion(
      appear: id == _arrived,
      onShown: () {
        if (_arrived == id) _arrived = null;
      },
      child: _cardOf(context, r, active, errors),
    );
  }

  /// The card of the row just removed, folding away: its texts as they
  /// were; no node of a cell (the row is gone) and no gestures.
  Widget _leavingCard(
    BuildContext context,
    ({int at, DocRow row, int id}) leaving,
  ) {
    String valueOf(int c) {
      if (c >= fields.length) return '';
      final f = fields[c];
      if (f.kind == FieldKind.bool_) {
        return leaving.row[f.name] == true ? f.label : '';
      }
      return _valueText(f, leaving.row);
    }

    return IgnorePointer(
      child: ExcludeSemantics(
        child: RowCardMotion(
          key: leavingKey,
          leave: true,
          onGone: () {
            if (mounted && _leaving?.id == leaving.id) {
              setState(() => _leaving = null);
            }
          },
          child: RowCard(
            spec: cardSpec,
            valueOf: valueOf,
            number: leaving.at + 1,
            position: leaving.at,
            cellId: (_) => null,
          ),
        ),
      ),
    );
  }

  /// Key of the animation that folds away the card of a removed row.
  static const leavingKey = Key('row-card-leaving');

  /// The card of row [r]: collapsed or, for the current row, expanded into the
  /// form of the row.
  Widget _cardOf(
    BuildContext context,
    int r,
    bool active,
    Map<String, String> errors,
  ) {
    final row = rows[r];
    final spec = cardSpec;
    final error = _rowHasError(r, errors);
    final status = GridCellMarks.rowStatus(context, error: error);
    if (!_expandedNow(r)) {
      return RowCard(
        spec: spec,
        valueOf: (c) => _cardText(r, c, row),
        number: r + 1,
        status: status,
        position: r,
        selected: r == _row,
        focused: active,
        error: error,
        cellId: (c) => _cellId(r, c),
        onTap: () => _openCard(r),
        onLongPressStart: (d) => _cardCopyMenu(r, d.globalPosition),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: DsSpace.xs),
      child: RowCard(
        spec: spec,
        valueOf: (c) => _cardText(r, c, row),
        number: r + 1,
        status: status,
        position: r,
        selected: true,
        focused: active,
        error: error,
        expanded: true,
        actions: _cardActions(context),
        // The cells of the form below are those nodes.
        cellId: (_) => null,
        onTap: _collapseCard,
        onLongPressStart: (d) => _cardCopyMenu(r, d.globalPosition),
        body: _cardForm(context, r, row, active, errors),
      ),
    );
  }

  /// The form of the current row: every column as a field under its label, in
  /// column order. Each field is the table cell itself, with its editor,
  /// conditions and recalculation; on a card as wide as a tablet, two fields
  /// sit side by side. A field the row hides is left out.
  Widget _cardForm(
    BuildContext context,
    int r,
    DocRow row,
    bool active,
    Map<String, String> errors,
  ) {
    final items = [
      for (var c = 0; c < fields.length; c++)
        if (_visibleInRow(fields[c], r, row))
          _cardField(context, r, c, row, active, errors),
    ];
    return LayoutBuilder(
      builder: (context, box) {
        if (!DsBreakpoint.isPhone(box.maxWidth) && items.length > 1) {
          return Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (var i = 0; i < items.length; i += 2)
                Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: items[i]),
                    const SizedBox(width: DsSpace.lg),
                    Expanded(
                      child: i + 1 < items.length
                          ? items[i + 1]
                          : const SizedBox.shrink(),
                    ),
                  ],
                ),
            ],
          );
        }
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: items,
        );
      },
    );
  }

  Widget _cardField(
    BuildContext context,
    int r,
    int c,
    DocRow row,
    bool active,
    Map<String, String> errors,
  ) {
    final style = GridStyle.of(context);
    final block = Padding(
      padding: const EdgeInsets.only(bottom: DsSpace.sm),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _headerTip(
            fields[c],
            Text(
              columnLabel(c),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: DsText.captionMuted(context),
            ),
          ),
          const SizedBox(height: DsSpace.xxs),
          DecoratedBox(
            decoration: BoxDecoration(
              border: Border.fromBorderSide(style.divider),
            ),
            child: _cell(context, r, c, row, double.infinity, active, errors),
          ),
          // Shows the error under the field, as under a header field, because a
          // finger has no hover for the tooltip. It comes after the cell, so
          // adding or removing it never rebuilds the editor.
          ?marksOf(r, c, active: active, errors: errors).message(context),
        ],
      ),
    );
    return KeyedSubtree(key: _fieldKey(c), child: block);
  }

  /// The screen keyboard of the cell editor of [f] for a finger: digits (with
  /// the separators a value of the kind needs) for a number, a date or a month,
  /// and letters for the rest.
  static TextInputType _screenKeyboardOf(FieldMeta f) => switch (f.kind) {
    FieldKind.int_ => const TextInputType.numberWithOptions(signed: true),
    // Uses the digit keyboard: «25112026», «2511», «112026» are a date or a
    // month (`Fmt.parseDateInput`), and a browser gives `datetime` a keyboard
    // with all the letters.
    FieldKind.date || FieldKind.period => TextInputType.number,
    FieldKind.decimal ||
    FieldKind.amount ||
    FieldKind.qty ||
    FieldKind.price ||
    FieldKind.rate => const TextInputType.numberWithOptions(
      decimal: true,
      signed: true,
    ),
    FieldKind.string ||
    FieldKind.text ||
    FieldKind.bool_ ||
    FieldKind.enum_ ||
    FieldKind.ref ||
    FieldKind.account ||
    FieldKind.composite ||
    FieldKind.analytics ||
    FieldKind.costAddress ||
    FieldKind.analyticsSplit =>
      DigitCode.of(f) != null ? TextInputType.number : TextInputType.text,
  };

  /// The width of a button over the right edge of the current cell («…» of a
  /// reference for a finger, «?» of an explanation).
  static const _sideButtonWidth = DsSize.iconSm + DsSpace.xs;
}

/// The table area of a form: the tab strip of the tables, its row buttons and
/// the grid. Ins anywhere in it adds a row to the table shown, also when the
/// focus is on a tab or a row button, or the table has no rows yet; the grid
/// handles its own Ins first. If [onInsert] is `null` (a read-only table),
/// nothing is added.
class TableAreaKeys extends StatelessWidget {
  const TableAreaKeys({super.key, required this.onInsert, required this.child});

  final VoidCallback? onInsert;
  final Widget child;

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    final insert = onInsert;
    if (insert == null ||
        event is! KeyDownEvent ||
        !AppCommands.isCreate(event)) {
      return KeyEventResult.ignored;
    }
    insert();
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    onKeyEvent: _onKey,
    child: child,
  );
}
