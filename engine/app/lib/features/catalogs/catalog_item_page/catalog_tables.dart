import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../../core/json.dart';
import '../../../core/models/models.dart';
import '../../../core/providers.dart';
import '../../../core/ui/actions/app_commands.dart';
import '../../../core/ui/ds/ds.dart';
import '../../documents/table_grid_source.dart';
import '../../documents/table_section_grid.dart';

/// Rows of the table part [table] in catalog item [data] (`data.<table>`).
/// Rows that are not objects are skipped; the list itself is left as it is.
List<DocRow> catalogTableRows(JsonMap data, String table) {
  final v = data[table];
  if (v is! List || v.isEmpty) return const [];
  if (v is List<DocRow>) return v;
  return [
    for (final r in v)
      if (r is Map) asJsonMap(r),
  ];
}

/// A copy of [data] with its [table] rows [edit]ed: the rows are copies, so the
/// form's item stays unchanged.
JsonMap _withRows(
  JsonMap data,
  String table,
  void Function(List<DocRow> rows) edit,
) {
  final out = Map<String, Object?>.of(data);
  final rows = [for (final r in catalogTableRows(data, table)) deepCopyMap(r)];
  edit(rows);
  out[table] = rows;
  return out;
}

JsonMap withCatalogCell(
  JsonMap data,
  String table,
  int row,
  String field,
  Object? value, {
  String? repr,
}) => _withRows(data, table, (rows) {
  if (row < 0 || row >= rows.length) {
    throw RangeError('Рядок $row відсутній у таблиці «$table»');
  }
  final r = rows[row];
  r[field] = value;
  if (repr != null || r.containsKey('$field\$')) r['$field\$'] = repr;
});

JsonMap withCatalogRowInserted(
  JsonMap data,
  String table,
  int index,
  DocRow row,
) => _withRows(
  data,
  table,
  (rows) => rows.insert(index.clamp(0, rows.length), deepCopyMap(row)),
);

JsonMap withCatalogRowRemoved(JsonMap data, String table, int index) =>
    _withRows(data, table, (rows) {
      if (index >= 0 && index < rows.length) rows.removeAt(index);
    });

JsonMap withCatalogRowMoved(JsonMap data, String table, int from, int to) =>
    _withRows(data, table, (rows) {
      if (from < 0 || from >= rows.length || to < 0 || to >= rows.length) {
        return;
      }
      rows.insert(to, rows.removeAt(from));
    });

/// Whether the server fills every column of [table] (the history of a fixed
/// asset's depreciation parameters), which makes the grid read-only.
bool catalogTableReadOnly(TableMeta table) =>
    table.fields.every((f) => f.readOnly || f.hidden);

/// The table parts the card shows for an item: all but a read-only table
/// without rows (nothing to enter there and nothing to see) and a table the
/// server says is not for the item's organization ([states],
/// `fieldStates.<table>.visible`), with the columns labeled for that
/// organization ([FieldStates.wordedTable]).
List<TableMeta> catalogTablesShown(
  CatalogTypeMeta meta,
  JsonMap data, [
  FieldStates states = FieldStates.unknown,
]) => [
  for (final t in states.shownTables(meta.tables))
    if (!catalogTableReadOnly(t) || catalogTableRows(data, t.name).isNotEmpty)
      t,
];

/// Required table part cells left blank, keyed as the server keys them without
/// `data.` (`materials[0].item`), with its message: «Матеріали, рядок 1: не
/// заповнено поле «Матеріал»». The server says whether a cell is required and
/// shown for each row ([states], [FieldStates.viewOfCell]); without its answer,
/// the column's metadata and conditions decide. The server checks the rows
/// again (`catalog.save`, 1001 at `data.<table>[i].<field>`).
Map<String, String> validateCatalogTables(
  CatalogTypeMeta meta,
  JsonMap data, [
  FieldStates states = FieldStates.unknown,
]) {
  final errors = <String, String>{};
  for (final t in meta.tables) {
    if (catalogTableReadOnly(t)) continue;
    final rows = catalogTableRows(data, t.name);
    for (var i = 0; i < rows.length; i++) {
      for (final field in t.fields) {
        final view = states.viewOfCell(t, i, field, data, rows[i]);
        final f = view.meta;
        if (!view.visible ||
            !f.required ||
            f.readOnly ||
            f.kind == FieldKind.bool_) {
          continue;
        }
        final v = rows[i][f.name];
        if (v == null || v.toString().trim().isEmpty) {
          errors['${t.name}[$i].${f.name}'] =
              '${t.label}, рядок ${i + 1}: не заповнено поле «${f.label}»';
        }
      }
    }
  }
  return errors;
}

