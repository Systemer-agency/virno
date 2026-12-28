// Tests MatrixGrid on artificial table parts whose model is a matrix
// (`TableMeta.shape` of kind `MATRIX`): the grid is built from the rows; a cell
// is edited by typing and in its dialog; Ins adds a row through the `rowsBy`
// picker; F9 copies a row; a range is filled and cleared; the keys of a table;
// read-only mode; the server's totals (the grid adds nothing up); the server's
// state of a cell; and the server's figures around the cells (`matrixInfo`: the
// columns and totals of a row, the attributes of a column, the bold value, the
// tone of a value).
import 'package:flutter/foundation.dart' show kIsWeb;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/document.dart' show DocRow;
import 'package:oblik/core/models/field_states.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_grid.dart';
import 'package:oblik/core/ui/table_selection/table_selection.dart';
import 'package:oblik/core/ui/typed_ahead.dart'
    show browserTextFieldHasFocus, refKeepsTypedKeys;
import 'package:oblik/core/validation/validation_errors.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../table_selection/table_selection_harness.dart';

const _a = 'cp-a';
const _b = 'cp-b';

/// Deliveries: counterparties × days of the month, with the quantity in each
/// cell.
final _deliveries = TableMeta.fromJson(_deliveriesJson());

/// The deliveries with the totals the server gives (`matrixInfo`, as in the
/// roster of shifts): the quantity per counterparty and per day.
final _deliveriesTotalled = TableMeta.fromJson(
  _deliveriesJson(
    totals: {
      'rowTotals': [
        {'name': 'totalQty', 'label': 'Разом', 'kind': 'DECIMAL'},
      ],
      'colAttributes': [
        {'name': 'dayQty', 'label': 'Разом', 'kind': 'DECIMAL'},
      ],
    },
  ),
);

/// The server's figures for [_deliveriesTotalled] and [_deliveryRows].
final _deliveryInfo = MatrixInfo(
  rowInfo: [
    {'counterparty': _a, 'totalQty': '6'},
    {'counterparty': _b, 'totalQty': '2.5'},
  ],
  colInfo: [
    {'day': '2026-02-02', 'dayQty': '7.5'},
    {'day': '2026-02-10', 'dayQty': '1'},
  ],
);

JsonMap _deliveriesJson({JsonMap totals = const {}}) => {
  'name': 'deliveries',
  'label': 'Поставки',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'day', 'label': 'День', 'kind': 'DATE'},
    {'name': 'qty', 'label': 'Кількість', 'kind': 'DECIMAL'},
  ],
  'shape': {
    'kind': 'MATRIX',
    'rowsBy': 'counterparty',
    'colsBy': 'day',
    'value': 'qty',
    'colsFrom': 'month',
    ...totals,
  },
};

/// Grades: counterparties × the dates present in the rows, with several grades
/// in a cell, each with an amount and a note that the server computes.
final _grades = TableMeta.fromJson({
  'name': 'grades',
  'label': 'Оцінки',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'day', 'label': 'День', 'kind': 'DATE'},
    {
      'name': 'grade',
      'label': 'Оцінка',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'GOOD', 'label': 'Добре'},
        {'value': 'BAD', 'label': 'Погано'},
      ],
    },
    {'name': 'amount', 'label': 'Сума', 'kind': 'DECIMAL'},
    {
      'name': 'note',
      'label': 'Примітка',
      'kind': 'STRING',
      'readOnly': true,
      'computed': true,
    },
    {'name': 'origin', 'label': 'Джерело', 'kind': 'STRING'},
  ],
  'shape': {
    'kind': 'MATRIX',
    'rowsBy': 'counterparty',
    'colsBy': 'day',
    'value': 'grade',
    'details': ['amount', 'note'],
    'multiple': true,
  },
});

final List<DocRow> _deliveryRows = [
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-02',
    'qty': '5.000',
  },
  {
    'counterparty': _b,
    r'counterparty$': 'ТОВ «Берег»',
    'day': '2026-02-02',
    'qty': '2.5',
  },
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-10',
    'qty': '1',
  },
];

final List<DocRow> _gradeRows = [
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-03',
    'grade': 'GOOD',
    'amount': '100',
    'note': 'вчасно',
    'origin': 'ДОК-1',
  },
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-03',
    'grade': 'BAD',
    'amount': '20',
  },
  {
    'counterparty': _b,
    r'counterparty$': 'ТОВ «Берег»',
    'day': '2026-02-05',
    'grade': 'GOOD',
  },
];

/// Marks: counterparties × days of the month, with codes and hours in each
/// cell. The metadata declares what the grid shows around the cells (as the
/// timesheet does): «Таб. №» beside the name, the totals of a row, the norm of
/// a day and whether it is a working day or a holiday, the bold mark changed by
/// hand, the tone of an absence.
final _marks = TableMeta.fromJson({
  'name': 'marks',
  'label': 'Відмітки',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'day', 'label': 'День', 'kind': 'DATE'},
    // The code of an item in the codes catalog, as the timesheet stores it.
    {'name': 'code', 'label': 'Код', 'kind': 'STRING', 'codeOf': 'codes'},
    {'name': 'hours', 'label': 'Годин', 'kind': 'DECIMAL'},
    {'name': 'manual', 'label': 'Змінено вручну', 'kind': 'BOOL'},
  ],
  'shape': {
    'kind': 'MATRIX',
    'rowsBy': 'counterparty',
    'colsBy': 'day',
    'value': 'code',
    'details': ['hours'],
    'colsFrom': 'month',
    'multiple': true,
    'emphasis': 'manual',
    'rowColumns': [
      {'name': 'tabNumber', 'label': 'Таб. №', 'kind': 'STRING'},
    ],
    'rowTotals': [
      {'name': 'workedDays', 'label': 'Днів', 'kind': 'INT'},
      {'name': 'workedHours', 'label': 'Годин', 'kind': 'DECIMAL'},
      {'name': 'absenceDays', 'label': 'Неявки', 'kind': 'STRING'},
    ],
    'colAttributes': [
      {'name': 'normHours', 'label': 'Норма годин', 'kind': 'DECIMAL'},
      {'name': 'working', 'label': 'Робочий день', 'kind': 'BOOL'},
      {'name': 'holiday', 'label': 'Святковий день', 'kind': 'BOOL'},
    ],
    'valueTones': {'В': 'INFO', 'ТН': 'INFO'},
  },
});

