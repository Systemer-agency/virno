// The parties of a document as data (the contract «точно, для сервера й
// клієнта»): the client reads `<field>$role`, `<field>$role$`, `parties`,
// `x-party` and the rows of `doc.list {party}`, never sends the roles back, and
// still works with a server that sends none of this.
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/api_schema.dart';
import 'package:oblik/core/models/models.dart';

import '../support/fake_rpc.dart';
import '../support/fixtures.dart';

/// A bank payment as the server answers `doc.get`.
JsonMap _payment() => {
  'id': paymentId,
  'type': 'cash.bank_payment',
  'org': orgId,
  'number': 'СБ-000007',
  'date': '2026-03-20',
  'status': 'DRAFT',
  'version': 2,
  'header': {
    'operation': 'SUPPLIER_PAYMENT',
    'counterparty': alphaId,
    r'counterparty$': 'ТОВ «Альфа»',
    r'counterparty$role': 'SUPPLIER',
    r'counterparty$role$': 'Постачальник',
    'amount': '1200.00',
  },
  'tables': {
    'withholdings': [
      {
        'recipient': betaId,
        r'recipient$': 'ТОВ «Бета»',
        r'recipient$role': 'PAYEE',
        r'recipient$role$': 'Отримувач утримання',
        'amount': '100.00',
      },
    ],
  },
  'totals': {'total': '1200.00'},
  'parties': [
    {
      'field': 'counterparty',
      'table': null,
      'row': null,
      'role': 'SUPPLIER',
      r'role$': 'Постачальник',
      'side': 'SUPPLIER',
      'settles': true,
      'id': alphaId,
      'name': 'ТОВ «Альфа»',
    },
    {
      'field': 'recipient',
      'table': 'withholdings',
      'row': 0,
      'role': 'PAYEE',
      r'role$': 'Отримувач утримання',
      'side': null,
      'settles': false,
      'id': betaId,
      'name': 'ТОВ «Бета»',
    },
  ],
};

JsonMap _wire(JsonMap m) => asJsonMap(jsonDecode(jsonEncode(m)));

