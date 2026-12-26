import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:livr/livr.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/validation/form_validation.dart';
import 'package:oblik/core/validation/livr_messages.dart';
import 'package:oblik/core/validation/livr_rules.dart';

/// Output value of one rule or its error code.
Object? check(Object? rule, Object? value) {
  final v = Validator.untyped({'v': rule}, rules: apiLivrRules);
  return switch (v.validate({'v': value})) {
    ValidationSuccess(:final output) => output['v'],
    ValidationFailure(:final errors) => 'ERR:${(errors as Map)['v']}',
  };
}

/// The schema `engine::usecase::meta_schema` publishes for a sale
/// (`livr.save` / `livr.post` of `meta.documentTypes`).
DocumentTypeMeta saleMeta() => DocumentTypeMeta.fromJson({
  'code': 'trade.sales_invoice',
  'label': 'Реалізація',
  'labelPlural': 'Реалізації',
  'fields': [
    {
      'name': 'counterparty',
      'label': 'Контрагент',
      'kind': 'REF',
      'refType': 'counterparty',
      'required': true,
    },
    {'name': 'amount', 'label': 'Сума', 'kind': 'AMOUNT'},
  ],
  'tables': [
    {
      'name': 'goods',
      'label': 'Товари',
      'fields': [
        {'name': 'qty', 'label': 'Кількість', 'kind': 'QTY', 'required': true},
        {'name': 'price', 'label': 'Ціна', 'kind': 'PRICE'},
      ],
    },
  ],
  'livr': {
    'save': {
      'type': ['required', 'string'],
      'org': ['required', 'uuid'],
      'date': ['required', 'date'],
      'status': {
        'one_of': ['DRAFT', 'POSTED'],
      },
      'header': {
        'nested_object': {
          'counterparty': ['trim', 'uuid'],
          'amount': ['trim', 'amount'],
        },
      },
      'tables': {
        'nested_object': {
          'goods': {
            'list_of_objects': {
              'qty': ['trim', 'qty'],
              'price': ['trim', 'price'],
            },
          },
        },
      },
    },
    'post': {
      'type': ['required', 'string'],
      'org': ['required', 'uuid'],
      'date': ['required', 'date'],
      'header': {
        'nested_object': {
          'counterparty': ['trim', 'required', 'uuid'],
          'amount': ['trim', 'amount'],
        },
      },
      'tables': {
        'nested_object': {
          'goods': {
            'list_of_objects': {
              'qty': ['trim', 'required', 'qty'],
              'price': ['trim', 'price'],
            },
          },
        },
      },
    },
  },
});

Document saleDoc({
  Object? counterparty,
  Object? amount,
  List<Map<String, Object?>> goods = const [],
  String date = '2026-10-15',
}) => Document.fromJson({
  'type': 'trade.sales_invoice',
  'org': '01a18ca1-3138-7415-8a5a-fcf2bd8aac28',
  'date': date,
  'status': 'DRAFT',
  'version': 0,
  'header': {'counterparty': counterparty, 'amount': amount},
  'tables': {'goods': goods},
});