final List<DocRow> _markRows = [
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-02',
    'code': 'Р',
    'hours': '8',
  },
  {
    'counterparty': _a,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-03',
    'code': 'В',
    'manual': true,
  },
];

/// The `codes` catalog: the items whose codes a [_marks] cell stores.
final _codes = [
  for (final (code, name) in [
    ('Р', 'Робота'),
    ('РН', 'Робота вночі'),
    ('ТН', 'Тимчасова непрацездатність'),
    ('В', 'Відпустка'),
  ])
    {'id': 'code-$code', 'code': code, 'name': name},
  {'id': 'code-old', 'code': 'Х', 'name': 'Скасований', 'deletionMark': true},
];

/// [standardRpc] that also lists the catalog `codes`.
FakeRpc _marksRpc() {
  final standard = standardRpc();
  return standardRpc()..on(
    'catalog.list',
    (p) =>
        p['type'] == 'codes' ? page(_codes) : standard.call('catalog.list', p),
  );
}

/// The server's figures for [_markRows] (`matrixInfo.marks`): the «Акорд» row,
/// then «Берег» with no marks (only in «Працівники»); in February 2026 the 7th
/// and the 8th are a weekend.
final _markInfo = MatrixInfo.fromJson({
  'rowInfo': [
    {
      'counterparty': _a,
      r'counterparty$': 'ТОВ «Акорд»',
      'tabNumber': '0007',
      'workedDays': 1,
      'workedHours': 8,
      'absenceDays': 'В 1',
    },
    {
      'counterparty': _b,
      r'counterparty$': 'ТОВ «Берег»',
      'tabNumber': '0012',
      'workedDays': 0,
      'workedHours': 0,
      'absenceDays': '',
    },
  ],
  'colInfo': [
    for (var d = 1; d <= 28; d++)
      {
        'day': '2026-02-${'$d'.padLeft(2, '0')}',
        'normHours': DateTime(2026, 2, d).weekday >= 6 ? 0 : 8,
        // The server omits a false boolean, so a day off has no `working`.
        if (DateTime(2026, 2, d).weekday < 6) 'working': true,
        'holiday': false,
      },
  ],
});

/// «Працівники» of [_marks]: the table part whose rows are the matrix rows
/// (`rowsTable`), as in the timesheet.
final _people = TableMeta.fromJson({
  'name': 'people',
  'label': 'Працівники',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
    },
    {'name': 'workedDays', 'label': 'Днів', 'kind': 'INT'},
  ],
});

final List<DocRow> _peopleRows = [
  {'counterparty': _a, r'counterparty$': 'ТОВ «Акорд»', 'workedDays': 1},
  {'counterparty': _b, r'counterparty$': 'ТОВ «Берег»', 'workedDays': 0},
];

/// The rows the grid gave back last.
class _Changes {
  List<DocRow>? rows;

  /// The rows of the listed table after Del on whole rows.
  List<DocRow>? listedRows;

  /// How many times the rows were deleted (one change of the document).
  int removals = 0;
}

/// Holds the table rows as a form does and passes them back.
class _Host extends StatefulWidget {
  const _Host({
    required this.table,
    required this.rows,
    required this.changes,
    this.values = const {},
    this.states = FieldStates.empty,
    this.errors = ValidationErrors.none,
    this.readOnly = false,
    this.info,
    this.autofocus = true,
    this.listedTable,
    this.listedRows = const [],
  });

  final TableMeta table;
  final List<DocRow> rows;
  final _Changes changes;
  final JsonMap values;
  final FieldStates states;
  final ValidationErrors errors;
  final bool readOnly;
  final MatrixInfo? info;
  final bool autofocus;
  final TableMeta? listedTable;
  final List<DocRow> listedRows;

  @override
  State<_Host> createState() => _HostState();
}

class _HostState extends State<_Host> {
  late List<DocRow> _rows = widget.rows;
  late List<DocRow> _listed = widget.listedRows;

  @override
  Widget build(BuildContext context) => MatrixGrid(
    table: widget.table,
    rows: _rows,
    values: widget.values,
    states: widget.states,
    errors: widget.errors,
    readOnly: widget.readOnly,
    info: widget.info,
    autofocus: widget.autofocus,
    onChanged: (rows) => setState(() => _rows = widget.changes.rows = rows),
    listedTable: widget.listedTable,
    listedRows: _listed,
    onRowsRemoved: widget.listedTable == null
        ? null
        : (rows, listed) => setState(() {
            _rows = widget.changes.rows = rows;
            _listed = widget.changes.listedRows = listed;
            widget.changes.removals++;
          }),
  );
}

Future<(MatrixGridHarness, _Changes)> _pump(
  WidgetTester tester, {
  TableMeta? table,
  List<DocRow>? rows,
  JsonMap values = const {'month': '2026-02'},
  FieldStates states = FieldStates.empty,
  ValidationErrors errors = ValidationErrors.none,
  bool readOnly = false,
  MatrixInfo? info,
  FakeRpc? rpc,
  Size window = const Size(1600, 900),
  bool autofocus = true,
  bool inputMode = false,
  TableMeta? listedTable,
  List<DocRow> listedRows = const [],
}) async {
  final changes = _Changes();
  final host = _Host(
    table: table ?? _deliveries,
    rows: rows ?? _deliveryRows,
    changes: changes,
    values: values,
    states: states,
    errors: errors,
    readOnly: readOnly,
    info: info,
    autofocus: autofocus,
    listedTable: listedTable,
    listedRows: listedRows,
  );
  await pumpHost(
    tester,
    // With [inputMode], puts it under the input mode scope, as in the app, so
    // that a finger switches it to touch.
    inputMode ? InputModeScope(child: host) : host,
    rpc: rpc,
    window: window,
  );
  return (ScreenHarness(tester).first(MatrixGridHarness.kind), changes);
}

/// A message of a failed save at [path] of the document (`/tables/…`
/// without the envelope): `[table, row, field]` or `[table, row]`.
ValidationError _error(String message, List<Object> path) =>
    ValidationError(message: message, path: path);