/// The table parts of a catalog item card as a [TableGridSource].
///
/// It reads the card's current item through [item] (an edit is visible
/// immediately) and passes every change to [update]; [changed] is the path of a
/// committed cell (`materials[0].item`) for `choice.links.calculate`, or `null`
/// for an inserted, removed or moved row.
class CatalogTableSource implements TableGridSource {
  CatalogTableSource({
    required this.meta,
    required this.item,
    required this.update,
    required this.errors,
    required this.choice,
  });

  final CatalogTypeMeta meta;
  final CatalogItem Function() item;
  final void Function(CatalogItem next, {String? changed}) update;
  final Map<String, String> Function() errors;

  /// The card's own choice context (form, organization, the item's data);
  /// [choiceFor] adds the table and the row.
  final ChoiceRequest Function() choice;

  // Rows of the last list read, so that the grid's many reads of one state
  // do not copy the rows again.
  Object? _rowsOf;
  List<DocRow> _rows = const [];

  JsonMap get _data => item().data;

  @override
  JsonMap get formValues => _data;

  @override
  List<DocRow> rows(String table) {
    final raw = _data[table];
    if (identical(raw, _rowsOf) && raw != null) return _rows;
    _rowsOf = raw;
    return _rows = catalogTableRows(_data, table);
  }

  @override
  Map<String, String> get fieldErrors => errors();

  @override
  FieldStates get fieldStates => item().fieldStates;

  void _set(JsonMap data, {String? changed}) =>
      update(item().copyWith(data: data), changed: changed);

  // The rows of [table] have shifted, so the server's cell states no longer
  // refer to the same rows.
  void _setRows(String table, JsonMap data) => update(
    item().copyWith(
      data: data,
      fieldStates: item().fieldStates.withoutRowsOf(table),
    ),
  );

  @override
  int addRow(String table, {int? at}) {
    final row = <String, Object?>{
      for (final f in meta.table(table)?.fields ?? const <FieldMeta>[])
        if (f.defaultValue != null) f.name: f.defaultValue,
    };
    final index = at ?? rows(table).length;
    _setRows(table, withCatalogRowInserted(_data, table, index, row));
    return index.clamp(0, rows(table).length - 1);
  }

  @override
  int copyRow(String table, int index) {
    final list = rows(table);
    if (index < 0 || index >= list.length) return -1;
    _setRows(
      table,
      withCatalogRowInserted(_data, table, index + 1, list[index]),
    );
    return index + 1;
  }

  @override
  void removeRow(String table, int index) =>
      _setRows(table, withCatalogRowRemoved(_data, table, index));

  @override
  void moveRow(String table, int from, int to) =>
      _setRows(table, withCatalogRowMoved(_data, table, from, to));

  @override
  void setCell(
    String table,
    int row,
    String field,
    Object? value, {
    String? repr,
    bool commit = true,
  }) => _set(
    withCatalogCell(_data, table, row, field, value, repr: repr),
    changed: commit ? '$table[$row].$field' : null,
  );

  @override
  ChoiceRequest choiceFor(String table, int row, String field) {
    final base = choice();
    final list = rows(table);
    return (
      form: base.form,
      field: field,
      table: table,
      org: base.org,
      date: base.date,
      values: base.values,
      row: row >= 0 && row < list.length ? list[row] : null,
    );
  }
}

/// The table parts of a catalog item card below its fields: a tab per table
/// with its row count, the row buttons and the document grid
/// ([TableSectionGrid]: Ins, Del, F2 / Enter, F4, Ctrl+↑/↓; Ctrl+PgUp /
/// Ctrl+PgDn switch tables).
class CatalogTablesPanel extends ConsumerStatefulWidget {
  const CatalogTablesPanel({
    super.key,
    required this.tables,
    required this.source,
    this.org,
    this.layoutChoiceOf,
    this.grows = false,
    this.onShown,
    this.onHeaderHeight,
  });

  /// Receives the header height of the shown grid as laid out
  /// (`TableSectionGrid.onHeaderHeight`).
  final ValueChanged<double>? onHeaderHeight;

  /// The tables shown ([catalogTablesShown]).
  final List<TableMeta> tables;
  final CatalogTableSource source;

  /// The item's organization, for the cell pickers.
  final String? org;

  /// The «Таблиця / Картки» layout of each table, if the card shares it with
  /// its body (`FormBody.restGrows`); `null` if each grid keeps its own.
  final GridLayoutChoice Function(String table)? layoutChoiceOf;

