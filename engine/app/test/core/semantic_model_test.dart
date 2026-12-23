// The client models read the whole semantic model of the server: attributes of
// fields, enum values, tables, document and catalog types and commands, with
// the wire names of the API.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/models/sections.dart';

JsonMap _field(JsonMap extra) => {
  'name': 'x',
  'label': 'Поле',
  'kind': 'STRING',
  ...extra,
};

void main() {
  group('FieldMeta', () {
    test('reads every semantic attribute', () {
      final f = FieldMeta.fromJson({
        'name': 'amount',
        'label': 'Сума у валюті',
        'kind': 'AMOUNT',
        'semantic': 'PERCENT',
        'constraints': {
          'maxLength': 12,
          'min': 0,
          'max': 100,
          'pattern': r'^\d{8}$',
        },
        'check': 'EDRPOU_OR_RNOKPP',
        'computed': true,
        'service': true,
        'role': 'AMOUNT',
        'summary': true,
        'facet': 'Оплата',
        'currencyOf': 'currency',
        'unitOf': 'unit',
        'multiple': true,
        'requiredWhen': {
          'field': 'operation',
          'in': ['TAX_PAYMENT'],
        },
        'readOnlyWhen': {
          'or': [
            {
              'field': 'filing',
              'notIn': ['', 'DRAFT'],
            },
            {
              'and': [
                {
                  'field': 'a',
                  'in': ['1'],
                },
                {
                  'field': 'b',
                  'in': ['2'],
                },
              ],
            },
          ],
        },
      });
      expect(f.semantic, FieldSemantic.percent);
      expect(f.constraints.maxLength, 12);
      expect(f.constraints.min, 0);
      expect(f.constraints.max, 100);
      expect(f.constraints.pattern, r'^\d{8}$');
      expect(f.check, FieldCheck.edrpouOrRnokpp);
      expect(f.check!.semantic, FieldSemantic.edrpouOrRnokpp);
      expect(f.computed, isTrue);
      expect(f.service, isTrue);
      expect(f.role, FieldRole.amount);
      expect(f.summary, isTrue);
      expect(f.facet, 'Оплата');
      expect(f.currencyOf, 'currency');
      expect(f.unitOf, 'unit');
      expect(f.multiple, isTrue);
      expect(f.requiredWhen!.field, 'operation');
      expect(f.requiredWhen!.anyOf, ['TAX_PAYMENT']);
      expect(f.readOnlyWhen!.or, hasLength(2));
      expect(f.readOnlyWhen!.or.first.notIn, ['', 'DRAFT']);
      expect(f.readOnlyWhen!.or.last.and, hasLength(2));
      expect(f.readOnlyWhen!.fields, ['filing', 'a', 'b']);
    });

    test('a field without the attributes has neutral values', () {
      final f = FieldMeta.fromJson(_field(const {}));
      expect(f.semantic, isNull);
      expect(f.constraints.isEmpty, isTrue);
      expect(f.check, isNull);
      expect(f.role, isNull);
      expect(
        (f.computed, f.service, f.summary, f.multiple),
        (false, false, false, false),
      );
      expect((f.hidden, f.skipOnTab, f.plain), (false, false, false));
      expect(f.requiredWhen, isNull);
      expect(f.readOnlyWhen, isNull);
    });

    test('an unknown enum value of a newer server is no value', () {
      final f = FieldMeta.fromJson(
        _field({'semantic': 'BARCODE', 'role': 'PROJECT', 'check': 'SWIFT'}),
      );
      expect((f.semantic, f.role, f.check), (null, null, null));
    });

    test('every wire value of the enums parses', () {
      // The generated list, in the order of the server; a password is
      // FieldMeta.masked of the client, no semantic.
      const semantics = [
        'EMAIL',
        'PHONE',
        'URL',
        'IBAN',
        'EDRPOU',
        'RNOKPP',
        'EDRPOU_OR_RNOKPP',
        'IPN',
        'YEAR',
        'CODE',
        'PERCENT',
        'CURRENCY_CODE',
        'TIME',
        'ADDRESS',
        'PERSON_NAME',
      ];
      expect([for (final s in FieldSemantic.values) s.wire], semantics);
      for (final s in semantics) {
        expect(FieldSemantic.parse(s), isNotNull, reason: s);
      }
      expect(
        [for (final r in FieldRole.values) r.wire],
        [
          'NUMBER',
          'DATE',
          'ORG',
          'COMMENT',
          'COUNTERPARTY',
          'CONTRACT',
          'WAREHOUSE',
          'AMOUNT',
          'CURRENCY',
          'OPERATION',
        ],
      );
      expect(
        [for (final o in ValueOutcome.values) o.wire],
        ['DONE', 'ATTENTION', 'FAILED', 'PENDING', 'NEUTRAL'],
      );
      expect(
        [for (final c in FieldCheck.values) c.wire],
        ['EDRPOU', 'RNOKPP', 'EDRPOU_OR_RNOKPP', 'IPN'],
      );
      expect(
        [for (final s in CommandScope.values) s.wire],
        ['ITEM', 'LIST', 'BATCH', 'TABLE'],
      );
      expect(
        [for (final s in StandardCommand.values) s.wire],
        ['CREATE', 'COPY', 'EDIT', 'MARK_DELETION', 'POST', 'UNPOST', 'PRINT'],
      );
      expect(
        [for (final k in RelatedKind.values) k.wire],
        ['CATALOG', 'DOCUMENT', 'REGISTER', 'REPORT'],
      );
    });

    group('the flags of the first model follow the semantic attributes', () {
      test('hidden: service, or the old flag', () {
        expect(FieldMeta.fromJson(_field({'service': true})).hidden, isTrue);
        expect(FieldMeta.fromJson(_field({'hidden': true})).hidden, isTrue);
        expect(FieldMeta.fromJson(_field({'hidden': true})).service, isFalse);
        expect(
          FieldMeta.fromJson(_field({'service': true}))
              .isVisibleIn(const <String, Object?>{}),
          isFalse,
        );
      });

      test('skipOnTab: computed, or the old flag', () {
        expect(
          FieldMeta.fromJson(_field({'computed': true})).skipOnTab,
          isTrue,
        );
        expect(
          FieldMeta.fromJson(_field({'skipOnTab': true})).skipOnTab,
          isTrue,
        );
        expect(
          FieldMeta.fromJson(_field({'skipOnTab': true})).computed,
          isFalse,
        );
      });

      test('plain: a number that is a year or a code, or the old flag', () {
        FieldMeta of(JsonMap extra) => FieldMeta.fromJson(_field(extra));
        expect(of({'kind': 'INT', 'semantic': 'YEAR'}).plain, isTrue);
        expect(of({'kind': 'INT', 'semantic': 'CODE'}).plain, isTrue);
        expect(of({'kind': 'INT', 'plain': true}).plain, isTrue);
        expect(of({'kind': 'INT', 'semantic': 'PERCENT'}).plain, isFalse);
        // A code kept as a string is written as is anyway.
        expect(of({'kind': 'STRING', 'semantic': 'CODE'}).plain, isFalse);
        expect(of({'kind': 'INT'}).plain, isFalse);
      });
    });

    test('toJson keeps every attribute (a field rebuilt from its JSON)', () {
      final json = <String, Object?>{
        'name': 'year',
        'label': 'Рік',
        'kind': 'INT',
        'required': true,
        'readOnly': false,
        'hint': 'Рік випуску',
        'hidden': true,
        'skipOnTab': true,
        'plain': true,
        'codeOf': 'hr.time_code',
        'multiple': true,
        'semantic': 'YEAR',
        'constraints': {'min': 1900, 'max': 2200},
        'check': 'IPN',
        'computed': true,
        'service': true,
        'role': 'DATE',
        'summary': true,
        'facet': 'Оплата',
        'currencyOf': 'currency',
        'unitOf': 'unit',
        'requiredWhen': {
          'field': 'kind',
          'in': ['A'],
        },
        'readOnlyWhen': {
          'field': 'state',
          'notIn': [''],
        },
        'enumValues': [
          {
            'value': 'DONE',
            'label': 'Виконано',
            'hint': 'Крок виконано',
            'outcome': 'DONE',
            'hiddenHint': 'Організація не веде облік запасів',
            'sets': {'kind': 'PURCHASE'},
          },
        ],
      };
      final again = FieldMeta.fromJson(FieldMeta.fromJson(json).toJson());
      expect(again.toJson(), json);
      expect(again.copyWith(readOnly: true).toJson(), {
        ...json,
        'readOnly': true,
      });
    });

    test('isRequiredIn: required, or requiredWhen over the form', () {
      final f = FieldMeta.fromJson(
        _field({
          'requiredWhen': {
            'field': 'operation',
            'in': ['TAX_PAYMENT'],
          },
        }),
      );
      expect(f.isRequiredIn({'operation': 'TAX_PAYMENT'}), isTrue);
      expect(f.isRequiredIn({'operation': 'OTHER'}), isFalse);
      // A field of the row wins over the header field of the same name.
      expect(
        f.isRequiredIn(
          {'operation': 'OTHER'},
          row: {'operation': 'TAX_PAYMENT'},
        ),
        isTrue,
      );
      expect(
        f.isRequiredIn(
          {'operation': 'TAX_PAYMENT'},
          row: const {'qty': '1'},
          rowFields: const {'qty'},
        ),
        isTrue,
      );
      expect(
        FieldMeta.fromJson(_field({'required': true})).isRequiredIn(const {}),
        isTrue,
      );
    });
  });

  group('Condition', () {
    bool holds(JsonMap condition, JsonMap form) =>
        Condition.fromJson(condition).holds((name) => form[name]);

    test('in: any of the values, compared by their string form', () {
      const c = {
        'field': 'x',
        'in': ['SALE', 'true', '20'],
      };
      expect(holds(c, {'x': 'SALE'}), isTrue);
      expect(holds(c, {'x': true}), isTrue);
      expect(holds(c, {'x': 20}), isTrue);
      expect(holds(c, {'x': 20.0}), isTrue);
      expect(holds(c, {'x': 'OTHER'}), isFalse);
      expect(holds(c, const {}), isFalse);
    });

    test('an empty value is "": absent, null, blank, an empty list', () {
      const c = {
        'field': 'x',
        'in': ['', 'true'],
      };
      expect(holds(c, const {}), isTrue);
      expect(holds(c, {'x': null}), isTrue);
      expect(holds(c, {'x': '  '}), isTrue);
      expect(holds(c, {'x': <Object?>[]}), isTrue);
      expect(holds(c, {'x': true}), isTrue);
      expect(holds(c, {'x': false}), isFalse);
    });

    test('notIn is the exact negation of in', () {
      const c = {
        'field': 'x',
        'notIn': ['', 'DRAFT'],
      };
      expect(holds(c, {'x': 'FILED'}), isTrue);
      expect(holds(c, {'x': 'DRAFT'}), isFalse);
      expect(holds(c, const {}), isFalse);
      // An object has no string form: in no list.
      expect(
        holds(c, {
          'x': {'a': 1},
        }),
        isTrue,
      );
      expect(
        holds(
          const {
            'field': 'x',
            'in': ['a'],
          },
          {
            'x': {'a': 1},
          },
        ),
        isFalse,
      );
    });

    test('and / or of nested conditions', () {
      const a = {
        'field': 'a',
        'in': ['1'],
      };
      const b = {
        'field': 'b',
        'in': ['2'],
      };
      expect(
        holds(
          {
            'and': [a, b],
          },
          {'a': 1, 'b': 2},
        ),
        isTrue,
      );
      expect(
        holds(
          {
            'and': [a, b],
          },
          {'a': 1, 'b': 3},
        ),
        isFalse,
      );
      expect(
        holds(
          {
            'or': [a, b],
          },
          {'a': 0, 'b': 2},
        ),
        isTrue,
      );
      expect(
        holds(
          {
            'or': [a, b],
          },
          {'a': 0, 'b': 0},
        ),
        isFalse,
      );
    });

    test('a malformed condition never holds', () {
      expect(holds(const {}, const {}), isFalse);
      expect(holds(const {'field': 'x'}, {'x': 1}), isFalse);
      expect(
        holds(
          const {
            'field': 'x',
            'in': ['1'],
            'notIn': ['2'],
          },
          {'x': 1},
        ),
        isFalse,
      );
      expect(
        holds(
          const {
            'in': ['1'],
          },
          {'x': 1},
        ),
        isFalse,
      );
    });

    test('the string form of numbers (LIVR 2.5 §2.2)', () {
      expect(Condition.conditionText(1.0), '1');
      expect(Condition.conditionText(-0.0), '0');
      expect(Condition.conditionText(100), '100');
      expect(Condition.conditionText(0.1), '0.1');
      expect(Condition.conditionText(-12.25), '-12.25');
      expect(Condition.conditionText(-3.0), '-3');
      expect(Condition.conditionText('x'), 'x');
      expect(Condition.conditionText(const [1]), isNull);
    });

    test('toJson gives the wire form back', () {
      const json = {
        'or': [
          {
            'field': 'a',
            'in': ['1'],
          },
          {
            'field': 'b',
            'notIn': ['2'],
          },
        ],
      };
      expect(Condition.fromJson(json).toJson(), json);
    });
  });

  group('EnumValue', () {
    test('outcome, hint, hiddenHint and sets', () {
      final v = EnumValue.fromJson({
        'value': 'TOLLING',
        'label': 'Переробка',
        'hint': 'Субрахунок 206',
        'outcome': 'ATTENTION',
        'visible': {'op': 'FLAG', 'name': 'hasProduction'},
        'hiddenHint': 'Організація не веде виробництво',
        'sets': {'kind': 'PURCHASE'},
      });
      expect(v.outcome, ValueOutcome.attention);
      expect(v.hint, 'Субрахунок 206');
      expect(v.hiddenHint, 'Організація не веде виробництво');
      expect(v.sets, {'kind': 'PURCHASE'});
    });

    test('an ordinary value has no outcome', () {
      final v = EnumValue.fromJson({'value': 'SALE', 'label': 'Продаж'});
      expect((v.outcome, v.hiddenHint), (null, null));
      expect(v.sets, isEmpty);
    });
  });

  group('TableMeta.shape', () {
    test('rows by default and for an explicit ROWS', () {
      expect(
        TableMeta.fromJson({'name': 'goods', 'label': 'Товари'}).shape.isMatrix,
        isFalse,
      );
      final rows = TableMeta.fromJson({
        'name': 'goods',
        'label': 'Товари',
        'shape': {'kind': 'ROWS'},
      });
      expect(rows.shape, same(TableShape.rows));
    });

    test('a matrix names its fields', () {
      final t = TableMeta.fromJson({
        'name': 'cells',
        'label': 'Табель',
        'fields': [
          {'name': 'employee', 'label': 'Працівник', 'kind': 'REF'},
        ],
        'shape': {
          'kind': 'MATRIX',
          'rowsBy': 'employee',
          'colsBy': 'date',
          'value': 'code',
          'details': ['hours'],
          'colsFrom': 'period',
          'multiple': true,
        },
      });
      final m = t.shape.matrix!;
      expect(t.shape.isMatrix, isTrue);
      expect((m.rowsBy, m.colsBy, m.value), ('employee', 'date', 'code'));
      expect(m.details, ['hours']);
      expect((m.colsFrom, m.multiple), ('period', true));
      expect(t.field('employee')!.label, 'Працівник');
      expect(t.field('nope'), isNull);
    });

    test('an unknown or incomplete shape is a list of rows', () {
      for (final shape in const [
        {'kind': 'TREE'},
        {'kind': 'MATRIX', 'rowsBy': 'employee'},
      ]) {
        final t = TableMeta.fromJson({
          'name': 't',
          'label': 'Т',
          'shape': shape,
        });
        expect(t.shape.isMatrix, isFalse, reason: '$shape');
      }
    });
  });

  group('commands', () {
    const post = {
      'id': 'post',
      'label': 'Провести',
      'scope': 'ITEM',
      'method': 'doc.post',
      'destructive': false,
      'irreversible': false,
      'standard': 'POST',
      'hint': 'Записати рухи документа (Ctrl+Enter)',
    };
    const unpost = {
      'id': 'unpost',
      'label': 'Скасувати проведення',
      'scope': 'ITEM',
      'method': 'doc.unpost',
      'destructive': true,
      'irreversible': true,
      'confirm': 'Скасувати проведення документа? Його рухи буде вилучено.',
      'standard': 'UNPOST',
      // The server tells the access of the method; the client reads none of it.
      'permission': 'document:{doc}:UNPOST',
    };
    const fill = {
      'id': 'inventory.count.fill',
      'label': 'Заповнити за обліковими залишками',
      'scope': 'ITEM',
      'method': 'inventory.count.fill',
      'needs': ['warehouse'],
      'destructive': false,
      'irreversible': false,
    };

    test('CommandMeta reads a standard command and a form command', () {
      final p = CommandMeta.fromJson(post);
      expect((p.id, p.label, p.method), ('post', 'Провести', 'doc.post'));
      expect((p.scope, p.standard), (CommandScope.item, StandardCommand.post));
      expect(
        (p.isStandard, p.destructive, p.irreversible),
        (true, false, false),
      );
      expect(p.hint, 'Записати рухи документа (Ctrl+Enter)');
      final u = CommandMeta.fromJson(unpost);
      expect((u.destructive, u.irreversible), (true, true));
      expect(u.confirm, startsWith('Скасувати проведення'));
      final f = CommandMeta.fromJson(fill);
      expect(f.isStandard, isFalse);
      expect(f.needs, ['warehouse']);
      expect(StandardCommand.markDeletion.id, 'markDeletion');
    });

    test('an unknown scope of a newer server is a command of an item', () {
      final c = CommandMeta.fromJson({...post, 'scope': 'WORKSPACE'});
      expect(c.scope, CommandScope.item);
    });

    test('a document type carries its actions, relations and requisites', () {
      final t = DocumentTypeMeta.fromJson({
        'code': 'stock_count',
        'label': 'Інвентаризація',
        'labelPlural': 'Інвентаризації',
        'module': 'inventory',
        'fields': [
          {
            'name': 'warehouse',
            'label': 'Склад',
            'kind': 'REF',
            'refType': 'warehouse',
            'role': 'WAREHOUSE',
          },
        ],
        'tables': <Object?>[],
        'basedOn': <Object?>[],
        'postable': true,
        'printable': true,
        'capabilities': ['STOCK_COUNT'],
        'hryvniaOnly': true,
        'standardFields': [
          {
            'name': 'number',
            'label': 'Номер',
            'kind': 'STRING',
            'role': 'NUMBER',
          },
          {'name': 'date', 'label': 'Дата', 'kind': 'DATE', 'role': 'DATE'},
          {
            'name': 'org',
            'label': 'Організація',
            'kind': 'REF',
            'refType': 'organization',
            'role': 'ORG',
          },
          {
            'name': 'comment',
            'label': 'Коментар',
            'kind': 'STRING',
            'role': 'COMMENT',
          },
        ],
        'related': [
          {'kind': 'REGISTER', 'code': 'stock', 'label': 'Запаси'},
          {
            'kind': 'REPORT',
            'code': 'document_movements',
            'param': 'document',
            'label': 'Рухи документа',
          },
          {
            'kind': 'DOCUMENT',
            'type': 'stock_write_off',
            'field': 'basis',
            'label': 'Списання',
          },
          {'kind': 'HOLOGRAM', 'label': 'Щось нове'},
        ],
        'actions': [post, unpost, fill],
        'commands': [
          {
            'method': 'inventory.count.fill',
            'label': 'Заповнити за обліковими залишками',
            'needs': ['warehouse'],
          },
        ],
        'totals': [
          {'key': 'fxDifference', 'label': 'Курсова різниця'},
        ],
      });
      expect(t.actions.map((a) => a.id), [
        'post',
        'unpost',
        'inventory.count.fill',
      ]);
      expect(t.action('unpost')!.destructive, isTrue);
      expect(t.action('nope'), isNull);
      expect(t.capabilities, ['STOCK_COUNT']);
      expect(t.hasCapability('STOCK_COUNT'), isTrue);
      expect(t.hryvniaOnly, isTrue);
      expect(t.standardFields.map((f) => f.name), [
        'number',
        'date',
        'org',
        'comment',
      ]);
      expect(t.fieldByRole(FieldRole.date)!.name, 'date');
      expect(t.fieldByRole(FieldRole.warehouse)!.name, 'warehouse');
      expect(t.fieldByRole(FieldRole.contract), isNull);
      expect(t.field('warehouse')!.role, FieldRole.warehouse);
      // A relation of an unknown kind is left out; the rest stay.
      expect(t.related.map((r) => r.kind), [
        RelatedKind.register,
        RelatedKind.report,
        RelatedKind.document,
      ]);
      expect(
        (t.related[1].code, t.related[1].param),
        ('document_movements', 'document'),
      );
      expect(
        (t.related[2].type, t.related[2].field),
        ('stock_write_off', 'basis'),
      );
      expect(t.totalLabels, {'fxDifference': 'Курсова різниця'});
      expect(t.commands.single.method, 'inventory.count.fill');
    });

    test('a catalog type carries its owner, search, summary and actions', () {
      final t = CatalogTypeMeta.fromJson({
        'code': 'contract',
        'label': 'Договір',
        'labelPlural': 'Договори',
        'hierarchical': false,
        'orgScoped': true,
        'module': 'engine',
        'creatable': true,
        'searchBy': ['code', 'name', 'number'],
        'presentation': '{code} {name}',
        'owner': {
          'field': 'counterparty',
          'types': ['counterparty'],
        },
        'related': [
          {
            'kind': 'CATALOG',
            'type': 'contract_addendum',
            'field': 'contract',
            'label': 'Додаткові угоди',
          },
        ],
        'actions': [
          {
            'id': 'create',
            'label': 'Створити',
            'scope': 'LIST',
            'method': 'catalog.new',
            'standard': 'CREATE',
          },
        ],
        'fields': [
          {
            'name': 'number',
            'label': 'Номер',
            'kind': 'STRING',
            'summary': true,
          },
          {'name': 'note', 'label': 'Примітка', 'kind': 'TEXT'},
        ],
      });
      expect(t.searchBy, ['code', 'name', 'number']);
      expect(t.presentation, '{code} {name}');
      expect(t.owner!.field, 'counterparty');
      expect(t.owner!.types, ['counterparty']);
      expect(t.related.single.kind, RelatedKind.catalog);
      expect(t.action('create')!.scope, CommandScope.list);
      expect(t.summaryFields.map((f) => f.name), ['number']);
    });

    test('a catalog type says the server composes the name', () {
      final t = CatalogTypeMeta.fromJson({
        'code': 'person',
        'label': 'Фізична особа',
        'nameComputed': true,
        'nameHint': 'Складається з прізвища, імені й по батькові',
      });
      expect(t.nameComputed, isTrue);
      expect(t.nameHint, 'Складається з прізвища, імені й по батькові');
    });

    test('older metadata without the new keys still parses', () {
      final d = DocumentTypeMeta.fromJson({'code': 'x', 'label': 'Х'});
      expect(d.actions, isEmpty);
      expect(d.related, isEmpty);
      expect(d.standardFields, isEmpty);
      expect(d.capabilities, isEmpty);
      expect(d.hryvniaOnly, isFalse);
      final c = CatalogTypeMeta.fromJson({'code': 'x', 'label': 'Х'});
      expect(c.actions, isEmpty);
      expect(c.related, isEmpty);
      expect(c.searchBy, isEmpty);
      expect((c.owner, c.presentation), (null, null));
      expect((c.nameComputed, c.nameHint), (false, null));
    });

    test('a processor of meta.sections carries its command', () {
      final item = SectionItem.fromJson({
        'kind': 'PROCESSOR',
        'code': 'vat_registry',
        'label': 'Реєстр ПН',
        'method': 'vat.registry',
        'actions': [
          {
            'id': 'run',
            'label': 'Реєстр ПН',
            'scope': 'LIST',
            'method': 'vat.registry',
          },
        ],
      })!;
      expect(item.actions.single.id, 'run');
      expect(item.actions.single.scope, CommandScope.list);
    });

    test('a report that is a register of accounting', () {
      final r = ReportMeta.fromJson({
        'code': 'trial_balance',
        'label': 'ОСВ',
        'registerForm': true,
      });
      expect(r.registerForm, isTrue);
      expect(
        ReportMeta.fromJson({'code': 'x', 'label': 'Х'}).registerForm,
        isFalse,
      );
    });
  });

  group('AvailableActions', () {
    test('entries by id, with the reason of unavailability', () {
      final a = AvailableActions.fromJson([
        {'id': 'edit', 'enabled': true},
        {'id': 'unpost', 'enabled': false, 'reason': 'Документ не проведено'},
      ]);
      expect(a.known, isTrue);
      expect(a.items.map((x) => x.id), ['edit', 'unpost']);
      expect(a.isEnabled('edit'), isTrue);
      expect(a.isEnabled('unpost'), isFalse);
      expect(a.reasonOf('unpost'), 'Документ не проведено');
      expect(a.reasonOf('edit'), isNull);
      expect(a.of(StandardCommand.unpost)!.enabled, isFalse);
      // A command the server did not list: the caller's default.
      expect(a['print'], isNull);
      expect(a.isEnabled('print'), isTrue);
      expect(a.isEnabled('print', orElse: false), isFalse);
    });

    test('an answer without the key is unknown, not «nothing allowed»', () {
      final a = AvailableActions.fromJson(null);
      expect(a.known, isFalse);
      expect(a.items, isEmpty);
      expect(a.isEnabled('post'), isTrue);
    });

    test('documents and catalog items carry them', () {
      final doc = Document.fromJson({
        'id': 'd1',
        'type': 'trade.sales_invoice',
        'org': 'o1',
        'date': '2026-03-15',
        'version': 2,
        'availableActions': [
          {'id': 'post', 'enabled': false, 'reason': 'Період закрито'},
        ],
      });
      expect(doc.availableActions.reasonOf('post'), 'Період закрито');
      // The server computes them: they are not sent back, an edit keeps them.
      expect(doc.toJson().containsKey('availableActions'), isFalse);
      expect(doc.extra.containsKey('availableActions'), isFalse);
      expect(
        doc.withHeaderValue('x', 1).availableActions.isEnabled('post'),
        isFalse,
      );
      expect(
        Document.fromJson({'type': 't', 'org': 'o'}).availableActions.known,
        isFalse,
      );
      final item = CatalogItem.fromJson({
        'id': 'c1',
        'name': 'ТОВ',
        'availableActions': [
          {'id': 'edit', 'enabled': true},
          {'id': 'markDeletion', 'enabled': true},
        ],
      });
      expect(item.availableActions.items, hasLength(2));
      expect(item.copyWith(name: 'ПП').availableActions.items, hasLength(2));
      expect(item.toJson().containsKey('availableActions'), isFalse);
    });
  });

  group('MetaModel', () {
    test('the whole model, without a version of its own (its etag is the '
        'version)', () {
      final m = MetaModel.fromJson({
        'livrVersion': '2.5',
        'livrRules': ['required', 'iban'],
        'documentTypes': [
          {'code': 'trade.sales_invoice', 'label': 'Реалізація'},
        ],
        'catalogTypes': [
          {'code': 'counterparty', 'label': 'Контрагент'},
        ],
        'reports': [
          {'code': 'trial_balance', 'label': 'ОСВ'},
        ],
        'subcontoKinds': [
          {'code': 'counterparty', 'label': 'Контрагенти'},
        ],
        'closingSteps': [
          {'code': 'assets.depreciation', 'label': 'Амортизація', 'order': 20},
        ],
        'policyOptions': [
          {
            'module': 'inventory',
            'moduleLabel': 'Запаси',
            'field': {
              'name': 'inventory.costing',
              'label': 'Метод',
              'kind': 'ENUM',
            },
          },
        ],
        'registers': [
          {'code': 'stock'},
        ],
        'infoRegisters': [
          {'code': 'prices'},
        ],
        'processors': [
          {'code': 'vat_registry'},
        ],
        'choicePredicates': [
          {'code': 'employedOn', 'target': 'employee', 'label': 'Працює'},
        ],
      });
      expect(m.livrVersion, '2.5');
      expect(m.livrRules, ['required', 'iban']);
      expect(m.documentType('trade.sales_invoice')!.label, 'Реалізація');
      expect(m.catalogType('counterparty')!.label, 'Контрагент');
      expect(m.report('trial_balance')!.label, 'ОСВ');
      expect(m.documentType('nope'), isNull);
      expect(m.subcontoKinds.single.code, 'counterparty');
      expect(m.closingSteps.single.order, 20);
      expect(m.policyOptions.single.field.name, 'inventory.costing');
      expect(
        (
          m.registers.length,
          m.infoRegisters.length,
          m.processors.length,
          m.choicePredicates.length,
        ),
        (1, 1, 1, 1),
      );
      expect(m.elements('closingSteps').single['code'], 'assets.depreciation');
    });
  });
}