void main() {
  group('Document', () {
    test('reads the roles of the parties and their list', () {
      final d = Document.fromJson(_wire(_payment()));
      expect(d.header[partyRoleKey('counterparty')], 'SUPPLIER');
      expect(partyRoleLabelIn(d.header, 'counterparty'), 'Постачальник');
      expect(
        partyRoleLabelIn(d.rows('withholdings').single, 'recipient'),
        'Отримувач утримання',
      );
      expect(d.parties.map((p) => p.field), ['counterparty', 'recipient']);
      final deal = d.parties.first;
      expect(deal.table, isNull);
      expect(deal.row, isNull);
      expect(deal.role, 'SUPPLIER');
      expect(deal.roleLabel, 'Постачальник');
      expect(deal.side, PartySide.supplier);
      expect(deal.settles, isTrue);
      expect(deal.id, alphaId);
      expect(deal.name, 'ТОВ «Альфа»');
      final extra = d.parties.last;
      expect((extra.table, extra.row), ('withholdings', 0));
      expect(extra.side, isNull);
      expect(extra.settles, isFalse);
      // `parties` is not an unknown key kept for the way back
      expect(d.extra.containsKey('parties'), isFalse);
    });

    test('never sends the roles and the parties back; the representations '
        'travel as before', () {
      final back = Document.fromJson(_wire(_payment())).toJson();
      expect(back.containsKey('parties'), isFalse);
      final header = asJsonMap(back['header']);
      expect(header.keys, isNot(contains(r'counterparty$role')));
      expect(header.keys, isNot(contains(r'counterparty$role$')));
      expect(header[r'counterparty$'], 'ТОВ «Альфа»');
      expect(header['counterparty'], alphaId);
      final row = asJsonMap(
        asJsonList(asJsonMap(back['tables'])['withholdings']).single,
      );
      expect(row.keys, isNot(contains(r'recipient$role')));
      expect(row.keys, isNot(contains(r'recipient$role$')));
      expect(row[r'recipient$'], 'ТОВ «Бета»');
    });

    test('the roles and the parties survive an edit until the next answer', () {
      final d = Document.fromJson(_wire(_payment()));
      final edited = d.withHeaderValue('amount', '1300.00');
      expect(edited.parties, hasLength(2));
      expect(partyRoleLabelIn(edited.header, 'counterparty'), 'Постачальник');
    });

    test('an older server: no roles, no parties, the same document', () {
      final d = Document.fromJson(_wire(invoiceJson()));
      expect(d.parties, isEmpty);
      expect(partyRoleLabelIn(d.header, 'counterparty'), isNull);
      expect(d.partyName(), 'ТОВ «Альфа»');
      expect(d.partyName(salesInvoiceType), 'ТОВ «Альфа»');
    });

    test('the name of the party of the deal: the settling party first', () {
      final d = Document.fromJson(
        _wire({
          ..._payment(),
          'header': {
            r'counterparty$': 'ТОВ «Альфа» (у шапці)',
            'counterparty': alphaId,
          },
        }),
      );
      expect(d.partyName(), 'ТОВ «Альфа»');
      // A payroll document: its type has no party to a deal.
      const payroll = DocumentTypeMeta(
        code: 'payroll',
        label: 'Нарахування зарплати',
        labelPlural: 'Нарахування зарплати',
      );
      expect(
        Document.fromJson(_wire(invoiceJson())).partyName(payroll),
        isEmpty,
      );
    });
  });

  group('FieldMeta.party', () {
    test('x-party of the schema and party of the model, the same shape', () {
      for (final key in ['x-party', 'party']) {
        final f = FieldMeta.fromJson({
          'name': 'counterparty',
          'label': 'Контрагент',
          'kind': 'REF',
          'refType': 'counterparty',
          key: {
            'role': null,
            'roleByOperation': {
              'SUPPLIER_PAYMENT': 'SUPPLIER',
              'CUSTOMER_REFUND': 'BUYER',
            },
            'side': null,
            'settles': true,
            'extra': false,
          },
        });
        final p = f.party!;
        expect(p.role, isNull, reason: key);
        expect(p.roleByOperation, {
          'SUPPLIER_PAYMENT': 'SUPPLIER',
          'CUSTOMER_REFUND': 'BUYER',
        });
        expect(p.followsOperation, isTrue);
        expect(p.settles, isTrue);
        expect(p.extra, isFalse);
        expect(FieldMeta.fromJson(f.toJson()).toJson(), f.toJson());
      }
    });

    test('a declared role with a side', () {
      final f = FieldMeta.fromJson({
        'name': 'counterparty',
        'label': 'Покупець',
        'kind': 'REF',
        'x-party': {'role': 'BUYER', 'side': 'CUSTOMER', 'settles': true},
      });
      expect(f.party!.role, 'BUYER');
      expect(f.party!.side, PartySide.customer);
      expect(f.party!.followsOperation, isFalse);
    });

    test('an older server: no party', () {
      final f = FieldMeta.fromJson({
        'name': 'counterparty',
        'label': 'Контрагент',
        'kind': 'REF',
      });
      expect(f.party, isNull);
      expect(f.toJson().containsKey('party'), isFalse);
    });

    test('the label follows the role of the instance only when the role '
        'follows the operation', () {
      final byOperation = FieldMeta.fromJson({
        'name': 'counterparty',
        'label': 'Контрагент',
        'kind': 'REF',
        'party': {
          'roleByOperation': {'SUPPLIER_PAYMENT': 'SUPPLIER'},
          'settles': true,
        },
      });
      expect(
        byOperation.labelledByRoleIn({
          r'counterparty$role$': 'Постачальник',
        }).label,
        'Постачальник',
      );
      // A draft without an operation: the role is null, so the field keeps its
      // own label.
      expect(
        byOperation.labelledByRoleIn({r'counterparty$role$': null}).label,
        'Контрагент',
      );
      expect(byOperation.labelledByRoleIn(const {}).label, 'Контрагент');
      final declared = FieldMeta.fromJson({
        'name': 'counterparty',
        'label': 'Покупець',
        'kind': 'REF',
        'party': {'role': 'BUYER', 'settles': true},
      });
      expect(
        declared.labelledByRoleIn({
          r'counterparty$role$': 'Покупець (ПДВ)',
        }).label,
        'Покупець',
      );
    });
  });

  group('DocumentTypeMeta', () {
    JsonMap field(String name, {JsonMap? party, String? role}) => {
      'name': name,
      'label': name,
      'kind': 'REF',
      'refType': 'counterparty',
      'party': ?party,
      'role': ?role,
    };

    test('the party of the deal: the settling field', () {
      final m = DocumentTypeMeta.fromJson({
        'code': 'trade.customs_declaration',
        'label': 'МД',
        'fields': [
          field('broker', party: {'role': 'BROKER', 'extra': true}),
          field('counterparty', party: {'role': 'CUSTOMS', 'settles': true}),
        ],
        'tables': [
          {
            'name': 'rows',
            'label': 'Рядки',
            'fields': [
              field('payee', party: {'role': 'PAYEE', 'extra': true}),
            ],
          },
        ],
      });
      expect(m.settlingParty?.name, 'counterparty');
      expect(
        [for (final p in m.partyFields) '${p.table}.${p.field.name}'],
        ['null.broker', 'null.counterparty', 'rows.payee'],
      );
    });

    test('an older server: the requisite «Контрагент», else the field of '
        'the deal', () {
      final byRole = DocumentTypeMeta.fromJson({
        'code': 'x',
        'fields': [field('counterparty', role: 'COUNTERPARTY')],
      });
      expect(byRole.settlingParty?.name, 'counterparty');
      expect(byRole.partyFields, isEmpty);
      final byName = DocumentTypeMeta.fromJson({
        'code': 'x',
        'fields': [field('counterparty')],
      });
      expect(byName.settlingParty?.name, dealPartyField);
      final none = DocumentTypeMeta.fromJson({
        'code': 'x',
        'fields': [field('employee')],
      });
      expect(none.settlingParty, isNull);
    });
  });

  group('DocListItem', () {
    JsonMap row([JsonMap more = const {}]) => {
      'id': 'd1',
      'type': 'cash.bank_payment',
      'typeLabel': 'Списання з банківського рахунку',
      'number': 'СБ-7',
      'date': '2026-03-20',
      'status': 'POSTED',
      'total': '1200.00',
      'counterparty': alphaId,
      r'counterparty$': 'ТОВ «Альфа»',
      ...more,
    };

    test('a row of doc.list {party}: the role of the party asked about', () {
      final i = DocListItem.fromJson(
        row({
          'partyRole': 'PAYEE',
          r'partyRole$': 'Отримувач утримання',
          'partyField': 'recipient',
          r'counterparty$role': 'SUPPLIER',
          r'counterparty$role$': 'Постачальник',
        }),
      );
      expect(i.partyRole, 'PAYEE');
      expect(i.partyRoleLabel, 'Отримувач утримання');
      expect(i.partyField, 'recipient');
    });

    test('a row of the journal: the role of the party of the deal', () {
      final i = DocListItem.fromJson(
        row({
          r'counterparty$role': 'SUPPLIER',
          r'counterparty$role$': 'Постачальник',
        }),
      );
      expect(i.partyRole, 'SUPPLIER');
      expect(i.partyRoleLabel, 'Постачальник');
      expect(i.partyField, isNull);
    });

    test('an older server: no role', () {
      final i = DocListItem.fromJson(row());
      expect(i.partyRole, isNull);
      expect(i.partyRoleLabel, isNull);
      expect(i.counterparty, 'ТОВ «Альфа»');
    });
  });

  test('doc.list sends party and partyRole only when asked', () async {
    final rpc = FakeRpc()
      ..on('doc.list', (_) => {'items': <Object?>[], 'total': 0});
    final api = LedgerApi(rpc);
    await api.docList(org: orgId, party: alphaId, partyRole: 'SUPPLIER');
    expect(rpc.lastParams('doc.list')['party'], alphaId);
    expect(rpc.lastParams('doc.list')['partyRole'], 'SUPPLIER');
    expect(rpc.lastParams('doc.list').containsKey('counterparty'), isFalse);
    await api.docList(org: orgId, counterparty: alphaId);
    expect(rpc.lastParams('doc.list').containsKey('party'), isFalse);
    expect(rpc.lastParams('doc.list').containsKey('partyRole'), isFalse);
  });

  test('«Опис API» says the role of a party field (x-party)', () {
    final node = SchemaBuilder().root('counterparty', {
      'type': 'string',
      'title': 'Покупець',
      'x-party': {
        'role': 'BUYER',
        'side': 'CUSTOMER',
        'settles': true,
        'extra': false,
      },
    });
    expect(
      node.rules,
      contains(
        'сторона документа (doc.list {party}): роль BUYER; бік CUSTOMER; '
        'сторона угоди — doc.list {counterparty}',
      ),
    );
    final byOperation = SchemaBuilder().root('counterparty', {
      'type': 'string',
      'x-party': {
        'role': null,
        'roleByOperation': {'SUPPLIER_PAYMENT': 'SUPPLIER'},
        'settles': true,
      },
    });
    expect(
      byOperation.rules.join('\n'),
      contains('роль за операцією: SUPPLIER_PAYMENT → SUPPLIER'),
    );
  });
}
