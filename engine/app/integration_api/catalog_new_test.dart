// `catalog.new` through
// LedgerApi against a live ledgerd with the demo data: the template of a new
// item created from a picker, the round trip through `catalog.save`, and the
// `creatable` flag of the catalog types.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('catalog.new', () {
    test('a contract from the «Договір» field of a sale: organization, '
        'counterparty and the default kind, nothing saved', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await server.findItem(
        'counterparty',
        (c) => c.name == 'ТОВ «Офіс-Центр»',
      );
      final suffix = LiveServer.uniqueSuffix();
      final before = await api.catalogList(type: 'contract', limit: 500);
      final ChoiceRequest choice = (
        form: ChoiceForm.document('trade.sales_invoice'),
        field: 'contract',
        table: null,
        org: org,
        date: null,
        values: {'counterparty': office.id},
        row: null,
      );

      final item = await api.catalogNew(
        'contract',
        org: org,
        choice: choice,
        name: '  Договір $suffix ',
      );
      expect(item.isNew, isTrue);
      expect(item.name, 'Договір $suffix');
      expect(item.data['org'], org);
      expect(item.data['counterparty'], office.id);
      expect(item.data[r'counterparty$'], 'ТОВ «Офіс-Центр»');
      expect(item.data['kind'], 'SALE');
      expect(item.data[r'kind$'], 'З покупцем');
      final after = await api.catalogList(type: 'contract', limit: 500);
      expect(after.total, before.total, reason: 'catalog.new saves nothing');

      // The card saves the template as it is; the field's picker offers it.
      final saved = await api.catalogSave('contract', item);
      expect(saved.id, isNotNull);
      final offered = await api.catalogList(
        type: 'contract',
        org: org,
        choice: choice,
        search: suffix,
      );
      expect(offered.items.map((i) => i.id), [saved.id]);
    });

    test('a purchase contract gets the first allowed kind and the choice narrowed to the allowed ones', () async {
      final api = server!.api;
      final org = await server.orgId();
      final office = await server.findItem(
        'counterparty',
        (c) => c.name == 'ТОВ «Офіс-Центр»',
      );
      final item = await api.catalogNew(
        'contract',
        choice: (
          form: ChoiceForm.document('trade.purchase_receipt'),
          field: 'contract',
          table: null,
          org: org,
          date: null,
          values: {'counterparty': office.id},
          row: null,
        ),
      );
      expect(item.data['counterparty'], office.id);
      // The picker allows «З постачальником» and «Інший» (1C «параметри
      // вибору»): the first one is filled and the choice of the field is
      // narrowed to the two.
      expect(item.data['kind'], 'PURCHASE');
      expect(item.optionsOf('kind'), ['PURCHASE', 'OTHER']);
    });

    test('parameter errors come together with code 1001', () async {
      final rpc = server!.rpc;
      await expectLater(
        rpc.call('catalog.new', {'org': 'x', 'isGroup': 'maybe'}),
        throwsA(
          isA<RpcException>()
              .having((e) => e.isValidation, 'validation', isTrue)
              .having((e) => e.messages.map((m) => m.field).toSet(), 'fields', {
                'type',
                'org',
                'isGroup',
              }),
        ),
      );
    });

    test(
      'organizations and tax offices are not created from a picker',
      () async {
        final types = await server!.api.catalogTypes();
        bool creatable(String code) =>
            types.firstWhere((t) => t.code == code).creatable;
        expect(creatable('organization'), isFalse);
        expect(creatable('tax_office'), isFalse);
        expect(creatable('counterparty'), isTrue);
        expect(creatable('contract'), isTrue);
        expect(creatable('item'), isTrue);
      },
    );
  }, skip: skip);
}