void main() {
  group('built from the model', () {
    testWidgets('rows — the values of rowsBy, columns — the days of the '
        'month of colsFrom, a cell — the value', (tester) async {
      final (grid, _) = await _pump(tester);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
      expect(grid.columnLabels, [for (var d = 1; d <= 28; d++) '$d']);
      expect(grid.columnValues.first, '2026-02-01');
      expect(grid.headerTexts, containsAll(['Контрагент', '2', 'пн']));
      expect(grid.cellText(_a, '2026-02-02'), '5');
      expect(grid.cellText(_b, '2026-02-02'), '2,5');
      expect(grid.cellText(_a, '2026-02-10'), '1');
      expect(grid.cellText(_b, '2026-02-10'), '');
    });

    testWidgets('a window lower than 800 px puts the day and its name on one '
        'line, for one row of height more', (tester) async {
      final (grid, _) = await _pump(tester);
      final twoLines = grid.headerHeight;
      tester.view.physicalSize = const Size(1600, 700);
      await tester.pumpAndSettle();
      expect(grid.headerTexts, containsAll(['2', 'пн']));
      expect(grid.headerHeight, lessThan(twoLines));
    });

    testWidgets('the totals of a row and of a day are the server\'s '
        '(matrixInfo)', (tester) async {
      final (grid, _) = await _pump(
        tester,
        table: _deliveriesTotalled,
        info: _deliveryInfo,
      );
      expect(grid.headerTexts.last, 'Разом');
      expect(grid.rowTexts(_a).last, '6');
      expect(grid.rowTexts(_b).last, '2,5');
      expect(grid.footerTexts.first, 'Разом');
      expect(grid.footerTexts, containsAllInOrder(['7,5', '1']));
    });

    testWidgets('a numeric value without the server\'s totals: no sums of '
        'the client', (tester) async {
      final (grid, _) = await _pump(tester);
      expect(grid.headerTexts, isNot(contains('Разом')));
      expect(grid.footerTexts, isEmpty);
    });

    testWidgets('without colsFrom the columns are the values in the rows; '
        'several rows of a cell show apart by « / »', (tester) async {
      final (grid, _) = await _pump(tester, table: _grades, rows: _gradeRows);
      expect(grid.columnValues, ['2026-02-03', '2026-02-05']);
      expect(grid.columnLabels, ['3', '5']);
      expect(grid.cellText(_a, '2026-02-03'), 'Добре 100 / Погано 20');
      expect(grid.cellText(_b, '2026-02-05'), 'Добре');
      // The value is not a number: no sums.
      expect(grid.footerTexts, isEmpty);
      expect(grid.headerTexts, isNot(contains('Разом')));
    });

    testWidgets('the line above the grid names the cell and all its fields', (
      tester,
    ) async {
      final (grid, _) = await _pump(tester, table: _grades, rows: _gradeRows);
      await grid.selectCell(_a, '2026-02-03');
      expect(
        grid.editLine,
        contains(
          'Оцінка Добре, Сума 100, Примітка вчасно; Оцінка Погано, Сума 20',
        ),
      );
      expect(grid.editLine, contains('ТОВ «Акорд», 03.02.2026, вт'));
    });

    testWidgets('fills the room it is given', (tester) async {
      final (grid, _) = await _pump(tester, window: const Size(1920, 1080));
      expect(grid.size.width, 1920);
      expect(grid.size.height, greaterThan(1000));
    });
  });

  group('a finger', () {
    testWidgets('one tap edits the cell, the screen keyboard is of digits '
        'and its «Готово» takes the value; a click only moves the cursor', (
      tester,
    ) async {
      final (grid, changes) = await _pump(tester, inputMode: true);
      await grid.selectCell(_b, '2026-02-10');
      expect(grid.currentCell, (_b, '2026-02-10'));
      expect(grid.isEditing, isFalse);

      await grid.touchCell(_b, '2026-02-10');
      expect(grid.isEditing, isTrue);
      expect(
        grid.cellKeyboard,
        const TextInputType.numberWithOptions(decimal: true),
      );
      await grid.cellInput.enterText('3,5');
      await grid.cellInput.commit();
      expect(grid.isEditing, isFalse);
      expect(grid.cellText(_b, '2026-02-10'), '3,5');
      expect(changes.rows, isNotNull);
      // The next cell: one tap again.
      await grid.touchCell(_a, '2026-02-02');
      expect(grid.isEditing, isTrue);
    });

    testWidgets('a cell with details opens all its fields with one tap; the '
        'line above names no keys', (tester) async {
      final (grid, _) = await _pump(
        tester,
        table: _grades,
        rows: _gradeRows,
        inputMode: true,
      );
      await grid.touchCell(_b, '2026-02-05');
      expect(grid.cellDialog, isShown);
      await grid.cellDialog.close();
      await grid.touchCell(_a, '2026-02-05');
      await grid.cellDialog.close();
      expect(grid.editLine, isNot(contains('Enter')));
      expect(grid.editLine, isNot(contains('Ins')));
    });
  });

  group('editing', () {
    testWidgets('typing starts editing; Enter saves the cell and moves '
        'right', (tester) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_b, '2026-02-10');
      await grid.typeCell('7,5');
      expect(grid.cellText(_b, '2026-02-10'), '7,5');
      expect(grid.currentCell, (_b, '2026-02-11'));
      expect(changes.rows, hasLength(4));
      expect(changes.rows!.last, {
        'counterparty': _b,
        r'counterparty$': 'ТОВ «Берег»',
        'day': '2026-02-10',
        'qty': '7.5',
      });
    });

    testWidgets('a typed value replaces the cell in place', (tester) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-02');
      await grid.typeCell('3');
      expect(changes.rows!.first['qty'], '3');
      expect(changes.rows, hasLength(3));
    });

    testWidgets('a value that is not a number is refused with a message and '
        'the editor stays', (tester) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-03');
      await grid.typeCell('5x');
      expect(changes.rows, isNull);
      expect(grid.isEditing, isTrue);
      expect(
        grid.screen.snack.message,
        '«Кількість»: потрібне число, а не «5x»',
      );
      await grid.pressInGrid(LogicalKeyboardKey.escape);
      expect(grid.isEditing, isFalse);
      expect(grid.cellText(_a, '2026-02-03'), '');
    });

    testWidgets('a cell of one value takes one value', (tester) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-03');
      await grid.typeCell('1 / 2');
      expect(changes.rows, isNull);
      expect(
        grid.screen.snack.message,
        'У клітинці лише одне значення «Кількість»',
      );
    });

    testWidgets('several rows of a cell are typed apart by «/»: the value '
        'by its label, then the details; the other fields of a row stay', (
      tester,
    ) async {
      final (grid, changes) = await _pump(
        tester,
        table: _grades,
        rows: _gradeRows,
      );
      await grid.selectCell(_a, '2026-02-03');
      await grid.typeCell('пог 5 / добре 7');
      expect(grid.cellText(_a, '2026-02-03'), 'Погано 5 / Добре 7');
      final rows = changes.rows!;
      expect(rows, hasLength(3));
      expect(rows[0]['grade'], 'BAD');
      expect(rows[0]['amount'], '5');
      expect(rows[0]['origin'], 'ДОК-1');
      expect(rows[1]['grade'], 'GOOD');
      expect(rows[1]['amount'], '7');
    });

    testWidgets('Delete clears the cell, not the row', (tester) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-02');
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(grid.cellText(_a, '2026-02-02'), '');
      expect(grid.cellText(_a, '2026-02-10'), '1');
      expect(changes.rows, hasLength(2));
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
    });

    testWidgets('Enter on a cell with details opens all its fields; Ins adds '
        'a row of the cell; «Готово» writes them', (tester) async {
      final (grid, changes) = await _pump(
        tester,
        table: _grades,
        rows: _gradeRows,
      );
      await grid.selectCell(_b, '2026-02-05');
      await grid.pressInGrid(LogicalKeyboardKey.enter);
      final dialog = grid.cellDialog;
      expect(dialog.title, 'ТОВ «Берег»: 05.02.2026, чт');
      expect(dialog.field(0, 'grade').text, 'Добре');
      expect(dialog.field(0, 'note').isReadOnly, isTrue);
      await dialog.addButton.tap();
      await dialog.field(1, 'grade').choose('Погано');
      await dialog.field(1, 'amount').enterText('12');
      await dialog.okButton.tap();
      expect(grid.cellText(_b, '2026-02-05'), 'Добре / Погано 12');
      expect(changes.rows!.last['amount'], '12');
    });

    testWidgets('Enter on a cell of one value edits it', (tester) async {
      final (grid, _) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-02');
      await grid.pressInGrid(LogicalKeyboardKey.enter);
      expect(grid.isEditing, isTrue);
      expect(grid.cellInput.text, '5');
    });
  });

  group('keys', () {
    testWidgets('arrows, Home / End, Tab across rows, Ctrl+End', (
      tester,
    ) async {
      final (grid, _) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-02');
      expect(grid.cursor, (0, 1));
      await grid.pressInGrid(LogicalKeyboardKey.arrowRight);
      expect(grid.cursor, (0, 2));
      await grid.pressInGrid(LogicalKeyboardKey.arrowDown);
      expect(grid.cursor, (1, 2));
      await grid.pressInGrid(LogicalKeyboardKey.home);
      expect(grid.cursor, (1, 0));
      await grid.pressInGrid(LogicalKeyboardKey.end);
      expect(grid.cursor, (1, 27));
      await grid.pressInGrid(LogicalKeyboardKey.arrowUp);
      await grid.pressInGrid(LogicalKeyboardKey.tab);
      expect(grid.cursor, (1, 0));
      await grid.keys.ctrl(LogicalKeyboardKey.home);
      expect(grid.cursor, (0, 0));
    });

    testWidgets('no typed digit is lost: keys within one frame', (
      tester,
    ) async {
      final (grid, changes) = await _pump(tester);
      await grid.selectCell(_b, '2026-02-03');
      await grid.keys.typeKeys('12', settle: false);
      await grid.keys.send(LogicalKeyboardKey.enter);
      await grid.settle();
      expect(grid.cellText(_b, '2026-02-03'), '12');
      expect(changes.rows!.last['qty'], '12');
    });

    testWidgets('Ins picks the value of rowsBy and adds a row', (tester) async {
      final (grid, _) = await _pump(tester, rpc: standardRpc());
      await grid.pressInGrid(LogicalKeyboardKey.insert);
      final picker = grid.screen.first(PickerDialogHarness.kind);
      await picker.chooseText('ТОВ «Альфа»');
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»', 'ТОВ «Альфа»']);
      expect(grid.currentCell, (alphaId, '2026-02-01'));
      await grid.typeCell('4');
      expect(grid.cellText(alphaId, '2026-02-01'), '4');
      await grid.keys.insertRowByPair();
      expect(grid.screen.first(PickerDialogHarness.kind), isShown);
    });

    testWidgets('a click on the header of the rows sorts them', (tester) async {
      final (grid, _) = await _pump(tester, rows: [..._deliveryRows.reversed]);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
      await grid.sortRows();
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
      await grid.sortRows();
      expect(grid.rowLabels, ['ТОВ «Берег»', 'ТОВ «Акорд»']);
    });
  });

  group('read-only and the state of the server', () {
    testWidgets('a read-only grid moves but does not change', (tester) async {
      final (grid, changes) = await _pump(tester, readOnly: true);
      await grid.selectCell(_a, '2026-02-02');
      await grid.keys.typeKeys('9');
      expect(grid.isEditing, isFalse);
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      await grid.pressInGrid(LogicalKeyboardKey.arrowRight);
      expect(grid.cursor, (0, 2));
      expect(changes.rows, isNull);
      expect(grid.cellText(_a, '2026-02-02'), '5');
    });

    testWidgets('a cell the server hides shows blank, one it locks is '
        'not edited', (tester) async {
      final states = FieldStates.fromJson({
        'deliveries/0/qty': {'visible': false},
        'deliveries/1/qty': {'readOnly': true},
      });
      final (grid, changes) = await _pump(tester, states: states);
      expect(grid.cellText(_a, '2026-02-02'), '');
      expect(grid.cellText(_b, '2026-02-02'), '2,5');
      await grid.selectCell(_b, '2026-02-02');
      await grid.keys.typeKeys('1');
      expect(grid.isEditing, isFalse);
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(changes.rows, isNull);
    });
  });

  group('the figures of the server', () {
    Future<(MatrixGridHarness, _Changes)> pumpMarks(
      WidgetTester tester, {
      List<DocRow>? rows,
      FakeRpc? rpc,
    }) => _pump(
      tester,
      table: _marks,
      rows: rows ?? _markRows,
      info: _markInfo,
      rpc: rpc ?? _marksRpc(),
    );

    testWidgets('the rows are those of the server, also one without marks; '
        '«Таб. №» beside the name, the totals of the row after the days, '
        'the norm of a day under the rows', (tester) async {
      final (grid, _) = await pumpMarks(tester);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
      expect(grid.headerTexts.take(3), ['№', 'Контрагент', 'Таб. №']);
      expect(grid.headerTexts.skip(grid.headerTexts.length - 3), [
        'Днів',
        'Годин',
        'Неявки',
      ]);
      final acord = grid.rowTexts(_a);
      expect(acord.take(3), ['1', 'ТОВ «Акорд»', '0007']);
      expect(acord.skip(acord.length - 3), ['1', '8', 'В 1']);
      expect(grid.rowTexts(_b).take(3), ['2', 'ТОВ «Берег»', '0012']);
      // No sums of a value that is no number: the norm of each day.
      final norm = grid.footerLine('Норма годин');
      expect(norm.first, 'Норма годин');
      expect(norm.sublist(1, 8), ['0', '8', '8', '8', '8', '8', '0']);
    });

    testWidgets('a narrow window keeps a week of days in sight: the totals '
        'scroll after the days instead of standing on the right', (
      tester,
    ) async {
      final (wide, _) = await pumpMarks(tester);
      expect(wide.totalsScroll, isFalse);
      expect(wide.columnsInSight, greaterThanOrEqualTo(7));

      final (narrow, _) = await _pump(
        tester,
        table: _marks,
        rows: _markRows,
        info: _markInfo,
        rpc: _marksRpc(),
        window: const Size(800, 700),
      );
      expect(narrow.totalsScroll, isTrue);
      expect(narrow.columnsInSight, greaterThanOrEqualTo(7));
      // The totals are still there, after the days.
      expect(narrow.headerTexts.skip(narrow.headerTexts.length - 3), [
        'Днів',
        'Годин',
        'Неявки',
      ]);
      // End moves the cursor to the last day, and the view scrolls to it.
      await narrow.selectCell(_a, '2026-02-02');
      await narrow.pressInGrid(LogicalKeyboardKey.end);
      expect(narrow.currentCell, (_a, '2026-02-28'));
    });

    testWidgets('a day off is shaded, the attributes of a day are its '
        'tooltip', (tester) async {
      final (grid, _) = await pumpMarks(tester);
      expect(grid.columnMuted('2026-02-07'), isTrue);
      expect(grid.columnMuted('2026-02-02'), isFalse);
      expect(grid.columnTooltip('2026-02-02'), '02.02.2026, пн; Норма годин 8');
    });

    testWidgets('a mark changed by hand is bold, an absence has its tone', (
      tester,
    ) async {
      final (grid, _) = await pumpMarks(tester);
      final context = grid.cell(_a, '2026-02-03').element;
      final info = Theme.of(context).colorScheme.toneColor(StatusTone.info);
      final absence = grid.cellStyle(_a, '2026-02-03')!;
      expect(absence.fontWeight, DsFontWeight.strong);
      expect(absence.color, info);
      final work = grid.cellStyle(_a, '2026-02-02')!;
      expect(work.fontWeight, isNot(DsFontWeight.strong));
      expect(work.color, isNot(info));
    });

    testWidgets('a click on a total sorts the rows by it', (tester) async {
      final (grid, _) = await pumpMarks(tester);
      await grid.sortBy(1); // «Днів»: the first total after «Таб. №»
      expect(grid.rowLabels, ['ТОВ «Берег»', 'ТОВ «Акорд»']);
      await grid.sortBy(1);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
    });

    testWidgets('a number typed where the value is a code goes to the hours '
        '(the server decides the code); a code typed alone has no hours (the '
        'server decides them); «Р8 РН2» and the Latin layout are read', (
      tester,
    ) async {
      final (grid, changes) = await pumpMarks(tester);
      DocRow? at(String day) => changes.rows!
          .where((r) => r['counterparty'] == _b && r['day'] == day)
          .firstOrNull;

      await grid.selectCell(_b, '2026-02-02');
      await grid.typeCell('8');
      expect(at('2026-02-02')!['hours'], '8');
      expect(at('2026-02-02')!.containsKey('code'), isFalse);

      await grid.selectCell(_b, '2026-02-04');
      await grid.typeCell('ny'); // «тн» with the Latin layout
      expect(at('2026-02-04')!['code'], 'ТН');
      expect(at('2026-02-04')!.containsKey('hours'), isFalse);

      await grid.selectCell(_b, '2026-02-05');
      await grid.typeCell('Р8 РН2');
      final cell = [
        for (final r in changes.rows!)
          if (r['counterparty'] == _b && r['day'] == '2026-02-05')
            (r['code'], r['hours']),
      ];
      expect(cell, [('Р', '8'), ('РН', '2')]);
    });

    testWidgets('what is typed is marked «changed by hand» (emphasis): the '
        'server keeps it through «Заповнити», also on a day off the fill '
        'gives nothing', (tester) async {
      final (grid, changes) = await pumpMarks(tester);
      List<Object?> flags(String day) => [
        for (final r in changes.rows!)
          if (r['counterparty'] == _b && r['day'] == day) r['manual'],
      ];
      // A sick leave over a weekend: a range, typed once.
      await grid.selectCell(_b, '2026-02-06');
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      await grid.typeCell('ТН');
      for (final d in ['06', '07', '08']) {
        expect(flags('2026-02-$d'), [true], reason: 'day $d');
      }
      await grid.selectCell(_b, '2026-02-10');
      await grid.typeCell('8');
      expect(flags('2026-02-10'), [true]);
      // A mark from the fill typed again unchanged now counts as the
      // accountant's.
      await grid.selectCell(_a, '2026-02-02');
      await grid.typeCell('Р 8');
      expect(
        [
          for (final r in changes.rows!)
            if (r['counterparty'] == _a && r['day'] == '2026-02-02')
              r['manual'],
        ],
        [true],
      );
      // Delete is a manual change too: one empty row carries the flag, so
      // «Заповнити» leaves the day empty.
      await grid.selectCell(_b, '2026-02-10');
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(flags('2026-02-10'), [true]);
      expect(grid.cellText(_b, '2026-02-10'), '');
      final cleared = changes.rows!.singleWhere(
        (r) => r['counterparty'] == _b && r['day'] == '2026-02-10',
      );
      expect(cleared, isNot(contains('code')));
      expect(cleared, isNot(contains('hours')));
      // An empty day stays as it is: Delete on it changes nothing.
      final before = changes.rows;
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(identical(changes.rows, before), isTrue);
    });

    testWidgets('the codes that fit what is typed stand beside the editor', (
      tester,
    ) async {
      final (grid, _) = await pumpMarks(tester);
      await grid.selectCell(_b, '2026-02-02');
      await grid.startTyping('р');
      expect(grid.suggestions, 'Р — Робота, РН — Робота вночі');
      await grid.cellInput.enterText('Р 8 / h');
      await tester.pump();
      expect(grid.suggestions, 'Р — Робота, РН — Робота вночі');
      await grid.cellInput.enterText('8');
      await tester.pump();
      expect(grid.suggestions, '');
    });

    testWidgets('F9 copies the cells of the row to the row picked', (
      tester,
    ) async {
      final (grid, changes) = await pumpMarks(tester);
      await grid.selectCell(_a, '2026-02-02');
      await grid.pressInGrid(LogicalKeyboardKey.f9);
      final picker = grid.screen.first(PickerDialogHarness.kind);
      await picker.chooseText('ТОВ «Альфа»');
      final copied = [
        for (final r in changes.rows!)
          if (r['counterparty'] == alphaId) (r['day'], r['code'], r['hours']),
      ];
      expect(copied, [('2026-02-02', 'Р', '8'), ('2026-02-03', 'В', null)]);
      // Every copied mark counts as the accountant's, whatever its source was
      // (a mark from the fill gets the flag too).
      expect(
        [
          for (final r in changes.rows!)
            if (r['counterparty'] == alphaId) r['manual'],
        ],
        [true, true],
      );
      expect(grid.currentCell.$1, alphaId);
      expect(grid.cellText(alphaId, '2026-02-03'), 'В');
    });

    testWidgets('Del on the row of an employee: Shift+Space selects it, a '
        'question with «Скасувати» first, then its days and its row of '
        '«Працівники» go in one change', (tester) async {
      final (grid, changes) = await _pump(
        tester,
        table: _marks,
        rows: _markRows,
        info: _markInfo,
        rpc: _marksRpc(),
        listedTable: _people,
        listedRows: _peopleRows,
      );
      await grid.selectCell(_a, '2026-02-02');
      await grid.selectCurrentRow();
      expect(grid.cellInRange(_a, '2026-02-02'), isTrue);
      expect(grid.cellInRange(_a, '2026-02-20'), isTrue);
      expect(grid.cellInRange(_b, '2026-02-02'), isFalse);
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      final question = grid.removeRowsQuestion;
      expect(question.title, 'Видалити рядок');
      expect(
        question.message,
        'Буде видалено всі відмітки рядка «ТОВ «Акорд»» і його рядок '
        'таблиці «Працівники».',
      );
      expect(question.isDestructive, isTrue);
      // Enter refuses: «Скасувати» has the focus
      await grid.keys.press(LogicalKeyboardKey.enter);
      expect(changes.removals, 0);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
      expect(grid.cellText(_a, '2026-02-02'), 'Р 8');

      await grid.selectCurrentRow();
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      await grid.removeRowsQuestion.confirmButton.tap();
      expect(changes.removals, 1);
      expect(changes.rows, isEmpty);
      expect(changes.listedRows, [_peopleRows[1]]);
      // The row is gone before the server responds (its figures still list it);
      // the cursor stays in the grid, on the remaining row.
      expect(grid.rowLabels, ['ТОВ «Берег»']);
      expect(grid.currentCell.$1, _b);
    });

    testWidgets('Del on a cell with a row of «Працівники» still clears the '
        'cell only', (tester) async {
      final (grid, changes) = await _pump(
        tester,
        table: _marks,
        rows: _markRows,
        info: _markInfo,
        rpc: _marksRpc(),
        listedTable: _people,
        listedRows: _peopleRows,
      );
      await grid.selectCell(_a, '2026-02-02');
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(grid.removeRowsQuestion.exists, isFalse);
      expect(grid.cellText(_a, '2026-02-02'), '');
      expect(changes.removals, 0);
      expect(grid.rowLabels, ['ТОВ «Акорд»', 'ТОВ «Берег»']);
    });

    // Another month: a range that kept its place would send a value typed next
    // to every day there.
    testWidgets('other columns at the positions of the range: the range is '
        'gone, a typed value goes to one cell', (tester) async {
      final (grid, _) = await _pump(tester);
      await grid.selectCell(_a, '2026-02-03');
      await grid.keys.shift(LogicalKeyboardKey.arrowDown);
      expect(grid.cellInRange(_b, '2026-02-03'), isTrue);
      await _pump(tester, values: const {'month': '2026-03'});
      expect(grid.columnValues.first, '2026-03-01');
      expect(grid.cellInRange(_a, '2026-03-03'), isFalse);
      expect(grid.cellInRange(_b, '2026-03-03'), isFalse);
      await grid.typeCell('4');
      expect(grid.cellText(_a, '2026-03-03'), '4');
      expect(grid.cellText(_b, '2026-03-03'), '');
    });

    testWidgets('a value typed with a range selected goes to each of its '
        'cells; Delete clears the range', (tester) async {
      final (grid, changes) = await pumpMarks(tester);
      await grid.selectCell(_b, '2026-02-09');
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      await grid.typeCell('В');
      for (final d in ['09', '10', '11']) {
        expect(grid.cellText(_b, '2026-02-$d'), 'В', reason: 'typed $d');
      }
      expect(grid.cellText(_b, '2026-02-12'), '');
      await grid.selectCell(_b, '2026-02-10');
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      await grid.pressInGrid(LogicalKeyboardKey.delete);
      expect(grid.cellText(_b, '2026-02-09'), 'В', reason: 'kept 09');
      expect(grid.cellText(_b, '2026-02-10'), '');
      expect(grid.cellText(_b, '2026-02-11'), '');
      // Each cleared day keeps an empty row «changed by hand».
      expect(
        [
          for (final r in changes.rows!)
            if (r['counterparty'] == _b) (r['day'], r['code'], r['manual']),
        ],
        [
          ('2026-02-09', 'В', true),
          ('2026-02-10', null, true),
          ('2026-02-11', null, true),
        ],
      );
    });
  });

  group('the web: a character the browser has not typed into the editor '
      'yet (live check: «тн» after Shift+→ kept «т»)', () {
    setUp(() {
      // The browser's text input is not the editor's yet.
      refKeepsTypedKeys = true;
      final hasFocus = browserTextFieldHasFocus;
      browserTextFieldHasFocus = () => false;
      addTearDown(() {
        refKeepsTypedKeys = kIsWeb;
        browserTextFieldHasFocus = hasFocus;
      });
    });

    testWidgets('the second letter typed at once after a range is in the '
        'editor, and both go to every cell of the range', (tester) async {
      final (grid, _) = await _pump(
        tester,
        table: _marks,
        rows: _markRows,
        info: _markInfo,
        rpc: _marksRpc(),
      );
      await grid.selectCell(_b, '2026-02-09');
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      // The first letter opens the editor; the second reaches it in the next
      // frame, as a key without the browser's text.
      await grid.keys.typeKeys('т', settle: false);
      await tester.pump();
      await grid.keys.typeKeys('н', settle: false);
      await tester.pump();
      expect(grid.cellInput.text, 'тн');
      await grid.keys.press(LogicalKeyboardKey.enter);
      expect(grid.cellText(_b, '2026-02-09'), 'ТН');
      expect(grid.cellText(_b, '2026-02-10'), 'ТН');
    });
  });

  group('errors of a failed save', () {
    testWidgets('an error of a row stands on its cell: marked as a cell of '
        'a table part, the message in the tooltip and, under the cursor, '
        'in the line above the grid', (tester) async {
      final (grid, _) = await _pump(
        tester,
        errors: ValidationErrors([
          _error('Забагато', ['deliveries', 1, 'qty']),
          // The error on the whole row and the error on a dimension field
          // belong to the same cell.
          _error('Рядок не з того складу', ['deliveries', 2]),
          _error('Контрагент закритий', ['deliveries', 2, 'counterparty']),
          // another table part
          _error('Чуже', ['other', 0, 'qty']),
        ]),
      );
      expect(grid.cellMarked(_b, '2026-02-02'), isTrue);
      expect(grid.cellError(_b, '2026-02-02'), 'Забагато');
      expect(
        grid.cellError(_a, '2026-02-10'),
        'Рядок не з того складу\nКонтрагент закритий',
      );
      expect(grid.cellMarked(_a, '2026-02-02'), isFalse);
      expect(grid.cellError(_a, '2026-02-02'), isNull);
      expect(grid.cellText(_b, '2026-02-02'), '2,5');

      expect(grid.errorLine, isNull);
      await grid.selectCell(_b, '2026-02-02');
      expect(grid.errorLine, 'Забагато');
      await grid.pressInGrid(LogicalKeyboardKey.arrowUp);
      expect(grid.errorLine, isNull);
    });

    testWidgets('focusCell takes the cursor and the focus to the cell of a '
        'row of the table part', (tester) async {
      final (grid, _) = await _pump(
        tester,
        errors: ValidationErrors([
          _error('Забагато', ['deliveries', 2, 'qty']),
        ]),
        autofocus: false,
      );
      expect(grid.hasFocus, isFalse);

      await grid.focusCell(2, 'qty');
      expect(grid.currentCell, (_a, '2026-02-10'));
      expect(grid.hasFocus, isTrue);
      expect(grid.errorLine, 'Забагато');

      // Focusing a field of the row does not move the cursor off the cell of
      // that row.
      await grid.focusCell(1, 'counterparty');
      expect(grid.currentCell, (_b, '2026-02-02'));
    });

    testWidgets('a row no cell shows: the cursor stays, the grid takes the '
        'focus', (tester) async {
      final rows = [
        ..._deliveryRows,
        {'counterparty': _b, r'counterparty$': 'ТОВ «Берег»', 'qty': '3'},
      ];
      final (grid, _) = await _pump(tester, rows: rows);
      await grid.selectCell(_b, '2026-02-02');
      await grid.focusCell(3, 'qty');
      expect(grid.currentCell, (_b, '2026-02-02'));
      expect(grid.hasFocus, isTrue);
    });

    testWidgets('the dialog of a cell puts an error under its field', (
      tester,
    ) async {
      final (grid, _) = await _pump(
        tester,
        table: _grades,
        rows: _gradeRows,
        errors: ValidationErrors([
          _error('Сума завелика', ['grades', 1, 'amount']),
          // A field the dialog does not show: under the value of its row.
          _error('Невідоме джерело', ['grades', 0, 'origin']),
        ]),
      );
      expect(
        grid.cellError(_a, '2026-02-03'),
        'Сума завелика\nНевідоме джерело',
      );
      await grid.selectCell(_a, '2026-02-03');
      await grid.pressInGrid(LogicalKeyboardKey.enter);
      final dialog = grid.cellDialog;
      expect(dialog.fieldError(1, 'amount'), 'Сума завелика');
      expect(dialog.fieldError(1, 'grade'), isNull);
      expect(dialog.fieldError(0, 'grade'), 'Невідоме джерело');
      expect(dialog.fieldError(0, 'amount'), isNull);
    });
  });

  group('MatrixGrid.unshown', () {
    test('the errors of rows no cell shows: without a column, outside the '
        'month, past the rows', () {
      final rows = [
        ..._deliveryRows,
        {'counterparty': _a, 'qty': '1'},
        {'counterparty': _a, 'day': '2026-03-01', 'qty': '1'},
      ];
      final shown = _error('У клітинці', ['deliveries', 0, 'qty']);
      final noColumn = _error('Без дня', ['deliveries', 3, 'qty']);
      final outside = _error('Не той місяць', ['deliveries', 4]);
      final past = _error('Немає рядка', ['deliveries', 9, 'qty']);
      final header = _error('Шапка', ['month']);
      final errors = ValidationErrors([shown, noColumn, outside, past, header]);
      expect(
        MatrixGrid.unshown(
          _deliveries,
          rows,
          errors,
          values: const {'month': '2026-02'},
        ),
        [noColumn, outside, past],
      );
      expect(
        MatrixGrid.unshown(_deliveries, rows, ValidationErrors.none),
        isEmpty,
      );
    });
  });

  group('copying as in a spreadsheet', () {
    testWidgets('Ctrl+C copies the cell under the cursor with a decimal '
        'comma; Shift+arrows select a range of the days', (tester) async {
      final clipboard = CopiedText(tester);
      final (grid, _) = await _pump(tester);
      await grid.cell(_b, '2026-02-02').click();
      await grid.keys.copyCells();
      expect(clipboard.last, '2,5');
      await grid.keys.shift(LogicalKeyboardKey.arrowUp);
      await grid.keys.shift(LogicalKeyboardKey.arrowRight);
      expect(grid.cellInRange(_a, '2026-02-03'), isTrue);
      expect(grid.cellInRange(_a, '2026-02-04'), isFalse);
      await grid.keys.copyWithHeaders();
      expect(clipboard.cells, [
        ['2', '3'],
        ['5', ''],
        ['2,5', ''],
      ]);
      // A move without Shift drops the range.
      await grid.keys.arrowLeft();
      expect(grid.cellInRange(_a, '2026-02-03'), isFalse);
    });

    testWidgets('a click of «№» selects the row whole: its name, every day '
        'and the total', (tester) async {
      final clipboard = CopiedText(tester);
      final (grid, _) = await _pump(
        tester,
        table: _deliveriesTotalled,
        info: _deliveryInfo,
      );
      await grid.rowNumber(_a).click();
      expect(grid.cellInRange(_a, '2026-02-28'), isTrue);
      expect(grid.cellInRange(_b, '2026-02-02'), isFalse);
      await grid.keys.copyCells();
      final row = clipboard.cells.single;
      expect(row.first, 'ТОВ «Акорд»');
      expect(row[2], '5'); // 2 February
      expect(row[10], '1'); // 10 February
      expect(row.last, '6'); // «Разом»
      expect(row.length, 1 + 28 + 1);
      // Shift+click on «№» selects the rows from the anchor.
      await grid.rowNumber(_b).shiftClick();
      await grid.keys.copyCells();
      expect(
        [for (final r in clipboard.cells) r.first],
        ['ТОВ «Акорд»', 'ТОВ «Берег»'],
      );
    });

    testWidgets('the right button: the menu of the cell at the press', (
      tester,
    ) async {
      final (grid, _) = await _pump(tester);
      final menu = MenuHarness(tester);
      late bool atPress;
      await grid
          .cell(_b, '2026-02-02')
          .rightPress(() async => atPress = menu.isOpen);
      expect(atPress, isTrue);
      expect(menu.isOpen, isTrue);
    });

    testWidgets('Ctrl+A and the menu of the right button', (tester) async {
      final clipboard = CopiedText(tester);
      final (grid, _) = await _pump(tester);
      await grid.cell(_a, '2026-02-10').click();
      await grid.keys.selectAll();
      expect(grid.cellInRange(_b, '2026-02-28'), isTrue);
      await grid.cell(_b, '2026-02-02').rightClick();
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер Ctrl+C', // the keys under the label
        'Копіювати з заголовками Ctrl+Shift+C',
        'Копіювати рядок',
        'Копіювати таблицю Ctrl+A, Ctrl+Shift+C',
      ]);
      await menu.choose(const Key(TableCopyIds.copyWithHeaders));
      expect(clipboard.cells.first.first, 'Контрагент');
      expect(clipboard.cells.length, 3);
    });

    testWidgets('«Копіювати таблицю»: the headers, every row whole and the '
        'line «Разом»; a long press of a finger opens the menu', (
      tester,
    ) async {
      final clipboard = CopiedText(tester);
      final (grid, _) = await _pump(
        tester,
        table: _deliveriesTotalled,
        info: _deliveryInfo,
        inputMode: true,
      );
      await grid.cell(_a, '2026-02-10').click();
      await grid.cell(_b, '2026-02-02').rightClick();
      await MenuHarness(tester).choose(const Key(TableCopyIds.copyTable));
      final lines = clipboard.cells;
      expect(lines.length, 4);
      expect(lines.first.first, 'Контрагент');
      expect(lines[1].first, 'ТОВ «Акорд»');
      expect(lines[2].first, 'ТОВ «Берег»');
      expect(lines.last.first, 'Разом');
      expect(lines.last[2], '7,5'); // the server's figure of 2 February
      expect(lines.last.length, lines.first.length);
      expect(ScreenHarness(tester).snack.message, 'Скопійовано 2 рядки');

      await grid.cell(_a, '2026-02-03').touchAndHold();
      final menu = MenuHarness(tester);
      expect(menu.labels, [
        'Копіювати в буфер',
        'Копіювати з заголовками',
        'Копіювати рядок',
        'Копіювати таблицю',
      ]);
      await menu.choose(const Key(TableCopyIds.copyRow));
      expect(clipboard.cells.single.first, 'ТОВ «Акорд»');
    });

    testWidgets('the mouse held long on a cell is a click: it selects, no '
        'menu, no editor', (tester) async {
      final (grid, _) = await _pump(tester, inputMode: true);
      await grid.cell(_b, '2026-02-03').clickAndHold();
      expect(MenuHarness(tester).isOpen, isFalse);
      expect(grid.currentCell, (_b, '2026-02-03'));
      expect(grid.isEditing, isFalse);
    });
  });
}
