// Tests `ValidationErrors`, the only adapter of error 1001: the first shape
// `{field, message}` and the details of LIVR 3 (`code`, `rule`, `params`,
// `pointer`).
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_exception.dart';
import 'package:oblik/core/validation/form_validation.dart';
import 'package:oblik/core/validation/validation_errors.dart';

RpcException _error(List<Object?> messages, {int code = 1001}) => RpcException(
  code: code,
  message: 'Помилка перевірки даних',
  data: {'kind': 'VALIDATION', 'messages': messages},
);

JsonMap _m(
  String? field,
  String message, {
  String? pointer,
  String? code,
  String? rule,
  Object? params,
}) => {
  'field': ?field,
  'message': message,
  'code': ?code,
  'rule': ?rule,
  'params': ?params,
  'pointer': ?pointer,
};

void main() {
  group('a document', () {
    // What the server sends for doc.save.
    final error = _error([
      _m(
        'goods[2].qty',
        'Кількість має бути > 0',
        code: 'BUSINESS_RULE',
        pointer: '/tables/goods/2/qty',
      ),
      _m(
        'counterparty',
        'Не заповнено поле «Контрагент»',
        code: 'REQUIRED',
        rule: 'required',
        pointer: '/header/counterparty',
      ),
      _m('date', 'Некоректна дата', code: 'WRONG_DATE', pointer: '/date'),
      _m('', 'Документ у закритому періоді', pointer: ''),
      _m(
        'goods[0].item',
        'Не заповнено поле «Номенклатура»',
        pointer: '/tables/goods/0/item',
      ),
      _m(
        'services[1].amount',
        'Некоректна сума',
        code: 'WRONG_AMOUNT',
        rule: 'amount',
        pointer: '/tables/services/1/amount',
      ),
      _m(
        'ipn',
        'Має бути не більше 12 символів',
        code: 'TOO_LONG',
        rule: 'max_length',
        params: 12,
        pointer: '/header/ipn',
      ),
    ]);
    final errors = ValidationErrors.of(error, form: ValidationForm.document);

    test('errors of a header field', () {
      expect(errors.length, 7);
      expect(
        errors.fieldMessage('counterparty'),
        'Не заповнено поле «Контрагент»',
      );
      expect(errors.fieldMessage('date'), 'Некоректна дата');
      expect(errors.fieldMessage('warehouse'), isNull);
      final cp = errors.forField('counterparty').single;
      expect((cp.code, cp.rule, cp.params), ('REQUIRED', 'required', null));
      expect((cp.pointer, cp.field), ('/header/counterparty', 'counterparty'));
      expect(
        (cp.headerField, cp.table, cp.row, cp.column),
        ('counterparty', null, null, null),
      );
      final ipn = errors.forField('ipn').single;
      expect((ipn.code, ipn.rule, ipn.params), ('TOO_LONG', 'max_length', 12));
      // A cell is not an error of a header field with the same name.
      expect(errors.forField('qty'), isEmpty);
      expect(errors.forField('goods'), isEmpty);
    });

    test('errors of a table cell', () {
      expect(errors.cellMessage('goods', 2, 'qty'), 'Кількість має бути > 0');
      expect(errors.cellMessage('goods', 1, 'qty'), isNull);
      expect(errors.cellMessage('services', 2, 'qty'), isNull);
      final cell = errors.forCell('goods', 2, 'qty').single;
      expect((cell.table, cell.row, cell.column), ('goods', 2, 'qty'));
      expect(
        (cell.isCell, cell.headerField, cell.key),
        (true, null, 'goods[2].qty'),
      );
      expect(errors.forTable('goods').map((e) => e.key), [
        'goods[2].qty',
        'goods[0].item',
      ]);
    });

    test('the tables with errors', () {
      expect(errors.tables, {'goods', 'services'});
    });

    test('the first error in the order of the document', () {
      // Without metadata: header fields as the server ordered them.
      expect(errors.first!.key, 'counterparty');
      // In the order of the form, the date stands before the counterparty.
      final meta = DocumentTypeMeta.fromJson({
        'code': 'trade.sales_invoice',
        'label': 'Реалізація',
        'fields': [
          {'name': 'ipn', 'label': 'ІПН', 'kind': 'STRING'},
          {'name': 'counterparty', 'label': 'Контрагент', 'kind': 'REF'},
        ],
        'tables': [
          {
            'name': 'services',
            'label': 'Послуги',
            'fields': [
              {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
            ],
          },
          {
            'name': 'goods',
            'label': 'Товари',
            'fields': [
              {'name': 'item', 'label': 'Номенклатура', 'kind': 'REF'},
              {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY'},
            ],
          },
        ],
      });
      expect(errors.firstIn(FormOrder.ofDocument(meta))!.key, 'date');
      // Only the tables in error: by table of the form, then by row.
      final cells = ValidationErrors.of(
        _error([
          _m('goods[2].qty', 'а'),
          _m('goods[0].qty', 'б'),
          _m('goods[0].item', 'в'),
          _m('services[5].amount', 'г'),
        ]),
        form: ValidationForm.document,
      );
      expect(cells.first!.key, 'goods[0].qty');
      expect(
        cells.firstIn(FormOrder.ofDocument(meta))!.key,
        'services[5].amount',
      );
      expect(
        cells
            .firstIn(
              const FormOrder(
                tables: {
                  'goods': ['item', 'qty'],
                },
              ),
            )!
            .key,
        'goods[0].item',
      );
    });

    test('errors without a place go to the banner', () {
      expect(errors.general.single.message, 'Документ у закритому періоді');
      expect(errors.general.single.isGeneral, isTrue);
      // A form that shows only the header and the goods: the rest is unmapped.
      const form = FormOrder(
        fields: ['date', 'counterparty'],
        tables: {
          'goods': ['item', 'qty'],
        },
      );
      expect(errors.unmapped(form).map((e) => e.message), [
        'Документ у закритому періоді',
        'Некоректна сума',
        'Має бути не більше 12 символів',
      ]);
      expect(errors.first, isNotNull);
      expect(
        ValidationErrors.of(_error([_m('', 'Лише загальна')])).first,
        isNull,
      );
    });

    test('byKey: what the forms have always shown next to a field', () {
      expect(errors.byKey(), {
        'goods[2].qty': 'Кількість має бути > 0',
        'counterparty': 'Не заповнено поле «Контрагент»',
        'date': 'Некоректна дата',
        'goods[0].item': 'Не заповнено поле «Номенклатура»',
        'services[1].amount': 'Некоректна сума',
        'ipn': 'Має бути не більше 12 символів',
      });
      expect(errors.messagesByKey()[''], ['Документ у закритому періоді']);
      expect(errors.messages, hasLength(7));
    });
  });

  group('both shapes give the same place', () {
    ValidationError one(JsonMap message, ValidationForm form) =>
        ValidationErrors.of(_error([message]), form: form).all.single;

    test('a document: the first shape, with and without the envelope', () {
      for (final field in ['counterparty', 'header.counterparty']) {
        final e = one(_m(field, 'х'), ValidationForm.document);
        expect((e.key, e.headerField), ('counterparty', 'counterparty'));
        expect((e.code, e.rule, e.pointer), (null, null, null));
      }
      for (final field in ['goods[1].qty', 'tables.goods[1].qty']) {
        final e = one(_m(field, 'х'), ValidationForm.document);
        expect((e.table, e.row, e.column), ('goods', 1, 'qty'));
      }
    });

    test('a document: a pointer alone', () {
      final header = one(
        _m(null, 'х', pointer: '/header/counterparty'),
        ValidationForm.document,
      );
      expect(
        (header.key, header.headerField),
        ('counterparty', 'counterparty'),
      );
      final cell = one(
        _m(null, 'х', pointer: '/tables/goods/2/qty'),
        ValidationForm.document,
      );
      expect((cell.table, cell.row, cell.column), ('goods', 2, 'qty'));
      expect(cell.key, 'goods[2].qty');
      final date = one(
        _m(null, 'х', pointer: '/date'),
        ValidationForm.document,
      );
      expect(date.headerField, 'date');
      final whole = one(_m(null, 'х', pointer: ''), ValidationForm.document);
      expect(whole.isGeneral, isTrue);
      // A row as a whole.
      final row = one(
        _m(null, 'х', pointer: '/tables/goods/3'),
        ValidationForm.document,
      );
      expect(
        (row.table, row.row, row.column, row.isCell),
        ('goods', 3, null, false),
      );
      expect(row.key, 'goods[3]');
    });

    test('a catalog item: data.<field>, name and rows of a table part', () {
      for (final m in [
        _m('data.edrpou', 'х', pointer: '/data/edrpou'),
        _m('data.edrpou', 'х'),
        _m(null, 'х', pointer: '/data/edrpou'),
      ]) {
        final e = one(m, ValidationForm.catalogItem);
        expect((e.key, e.headerField), ('edrpou', 'edrpou'), reason: '$m');
      }
      final name = one(
        _m('name', 'х', pointer: '/name'),
        ValidationForm.catalogItem,
      );
      expect(name.headerField, 'name');
      for (final m in [
        _m('data.children[0].name', 'х', pointer: '/data/children/0/name'),
        _m(null, 'х', pointer: '/data/children/0/name'),
        // This is what the client's own check of the table parts gives.
        _m('children[0].name', 'х'),
      ]) {
        final e = one(m, ValidationForm.catalogItem);
        expect((e.table, e.row, e.column), ('children', 0, 'name'));
        expect(e.key, 'children[0].name');
      }
    });

    test('params of a method keep their path as it is', () {
      final e = one(
        _m('codes[1].kind', 'х', pointer: '/codes/1/kind'),
        ValidationForm.params,
      );
      expect(
        (e.key, e.table, e.row, e.column),
        ('codes[1].kind', 'codes', 1, 'kind'),
      );
      // No envelope is stripped: `data` is a param like any other.
      final data = one(_m('data.edrpou', 'х'), ValidationForm.params);
      expect((data.key, data.headerField), ('data.edrpou', 'data.edrpou'));
      final nested = one(
        _m(null, 'х', pointer: '/spec/rows/0/field'),
        ValidationForm.params,
      );
      expect(nested.key, 'spec.rows[0].field');
      expect(nested.fieldPath, 'spec.rows[0].field');
    });

    test('the path the server sent wins over its pointer', () {
      final e = one(
        _m('terms.rate', 'х', pointer: '/somewhere/else'),
        ValidationForm.params,
      );
      expect(
        (e.key, e.fieldPath, e.pointer),
        ('terms.rate', 'terms.rate', '/somewhere/else'),
      );
    });

    test('a pointer escapes ~ and / (RFC 6901)', () {
      final e = one(
        _m(null, 'х', pointer: '/a~1b/c~0d'),
        ValidationForm.params,
      );
      expect(e.path, ['a/b', 'c~d']);
    });

    test('fieldPath keeps the envelope the server sent', () {
      final e = one(
        _m('data.edrpou', 'х', pointer: '/data/edrpou'),
        ValidationForm.catalogItem,
      );
      expect((e.key, e.fieldPath), ('edrpou', 'data.edrpou'));
      expect(one(_m('', 'х'), ValidationForm.params).fieldPath, isNull);
    });
  });

  group('lookups', () {
    test('several messages of one field: one per line, each once', () {
      final errors = ValidationErrors.of(
        _error([
          _m('name', 'Занадто довга назва'),
          _m('name', 'Така назва вже є'),
          _m('name', 'Така назва вже є'),
        ]),
      );
      expect(
        errors.fieldMessage('name'),
        'Занадто довга назва\nТака назва вже є',
      );
      // The map used by the forms keeps the later one.
      expect(errors.byKey(), {'name': 'Така назва вже є'});
      expect(errors.messagesByKey()['name'], hasLength(3));
    });

    test('a nested field of the params is a field, not a table', () {
      final errors = ValidationErrors.of(_error([_m('terms.rate', 'х')]));
      expect(errors.fieldMessage('terms.rate'), 'х');
      expect(errors.tables, isEmpty);
    });

    test('a message that is not an object goes to the banner', () {
      final errors = ValidationErrors.of(_error(['Щось не так', null]));
      expect(errors.general.single.message, 'Щось не так');
      expect(errors.byKey(), isEmpty);
    });
  });

  group('sources', () {
    test('anything but an RpcException with messages is no errors', () {
      expect(ValidationErrors.of(null), same(ValidationErrors.none));
      expect(ValidationErrors.of(StateError('x')).isEmpty, isTrue);
      expect(
        ValidationErrors.of(
          const RpcException(code: 1002, message: 'Період закрито'),
        ).isEmpty,
        isTrue,
      );
      expect(
        ValidationErrors.of(
          const RpcException(code: 1001, message: 'х', data: 'text'),
        ).isEmpty,
        isTrue,
      );
      expect(ValidationErrors.of(_error(const [])).isNotEmpty, isFalse);
    });

    test('an error the client found itself has the same shape', () {
      final error = clientValidationError(const [
        FieldMessage(field: 'counterparty', message: 'Не заповнено'),
        FieldMessage(field: 'goods[0].qty', message: 'Некоректна кількість'),
      ]);
      final errors = ValidationErrors.of(error, form: ValidationForm.document);
      expect(errors.fieldMessage('counterparty'), 'Не заповнено');
      expect(errors.cellMessage('goods', 0, 'qty'), 'Некоректна кількість');
      expect(isClientValidation(error), isTrue);
    });

    test('FormOrder of a catalog type', () {
      final meta = CatalogTypeMeta.fromJson({
        'code': 'person',
        'label': 'Фізична особа',
        'fields': [
          {'name': 'rnokpp', 'label': 'РНОКПП', 'kind': 'STRING'},
        ],
        'tables': [
          {
            'name': 'children',
            'label': 'Діти',
            'fields': [
              {'name': 'name', 'label': 'Ім\'я', 'kind': 'STRING'},
            ],
          },
        ],
      });
      final order = FormOrder.ofCatalog(meta);
      expect(order.fields, ['code', 'name', 'parent', 'rnokpp']);
      expect(order.tables, {
        'children': ['name'],
      });
      final errors = ValidationErrors.of(
        _error([
          _m('data.children[1].name', 'а'),
          _m('data.rnokpp', 'б'),
          _m('name', 'в'),
          _m('data.unknown', 'г'),
          _m('data.children[0].birthday', 'ґ'),
        ]),
        form: ValidationForm.catalogItem,
      );
      expect(errors.firstIn(order)!.key, 'name');
      expect(errors.unmapped(order).map((e) => e.message), ['г', 'ґ']);
    });
  });
}
