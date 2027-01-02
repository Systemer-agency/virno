part of 'document_form_page.dart';

/// The table parts of the form. A single one shows its name and row count above
/// the grid; several are tabs. A table part that the model describes as a
/// matrix (`shape == MATRIX`) is a [MatrixGrid]; the rest are
/// [TableSectionGrid]s.
extension _DocumentTables on _DocumentFormPageState {
  /// The key of the matrix of [table] for the document's current generation;
  /// the form uses it to focus a cell after a failed save.
  GlobalKey<MatrixGridState> _matrixKey(String table) {
    final generation = _editor?.generation ?? 0;
    final keys = _matrixKeys;
    final known = keys[table];
    if (known != null && known.$1 == generation) return known.$2;
    final key = GlobalKey<MatrixGridState>(debugLabel: 'matrix:$table');
    keys[table] = (generation, key);
    return key;
  }

  /// The height of the grid besides its rows as the grid laid it out: the
  /// header of a [TableSectionGrid], the header, the line above and the
  /// footer of a [MatrixGrid] ([_tablesInSight]).
  void _onGridHeader(double h) {
    if (mounted && h != (_gridHeader ?? _tableSize.header)) {
      _update(() => _gridHeader = h);
    }
  }

  /// `null` for a type without table parts.
  Widget? _tables(
    DocumentEditor e, {
    required bool readOnly,
    required Map<String, AccountMeta> accounts,
    required Map<String, SubcontoKind> subcontoKinds,
  }) {
    final doc = e.doc!;
    final tables = e.tables;
    if (tables.isEmpty) return null;
    final index = _tableIndex.clamp(0, tables.length - 1);
    final table = tables[index];
    final matrix = table.shape.isMatrix;
    // A table part the server locks (a closed period): no rows added,
    // changed or removed.
    final tableReadOnly =
        readOnly || doc.fieldStates.isTableReadOnly(table.name);
    // The table part whose rows the matrix shows («Працівники»).
    final listed = switch (table.shape.matrix?.rowsTable) {
      final name? => e.meta.table(name),
      null => null,
    };
    // A block «Аналітика» of the rows: a column per type.
    final names = _blockNames;
    final TableGridSource source =
        !matrix && AnalyticsBlocks.anyIn(table.fields)
        ? AnalyticsGridSource(
            editor: e,
            table: table,
            blocks: _blocks,
            names: (id) => names[id],
            accounts: accounts,
          )
        : e;
    final Widget shown = matrix
        ? MatrixGrid(
            key: _matrixKey(table.name),
            table: table,
            rows: doc.rows(table.name),
            onChanged: (rows) => e.setRows(table.name, rows),
            values: doc.header,
            states: doc.fieldStates,
            errors: e.validationErrors,
            readOnly: tableReadOnly,
            org: doc.org,
            choice: (f) => e.choiceFor(table.name, -1, f.name),
            info: doc.matrixInfo[table.name],
            listedTable: listed,
            listedRows: listed == null ? const [] : doc.rows(listed.name),
            onRowsRemoved: (rows, listedRows) => e.setTables({
              table.name: rows,
              if (listed != null) listed.name: listedRows,
            }),
            // The line above, the header of two lines and the footer keep the
            // eight rows in sight too.
            onChromeHeight: _onGridHeader,
          )
        : TableSectionGrid(
            key: _gridKey(table.name),
            editor: source,
            table: source is AnalyticsGridSource ? source.view : table,
            org: doc.org,
            accounts: accounts,
            subcontoKinds: subcontoKinds,
            readOnly: tableReadOnly,
            layoutChoice: _layoutChoice(table.name),
            marked: e.assistedPaths,
            onExplain: _opener == null
                ? null
                : (row, field) => _explain('field:${table.name}/$row/$field'),
            // With a two-line header the eight rows stay in sight too.
            onHeaderHeight: _onGridHeader,
          );
    // The cells of a document that is only read show numbers without the
    // zeros that say nothing.
    final Widget grid = DsReadView(on: readOnly, child: shown);
    void select(int i) => _update(() => _tableIndex = i);
    final toolbar = [if (!tableReadOnly && !matrix) _tableToolbar(table)];
    final strip = tables.length == 1
        ? Row(
            children: [
              Expanded(
                child: Text(
                  '${table.label} (${doc.rows(table.name).length})',
                  key: Key('table-tab-${table.name}'),
                  style: SectionTitle.styleOf(context, minor: true),
                ),
              ),
              ...toolbar,
            ],
          )
        : AppTabBar(
            tabs: [
              for (final t in tables)
                AppTab(
                  t.label,
                  key: Key('table-tab-${t.name}'),
                  count: doc.rows(t.name).length,
                ),
            ],
            selected: index,
            onSelected: select,
            trailing: toolbar,
          );
    final body = DsCard(clipBehavior: Clip.antiAlias, child: grid);
    final keyed = tables.length == 1
        ? body
        : TabKeys.controlled(
            count: tables.length,
            selected: index,
            onSelected: select,
            child: AppTabSwitch(index: index, child: body),
          );
    // Cards in the single scroll of a phone: the table part is as tall as its
    // cards, not a box with its own scroll.
    final grows = !matrix && _cardsFlow(context, table);
    return TableAreaKeys(
      onInsert: _insertRow(e, readOnly: readOnly),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: grows ? MainAxisSize.min : MainAxisSize.max,
        children: [
          strip,
          SizedBox(
            height: CompactWindow.lowOf(context) ? DsSpace.xxs : DsSpace.sm,
          ),
          if (grows) keyed else Expanded(child: keyed),
        ],
      ),
    );
  }

  /// Ins in the form adds a row to the table part shown (its tab), with the
  /// cursor in its first column. It works from the grid, the tab strip, the row
  /// buttons and a field of the header or «Коментар» (Ins in «Договір» too, as
  /// a BAS form adds the row to its table part). A field that takes Ins itself
  /// (the list under a reference field: «Створити „текст“») handles it first.
  /// Returns `null` if there is nothing to add to: no table parts, a matrix or
  /// a locked table.
  VoidCallback? _insertRow(DocumentEditor e, {required bool readOnly}) {
    final doc = e.doc!;
    final tables = e.tables;
    if (tables.isEmpty) return null;
    final table = tables[_tableIndex.clamp(0, tables.length - 1)];
    if (table.shape.isMatrix) return null;
    if (readOnly || doc.fieldStates.isTableReadOnly(table.name)) return null;
    return () => _gridKey(table.name).currentState?.addRow();
  }

  Widget _tableToolbar(TableMeta table) {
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
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        action(
          'Додати рядок',
          AppCommands.create,
          DsIcons.add,
          (g) => g.addRow(),
          key: const Key('row-add'),
        ),
        action(
          'Скопіювати рядок',
          AppCommands.copy,
          DsIcons.copy,
          (g) => g.copyRow(),
          key: const Key('row-copy'),
        ),
        action(
          'Видалити рядок',
          AppCommands.markDeletion,
          DsIcons.remove,
          (g) => g.removeRow(),
          key: const Key('row-remove'),
        ),
        action(
          'Перемістити вгору',
          AppCommands.moveRowUp,
          DsIcons.arrowUp,
          (g) => g.moveRow(-1),
          key: const Key('row-up'),
        ),
        action(
          'Перемістити вниз',
          AppCommands.moveRowDown,
          DsIcons.arrowDown,
          (g) => g.moveRow(1),
          key: const Key('row-down'),
        ),
      ],
    );
  }
}