void main() {
  group('custom rules (engine/src/usecase/rules.rs)', () {
    test('take no names of the rules of the package (LIVR 2.0 and 2.5)', () {
      for (final name in apiLivrRules.keys) {
        expect(builtInRules, isNot(contains(name)), reason: name);
      }
      for (final name in ['uuid', 'boolean', 'required_if', 'when', 'iban']) {
        expect(builtInRules, contains(name), reason: name);
      }
    });

    test(
      'object (rpc_kit::OBJECT) is an object or no value, as any_object',
      () {
        expect(check('object', {'a': 1}), {'a': 1});
        expect(check('object', null), isNull);
        expect(check('object', ''), '');
        expect(check('object', 'x'), 'ERR:FORMAT_ERROR');
        expect(check('object', [1]), 'ERR:FORMAT_ERROR');
        expect(check('object', 5), 'ERR:FORMAT_ERROR');
        expect(
          apiValidator({
            'spec': ['required', 'object'],
          }),
          isNotNull,
        );
      },
    );

    test('numbers follow the kernel types', () {
      expect(check('amount', '1 200,5'), '1200.50');
      expect(check('amount', 1200.5), '1200.50');
      expect(check('amount', "1'200.505"), '1200.51', reason: 'half up');
      expect(check('amount', '-0,005'), '-0.01');
      expect(check('amount', '0.004'), '0.00');
      expect(check('amount', '1e3'), '1000.00');
      expect(check('amount', 'abc'), 'ERR:WRONG_AMOUNT');
      expect(check('amount', true), 'ERR:WRONG_AMOUNT');
      expect(check('amount', '10000000000000.01'), 'ERR:NUMBER_OUT_OF_RANGE');
      expect(check('amount', '-10000000000000'), '-10000000000000.00');
      expect(check('qty', '2,5'), '2.500');
      expect(check('qty', '1000000001'), 'ERR:NUMBER_OUT_OF_RANGE');
      expect(check('qty', 'x'), 'ERR:WRONG_QTY');
      expect(check('price', '41.12345'), '41.1235');
      expect(check('price', '-'), 'ERR:WRONG_PRICE');
      expect(check('rate', '41,2345'), '41.2345');
      expect(check('rate', '41,25'), '41.2500');
      expect(check('rate', '0,0017576'), '0.0017576');
      expect(check('rate', '0,123456785'), '0.12345679');
      expect(check('rate', '1000001'), 'ERR:NUMBER_OUT_OF_RANGE');
      expect(check('number', '1 234,5678'), '1234.5678');
      expect(check('number', 'x'), 'ERR:WRONG_NUMBER');
    });

    test('empty values are left to required', () {
      // The LIVR 2.5 rules that need arguments, with some
      const withArgs = <String, Object?>{
        'required_if': {
          'required_if': {'other': 'x'},
        },
        'when': {
          'when': ['other', 'required', 'string'],
        },
        'not_one_of': {
          'not_one_of': ['a'],
        },
        'max_decimals': {'max_decimals': 2},
        'list_length': {
          'list_length': [1, 2],
        },
      };
      for (final rule in apiLivrRules.keys) {
        final rules = withArgs[rule] ?? rule;
        expect(check(rules, null), isNull, reason: rule);
        expect(check(rules, ''), anyOf(isNull, ''), reason: rule);
      }
    });

    test('identifiers, dates, months, accounts, booleans', () {
      // LIVR 2.5 `uuid`: the hyphenated form only, as written
      expect(
        check('uuid', '01A18CA1-3138-7415-8A5A-FCF2BD8AAC28'),
        '01A18CA1-3138-7415-8A5A-FCF2BD8AAC28',
      );
      expect(
        check('uuid', ' 01a18ca1-3138-7415-8a5a-fcf2bd8aac28 '),
        'ERR:WRONG_UUID',
      );
      expect(
        check(['trim', 'uuid'], ' 01a18ca1-3138-7415-8a5a-fcf2bd8aac28 '),
        '01a18ca1-3138-7415-8a5a-fcf2bd8aac28',
      );
      expect(
        check(
          'uuid',
          '01a18ca131387415'
              '8a5afcf2bd8aac28',
        ),
        'ERR:WRONG_UUID',
      );
      expect(check('uuid', 'not-an-id'), 'ERR:WRONG_UUID');
      expect(check('uuid', 5), 'ERR:WRONG_UUID');
      expect(check('date', ' 2026-10-05 '), '2026-10-05');
      expect(check('date', '2026-02-30'), 'ERR:WRONG_DATE');
      expect(check('date', '05.10.2026'), 'ERR:WRONG_DATE');
      expect(check('date', '1899-12-31'), 'ERR:DATE_OUT_OF_RANGE');
      expect(check('date', '2024-02-29'), '2024-02-29');
      expect(check('period', '2026-10'), '2026-10');
      expect(check('period', '2026-13'), 'ERR:WRONG_PERIOD');
      expect(check('account', 361), '361');
      expect(check('account', ' 3611 '), '3611');
      expect(check('account', '3'), 'ERR:WRONG_ACCOUNT');
      expect(check('account', '36a'), 'ERR:WRONG_ACCOUNT');
      // The twin of `AnalyticTypeCode::parse`
      // (engine/src/platform/analytics/codes.rs).
      for (final code in ['cost_object', 'projects.project', 'user.t12']) {
        expect(check('analytic_type_code', code), code, reason: code);
      }
      expect(check('analytic_type_code', ' user.t1 '), 'user.t1');
      for (final bad in <Object>['User.t1', 'user.t0', 'core.x', 'a__b', 7]) {
        expect(
          check('analytic_type_code', bad),
          'ERR:WRONG_ANALYTIC_TYPE_CODE',
          reason: '$bad',
        );
      }
      expect(check('boolean', false), false);
      expect(check('boolean', 'true'), true);
      expect(check('boolean', 0), false);
      expect(check('boolean', 'True'), 'ERR:NOT_BOOLEAN');
    });

    test('property: amounts written with separators keep their value', () {
      final random = Random(7);
      for (var i = 0; i < 500; i++) {
        final kop = random.nextInt(1 << 31) * (random.nextBool() ? 1 : -1);
        final units = kop ~/ 100;
        final frac = (kop.abs() % 100).toString().padLeft(2, '0');
        final sign = kop < 0 && units == 0 ? '-' : '';
        final canonical = '$sign$units.$frac';
        final grouped = '$sign$units'.replaceAllMapped(
          RegExp(r'(\d)(?=(\d{3})+$)'),
          (m) => '${m[1]} ',
        );
        expect(check('amount', '$grouped,$frac'), canonical);
      }
    });
  });

  group('messages (engine/src/usecase/messages.rs)', () {
    List<String> run(Map<Object?, Object?> schema, Map<String, Object?> data) {
      final v = Validator.untyped(schema, rules: apiLivrRules);
      final failure = v.validate(data) as ValidationFailure;
      return [
        for (final e in translateLivrErrors(failure.errors, schema, data, (
          path,
        ) {
          final last = path.whereType<FieldSeg>().last.name;
          final index = path.whereType<IndexSeg>().lastOrNull;
          const labels = {'org': 'Організація', 'qty': 'Кількість'};
          return LivrFieldLabel(
            label: labels[last],
            row: index == null
                ? null
                : '${(path.first as FieldSeg).name}, рядок ${index.index + 1}',
          );
        }))
          '${e.path}: ${e.message}',
      ];
    }

    test('follow the order of the schema, rows get their prefix', () {
      expect(
        run(
          {
            'zeta': ['required', 'string'],
            'org': ['required', 'uuid'],
            'limit': [
              'integer',
              {
                'number_between': [1, 100],
              },
            ],
            'kind': {
              'one_of': ['a', 'b'],
            },
            'goods': {
              'list_of_objects': {
                'qty': ['required', 'qty'],
              },
            },
          },
          {
            'org': '1',
            'limit': 500,
            'kind': 'c',
            'goods': [
              {'qty': 1},
              {'x': 1},
            ],
          },
        ),
        [
          'zeta: Не заповнено параметр «zeta»',
          'org: Поле «Організація»: некоректний ідентифікатор',
          'limit: Параметр «limit»: значення має бути не більше 100',
          'kind: Параметр «kind»: недопустиме значення «c» (допустимі: a, b)',
          'goods[1].qty: goods, рядок 2: не заповнено поле «Кількість»',
        ],
      );
    });

    test('codes of the LIVR 2.5 rules read in Ukrainian', () {
      final today = DateTime.now().toUtc();
      String iso(DateTime d) => d.toIso8601String().substring(0, 10);
      expect(
        run(
          {
            'org': ['required', 'uuid'],
            'iban': 'iban',
            'zip': 'digits',
            'sum': {'max_decimals': 2},
            'whole': {'max_decimals': 0},
            'from': {
              'iso_date': {'min': '2026-01-01'},
            },
            'until': {
              'iso_date': {'max': 'today'},
            },
            'at': 'iso_datetime',
            'since': {
              'iso_datetime': {'min': 'tomorrow'},
            },
            'rows': {'list_length': 2},
            'more': {
              'list_length': {'max': 1},
            },
            'tags': 'unique',
            'status': {
              'not_one_of': ['DELETED'],
            },
            'vat': {
              'required_if': {'kind': 'COMPANY'},
            },
          },
          {
            'org': 'not-an-id',
            'iban': 'UA00',
            'zip': '01-001',
            'sum': '1.234',
            'whole': 1.5,
            'from': '2025-12-31',
            'until': iso(today.add(const Duration(days: 1))),
            'at': '2026-10-29T10:00',
            'since': '${iso(today)}T00:00Z',
            'rows': [1],
            'more': [1, 2],
            'tags': ['a', 'a'],
            'status': 'DELETED',
            'kind': 'COMPANY',
          },
        ),
        [
          'org: Поле «Організація»: некоректний ідентифікатор',
          // The single IBAN policy names the value, as the server does.
          'iban: Параметр «iban»: IBAN «UA00» містить 4 знаки, а IBAN '
              'українського банку — 29 знаків (UA і 27 цифр)',
          'zip: Параметр «zip»: очікуються лише цифри',
          'sum: Параметр «sum»: має бути не більше 2 знаків після коми',
          'whole: Параметр «whole»: має бути не більше 0 знаків після коми',
          'from: Параметр «from»: дата має бути не раніше 2026-01-01',
          'until: Параметр «until»: дата має бути не пізніше сьогоднішньої '
              'дати',
          'at: Параметр «at»: некоректні дата й час (очікується '
              'РРРР-ММ-ДДTгг:хх зі зсувом, наприклад 2026-10-29T10:00+02:00)',
          'since: Параметр «since»: дата й час мають бути не раніше '
              'завтрашньої дати (UTC)',
          'rows: Параметр «rows»: кількість елементів має бути не менше 2',
          'more: Параметр «more»: кількість елементів має бути не більше 1',
          'tags: Параметр «tags»: елементи списку повторюються',
          'status: Параметр «status»: недопустиме значення «DELETED»',
          'vat: Не заповнено параметр «vat»',
        ],
      );
    });

    test('limits of numbers come from the kernel types', () {
      expect(
        run(
          {
            'qty': ['qty'],
          },
          {'qty': '5000000000'},
        ),
        [
          'qty: Поле «Кількість»: значення перевищує допустиму межу '
              '±1 000 000 000',
        ],
      );
    });
  });

  group('documents and catalog items by the metadata', () {
    test('a saved draft is checked for formats only', () {
      final meta = saleMeta();
      expect(
        validateDocument(meta, saleDoc(), post: false),
        isEmpty,
        reason: 'missing required fields do not block saving a draft',
      );
      final messages = validateDocument(
        meta,
        saleDoc(
          amount: '12,345',
          goods: [
            {'qty': '1', 'price': 'abc'},
          ],
          date: '2026-02-31',
        ),
        post: false,
      );
      expect(
        [for (final m in messages) '${m.field}: ${m.message}'],
        [
          'date: Поле «Дата»: некоректна дата (очікується РРРР-ММ-ДД)',
          'goods[0].price: Товари, рядок 1: поле «Ціна»: некоректна ціна',
        ],
      );
    });

    test('posting requires the required fields, header first', () {
      final messages = validateDocument(
        saleMeta(),
        saleDoc(
          amount: 'x',
          goods: [
            {'qty': '2'},
            {'qty': ''},
          ],
        ),
        post: true,
      );
      expect(
        [for (final m in messages) '${m.field}: ${m.message}'],
        [
          'counterparty: Не заповнено поле «Контрагент»',
          'amount: Поле «Сума»: некоректна сума',
          'goods[1].qty: Товари, рядок 2: не заповнено поле «Кількість»',
        ],
      );
      final error = clientValidationError(messages);
      expect(error.isValidation, isTrue);
      expect(isClientValidation(error), isTrue);
      expect(error.messagesFor('counterparty'), [
        'Не заповнено поле «Контрагент»',
      ]);
    });

    test('a valid document passes; no rules — nothing is checked', () {
      final ok = saleDoc(
        counterparty: '01a18ca1-3138-7415-8a5a-fcf2bd8aac29',
        amount: '1 200,00',
        goods: [
          {'qty': '1', 'price': '1200'},
        ],
      );
      expect(validateDocument(saleMeta(), ok, post: true), isEmpty);
      const bare = DocumentTypeMeta(code: 'x', label: 'X', labelPlural: 'X');
      expect(validateDocument(bare, saleDoc(amount: 'x'), post: true), isEmpty);
    });

    test('a table that does not store blank rows: those at its end are not '
        'checked, and a blank required cell says what it asks for', () {
      final json = {
        'code': 'opening_balance',
        'label': 'Введення залишків',
        'labelPlural': 'Введення залишків',
        'tables': [
          {
            'name': 'goods',
            'label': 'Грошові кошти',
            'skipsBlankRows': true,
            'fields': [
              {
                'name': 'qty',
                'label': 'Сума, грн',
                'kind': 'AMOUNT',
                'required': true,
                'blankText': 'вкажіть суму або 0, якщо залишку немає',
              },
              {'name': 'price', 'label': 'Каса', 'kind': 'STRING'},
            ],
          },
        ],
        'livr': {
          'post': {
            'tables': {
              'nested_object': {
                'goods': {
                  'list_of_objects': {
                    'qty': ['required', 'amount'],
                  },
                },
              },
            },
          },
        },
      };
      List<String> errors(List<Map<String, Object?>> rows) => [
        for (final m in validateDocument(
          DocumentTypeMeta.fromJson(json),
          saleDoc(goods: rows),
          post: true,
        ))
          '${m.field}: ${m.message}',
      ];
      expect(
        errors([
          {'qty': '0'},
          {'qty': null, 'price': ''},
        ]),
        isEmpty,
      );
      expect(
        errors([
          {},
          {'price': 'Основна'},
          {},
        ]),
        [
          for (final i in [0, 1])
            'goods[$i].qty: Грошові кошти, рядок ${i + 1}: вкажіть суму або 0, '
                'якщо залишку немає',
        ],
      );
    });

    test('catalog element: name and required data, groups formats only', () {
      final meta = CatalogTypeMeta.fromJson({
        'code': 'counterparty',
        'label': 'Контрагент',
        'labelPlural': 'Контрагенти',
        'fields': [
          {
            'name': 'edrpou',
            'label': 'Код ЄДРПОУ',
            'kind': 'STRING',
            'required': true,
          },
          {'name': 'creditLimit', 'label': 'Ліміт', 'kind': 'AMOUNT'},
        ],
        'livr': {
          'item': {
            'name': ['trim', 'required', 'string'],
            'data': {
              'nested_object': {
                'edrpou': ['trim', 'required', 'string'],
                'creditLimit': ['trim', 'amount'],
              },
            },
          },
          'group': {
            'name': ['trim', 'string'],
            'data': {
              'nested_object': {
                'edrpou': ['trim', 'string'],
                'creditLimit': ['trim', 'amount'],
              },
            },
          },
        },
      });
      final item = CatalogItem.fromJson({
        'name': ' ',
        'data': {'creditLimit': '1,2,3'},
      });
      expect(
        [
          for (final m in validateCatalogItem(meta, item))
            '${m.field}: ${m.message}',
        ],
        [
          'name: Не заповнено поле «Назва»',
          'data.edrpou: Не заповнено поле «Код ЄДРПОУ»',
          'data.creditLimit: Поле «Ліміт»: некоректна сума',
        ],
      );
      final group = CatalogItem.fromJson({
        'name': 'Постачальники',
        'isGroup': true,
        'data': <String, Object?>{},
      });
      expect(validateCatalogItem(meta, group), isEmpty);
    });

    test(
      'a schema with a rule unknown to the client is left to the server',
      () {
        expect(apiValidator({'v': 'some_future_rule'}), isNull);
      },
    );
  });
}
