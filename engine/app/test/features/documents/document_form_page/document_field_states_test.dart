// The document form gets the state of its fields from the server (`fieldStates`
// of `doc.get` / `doc.recalculate`): a hidden field is not shown, a required
// one is marked, a read-only one is locked with its reason, and an enum offers
// the server's options. A tabular section and its cells follow the states of
// their paths (`goods`, `goods/0/price`).
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// The sales invoice with a field the form shows only for a tax payment and
/// one more column.
final _meta = <String, Object?>{
  ...salesInvoiceMeta,
  'fields': [
    ...asJsonList(salesInvoiceMeta['fields']),
    {
      'name': 'operation',
      'label': 'Операція',
      'kind': 'ENUM',
      'enumValues': [
        {'value': 'SALE', 'label': 'Продаж'},
        {'value': 'TAX_PAYMENT', 'label': 'Сплата податку'},
      ],
    },
    {
      'name': 'budgetCode',
      'label': 'Код бюджету',
      'kind': 'STRING',
      'visibleWhen': {
        'field': 'operation',
        'in': ['TAX_PAYMENT'],
      },
    },
  ],
};

FakeRpc _rpc({JsonMap fieldStates = const {}, JsonMap header = const {}}) {
  JsonMap doc() {
    final d = invoiceJson();
    return {
      ...d,
      'header': {...asJsonMap(d['header']), ...header},
      'fieldStates': fieldStates,
    };
  }

  return standardRpc()
    ..onValue('meta.documentTypes', [_meta])
    ..onValue('doc.get', doc())
    ..onValue('doc.movements.get', movementsJson);
}

Future<DocumentFormHarness> _open(WidgetTester tester, FakeRpc rpc) async {
  final app = await pumpApp(tester, rpc, location: '/documents/$invoiceId');
  return app.harness(DocumentFormHarness.kind);
}

