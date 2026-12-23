// Inventory count against a live ledgerd: the form command «Заповнити за
// обліковими залишками» from the metadata, a write-off of the shortage on the
// count's basis and its recovery from a culpable person.
//
// Amounts are computed by hand (prices include 20 % VAT):
//   purchase 10 × 120.00 = 1 200.00, net 1 000.00 → unit cost 100.00
//   counted 8 of 10 → shortage 2 × 100.00 = 200.00 (Дт 947 Кт 281)
//   the culpable person recovers 2 × 150.00 = 300.00 (Дт 375 Кт 716)
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/models/models.dart';

import 'support/live_server.dart';
import 'support/trade_fixture.dart';

String money(Object? v) => Decimal.parse(v.toString()).toStringAsFixed(2);

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('inventory', () {
    late TradeFixture f;

    setUpAll(() async {
      f = await TradeFixture.create(server!);
      final purchase = await f.purchaseDraft(qty: '10', price: '120');
      await server.api.docSave(purchase, post: true);
    });

    test('the count is filled by its metadata command, the shortage is '
        'written off and charged to a culpable person', () async {
      final api = server!.api;
      final types = await api.documentTypes();
      final countType = types.firstWhere((t) => t.code == 'inventory.count');
      final fill = countType.commands.singleWhere(
        (c) => c.method == 'inventory.count.fill',
      );
      expect(fill.label, 'Заповнити за обліковими залишками');
      expect(fill.needs, ['warehouse']);

      final draft = (await api.docNew(
        'inventory.count',
        f.org,
      )).copyWith(date: f.day(6)).withHeaderValue('warehouse', f.warehouse.id);
      final filled = await api.docCommand(fill.method, draft);
      expect(filled.id, draft.id);
      expect(filled.isNew, isTrue, reason: 'the command does not save');
      final row = filled
          .rows('goods')
          .singleWhere((r) => r['item'] == f.item.id);
      expect(Decimal.parse(row['bookQty'].toString()), Decimal.parse('10'));
      expect(Decimal.parse(row['actualQty'].toString()), Decimal.parse('10'));
      expect(money(row['bookAmount']), '1000.00');
      expect(money(row['price']), '100.00');

      // Only our item is counted short: 8 of 10.
      final counted = filled.copyWith(
        tables: {
          'goods': [
            {...row, 'actualQty': '8'},
          ],
        },
      );
      final count = await api.docSave(counted);
      expect(count.number, startsWith('ІН-'));
      final saved = count.rows('goods').single;
      expect(Decimal.parse(saved['diffQty'].toString()), Decimal.parse('-2'));
      expect(money(saved['diffAmount']), '-200.00');

      final writeoff =
          (await api.docNew(
                'inventory.stock_writeoff',
                f.org,
                basedOn: count.id,
              ))
              .withHeaderValue('culpablePerson', f.customer.id)
              .withHeaderValue('recoveryAmount', '300');
      final posted = await api.docSave(writeoff, post: true);
      expect(posted.status, DocStatus.posted);
      expect(posted.header[r'culpablePerson$'], f.customer.name);
      expect(
        posted.header[r'recoveryIncomeItem$'],
        'Відшкодування раніше списаних активів',
      );

      final movements = await api.docMovements(posted.id!);
      final gl = {
        for (final g in movements.gl) '${g.dr}/${g.cr}': money(g.amount),
      };
      // A shortage with a culpable person bears the VAT of the deemed supply
      // like one without (a provisional decision; п. 198.5 «г» ПКУ): 200.00 ×
      // 20 % = 40.00.
      expect(gl, {
        '947/281': '200.00',
        '947/641': '40.00',
        '375/716': '300.00',
      });
    }, skip: skip);
  });
}
