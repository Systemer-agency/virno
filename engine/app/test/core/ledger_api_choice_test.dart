import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/artifacts.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';

import '../support/choice_fixtures.dart';
import '../support/fake_rpc.dart';
import '../support/fixtures.dart';

ChoiceRequest _req({JsonMap values = const {}}) => (
  form: ChoiceForm.document('trade.purchase_receipt'),
  field: 'contract',
  table: null,
  org: orgId,
  date: '2026-03-15',
  values: values,
  row: null,
);

void main() {
  late FakeRpc rpc;
  late LedgerApi api;

  setUp(() {
    rpc = FakeRpc();
    api = LedgerApi(rpc);
  });

  group('catalog.list', () {
    test('without the new arguments sends exactly the old request', () async {
      rpc.onValue('catalog.list', page(contracts));
      final p = await api.catalogList(type: 'contract', org: orgId);
      expect(rpc.lastParams('catalog.list'), {
        'type': 'contract',
        'org': orgId,
        'limit': 100,
        'offset': 0,
      });
      expect(p.items, hasLength(4));
      expect(p.applied, isEmpty);
      expect(p.relaxed, isFalse);
    });

    test(
      'sends choice, choiceAll, dataIn and orderBy; parses applied',
      () async {
        rpc.on('catalog.list', contractChoiceList((_) => page(const [])));
        final p = await api.catalogList(
          type: 'contract',
          org: orgId,
          choice: _req(
            values: {
              'counterparty': officeId,
              r'counterparty$': 'ТОВ «Офіс-Центр»',
            },
          ),
          choiceAll: true,
          dataIn: {
            'kind': ['PURCHASE', 'OTHER'],
          },
          orderBy: 'name',
          ascending: false,
        );
        final sent = rpc.lastParams('catalog.list');
        expect(sent['choice'], {
          'form': 'document:trade.purchase_receipt',
          'field': 'contract',
          'org': orgId,
          'date': '2026-03-15',
          'values': {
            'counterparty': officeId,
            r'counterparty$': 'ТОВ «Офіс-Центр»',
          },
        });
        expect(sent['choiceAll'], isTrue);
        expect(sent['dataIn'], {
          'kind': ['PURCHASE', 'OTHER'],
        });
        expect(sent['orderBy'], 'name');
        expect(sent['ascending'], isFalse);
        expect(p.items.map((i) => i.id), [contractOfficePurchaseId]);
        expect(
          p.applied.map((a) => a.display),
          contains('Контрагент = ТОВ «Офіс-Центр»'),
        );
      },
    );

    test('choiceAll is not sent without choice', () async {
      rpc.onValue('catalog.list', page(const []));
      await api.catalogList(type: 'item', choiceAll: true);
      expect(rpc.lastParams('catalog.list').containsKey('choiceAll'), isFalse);
    });
  });

  group('doc.list', () {
    test('the next page goes by the cursor of the previous one', () async {
      rpc.onValue('doc.list', {
        'items': const <Object?>[],
        'total': 5,
        'next': '2026-03-03/7',
      });
      final first = await api.docList(org: orgId, limit: 2);
      expect(first.next, '2026-03-03/7');
      await api.docList(org: orgId, limit: 2, offset: 2, after: first.next);
      expect(rpc.lastParams('doc.list'), {
        'org': orgId,
        'limit': 2,
        'after': '2026-03-03/7',
      });
      rpc.onValue('doc.list', {'items': const <Object?>[], 'total': 0});
      expect((await api.docList(org: orgId)).next, isNull);
    });

    test('old request unchanged; new filters and order on demand', () async {
      rpc.onValue('doc.list', {
        'items': const <Object?>[],
        'total': 0,
        'applied': [
          {'param': r'$status', 'label': 'Стан', 'value': 'Проведено'},
        ],
        'relaxed': true,
      });
      await api.docList(org: orgId);
      expect(rpc.lastParams('doc.list'), {
        'org': orgId,
        'limit': 100,
        'offset': 0,
      });
      final p = await api.docList(
        org: orgId,
        choice: _req(),
        where: {
          'counterparty': KeyCond.eq(officeId),
          'store': const KeyCond.oneOf(['s1', 's2']),
          'kind': const KeyCond.noneOf(['A']),
          'basis': const KeyCond.blank(),
          'endDate': const KeyCond.atLeast('2026-03-01'),
          'travellers.to': const KeyCond.atMost('2026-03-31'),
        },
        orderBy: 'total',
        ascending: false,
      );
      final sent = rpc.lastParams('doc.list');
      expect(sent['choice'], isA<Map<String, Object?>>());
      expect(sent['where'], {
        'counterparty': {'eq': officeId},
        'store': {
          'in': ['s1', 's2'],
        },
        'kind': {
          'notIn': ['A'],
        },
        'basis': {'blank': true},
        'endDate': {'gte': '2026-03-01'},
        'travellers.to': {'lte': '2026-03-31'},
      });
      expect(sent['orderBy'], 'TOTAL');
      expect(sent['ascending'], isFalse);
      expect(p.applied.single.display, 'Стан = Проведено');
      expect(p.relaxed, isTrue);
    });
  });

  group('documents', () {
    test('doc.recalculate sends changed only when there are changes', () async {
      rpc.on('doc.recalculate', (p) => recalcInvoice(asJsonMap(p['doc'])));
      final doc = Document.fromJson(invoiceJson());
      await api.docRecalc(doc);
      expect(rpc.lastParams('doc.recalculate').containsKey('changed'), isFalse);
      await api.docRecalc(doc, changed: ['counterparty', 'goods[0].item']);
      expect(rpc.lastParams('doc.recalculate')['changed'], [
        'counterparty',
        'goods[0].item',
      ]);
    });

    test('doc.copy with and without date', () async {
      rpc.on('doc.copy', (_) => invoiceJson(id: null));
      await api.docCopy(invoiceId);
      expect(rpc.lastParams('doc.copy'), {'id': invoiceId});
      await api.docCopy(invoiceId, date: '2026-10-30');
      expect(rpc.lastParams('doc.copy'), {
        'id': invoiceId,
        'date': '2026-10-30',
      });
    });

    test('doc.basedOnOption.list', () async {
      rpc.onValue('doc.basedOnOption.list', basedOnOptionsResident);
      final options = await api.docBasedOnOptions(invoiceId);
      expect(rpc.lastParams('doc.basedOnOption.list'), {'id': invoiceId});
      expect(options.map((o) => (o.type, o.available)), [
        ('vat.incoming_tax_invoice', true),
        ('vat.tax_invoice', false),
      ]);
    });
  });

  group('choice.links.calculate and meta', () {
    test(
      'choice.links.calculate sends the form context without field',
      () async {
        rpc.onValue('choice.links.calculate', {
          'changes': [
            {'path': 'division', 'value': null},
          ],
          'notices': [
            {'field': 'division', 'message': 'Поле «Підрозділ» очищено'},
          ],
        });
        final links = await api.choiceLinks(
          (
            form: ChoiceForm.catalog('employee'),
            field: 'org',
            table: null,
            org: org2Id,
            date: null,
            values: const {'org': org2Id, 'division': divisionMainId},
            row: null,
          ),
          ['org'],
        );
        expect(rpc.lastParams('choice.links.calculate'), {
          'form': 'catalog:employee',
          'org': org2Id,
          'values': {'org': org2Id, 'division': divisionMainId},
          'changed': ['org'],
        });
        expect(links.changes.single.path, 'division');
        expect(links.notices.single.field, 'division');
      },
    );

    test('meta.accounts with choice, prefixes and leafOnly', () async {
      rpc.onValue('meta.accounts', [
        {'code': '36', 'name': 'Розрахунки з покупцями', 'selectable': false},
        {
          'code': '361',
          'name': 'Розрахунки з вітчизняними покупцями',
          'parentCode': '36',
        },
      ]);
      final list = await api.accounts(search: '36');
      expect(rpc.lastParams('meta.accounts'), {'search': '36'});
      expect(list.first.selectable, isFalse);
      expect(list.last.selectable, isTrue);
      await api.accounts(choice: _req(), prefixes: ['36'], leafOnly: true);
      final sent = rpc.lastParams('meta.accounts');
      expect(sent['choice'], isNotNull);
      expect(sent['prefixes'], ['36']);
      expect(sent['leafOnly'], isTrue);
    });

    test('the policy options come with the model of the build (meta.model, '
        'an artifact: the first read asks with ifNoneMatch «-»)', () async {
      rpc.onValue('meta.policyOptions', [
        {
          'module': 'production',
          'moduleLabel': 'Виробництво',
          'field': {
            'name': 'defaultDivision',
            'label': 'Підрозділ за замовчуванням',
            'kind': 'REF',
            'refType': 'division',
          },
        },
      ]);
      final answer = await api.metaModel();
      final options = MetaModel.fromJson(asJsonMap(answer.value)).policyOptions;
      expect(options.single.field.name, 'defaultDivision');
      expect(rpc.lastParams('meta.model'), {'ifNoneMatch': noEtag});
      expect(answer.etag, isNotEmpty);
      // The same etag: not modified, so nothing is sent again.
      final again = await api.metaModel(etag: answer.etag);
      expect((again.notModified, again.value), (true, null));
    });

    test(
      'the policy options of the model: a flat option with its clause',
      () async {
        rpc.onValue('meta.policyOptions', [
          {
            'module': 'core',
            'moduleLabel': 'Основні положення',
            'flat': true,
            'field': {
              'name': 'inventoryMethod',
              'label': 'Оцінка',
              'kind': 'ENUM',
            },
            'clause': {
              'number': '1.10',
              'section': 'core',
              'norm': {
                'act': 'НП(С)БО 9',
                'article': 'п. 16',
                'redaction': '2023-01-01',
                'verified': true,
              },
              'printed': false,
              'valueNotes': [
                {
                  'value': 'AVERAGE',
                  'note': 'на дату операції',
                  'tone': 'WARNING',
                },
              ],
            },
          },
        ]);
        final o = MetaModel.fromJson(asJsonMap((await api.metaModel()).value))
            .policyOptions
            .single;
        expect(o.flat, isTrue);
        final c = o.clause!;
        expect(c.number, '1.10');
        expect(c.numberParts, [1, 10]);
        expect(c.sectionNo, 1);
        expect(c.norm!.verified, isTrue);
        expect(c.norm!.redaction, '2023-01-01');
        expect(c.printed, isFalse);
        expect(c.valueNotes.single.warning, isTrue);
        // A flat value is a top-level key of the policy.
        expect(o.withValue({'x': 1}, 'AVERAGE'), {
          'x': 1,
          'inventoryMethod': 'AVERAGE',
        });
        expect(o.valueIn({'inventoryMethod': 'FIFO'}), 'FIFO');
        // «1.10» comes after «1.9».
        const nine = PolicyClauseMeta(number: '1.9');
        expect(PolicyClauseMeta.compare(nine, c), lessThan(0));
      },
    );
  });
}
