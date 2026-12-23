// Tests the document form as a composition of the core's parts (ui-builders):
// the number is a field of the model, table parts are shown by their shape (a
// matrix, rows; one without tabs), Ctrl+Enter works for a type that is not
// posted, and a new document nobody typed into closes without a question.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _employee = '0192f000-0000-7000-8000-0000000000f1';

/// A type whose table part the model describes as a matrix (the shift roster:
/// employees × days, with a shift in each cell).
JsonMap _matrixMeta(String code) => {
  'code': code,
  'label': 'Графік змінності',
  'labelPlural': 'Графіки змінності',
  'module': 'hr',
  'fields': <JsonMap>[],
  'tables': [
    {
      'name': 'cells',
      'label': 'Зміни',
      'shape': {
        'kind': 'MATRIX',
        'rowsBy': 'employee',
        'colsBy': 'day',
        'value': 'shift',
      },
      'fields': [
        {
          'name': 'employee',
          'label': 'Працівник',
          'kind': 'REF',
          'refType': 'employee',
        },
        {'name': 'day', 'label': 'День', 'kind': 'INT'},
        {'name': 'shift', 'label': 'Зміна', 'kind': 'STRING'},
      ],
    },
  ],
  'basedOn': <String>[],
  'postable': true,
};

JsonMap _matrixDoc(String type) => {
  ...invoiceJson(),
  'type': type,
  'header': <String, Object?>{},
  'tables': {
    'cells': [
      {
        'employee': _employee,
        r'employee$': 'Коваль А.',
        'day': 1,
        'shift': 'Д',
      },
      {
        'employee': _employee,
        r'employee$': 'Коваль А.',
        'day': 2,
        'shift': 'Н',
      },
    ],
  },
};

FakeRpc _matrixRpc(String code) => standardRpc()
  ..onValue('meta.documentTypes', [..._withOne(_matrixMeta(code))])
  ..onValue('doc.get', _matrixDoc(code))
  ..on('doc.recalculate', (p) => asJsonMap(p['doc']));

List<JsonMap> _withOne(JsonMap meta) => [...documentTypes, meta];

/// A server whose invoice has one table part, with [postable] as given.
FakeRpc _oneTableRpc({bool postable = true}) {
  final meta = deepCopyMap(salesInvoiceMeta)
    ..['postable'] = postable
    ..['tables'] = [asJsonList(salesInvoiceMeta['tables']).first];
  return standardRpc()
    ..onValue('meta.documentTypes', [meta, ...documentTypes.skip(1)])
    ..onValue('doc.get', invoiceJson())
    ..on('doc.save', (p) => {...asJsonMap(p['doc']), 'version': 4});
}

void main() {
  testWidgets('a table part of the shape MATRIX is a matrix in the form', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _matrixRpc('hr.shift_roster'),
      location: '/documents/$invoiceId',
    );
    final form = app.documentForm;
    final matrix = form.first(MatrixGridHarness.kind);
    expect(matrix, isShown);
    expect(matrix.rowLabels, ['Коваль А.']);
    expect(matrix.cellText(_employee, '1'), 'Д');
    expect(form.first(TableSectionGridHarness.kind), isNotShown);
    // One table part: its name and the number of its rows, no tabs.
    expect(form.tableTab('cells').text, 'Зміни (2)');
    expect(form.tableTabs, isNotShown);
  });

  testWidgets('the figures of the server around a matrix come with the '
      'document and with each recalculation, and are never sent back', (
    tester,
  ) async {
    const other = '0192f000-0000-7000-8000-0000000000f2';
    JsonMap info(int days) => {
      'cells': {
        'rowInfo': [
          {'employee': _employee, r'employee$': 'Коваль А.', 'days': days},
          // In the document without shifts: still a row of the grid.
          {'employee': other, r'employee$': 'Бондар О.', 'days': 0},
        ],
        'colInfo': <JsonMap>[],
      },
    };
    final meta = deepCopyMap(_matrixMeta('hr.shift_roster'));
    final shape = asJsonMap(
      asJsonMap(asJsonList(meta['tables']).first)['shape'],
    );
    shape['rowTotals'] = [
      {'name': 'days', 'label': 'Днів', 'kind': 'INT'},
    ];
    final rpc = standardRpc()
      ..onValue('meta.documentTypes', _withOne(meta))
      ..onValue('doc.get', {
        ..._matrixDoc('hr.shift_roster'),
        'matrixInfo': info(2),
      })
      ..on('doc.recalculate', (p) {
        final doc = asJsonMap(p['doc']);
        final cells = asJsonList(asJsonMap(doc['tables'])['cells']);
        return {...doc, 'matrixInfo': info(cells.length)};
      });
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final matrix = app.documentForm.first(MatrixGridHarness.kind);
    expect(matrix.rowLabels, ['Коваль А.', 'Бондар О.']);
    expect(matrix.rowTexts(_employee).last, '2');

    await matrix.selectCell(other, '1');
    await matrix.typeCell('Д');
    expect(
      rpc.lastParams('doc.recalculate')['doc'],
      isNot(contains('matrixInfo')),
    );
    expect(matrix.rowTexts(_employee).last, '3');
  });

  testWidgets('one table part has no tabs; several have them', (tester) async {
    var app = await pumpApp(
      tester,
      _oneTableRpc(),
      location: '/documents/$invoiceId',
    );
    expect(app.documentForm.tableTab('goods').text, 'Товари (1)');
    expect(app.documentForm.tableTabs, isNotShown);

    app = await pumpApp(
      tester,
      standardRpc()..onValue('doc.get', invoiceJson()),
      location: '/documents/$invoiceId',
    );
    expect(app.documentForm.tableTabs, isShown);
  });

  testWidgets('Ctrl+Enter of a type that is not posted saves and closes', (
    tester,
  ) async {
    final rpc = _oneTableRpc(postable: false);
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    expect(form.postButton, isNotShown);
    await form.post();
    expect(rpc.count('doc.save'), 1);
    expect(rpc.lastParams('doc.save')['post'], isFalse);
    expect(app.documentForm, isNotShown);
  });

  testWidgets('«Номер» is typed like any field and goes to the server', (
    tester,
  ) async {
    final rpc = _oneTableRpc();
    final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
    final form = app.documentForm;
    expect(form.number.text, 'РН-000012');
    await form.number.enterText('РН-000100');
    await form.save();
    final sent = asJsonMap(rpc.lastParams('doc.save')['doc']);
    expect(sent['number'], 'РН-000100');
  });

  testWidgets('a new document nobody typed into closes without a question', (
    tester,
  ) async {
    final rpc = standardRpc()..onValue('doc.new', invoiceJson(id: null));
    final app = await pumpApp(
      tester,
      rpc,
      location: '/documents/new/trade.sales_invoice',
    );
    final form = app.documentForm;
    expect(form.isDirty, isFalse);
    await form.close();
    expect(form.leaveDialog, isNotShown);
    expect(app.documentForm, isNotShown);
  });
}
