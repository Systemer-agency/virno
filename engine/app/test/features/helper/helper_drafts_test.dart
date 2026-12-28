// A document the helper fills in: the program checks it as a form would, the
// model is told what came out, and nothing is ever saved.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/api/ledger_api.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/helper/helper_drafts.dart';
import 'package:oblik/shell/screen_context.dart';

import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';

const _type = 'trade.sales_invoice';
final _goods = {'item': items.first['id'], 'qty': '3', 'price': '100.00'};

void main() {
  late FakeRpc rpc;

  setUp(() {
    rpc = standardRpc()
      ..on(
        'catalog.get',
        (p) =>
            [...counterparties, ...items].firstWhere((i) => i['id'] == p['id']),
      )
      ..on('doc.new', (p) {
        final blank = invoiceJson(id: null);
        return {
          ...blank,
          'date': p['date'] ?? blank['date'],
          'header': {'vatMode': 'ON_TOP'},
          'tables': {'goods': <Object?>[], 'services': <Object?>[]},
        };
      });
  });

  tearDown(() {
    for (final method in ['doc.save', 'doc.post']) {
      expect(rpc.count(method), 0);
    }
  });

  Future<({HelperDraft? draft, Object answer})> make(
    JsonMap arguments, {
    ScreenObject? open,
    String? org = orgId,
  }) => makeDraft(
    {'type': _type, ...arguments},
    (
      api: LedgerApi(rpc),
      types: () async => [
        for (final t in documentTypes) DocumentTypeMeta.fromJson(t),
      ],
      org: org,
      open: open,
    ),
  );

  ScreenObject opened({String status = 'DRAFT', String type = _type}) =>
      ScreenObject(
        kind: ScreenObjectKind.document,
        type: type,
        id: invoiceId,
        body: invoiceJson(status: status),
      );

  test('a new document: what was filled in, in the words of the program, with '
      'the sums it counted', () async {
    final (:draft, :answer) = await make({
      'date': '2026-03-18',
      'comment': 'за рахунком 7',
      'header': {'counterparty': alphaId},
      'tables': {
        'goods': [_goods],
      },
    });
    expect(draft!.isNew, isTrue);
    expect(draft.label, 'Реалізація товарів і послуг');
    expect(draft.header, [
      (label: 'Дата', value: '18.03.2026'),
      (label: 'Коментар', value: 'за рахунком 7'),
      (label: 'Контрагент', value: 'ТОВ «Альфа»'),
    ]);
    final goods = draft.tables.single;
    expect(goods.label, 'Товари');
    expect(goods.rows.single.label, items.first['name']);
    expect(goods.rows.single.value, 'Кількість 3, Ціна 100,00');
    expect(draft.totals.last.value, contains('360,00'));

    // The form starts from what was given; the program fills in the rest again.
    expect(draft.body['type'], _type);
    expect(draft.body['org'], orgId);
    expect(draft.body['date'], '2026-03-18');
    expect(draft.body['header'], {'counterparty': alphaId});

    final told = asJsonMap(answer);
    expect(told['shown'], isTrue);
    expect(asJsonMap(told['totals'])['total'], '360.00');
    expect(told['missing'], isEmpty);
  });

  test('the date in the header is the date of the document; what is missing is '
      'named', () async {
    final (:draft, :answer) = await make({
      'header': {'date': '2026-03-18'},
      'tables': {
        'goods': [
          {'item': items.first['id']},
        ],
      },
    });
    expect(draft!.body['date'], '2026-03-18');
    expect(
      asJsonMap(answer)['missing'],
      containsAll(['Контрагент', 'Товари, рядок 1: Кількість']),
    );
  });

  test('what the document has not is refused, and there is no card', () async {
    final (:draft, :answer) = await make({
      'header': {'buyer': alphaId},
      'tables': {
        'things': [_goods],
      },
    });
    expect(draft, isNull);
    final told = asJsonMap(answer);
    expect(told['shown'], isFalse);
    expect(
      '${told['notAccepted']}',
      allOf(contains('buyer'), contains('things')),
    );
    expect(rpc.count('doc.new'), 0);
  });

  test('an unknown type and a base without an organization are said in '
      'words', () async {
    expect(
      (await make({'type': 'trade.unknown'})).answer,
      contains('«trade.unknown» немає'),
    );
    expect((await make({}, org: null)).answer, contains('немає організації'));
  });

  group('the document on the screen', () {
    test('rows are added after its own, a cell is changed in place', () async {
      final (:draft, :answer) = await make({
        'open': true,
        'comment': 'уточнено',
        'header': {'goods[0].qty': '5'},
        'tables': {
          'goods': [_goods],
        },
      }, open: opened());
      expect(asJsonMap(answer)['shown'], isTrue);
      expect(draft!.isNew, isFalse);
      expect(draft.target!.id, invoiceId);
      expect(draft.edits.map((e) => e.path), [
        'comment',
        'goods[0].qty',
        'goods',
      ]);
      expect(draft.tables.single.rows, hasLength(2));
      expect(draft.tables.single.rows.last.value, 'Кількість 3, Ціна 100,00');
      // The row may be another one if the form changes meanwhile.
      expect(draft.stamp, opened().stamp);
      final asked = asJsonList(rpc.lastParams('doc.recalculate')['changed']);
      expect(asked, contains('goods[1].item'));
      expect(rpc.count('doc.new'), 0);
    });

    test('values for the header alone fit the form as it is later', () async {
      final (:draft, answer: _) = await make({
        'open': true,
        'header': {'warehouse': warehouseId},
      }, open: opened());
      expect(draft!.stamp, isNull);
      expect(draft.header.single.label, 'Склад');
      expect(draft.tables, isEmpty);
    });

    test('a cell that is not there, another kind of document, a posted one and '
        'nothing to fill in are refused', () async {
      final cell = await make({
        'open': true,
        'header': {'goods[9].qty': '5'},
      }, open: opened());
      expect(cell.draft, isNull);
      expect('${cell.answer}', contains('goods[9].qty'));

      final values = {
        'open': true,
        'header': {'warehouse': warehouseId},
      };
      for (final (open, said) in [
        (null, 'На екрані немає'),
        (opened(type: 'trade.other'), 'На екрані немає'),
        (opened(status: 'POSTED'), 'проведений'),
      ]) {
        final (:draft, :answer) = await make(values, open: open);
        expect(draft, isNull);
        expect(answer, contains(said));
      }
      expect(
        (await make({'open': true}, open: opened())).answer,
        contains('Не вказано'),
      );
    });
  });
}
