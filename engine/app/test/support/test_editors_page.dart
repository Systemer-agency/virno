// A test page with one field for every kind of metadata editor (`FieldEditor`:
// text, multi-line text, number, date, period, check box, list, reference): the
// rows of the keyboard matrix of a module's panel
// (shell_dock_area/dock_keyboard_matrix_test.dart). The cells of a table part
// belong to a document's own form; the page also has a table part shown as a
// matrix (`MatrixGrid`, [testMatrixCounterparty] × the days of February 2026).
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/document.dart' show DocRow;
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/matrix_grid/matrix_grid.dart';

/// The address of the page.
const testEditorsLocation = '/test-editors';

/// The fields of the page, by editor kind.
const testEditorFields = <FieldMeta>[
  FieldMeta(name: 'note', label: 'Примітка', kind: FieldKind.string),
  FieldMeta(name: 'memo', label: 'Опис', kind: FieldKind.text),
  FieldMeta(name: 'sum', label: 'Сума', kind: FieldKind.amount),
  FieldMeta(name: 'day', label: 'Дата', kind: FieldKind.date),
  FieldMeta(name: 'month', label: 'Місяць', kind: FieldKind.period),
  FieldMeta(name: 'flag', label: 'Позначка', kind: FieldKind.bool_),
  FieldMeta(
    name: 'mode',
    label: 'Режим',
    kind: FieldKind.enum_,
    enumValues: [
      EnumValue(value: 'ONE', label: 'Перший'),
      EnumValue(value: 'TWO', label: 'Другий'),
    ],
  ),
  FieldMeta(
    name: 'accounts',
    label: 'Рахунки',
    kind: FieldKind.account,
    multiple: true,
  ),
  FieldMeta(
    name: 'party',
    label: 'Контрагент',
    kind: FieldKind.ref,
    refType: 'counterparty',
  ),
];

/// The page's values as typed (a test reads them).
final testEditorValues = <String, Object?>{};

/// The matrix row: deliveries of this counterparty by day.
const testMatrixCounterparty = 'cp-a';

final _deliveries = TableMeta.fromJson({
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
  },
});

/// The rows the matrix starts with.
const testMatrixInitialRows = <DocRow>[
  {
    'counterparty': testMatrixCounterparty,
    r'counterparty$': 'ТОВ «Акорд»',
    'day': '2026-02-02',
    'qty': '5.000',
  },
];

/// The matrix rows as the grid last returned them.
List<DocRow> testMatrixRows = testMatrixInitialRows;

/// The module of the page (a test adds «Тестова панель» beside it).
final testEditorsModule = ClientModule(
  'test_editors',
  label: 'Тестові поля',
  routes: [GoRoute(path: testEditorsLocation, builder: _page)],
);

Widget _page(BuildContext context, GoRouterState state) =>
    const _TestEditorsPage();

class _TestEditorsPage extends StatefulWidget {
  const _TestEditorsPage();

  @override
  State<_TestEditorsPage> createState() => _TestEditorsPageState();
}

class _TestEditorsPageState extends State<_TestEditorsPage> {
  @override
  Widget build(BuildContext context) => Material(
    child: ListView(
      padding: const EdgeInsets.all(16),
      children: [
        for (final meta in testEditorFields)
          Padding(
            padding: const EdgeInsets.only(bottom: 8),
            child: FieldEditor(
              meta: meta,
              value: testEditorValues[meta.name],
              onChanged: (value, repr, {required commit}) =>
                  setState(() => testEditorValues[meta.name] = value),
            ),
          ),
        SizedBox(
          height: 240,
          child: MatrixGrid(
            table: _deliveries,
            rows: testMatrixRows,
            values: const {'month': '2026-02'},
            onChanged: (rows) => setState(() => testMatrixRows = rows),
          ),
        ),
      ],
    ),
  );
}