  /// The shown table is in a phone's single scroll at the height of its cards,
  /// so the panel is as tall as its content rather than a fixed box.
  final bool grows;

  /// Another table is shown (its name): the card lays its body out again.
  final ValueChanged<String>? onShown;

  @override
  ConsumerState<CatalogTablesPanel> createState() => CatalogTablesPanelState();
}

class CatalogTablesPanelState extends ConsumerState<CatalogTablesPanel> {
  int _index = 0;
  final _gridKeys = <String, GlobalKey<TableSectionGridState>>{};

  List<TableMeta> get _tables => widget.tables;

  GlobalKey<TableSectionGridState> _gridKey(String table) =>
      _gridKeys.putIfAbsent(
        table,
        () => GlobalKey<TableSectionGridState>(debugLabel: table),
      );

  /// Name of the table shown now.
  String? get selectedTable => _tables.isEmpty
      ? null
      : _tables[_index.clamp(0, _tables.length - 1)].name;

  /// Writes an open cell edit into the item before saving; `false` when
  /// the typed text is invalid (the cell stays open with its error).
  bool commitPendingEdits() {
    for (final key in _gridKeys.values) {
      final grid = key.currentState;
      if (grid != null && !grid.commitPendingEdit()) return false;
    }
    return true;
  }

  /// Drops an open cell edit (the card re-reads the item).
  void cancelPendingEdits() {
    for (final key in _gridKeys.values) {
      key.currentState?.cancelPendingEdit();
    }
  }

  /// Whether [node] is inside the panel (a grid or its cell editor).
  bool contains(FocusNode? node) {
    final ctx = node?.context;
    if (ctx == null || !ctx.mounted) return false;
    return ctx.findAncestorStateOfType<CatalogTablesPanelState>() == this;
  }

  /// Whether [errors] name the table [table] or a cell of it
  /// (`activities`, `activities[0].kved`).
  static bool _hasError(Map<String, String> errors, String table) =>
      errors.keys.any((k) => k == table || k.startsWith('$table['));

  /// After a failed save, if the shown table has no error, shows the first
  /// table that has one, whether an error of a cell or of the whole table
  /// («Вкажіть основний вид діяльності»).
  void revealErrors(Map<String, String> errors) {
    final current = selectedTable;
    if (current == null || _hasError(errors, current)) return;
    final i = _tables.indexWhere((t) => _hasError(errors, t.name));
    if (i >= 0) _show(i);
  }