void main() {
  testWidgets('a field the server hides is not shown', (tester) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'warehouse': {'visible': false},
        },
      ),
    );
    expect(form.field('warehouse').exists, isFalse);
    expect(form.field('counterparty').exists, isTrue);
  });

  testWidgets('the server is the last word over visibleWhen', (tester) async {
    // The field's condition holds, but the server still hides it.
    final form = await _open(
      tester,
      _rpc(
        header: {'operation': 'TAX_PAYMENT'},
        fieldStates: {
          'budgetCode': {'visible': false},
        },
      ),
    );
    expect(form.field('operation').text, 'Сплата податку');
    expect(form.field('budgetCode').exists, isFalse);
  });

  testWidgets('without a state the condition of the field decides', (
    tester,
  ) async {
    var form = await _open(tester, _rpc(header: {'operation': 'TAX_PAYMENT'}));
    expect(form.field('budgetCode').exists, isTrue);
    form = await _open(tester, _rpc(header: {'operation': 'SALE'}));
    expect(form.field('budgetCode').exists, isFalse);
  });

  testWidgets('a field the server requires is marked as required', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'warehouse': {'required': true},
        },
      ),
    );
    final warehouse = form.field('warehouse');
    expect((warehouse.label, warehouse.isRequired), ('Склад *', true));
    // The other fields keep their metadata.
    expect(form.field('vatMode').label, 'ПДВ');
    expect(form.field('counterparty').label, 'Контрагент *');
  });

  testWidgets('read-only with its reason, and the options of an enum', (
    tester,
  ) async {
    const hint = 'Постачальник — нерезидент';
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'vatMode': {'readOnly': true, 'hint': hint},
          'operation': {
            'options': ['SALE'],
          },
          'date': {'readOnly': true},
          'comment': {'readOnly': true},
        },
        header: {'operation': 'SALE'},
      ),
    );
    final vat = form.field('vatMode');
    expect((vat.isReadOnly, vat.helperText), (true, hint));
    // «—» clears a field that is not required; «Сплата податку» is not
    // offered to this document
    expect(form.field('operation').dropdown.options, ['—', 'Продаж']);
    expect(form.field('operation').helperText, isNull);
    // The standard fields of the document have states too.
    expect((form.date.isReadOnly, form.comment.isReadOnly), (true, true));
    expect(form.field('counterparty').isReadOnly, isFalse);
  });

  testWidgets('a table part the server locks takes no rows and no edits', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'goods': {'readOnly': true},
        },
      ),
    );
    final goods = form.table('goods');
    expect((goods.isReadOnly, goods.rowCount), (true, 1));
    await goods.select(0, 'Кількість');
    await goods.insertRow();
    expect(goods.rowCount, 1);
    await goods.edit();
    expect(goods.isEditing, isFalse);
    // The other tabular section of the same document stays editable.
    await form.showTable('services');
    expect(form.table('services').isReadOnly, isFalse);
  });

  testWidgets('cells: read-only, hidden and required by the row', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'goods/0/price': {'readOnly': true},
          'goods/0/vat': {'visible': false},
          'goods/0/qty': {'required': true},
        },
      ),
    );
    final goods = form.table('goods');
    expect(goods.isReadOnly, isFalse);
    // «Кількість» is required by the metadata, «Ціна» by nobody
    expect(goods.columns, [
      'Номенклатура *',
      'Кількість *',
      'Ціна',
      'Сума',
      'ПДВ',
    ]);
    // A cell the server locks does not open for editing.
    await goods.select(0, 'Ціна');
    await goods.edit();
    expect(goods.isEditing, isFalse);
    expect(goods.cell(0, 'Ціна').text, '600,0000');
    // A cell that the server hides shows as blank.
    expect(goods.cell(0, 'ПДВ').text, '');
    expect(goods.cell(0, 'Сума').text, endsWith('200,00'));
    // The other cells of the row are edited as usual.
    await goods.select(0, 'Кількість');
    await goods.edit();
    expect(goods.isEditing, isTrue);
    await goods.keys.send(LogicalKeyboardKey.escape);
  });

  testWidgets('a column the server requires in a row gets the mark', (
    tester,
  ) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'goods/0/price': {'required': true},
        },
      ),
    );
    expect(form.table('goods').columns, contains('Ціна *'));
  });

  testWidgets('a field takes the label and the hint of the organization', (
    tester,
  ) async {
    // The server chose the field's wording for the profile of the document's
    // organization (`FieldMeta.wordings`).
    const help = 'Склад, з якого відвантажує підприємець';
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'warehouse': {'label': 'Місце зберігання', 'help': help},
        },
      ),
    );
    final warehouse = form.field('warehouse');
    expect((warehouse.label, warehouse.meta.hint), ('Місце зберігання', help));
    // A field without a wording keeps the text of the metadata.
    expect(form.field('vatMode').label, 'ПДВ');
  });

  testWidgets('a column takes the label of the organization', (tester) async {
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'goods/*/price': {'label': 'Ціна без ПДВ', 'help': 'За одиницю'},
        },
      ),
    );
    expect(form.table('goods').columns, [
      'Номенклатура *',
      'Кількість *',
      'Ціна без ПДВ',
      'Сума',
      'ПДВ',
    ]);
  });

  testWidgets('a table part not for the organization is not shown', (
    tester,
  ) async {
    // `fieldStates.<table>.visible: false` (`TableMeta.applies`): «ЄСВ за
    // себе» of a ФОП is no table part of a legal entity
    var form = await _open(tester, _rpc());
    expect(form.tableTabs.labels, hasLength(2));
    form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'services': {'visible': false},
        },
      ),
    );
    expect(form.tableTab('services').exists, isFalse);
    expect(form.table('goods').rowCount, 1);
  });

  // When the accountant has typed a derived value by hand, the server says so
  // under the field (`fieldStates.<path>.hint`), and the client adds nothing.
  testWidgets('«Змінено вручну» of the server: under the header field and as '
      'the note of the cell of a row', (tester) async {
    const manual =
        'Змінено вручну. Очистіть поле, щоб програма знову заповнила '
        'його сама';
    final form = await _open(
      tester,
      _rpc(
        fieldStates: {
          'operation': {'hint': manual},
          'goods/0/price': {'hint': manual},
        },
        header: {'operation': 'SALE'},
      ),
    );
    expect(form.field('operation').helperText, manual);
    expect(form.field('operation').isReadOnly, isFalse);
    expect(form.field('comment').helperText, isNull);
    final goods = form.table('goods');
    expect((await goods.marksOf(0, 'Ціна')).note, manual);
    expect((await goods.marksOf(0, 'Кількість')).note, isNull);
  });
}
