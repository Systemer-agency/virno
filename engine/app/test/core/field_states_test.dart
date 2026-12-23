// The `fieldStates` of an instance: one model for documents and catalog items,
// covering header fields, whole table parts and cells by row.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';

FieldMeta _f(String name, [JsonMap extra = const {}]) => FieldMeta.fromJson({
  'name': name,
  'label': name,
  'kind': 'STRING',
  ...extra,
});

const _whenTax = {
  'field': 'operation',
  'in': ['TAX_PAYMENT'],
};
const _requiredWhenTax = {
  'field': 'operation',
  'in': ['TAX_PAYMENT'],
};

void main() {
  group('FieldStates', () {
    final states = FieldStates.fromJson({
      'counterparty': {'required': true},
      'tax': {'visible': false},
      'vatPayer': {
        'readOnly': true,
        'hint': 'Змінюється документом «Податковий статус»',
      },
      'kind': {
        'options': ['SALE', 'PURCHASE'],
      },
      'rows': {'readOnly': true},
      'goods/0/vatRate': {'visible': false},
      'goods/2/qty': {'required': true, 'readOnly': true},
    });

    test('header fields: visible, required, readOnly, hint, options', () {
      expect(states.known, isTrue);
      expect(states.stale, isFalse);
      expect(states.stateOf('counterparty').isRequired, isTrue);
      expect(states.stateOf('tax').isHidden, isTrue);
      expect(states.stateOf('vatPayer').isReadOnly, isTrue);
      expect(
        states.stateOf('vatPayer').hint,
        'Змінюється документом «Податковий статус»',
      );
      expect(states.stateOf('kind').options, ['SALE', 'PURCHASE']);
    });

    test('a field without a state follows the metadata', () {
      final s = states.stateOf('comment');
      expect(s, same(FieldState.none));
      expect((s.visible, s.required, s.readOnly), (null, null, null));
      expect((s.hint, s.options), (null, null));
      expect((s.isHidden, s.isRequired, s.isReadOnly), (false, false, false));
      expect(s.isEmpty, isTrue);
    });

    test('a whole table part and its cells', () {
      expect(states.isTableReadOnly('rows'), isTrue);
      expect(states.isTableReadOnly('goods'), isFalse);
      expect(states.stateOfTable('rows').isReadOnly, isTrue);
      expect(states.stateOfCell('goods', 0, 'vatRate').isHidden, isTrue);
      expect(states.stateOfCell('goods', 1, 'vatRate').isHidden, isFalse);
      expect(states.stateOfCell('goods', 2, 'qty').isRequired, isTrue);
      expect(states.isCellReadOnly('goods', 2, 'qty'), isTrue);
      expect(states.isCellReadOnly('goods', 1, 'qty'), isFalse);
      // Every cell of a read-only table is read-only.
      expect(states.isCellReadOnly('rows', 5, 'amount'), isTrue);
      expect(FieldStates.cellPath('goods', 2, 'qty'), 'goods/2/qty');
      expect(states['goods/2/qty'].isReadOnly, isTrue);
    });

    test('paths keep the order of the form; toJson gives the wire back', () {
      expect(states.paths, [
        'counterparty',
        'tax',
        'vatPayer',
        'kind',
        'rows',
        'goods/0/vatRate',
        'goods/2/qty',
      ]);
      expect(states.toJson()['goods/2/qty'], {
        'required': true,
        'readOnly': true,
      });
      expect(FieldStates.fromJson(states.toJson()).paths, states.paths);
    });

    test('{} is a known answer, an absent key is unknown', () {
      final empty = FieldStates.fromJson(const <String, Object?>{});
      expect((empty.known, empty.isEmpty), (true, true));
      final unknown = FieldStates.fromJson(null);
      expect((unknown.known, unknown.isEmpty), (false, true));
      expect(unknown.stateOf('x').isEmpty, isTrue);
      expect(unknown.isTableReadOnly('goods'), isFalse);
    });

    test('values of other types are ignored, not misread', () {
      final s = FieldStates.fromJson({
        'a': {'visible': 'no', 'required': 1, 'hint': '', 'options': null},
        'b': 'readOnly',
      });
      expect(s.stateOf('a').isEmpty, isTrue);
      expect(s.paths, ['a']);
    });

    test('rows that shifted lose the states of their cells', () {
      final shifted = states.withoutRowsOf('goods');
      expect(shifted.stateOfCell('goods', 0, 'vatRate').isHidden, isFalse);
      expect(shifted.stateOfCell('goods', 2, 'qty').isEmpty, isTrue);
      // The table itself and the header keep their states.
      expect(shifted.isTableReadOnly('rows'), isTrue);
      expect(shifted.stateOf('tax').isHidden, isTrue);
      expect((shifted.known, shifted.stale), (true, true));
      // A table whose name starts the same way is not affected.
      final other = FieldStates.fromJson({
        'goodsReturn/0/qty': {'readOnly': true},
      }).withoutRowsOf('goods');
      expect(other.isCellReadOnly('goodsReturn', 0, 'qty'), isTrue);
    });
  });

  group('FieldStates.viewOf (header / card)', () {
    test('the server hides, requires and locks a field', () {
      final states = FieldStates.fromJson({
        'tax': {'visible': false},
        'counterparty': {'required': true},
        'vatMode': {
          'readOnly': true,
          'hint': 'Нерезидент',
          'options': ['WITHOUT'],
        },
      });
      const values = <String, Object?>{};
      expect(states.viewOf(_f('tax'), values).visible, isFalse);
      final cp = states.viewOf(_f('counterparty'), values);
      expect((cp.visible, cp.required, cp.readOnly), (true, true, false));
      expect(cp.meta.required, isTrue);
      final vat = states.viewOf(_f('vatMode'), values);
      expect((vat.readOnly, vat.hint), (true, 'Нерезидент'));
      expect(vat.options, ['WITHOUT']);
    });

    test('a field without a state is the metadata itself', () {
      final f = _f('comment', {'required': true});
      final view = FieldStates.empty.viewOf(f, const {});
      expect(view.meta, same(f));
      expect((view.visible, view.required, view.readOnly), (true, true, false));
      expect((view.hint, view.options), (null, null));
    });

    test('the server is the last word over visibleWhen', () {
      final f = _f('tax', {'visibleWhen': _whenTax});
      const values = {'operation': 'TAX_PAYMENT'};
      // The client condition holds, but the server still hides the field.
      final hidden = FieldStates.fromJson({
        'tax': {'visible': false},
      });
      expect(f.isVisibleIn(values), isTrue);
      expect(hidden.viewOf(f, values).visible, isFalse);
      // The server says nothing, so the condition decides.
      expect(FieldStates.empty.viewOf(f, values).visible, isTrue);
      expect(
        FieldStates.empty.viewOf(f, const {'operation': 'OTHER'}).visible,
        isFalse,
      );
    });

    test('a service field is never shown, whatever the state', () {
      final f = _f('internal', {'service': true});
      final states = FieldStates.fromJson({
        'internal': {'visible': true},
      });
      expect(states.viewOf(f, const {}).visible, isFalse);
    });

    test('after an edit the conditions of the field react at once (stale)', () {
      final tax = _f('tax', {'visibleWhen': _whenTax});
      final budget = _f('budgetCode', {'requiredWhen': _requiredWhenTax});
      // The answer for operation = OTHER.
      final fresh = FieldStates.fromJson({
        'tax': {'visible': false},
      });
      const edited = {'operation': 'TAX_PAYMENT'};
      // Not edited yet, so the server's response holds.
      expect(fresh.viewOf(tax, edited).visible, isFalse);
      expect(fresh.viewOf(budget, edited).required, isFalse);
      // edited: the conditions decide until the next answer
      final stale = fresh.outdated;
      expect(stale.stale, isTrue);
      expect(stale.viewOf(tax, edited).visible, isTrue);
      expect(stale.viewOf(budget, edited).required, isTrue);
      expect(stale.viewOf(budget, const {'operation': 'X'}).required, isFalse);
    });

    test('what no condition of the field decides stays as the server said', () {
      final stale = FieldStates.fromJson({
        // A state from a module: the field has no visibleWhen.
        'account': {'visible': false},
        'signer': {'required': true},
        'filing': {'readOnly': true, 'hint': 'Декларацію подано'},
        'kind': {
          'options': ['SALE'],
        },
      }).outdated;
      const values = <String, Object?>{};
      expect(stale.viewOf(_f('account'), values).visible, isFalse);
      expect(stale.viewOf(_f('signer'), values).required, isTrue);
      final filing = stale.viewOf(_f('filing'), values);
      expect((filing.readOnly, filing.hint), (true, 'Декларацію подано'));
      expect(stale.viewOf(_f('kind'), values).options, ['SALE']);
    });

    test('without an answer of the server the conditions decide', () {
      final budget = _f('budgetCode', {'requiredWhen': _requiredWhenTax});
      expect(
        FieldStates.unknown.viewOf(budget, const {
          'operation': 'TAX_PAYMENT',
        }).required,
        isTrue,
      );
      // A known empty answer: the server does not require it.
      expect(
        FieldStates.empty.viewOf(budget, const {
          'operation': 'TAX_PAYMENT',
        }).required,
        isFalse,
      );
    });
  });

  group('FieldStates.viewOfCell (table part)', () {
    final table = TableMeta.fromJson({
      'name': 'goods',
      'label': 'Товари',
      'fields': [
        {'name': 'kind', 'label': 'Вид', 'kind': 'STRING'},
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
        {
          'name': 'excise',
          'label': 'Акциз',
          'kind': 'AMOUNT',
          'visibleWhen': {
            'field': 'kind',
            'in': ['EXCISABLE'],
          },
        },
        {
          'name': 'customsCode',
          'label': 'Код УКТ ЗЕД',
          'kind': 'STRING',
          'requiredWhen': {
            'field': 'operation',
            'in': ['EXPORT'],
          },
        },
        {
          'name': 'batch',
          'label': 'Партія',
          'kind': 'STRING',
          'requiredWhen': {
            'field': 'kind',
            'in': ['EXCISABLE'],
          },
        },
      ],
    });
    FieldMeta col(String name) => table.field(name)!;

    test('the server hides, requires and locks a cell of one row', () {
      final states = FieldStates.fromJson({
        'goods/0/qty': {'readOnly': true},
        'goods/1/qty': {'required': true},
        'goods/1/kind': {'visible': false},
      });
      const header = <String, Object?>{};
      const row = <String, Object?>{};
      expect(
        states.viewOfCell(table, 0, col('qty'), header, row).readOnly,
        isTrue,
      );
      expect(
        states.viewOfCell(table, 1, col('qty'), header, row).readOnly,
        isFalse,
      );
      expect(
        states.viewOfCell(table, 1, col('qty'), header, row).required,
        isTrue,
      );
      expect(
        states.viewOfCell(table, 0, col('qty'), header, row).required,
        isFalse,
      );
      expect(
        states.viewOfCell(table, 1, col('kind'), header, row).visible,
        isFalse,
      );
      expect(
        states.viewOfCell(table, 0, col('kind'), header, row).visible,
        isTrue,
      );
    });

    test('a condition reads the row when the table has the field', () {
      const header = {'kind': 'EXCISABLE', 'operation': 'EXPORT'};
      final s = FieldStates.unknown;
      // `kind` is a column, so the header value of the same name is not read.
      expect(
        s.viewOfCell(table, 0, col('excise'), header, const {
          'kind': 'PLAIN',
        }).visible,
        isFalse,
      );
      expect(
        s.viewOfCell(table, 0, col('excise'), header, const {
          'kind': 'EXCISABLE',
        }).visible,
        isTrue,
      );
      expect(
        s.viewOfCell(table, 0, col('batch'), header, const {
          'kind': 'EXCISABLE',
        }).required,
        isTrue,
      );
      expect(
        s.viewOfCell(table, 0, col('batch'), header, const {}).required,
        isFalse,
      );
      // `operation` is not a column: read from the header
      expect(
        s.viewOfCell(table, 0, col('customsCode'), header, const {}).required,
        isTrue,
      );
    });

    test('isColumnRequired: the metadata, the server in a row, the header', () {
      const header = {'operation': 'EXPORT'};
      final required = FieldMeta.fromJson({
        'name': 'item',
        'label': 'Номенклатура',
        'kind': 'REF',
        'required': true,
      });
      expect(
        FieldStates.empty.isColumnRequired(table, required, header),
        isTrue,
      );
      // The server requires the cell of some row.
      final byServer = FieldStates.fromJson({
        'goods/3/qty': {'required': true},
        'goodsReturn/0/kind': {'required': true},
        'kind': {'required': true},
      });
      expect(byServer.isColumnRequired(table, col('qty'), header), isTrue);
      expect(byServer.isColumnRequired(table, col('kind'), header), isFalse);
      // A fresh answer that requires no row: not required.
      expect(
        FieldStates.empty.isColumnRequired(table, col('customsCode'), header),
        isFalse,
      );
      // No answer yet (or an outdated one): a condition on the header decides.
      expect(
        FieldStates.unknown.isColumnRequired(table, col('customsCode'), header),
        isTrue,
      );
      expect(
        FieldStates.empty.outdated.isColumnRequired(
          table,
          col('customsCode'),
          const {'operation': 'IMPORT'},
        ),
        isFalse,
      );
      // A condition on a field of the row is not a property of the column.
      expect(
        FieldStates.unknown.isColumnRequired(table, col('batch'), const {
          'kind': 'EXCISABLE',
        }),
        isFalse,
      );
    });
  });

  group('documents and catalog items carry the same model', () {
    JsonMap docJson([JsonMap? states]) => {
      'id': 'd1',
      'type': 'trade.sales_invoice',
      'org': 'o1',
      'date': '2026-03-15',
      'version': 3,
      'header': {'operation': 'SALE'},
      'tables': {
        'goods': [
          {'qty': '1'},
          {'qty': '2'},
        ],
      },
      'fieldStates': ?states,
    };

    test('a document reads header, table and cell states', () {
      final doc = Document.fromJson(
        docJson({
          'vatMode': {'readOnly': true},
          'goods': {'readOnly': true},
          'goods/1/qty': {'required': true},
        }),
      );
      expect(doc.fieldStates.known, isTrue);
      expect(doc.isFieldReadOnly('vatMode'), isTrue);
      expect(doc.fieldStates.isTableReadOnly('goods'), isTrue);
      expect(doc.fieldStates.stateOfCell('goods', 1, 'qty').isRequired, isTrue);
    });

    test('the states are the server\'s: never sent back', () {
      final doc = Document.fromJson(
        docJson({
          'vatMode': {'readOnly': true},
        }),
      );
      expect(doc.toJson().containsKey('fieldStates'), isFalse);
      expect(doc.extra.containsKey('fieldStates'), isFalse);
    });

    test('an answer without fieldStates is unknown (doc.new, doc.save)', () {
      final doc = Document.fromJson(docJson());
      expect(doc.fieldStates.known, isFalse);
      expect(doc.isFieldReadOnly('vatMode'), isFalse);
    });

    test('an edit keeps the states and marks them outdated', () {
      final doc = Document.fromJson(
        docJson({
          'vatMode': {'readOnly': true},
          'goods/1/qty': {'readOnly': true},
        }),
      );
      expect(doc.fieldStates.stale, isFalse);
      final header = doc.withHeaderValue('operation', 'TAX_PAYMENT');
      expect(header.fieldStates.stale, isTrue);
      expect(header.isFieldReadOnly('vatMode'), isTrue);
      final cell = doc.withCell('goods', 0, 'qty', '5');
      expect(cell.fieldStates.stale, isTrue);
      expect(cell.fieldStates.isCellReadOnly('goods', 1, 'qty'), isTrue);
      expect(doc.copyWith(date: '2026-03-16').fieldStates.stale, isTrue);
      // The comment and the totals are no input of any condition.
      expect(doc.copyWith(comment: 'x').fieldStates.stale, isFalse);
    });

    test('inserting, removing or moving a row drops the cell states', () {
      final doc = Document.fromJson(
        docJson({
          'vatMode': {'readOnly': true},
          'goods': {'required': true},
          'goods/1/qty': {'readOnly': true},
        }),
      );
      for (final changed in [
        doc.withRowInserted('goods', 0, const {}),
        doc.withRowRemoved('goods', 0),
        doc.withRowMoved('goods', 0, 1),
      ]) {
        expect(changed.fieldStates.isCellReadOnly('goods', 1, 'qty'), isFalse);
        expect(changed.fieldStates.stateOfTable('goods').isRequired, isTrue);
        expect(changed.isFieldReadOnly('vatMode'), isTrue);
        expect(changed.fieldStates.stale, isTrue);
      }
    });

    test('a catalog item reads the same paths', () {
      final item = CatalogItem.fromJson({
        'id': 'c1',
        'name': 'ТОВ «Приклад»',
        'data': {'kind': 'LEGAL'},
        'fieldStates': {
          'vatPayer': {'readOnly': true, 'hint': 'Податковий статус'},
          'kind': {
            'options': ['LEGAL', 'FOP'],
          },
          'passport': {'visible': false},
          'children': {'readOnly': true},
          'children/0/name': {'required': true},
        },
      });
      expect(item.isFieldReadOnly('vatPayer'), isTrue);
      expect(item.stateHintOf('vatPayer'), 'Податковий статус');
      expect(item.optionsOf('kind'), ['LEGAL', 'FOP']);
      expect(item.optionsOf('vatPayer'), isNull);
      expect(item.fieldStates.stateOf('passport').isHidden, isTrue);
      expect(item.fieldStates.isTableReadOnly('children'), isTrue);
      expect(
        item.fieldStates.stateOfCell('children', 0, 'name').isRequired,
        isTrue,
      );
      expect(item.toJson().containsKey('fieldStates'), isFalse);
      // Editing the data makes them outdated; editing the name does not.
      expect(item.copyWith(name: 'ПП').fieldStates.stale, isFalse);
      final edited = item.copyWith(data: {'kind': 'FOP'});
      expect(edited.fieldStates.stale, isTrue);
      expect(edited.isFieldReadOnly('vatPayer'), isTrue);
    });

    test('a new item without an answer of the server', () {
      final item = CatalogItem(name: '');
      expect(item.fieldStates.known, isFalse);
      expect(item.availableActions.known, isFalse);
    });
  });
}