  /// Goes to an error of the table part [table] (`ErrorStops`): shows its tab
  /// and puts the cursor of its grid on [row] in [column], falling back to the
  /// first row and the first column for an error of the whole row or table (an
  /// empty grid takes focus, and Ins adds a row). Returns `false` if the panel
  /// has no such table part.
  bool focusError(String table, {int? row, String? column}) {
    final i = _tables.indexWhere((t) => t.name == table);
    if (i < 0) return false;
    void focus() => _gridKey(table).currentState?.focusCell(row ?? 0, column);
    if (i == _index && _gridKey(table).currentState != null) {
      focus();
      return true;
    }
    _show(i);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) focus();
    });
    return true;
  }

  /// Shows the table [i] and tells the card.
  void _show(int i) {
    setState(() => _index = i);
    final name = selectedTable;
    if (name != null) widget.onShown?.call(name);
  }

  /// After a failed save, once [revealErrors] has shown the table, puts the
  /// grid cursor on the first wrong cell (the first row of the first column for
  /// an error of the whole table; an empty grid takes focus, and Ins adds a
  /// row) and focus in the grid. Returns `false` if the shown table has no
  /// error.
  bool focusFirstError(Map<String, String> errors) {
    final table = selectedTable;
    if (table == null || !_hasError(errors, table)) return false;
    final grid = _gridKey(table).currentState;
    if (grid == null) return false;
    final cell = RegExp('^${RegExp.escape(table)}\\[(\\d+)\\]\\.(\\w+)');
    final first = errors.keys.map(cell.firstMatch).nonNulls.firstOrNull;
    grid.focusCell(int.tryParse(first?.group(1) ?? '') ?? 0, first?.group(2));
    return true;
  }

  /// Shows table [i]. Ctrl+PgUp / Ctrl+PgDn pressed in a grid keep focus in the
  /// grid of the shown table; on the tab strip (← / →) focus stays on the
  /// strip.
  void _select(int i) {
    final focus = FocusManager.instance.primaryFocus?.context;
    final inGrid =
        focus != null &&
        focus.mounted &&
        focus.findAncestorStateOfType<TableSectionGridState>() != null;
    _show(i);
    if (!inGrid) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final name = selectedTable;
      if (name != null) _gridKey(name).currentState?.focusGrid();
    });
  }

  @override
  Widget build(BuildContext context) {
    final tables = _tables;
    if (tables.isEmpty) return const SizedBox.shrink();
    final index = _index.clamp(0, tables.length - 1);
    final table = tables[index];
    // The server's state of this item wins (`fieldStates.<table>.readOnly`).
    final readOnly =
        catalogTableReadOnly(table) ||
        widget.source.fieldStates.isTableReadOnly(table.name);
    final needsAccounts = tables.any(
      (t) => t.fields.any((f) => f.subcontoOf != null),
    );
    final accounts = needsAccounts
        ? (ref.watch(accountsProvider).value ?? const <String, AccountMeta>{})
        : const <String, AccountMeta>{};
    final subcontoKinds = needsAccounts
        ? (ref.watch(subcontoKindsProvider).value ??
              const <String, SubcontoKind>{})
        : const <String, SubcontoKind>{};
    final errors = widget.source.fieldErrors;
    final grid = TabKeys.controlled(
      count: tables.length,
      selected: index,
      onSelected: _select,
      // The shown table part comes in with the same motion as every tab.
      child: AppTabSwitch(
        index: index,
        child: Card(
          clipBehavior: Clip.antiAlias,
          child: TableSectionGrid(
            key: _gridKey(table.name),
            editor: widget.source,
            table: table,
            org: widget.org,
            accounts: accounts,
            subcontoKinds: subcontoKinds,
            readOnly: readOnly,
            layoutChoice: widget.layoutChoiceOf?.call(table.name),
            onHeaderHeight: widget.onHeaderHeight,
          ),
        ),
      ),
    );
    return Padding(
      padding: const EdgeInsets.fromLTRB(
        DsPage.gutter,
        DsSpace.sm,
        DsPage.gutter,
        DsPage.gutter,
      ),
      child: TableAreaKeys(
        onInsert: readOnly
            ? null
            : () => _gridKey(table.name).currentState?.addRow(),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: widget.grows ? MainAxisSize.min : MainAxisSize.max,
          children: [
            AppTabBar(
              tabs: [
                for (final t in tables)
                  AppTab(
                    t.label,
                    key: Key('catalog-table-tab-${t.name}'),
                    count: widget.source.rows(t.name).length,
                    tooltip: _hasError(errors, t.name)
                        ? 'Є помилки в рядках'
                        : null,
                  ),
              ],
              selected: index,
              onSelected: _select,
              trailing: [if (!readOnly) _toolbar(table)],
            ),
            const SizedBox(height: DsSpace.sm),
            if (widget.grows) grid else Expanded(child: grid),
          ],
        ),
      ),
    );
  }

  Widget _toolbar(TableMeta table) {
    Widget action(
      String tip,
      SingleActivator shortcut,
      IconData icon,
      void Function(TableSectionGridState g) run, {
      Key? key,
    }) => ToolbarIconButton(
      key: key,
      tooltip: AppCommands.withKey(context, tip, shortcut),
      icon: icon,
      onPressed: () {
        final g = _gridKey(table.name).currentState;
        if (g != null) run(g);
      },
    );
    // These are mouse helpers: the grid has their keys (Ins, F9, Del,
    // Ctrl+↑/↓), so Tab goes from the tabs straight into the grid.
    return ExcludeFocus(
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          action(
            'Додати рядок',
            AppCommands.create,
            Icons.add,
            (g) => g.addRow(),
            key: const Key('catalog-row-add'),
          ),
          action(
            'Скопіювати рядок',
            AppCommands.copy,
            Icons.content_copy_outlined,
            (g) => g.copyRow(),
            key: const Key('catalog-row-copy'),
          ),
          action(
            'Видалити рядок',
            AppCommands.markDeletion,
            Icons.remove,
            (g) => g.removeRow(),
            key: const Key('catalog-row-remove'),
          ),
          action(
            'Перемістити вгору',
            AppCommands.moveRowUp,
            Icons.arrow_upward,
            (g) => g.moveRow(-1),
            key: const Key('row-up'),
          ),
          action(
            'Перемістити вниз',
            AppCommands.moveRowDown,
            Icons.arrow_downward,
            (g) => g.moveRow(1),
            key: const Key('row-down'),
          ),
        ],
      ),
    );
  }
}
