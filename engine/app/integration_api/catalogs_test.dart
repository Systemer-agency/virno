// Catalog CRUD through LedgerApi against a live ledgerd.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;
  final suffix = LiveServer.uniqueSuffix();

  group('catalogs', () {
    test('every catalog type lists its items', () async {
      final api = server!.api;
      final org = await server.orgId();
      for (final t in await api.catalogTypes()) {
        final page = await api.catalogList(
          type: t.code,
          org: t.orgScoped ? org : null,
          limit: 5,
        );
        expect(page.total >= page.items.length, isTrue, reason: t.code);
        for (final i in page.items) {
          expect(i.id, isNotNull, reason: t.code);
          expect(i.display, isNotEmpty, reason: t.code);
        }
      }
      // The demo organization has its own bank account and employees.
      final banks = await api.catalogList(type: 'bank_account', org: org);
      expect(banks.items, isNotEmpty);
      for (final b in banks.items) {
        expect(b.data['org'], org);
        expect(b.data['iban'].toString(), startsWith('UA'));
      }
    });

    test('create → get → update → search → mark deleted', () async {
      final api = server!.api;
      final name = 'ТОВ «Інтеграція $suffix»';
      final created = await api.catalogSave(
        'counterparty',
        CatalogItem(
          name: name,
          data: {
            'kind': 'LEGAL',
            'edrpou':
                '4${suffix.hashCode.abs().toString().padLeft(7, '0').substring(0, 7)}',
            'vatPayer': true,
            'ipn': '412345678901',
            'address': 'м. Київ, вул. Тестова, 1',
          },
        ),
      );
      expect(created.id, isNotNull);
      expect(created.code, isNotEmpty, reason: 'код присвоює сервер');
      expect(created.name, name);
      expect(created.data['kind'], 'LEGAL');
      expect(created.data[r'kind$'], 'Юридична особа');

      final loaded = await api.catalogGet('counterparty', created.id!);
      expect(loaded.name, name);
      expect(loaded.data['vatPayer'], isTrue);

      final renamed = await api.catalogSave(
        'counterparty',
        loaded.copyWith(name: '$name (змінено)'),
      );
      expect(renamed.id, created.id);
      expect(renamed.code, created.code);
      expect(renamed.name, '$name (змінено)');

      final found = await api.catalogList(type: 'counterparty', search: suffix);
      expect(found.items.map((i) => i.id), [created.id]);

      final marked = await api.catalogMarkDeleted(
        'counterparty',
        created.id!,
        true,
      );
      expect(marked.deletionMark, isTrue);
      final hidden = await api.catalogList(
        type: 'counterparty',
        search: suffix,
      );
      expect(hidden.items, isEmpty);
      final shown = await api.catalogList(
        type: 'counterparty',
        search: suffix,
        includeDeleted: true,
      );
      expect(shown.items.single.deletionMark, isTrue);
      final restored = await api.catalogMarkDeleted(
        'counterparty',
        created.id!,
        false,
      );
      expect(restored.deletionMark, isFalse);
    });

    test('groups of a hierarchical catalog', () async {
      final api = server!.api;
      final group = await api.catalogSave(
        'item',
        CatalogItem(
          name: 'Група $suffix',
          isGroup: true,
          data: {'kind': 'GOODS'},
        ),
      );
      expect(group.isGroup, isTrue);
      final child = await api.catalogSave(
        'item',
        CatalogItem(
          name: 'Товар у групі $suffix',
          parent: group.id,
          data: {'kind': 'GOODS', 'vatRate': '20'},
        ),
      );
      expect(child.parent, group.id);
      final inGroup = await api.catalogList(type: 'item', parent: group.id);
      expect(inGroup.items.map((i) => i.id), [child.id]);
      final groups = await api.catalogList(
        type: 'item',
        groupsOnly: true,
        search: suffix,
      );
      expect(groups.items.map((i) => i.id), [group.id]);
    });

    test('org-scoped contract keeps the organization', () async {
      final api = server!.api;
      final org = await server.orgId();
      final cp = await server.findItem(
        'counterparty',
        (c) => c.data['kind'] == 'LEGAL',
      );
      final contract = await api.catalogSave(
        'contract',
        CatalogItem(
          name: 'Договір $suffix',
          data: {
            'org': org,
            'counterparty': cp.id,
            'kind': 'SALE',
            'number': 'Т-$suffix',
            'date': '2026-01-01',
            'paymentDays': 10,
            'vatMode': 'INCLUDED',
          },
        ),
      );
      expect(contract.data['org'], org);
      expect(contract.data[r'counterparty$'], cp.name);
      final list = await api.catalogList(
        type: 'contract',
        org: org,
        search: suffix,
      );
      expect(list.items.map((i) => i.id), [contract.id]);
    });

    test('validation errors name the field', () async {
      final api = server!.api;
      await expectLater(
        api.catalogSave(
          'counterparty',
          CatalogItem(name: '', data: {'kind': 'bogus'}),
        ),
        throwsA(
          isA<RpcException>()
              .having((e) => e.isValidation, 'validation', isTrue)
              .having((e) => e.messages.map((m) => m.field).toSet(), 'fields', {
                'name',
                'data.kind',
              }),
        ),
      );
      // Type rule of counterparty: a VAT payer needs an individual tax number.
      await expectLater(
        api.catalogSave(
          'counterparty',
          CatalogItem(
            name: 'Платник $suffix',
            data: {'kind': 'LEGAL', 'vatPayer': true},
          ),
        ),
        throwsA(
          isA<RpcException>().having(
            (e) => [for (final m in e.messages) '${m.field}: ${m.message}'],
            'messages',
            ['data.ipn: Для платника ПДВ потрібно вказати ІПН'],
          ),
        ),
      );
      await expectLater(
        api.catalogGet('counterparty', '00000000-0000-7000-8000-000000000000'),
        throwsA(
          isA<RpcException>().having((e) => e.isNotFound, 'notFound', isTrue),
        ),
      );
    });
  }, skip: skip);
}
