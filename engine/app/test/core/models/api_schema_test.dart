// `SchemaBuilder` turns a JSON Schema of the API with the project's extensions
// into a tree of fields with every rule in words. The real schemas come from
// the fixtures of «Опис API».
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/api_docs.dart';
import 'package:oblik/core/models/api_schema.dart';
import 'package:oblik/core/models/condition.dart';

import '../../features/api_docs/api_docs_fixtures.dart';

SchemaNode _field(List<SchemaNode> nodes, String path) => nodes
    .expand((n) => n.all)
    .firstWhere(
      (n) => n.path == path,
      orElse: () => throw StateError('немає поля $path'),
    );

void main() {
  group('a real document body (doc:trade.sales_invoice)', () {
    final save = ApiSchemaDoc.fromJson(
      apiFixture('api.schema.doc.sales_invoice'),
    );
    final post = ApiSchemaDoc.fromJson(
      apiFixture('api.schema.doc.sales_invoice.post'),
    );
    List<SchemaNode> fields(ApiSchemaDoc doc) =>
        SchemaBuilder.ofComponents(doc.components).fields(doc.schema);

    test('the roots are the fields of the envelope; header and tables '
        'have their own', () {
      final nodes = fields(save);
      expect(
        nodes.map((n) => n.name),
        containsAllInOrder(['type', 'org', 'date', 'header', 'tables']),
      );
      expect(
        _field(nodes, 'type').rules,
        contains('завжди "trade.sales_invoice"'),
      );
      final org = _field(nodes, 'org');
      expect(org.type, 'Id');
      expect(org.required, isTrue);
      expect(org.typeHint, contains('UUID'));
      expect(_field(nodes, 'header').children, isNotEmpty);
      // An array of objects gives its fields to the list itself.
      final goods = _field(nodes, 'tables.goods');
      expect(goods.type, 'array<object>');
      expect(goods.title, 'Товари');
      expect(_field(nodes, 'tables.goods[].qty').type, 'Qty | null');
    });

    test('a reference: the named type, «or null», the catalog it leads to', () {
      final counterparty = _field(fields(save), 'header.counterparty');
      expect(counterparty.type, 'Id | null');
      expect(counterparty.title, 'Покупець');
      expect(
        counterparty.rules,
        contains('посилання на довідник «counterparty»'),
      );
      expect(counterparty.link, 'catalog:counterparty');
    });

    test('an enumeration: the values with their names; null is not a '
        'value', () {
      final vatMode = _field(fields(save), 'header.vatMode');
      expect(vatMode.type, 'string | null');
      expect(
        [for (final v in vatMode.enumValues) '${v.value}=${v.label}'],
        [
          'INCLUDED=Ціни включають ПДВ',
          'EXCLUDED=ПДВ зверху ціни',
          'NONE=Без ПДВ',
        ],
      );
      expect(
        vatMode.rules,
        contains('показується, коли поле «orgVatPayer» — одне з: порожнє, так'),
      );
    });

    test('computed, read-only and hidden fields say so', () {
      final nodes = fields(save);
      final amount = _field(nodes, 'tables.goods[].amount');
      expect(amount.computed, isTrue);
      expect(amount.readOnly, isTrue);
      expect(
        amount.rules,
        contains('рахує сервер: у запиті можна не надсилати'),
      );
      final service = _field(nodes, 'header.orgVatPayer');
      expect(service.hidden, isTrue);
    });

    test('required for posting: a mark without a purpose, «обов\'язкове» '
        'with POST', () {
      final draft = _field(fields(save), 'header.counterparty');
      expect(draft.required, isFalse);
      expect(draft.requiredFor, 'для проведення');
      final posted = _field(fields(post), 'header.counterparty');
      expect(posted.required, isTrue);
      expect(posted.requiredFor, isNull);
    });
  });

  group('a real method (closing.month.close)', () {
    final doc = ApiMethodDoc.fromJson(
      apiFixture('api.method.closing.month.close'),
    );
    final builder = SchemaBuilder.ofComponents(doc.components);

    test('params: the name, the label, required and the LIVR rules in '
        'words', () {
      final params = builder.params(doc.params);
      final org = params.firstWhere((p) => p.name == 'org');
      expect(org.title, 'Організація');
      expect(org.required, isTrue);
      expect(org.type, 'Id');
      expect(
        org.rules,
        contains('перевірка: обов\'язкове; ідентифікатор (UUID)'),
      );
      final period = params.firstWhere((p) => p.name == 'period');
      expect(period.type, 'Period');
      expect(period.rules.join('\n'), contains('місяць РРРР-ММ'));
    });

    test('the result: its shared schemas are opened in place', () {
      final result = builder.root('result', doc.result['schema']);
      expect(result.children, isNotEmpty);
      // Every field is reachable and no `$ref` is left unread.
      expect(result.all.every((n) => n.type.isNotEmpty), isTrue);
    });
  });

  group('the keywords of the schemas', () {
    SchemaNode build(
      Object? schema, {
      Map<String, Object?> shared = const {},
    }) => SchemaBuilder(schemas: shared).root('x', schema);

    test('oneOf of constants is an enumeration with what each value '
        'means', () {
      final node = build({
        'oneOf': [
          {
            'type': 'string',
            'enum': ['STRING', 'TEXT'],
          },
          {
            'type': 'string',
            'const': 'PERIOD',
            'description': 'Month "YYYY-MM"',
          },
        ],
      });
      expect(node.type, 'string');
      expect(node.enumValues.map((v) => v.value), ['STRING', 'TEXT', 'PERIOD']);
      expect(node.enumValues.last.description, 'Month "YYYY-MM"');
      expect(node.children, isEmpty);
    });

    test('oneOf of objects: a child per variant', () {
      final node = build({
        'oneOf': [
          {
            'type': 'object',
            'properties': {
              'op': {'const': 'ALWAYS'},
            },
          },
          {
            'type': 'object',
            'properties': {
              'op': {'const': 'FLAG'},
              'name': {'type': 'string'},
            },
          },
        ],
      });
      expect(node.type, 'oneOf');
      expect(node.children.map((c) => c.name), ['варіант 1', 'варіант 2']);
      expect(node.children.last.children.map((c) => c.name), ['op', 'name']);
    });

    test('allOf merges the members; if / then is counted, not lost', () {
      final node = build({
        'type': 'object',
        'properties': {
          'type': {'type': 'string'},
        },
        'allOf': [
          {
            'properties': {
              'org': {'type': 'string'},
            },
            'required': ['org'],
          },
          {
            'if': {
              'properties': {
                'type': {'const': 'a'},
              },
            },
            'then': {
              'required': ['x'],
            },
          },
        ],
      });
      expect(node.children.map((c) => c.name), containsAll(['type', 'org']));
      expect(node.children.firstWhere((c) => c.name == 'org').required, isTrue);
      expect(node.rules, contains('умовні правила (if / then): 1'));
    });

    test('a tuple: a child per position', () {
      final node = build({
        'type': 'array',
        'items': [
          {'type': 'string'},
          {'type': 'boolean'},
        ],
        'minItems': 2,
        'maxItems': 2,
      });
      expect(node.type, 'array<string, boolean>');
      expect(node.children.map((c) => c.name), ['[0]', '[1]']);
      expect(node.rules, contains('елементів: 2'));
    });

    test('a schema that refers to itself is cut at the second level', () {
      final node = build(
        {r'$ref': '#/components/schemas/Condition'},
        shared: {
          'Condition': {
            'type': 'object',
            'properties': {
              'field': {'type': 'string'},
              'and': {
                'type': 'array',
                'items': {r'$ref': '#/components/schemas/Condition'},
              },
            },
          },
        },
      );
      final and = node.children.firstWhere((c) => c.name == 'and');
      expect(and.type, 'array<Condition>');
      expect(and.children, isEmpty);
      expect(
        and.rules,
        contains('елемент: та сама схема «Condition», що вище'),
      );
    });

    test('a component the answer does not carry is a link, not an '
        'error', () {
      final builder = SchemaBuilder();
      final node = builder.root('fields', {
        'type': 'array',
        'items': {r'$ref': '#/components/schemas/FieldMeta'},
      });
      expect(node.type, 'array<FieldMeta>');
      expect(builder.unresolved, {'schema:FieldMeta'});
      // The link sits on the items; the list repeats what they are.
      expect(node.rules, contains('елемент: опис — у схемі «FieldMeta»'));
    });

    test('a reference into the body of a type: the body is what '
        'api.schema gives', () {
      final builder = SchemaBuilder();
      final node = builder.root('org', {
        r'$ref': '#/components/schemas/catalog:organization/properties/data',
      });
      expect(node.link, 'catalog:organization');
      expect(builder.unresolved, {'catalog:organization'});
      final resolved =
          SchemaBuilder(
            schemas: {
              'catalog:organization': {
                'properties': {
                  'data': {
                    'type': 'object',
                    'properties': {
                      'edrpou': {'type': 'string', 'title': 'ЄДРПОУ'},
                    },
                  },
                },
              },
            },
          ).root('org', {
            r'$ref':
                '#/components/schemas/catalog:organization/properties/data',
          });
      expect(resolved.children.single.title, 'ЄДРПОУ');
    });

    test('limits, formats and the other extensions in words', () {
      final node = build({
        'type': 'string',
        'pattern': r'^\d{2,6}$',
        'maxLength': 6,
        'default': '361',
        'x-semantic': 'IBAN',
        'x-multiline': true,
        'x-requiredWhen': {
          'field': 'operation',
          'in': ['SALE'],
        },
        'x-readOnlyWhen': {
          'or': [
            {
              'field': 'status',
              'in': ['POSTED'],
            },
            {
              'field': 'locked',
              'notIn': ['', 'false'],
            },
          ],
        },
        'x-ref': {
          'subcontoOf': {'accountField': 'account', 'index': 2},
        },
        'examples': ['361'],
      });
      expect(
        node.rules,
        containsAll([
          'типово: "361"',
          r'шаблон: ^\d{2,6}$',
          'не довше 6 символів',
          'зміст: IBAN',
          'багаторядковий текст',
          'аналітика 2 рахунку з поля «account»',
          'обов\'язкове, коли поле «operation» — SALE',
          'лише для читання, коли поле «status» — POSTED або '
              'поле «locked» — жодне з: порожнє, ні',
          'приклад: "361"',
        ]),
      );
    });

    test('the moment, the conditions and the source of the values: one '
        'language', () {
      final node = build({
        'type': 'object',
        'properties': {
          'counterparty': {'type': 'string', 'x-required': 'POST'},
          'edrpou': {'type': 'string', 'x-required': 'ITEM'},
          'dim': {
            'type': 'string',
            'x-visibleWhen': {
              'field': 'kind',
              'in': ['A'],
            },
            'x-valuesFrom': {
              'method': 'meta.registers',
              'dependsOn': 'register',
            },
          },
          'register': {
            'type': 'string',
            'x-valuesFrom': {'method': 'meta.registers'},
          },
        },
      });
      SchemaNode child(String name) =>
          node.children.singleWhere((c) => c.name == name);
      expect(child('counterparty').requiredFor, 'для проведення');
      expect(child('edrpou').requiredFor, 'для елемента');
      expect(child('dim').requiredFor, isNull);
      expect(
        child('dim').rules,
        containsAll([
          'показується, коли поле «kind» — A',
          'значення — з meta.registers, за полем «register»',
        ]),
      );
      expect(child('register').rules, contains('значення — з meta.registers'));
    });

    test('a schema that is not a schema names the place', () {
      expect(
        () => build({
          'type': 'object',
          'properties': {'a': 5},
        }),
        throwsA(
          isA<SchemaFormatException>().having(
            (e) => e.message,
            'message',
            contains('«x.a»'),
          ),
        ),
      );
      expect(
        () => build({r'$ref': 'other.json#/Id'}),
        throwsA(isA<SchemaFormatException>()),
      );
    });
  });

  test('table descriptions of a result (x-tables) are trees of columns', () {
    final doc = ApiMethodDoc.fromJson(
      apiFixture('api.method.vat.erpnStatus.list'),
    );
    expect(doc.tables, isNotEmpty);
    final tables = SchemaBuilder().tables(doc.tables);
    expect(tables.single.title, 'Податкові накладні й розрахунки коригування');
    final docId = tables.single.children.firstWhere((c) => c.name == 'docId');
    expect(docId.title, 'Документ');
    expect(docId.type, 'REF');
    expect(docId.rules, contains('посилання на документ'));
  });

  test('LIVR rules in words, in the order of the server', () {
    expect(
      livrInWords([
        'trim',
        'required',
        'string',
        {'max_length': 200},
      ]),
      [
        'пробіли по краях відкидаються',
        'обов\'язкове',
        'рядок',
        'не довше 200 символів',
      ],
    );
    expect(livrInWords('boolean'), ['так або ні (true / false)']);
    expect(
      livrInWords([
        {'default': 'SUMMARY'},
        {
          'one_of': ['SUMMARY', 'FULL'],
        },
      ]),
      ['типово: "SUMMARY"', 'одне з: SUMMARY, FULL'],
    );
    expect(
      livrInWords({
        'list_of': [
          'required',
          {
            'one_of': ['METHOD', 'GUIDE'],
          },
        ],
      }),
      ['список; кожен елемент: обов\'язкове, одне з: METHOD, GUIDE'],
    );
    expect(
      livrInWords({
        'nested_object': {'id': 'uuid', 'code': 'string'},
      }),
      ['об\'єкт з полями: id, code'],
    );
    expect(
      livrInWords({
        'number_between': [1, 50],
      }),
      ['від 1 до 50'],
    );
    // A rule this client does not know stays as written.
    expect(livrInWords('brand_new'), ['brand_new']);
    expect(
      livrInWords({
        'brand_new': [1, 2],
      }),
      ['brand_new: [1,2]'],
    );
    expect(livrInWords(null), isEmpty);
  });

  test('a condition in words', () {
    expect(
      conditionInWords(const Condition.fieldIn('kind', ['A', 'B'])),
      'поле «kind» — одне з: A, B',
    );
    expect(
      conditionInWords(const Condition.fieldNotIn('kind', [''])),
      'поле «kind» — не порожнє',
    );
    expect(
      conditionInWords(
        const Condition.all([
          Condition.fieldIn('a', ['true']),
          Condition.any([
            Condition.fieldIn('b', ['1']),
            Condition.fieldIn('c', ['2']),
          ]),
        ]),
      ),
      'поле «a» — так і (поле «b» — 1 або поле «c» — 2)',
    );
  });
}
