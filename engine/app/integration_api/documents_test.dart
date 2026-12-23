// Document lifecycle against a live ledgerd: new → recalc → save → post →
// movements → related → versions → based-on → unpost → copy → deletion.
//
// Amounts are computed by hand (prices include 20 % VAT):
//   purchase 10 × 120.00 = 1 200.00, VAT 1 200 × 20/120 = 200.00, net 1 000.00
//   sale      4 × 240.00 =   960.00, VAT   960 × 20/120 = 160.00, net   800.00
//   cost of the sale (FIFO, own batch) 4 × 100.00 = 400.00
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/rpc/rpc_client.dart';
import 'package:oblik/features/vat/vat_models.dart' show DocumentErpn;

import 'support/live_server.dart';
import 'support/trade_fixture.dart';

/// `(dr, cr, amount)` of every GL entry, in line order.
List<(String, String, String)> entries(DocMovements m) => [
  for (final g in m.gl)
    (g.dr, g.cr, Decimal.parse(g.amount).toStringAsFixed(2)),
];

RegisterMovements register(DocMovements m, String code) =>
    m.registers.firstWhere((r) => r.register == code);

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('documents', () {
    late TradeFixture f;

    setUpAll(() async => f = await TradeFixture.create(server!));

    test(
      'every creatable type opens a draft that the server recalculates',
      () async {
        final api = server!.api;
        final types = await api.documentTypes();
        for (final t in types.where((t) => t.editable)) {
          final draft = await api.docNew(t.code, f.org);
          expect(draft.type, t.code);
          expect(draft.id, isNotNull, reason: t.code);
          expect(draft.isNew, isTrue, reason: t.code);
          expect(draft.number, isNull, reason: t.code);
          expect(draft.status, DocStatus.draft);
          for (final table in t.tables) {
            expect(
              draft.tables.containsKey(table.name),
              isTrue,
              reason: '${t.code}.${table.name}',
            );
          }
          final recalculated = await api.docRecalc(draft);
          expect(recalculated.type, t.code);
          expect(recalculated.id, draft.id);
        }
      },
    );

    test('purchase: recalc, save, post and movements', () async {
      final api = server!.api;
      final draft = await f.purchaseDraft(qty: '10', price: '120');
      final calc = await api.docRecalc(draft);
      final row = calc.rows('goods').single;
      expect(Decimal.parse(row['amount'].toString()), Decimal.parse('1200'));
      expect(Decimal.parse(row['vat'].toString()), Decimal.parse('200'));
      expect(Decimal.parse(calc.totals['total']!), Decimal.parse('1200'));
      expect(Decimal.parse(calc.totals['vat']!), Decimal.parse('200'));
      expect(row[r'item$'], f.item.name);

      final saved = await api.docSave(calc);
      expect(saved.isNew, isFalse);
      expect(saved.version, 1);
      expect(saved.status, DocStatus.draft);
      expect(saved.number, startsWith('НТ-'));
      expect(saved.header[r'counterparty$'], f.supplier.name);
      expect((await api.docMovements(saved.id!)).isEmpty, isTrue);

      final posted = await api.docPost(saved.id!);
      expect(posted.isPosted, isTrue);
      expect(posted.version, 2);
      final m = await api.docMovements(posted.id!);
      expect(entries(m), [('281', '631', '1000.00'), ('644', '631', '200.00')]);
      expect(m.gl.first.drSub, contains(f.item.name));
      expect(
        m.gl.first.crSub,
        containsAll([f.supplier.name, f.purchaseContract.name]),
      );
      final stock = register(m, 'stock');
      expect(stock.label, isNotEmpty);
      expect(stock.dims.map((d) => d.name), containsAll(['warehouse', 'item']));
      final stockRow = stock.rows.single;
      expect(Decimal.parse(stockRow['qty'].toString()), Decimal.parse('10'));
      expect(
        Decimal.parse(stockRow['amount'].toString()),
        Decimal.parse('1000'),
      );
      expect(stockRow[r'item$'], f.item.name);
      final settlements = register(m, 'settlements');
      expect(
        Decimal.parse(settlements.rows.single['amount'].toString()),
        Decimal.parse('1200'),
      );
    });

    test(
      'sale: posting, cost, related tax invoice, versions, unpost, copy',
      () async {
        final api = server!.api;
        final calc = await api.docRecalc(
          await f.saleDraft(qty: '4', price: '240'),
        );
        expect(Decimal.parse(calc.totals['total']!), Decimal.parse('960'));
        expect(Decimal.parse(calc.totals['vat']!), Decimal.parse('160'));

        // Save and post in one call (Ctrl+Enter on a new document).
        final sale = await api.docSave(calc, post: true);
        expect(sale.isPosted, isTrue);
        expect(sale.number, startsWith('РН-'));
        final m = await api.docMovements(sale.id!);
        expect(
          entries(m),
          containsAll([
            ('361', '702', '960.00'),
            // There is no advance, so the liability of the shipment goes to
            // 641.
            ('702', '641', '160.00'),
            ('902', '281', '400.00'),
          ]),
        );
        expect(m.gl.length, 3);
        final costing = m.gl.firstWhere((g) => g.dr == '902');
        expect(
          costing.source,
          isNot('primary'),
          reason: 'собівартість рахує калькулятор',
        );
        final stock = register(m, 'stock').rows.single;
        expect(Decimal.parse(stock['qty'].toString()), Decimal.parse('4'));
        expect(Decimal.parse(stock['amount'].toString()), Decimal.parse('400'));

        // «Ввести на підставі»: the tax invoice for the first event.
        final types = await api.documentTypes();
        final taxType = types.firstWhere((t) => t.code == 'vat.tax_invoice');
        expect(taxType.basedOn, contains('trade.sales_invoice'));
        final tax = await api.docNew(
          'vat.tax_invoice',
          f.org,
          basedOn: sale.id,
        );
        expect(tax.basedOn, sale.id);
        expect(tax.header['counterparty'], f.customer.id);
        expect(tax.header['firstEvent'], 'SHIPMENT');
        final taxRow = tax.rows('goods').single;
        // A tax invoice states the base without VAT: 960 − 160 = 800.
        expect(
          Decimal.parse(taxRow['amount'].toString()),
          Decimal.parse('800'),
        );
        expect(Decimal.parse(taxRow['total'].toString()), Decimal.parse('960'));
        expect(Decimal.parse(taxRow['vat'].toString()), Decimal.parse('160'));
        final taxSaved = await api.docSave(
          tax.copyWith(date: sale.date),
          post: true,
        );
        expect(taxSaved.number, startsWith('ПН-'));
        final erpn = taxSaved.erpn;
        expect(erpn, isNotNull);
        expect(erpn!.status, VatErpnStatus.notSubmitted);
        expect(erpn.statusLabel, isNot(VatErpnStatus.notSubmitted.wire));
        expect(erpn.deadline, isNotNull);

        // The sale is the only root: its ПН refers to it.
        final tree = (await api.docRelated(sale.id!)).roots.single;
        expect(tree.id, sale.id);
        expect(tree.children.map((c) => c.id), contains(taxSaved.id));
        expect(
          tree.children.firstWhere((c) => c.id == taxSaved.id).type,
          'vat.tax_invoice',
        );
        final fromTax = await api.docRelated(taxSaved.id!);
        expect(
          fromTax.roots.single.id,
          sale.id,
          reason: 'дерево будується від кореня',
        );

        // History: one version for the save-and-post.
        final versions = await api.docVersions(sale.id!);
        expect(versions.map((v) => v.action), ['POST']);
        expect(versions.single.status, DocStatus.posted);
        expect(versions.single.actionLabel, 'Проведено');
        final snapshot = await api.docVersion(
          sale.id!,
          versions.single.version,
        );
        expect(snapshot.id, sale.id);
        expect(snapshot.rows('goods').single['item'], f.item.id);

        // Unposting removes every movement, including the calculator's.
        final unposted = await api.docUnpost(sale.id!);
        expect(unposted.isPosted, isFalse);
        expect((await api.docMovements(sale.id!)).isEmpty, isTrue);
        final reposted = await api.docPost(sale.id!);
        expect(reposted.isPosted, isTrue);
        expect((await api.docVersions(sale.id!)).map((v) => v.action), [
          'POST',
          'UNPOST',
          'POST',
        ]);

        // A copy is a new unsaved draft with the same rows.
        final copy = await api.docCopy(sale.id!);
        expect(copy.id, isNot(sale.id));
        expect(copy.isNew, isTrue);
        expect(copy.status, DocStatus.draft);
        expect(
          copy.rows('goods').single['qty'],
          sale.rows('goods').single['qty'],
        );
      },
    );

    test('journal lists, filters and searches documents', () async {
      final api = server!.api;
      final month = await api.docList(
        org: f.org,
        from: f.month.fromIso,
        to: f.month.toIso,
        types: const ['trade.sales_invoice', 'trade.purchase_receipt'],
      );
      expect(month.items.map((d) => d.type).toSet(), {
        'trade.sales_invoice',
        'trade.purchase_receipt',
      });
      for (final d in month.items) {
        expect(d.date.startsWith(f.month.toString()), isTrue);
        expect(d.typeLabel, isNot(d.type));
      }
      final byCustomer = await api.docList(
        org: f.org,
        counterparty: f.customer.id,
        types: const ['trade.sales_invoice'],
      );
      expect(byCustomer.items, isNotEmpty);
      for (final d in byCustomer.items) {
        expect(d.counterparty, f.customer.name);
        expect(Decimal.parse(d.total!), Decimal.parse('960'));
      }
      final posted = await api.docList(
        org: f.org,
        status: DocStatus.posted,
        limit: 3,
      );
      expect(posted.items.every((d) => d.status == DocStatus.posted), isTrue);
      expect(
        posted.total,
        greaterThan(300),
        reason: 'демо-рік має понад 300 документів',
      );
      final page2 = await api.docList(
        org: f.org,
        status: DocStatus.posted,
        limit: 3,
        offset: 3,
      );
      expect(page2.total, posted.total);
      expect(
        page2.items
            .map((d) => d.id)
            .toSet()
            .intersection(posted.items.map((d) => d.id).toSet()),
        isEmpty,
      );
    });

    test('manual operation: validation paths, deletion mark', () async {
      final api = server!.api;
      final draft = (await api.docNew('manual_operation', f.org))
          .copyWith(
            date: f.day(20),
            comment: 'Інтеграційний тест: ручна операція',
          )
          .withRowInserted('entries', 0, {'dr': '92', 'amount': '5.00'});
      await expectLater(
        api.docSave(draft, post: true),
        throwsA(
          isA<RpcException>()
              .having((e) => e.isValidation, 'validation', isTrue)
              .having(
                (e) => e.messages.map((m) => m.field),
                'fields',
                contains('entries[0].cr'),
              ),
        ),
      );
      // Accounts 30/31 need a cash desk or bank account (the integrity rules of
      // the books), 66 an employee (Інструкція № 291 рах. 66) and 471 the
      // expense item of the vacation provision, so the posted operation uses
      // accounts without required analytics.
      final ok = draft.withCell('entries', 0, 'cr', '474');
      final posted = await api.docSave(await api.docRecalc(ok), post: true);
      expect(posted.number, startsWith('РО-'));
      expect(entries(await api.docMovements(posted.id!)), [
        ('92', '474', '5.00'),
      ]);

      final marked = await api.docMarkDeleted(posted.id!, true);
      expect(marked.deletionMark, isTrue);
      expect(marked.isPosted, isFalse, reason: 'позначка спершу розпроводить');
      expect((await api.docMovements(posted.id!)).isEmpty, isTrue);
      final unmarked = await api.docMarkDeleted(posted.id!, false);
      expect(unmarked.deletionMark, isFalse);
    });

    test('optimistic locking and the closed period are reported', () async {
      final api = server!.api;
      final saved = await api.docSave(
        (await api.docNew('manual_operation', f.org))
            .copyWith(date: f.day(21), comment: 'Інтеграційний тест: версія')
            .withRowInserted('entries', 0, {
              'dr': '301',
              'cr': '311',
              'amount': '1.00',
            }),
      );
      final stale = Document.fromJson({
        ...saved.toJson(),
        'comment': 'застаріла версія',
        'version': saved.version - 1,
      });
      await expectLater(
        api.docSave(stale),
        throwsA(
          isA<RpcException>().having((e) => e.isConflict, 'conflict', isTrue),
        ),
      );
      final lock = await server.lockDate();
      expect(lock, isNotNull, reason: 'демо-рік закрито');
      final locked = saved.copyWith(date: lock);
      await expectLater(
        api.docSave(locked),
        throwsA(
          isA<RpcException>()
              .having((e) => e.isPeriodLocked, 'periodLocked', isTrue)
              .having((e) => e.message, 'message', contains('Період закрито')),
        ),
      );
      // System documents cannot be created by hand.
      final closing = await api.docList(
        org: f.org,
        types: const ['month_closing'],
        limit: 1,
      );
      expect(closing.items, isNotEmpty);
      await expectLater(
        api.docCopy(closing.items.single.id),
        throwsA(
          isA<RpcException>().having(
            (e) => e.code,
            'code',
            RpcErrorCode.businessRule,
          ),
        ),
      );
    });
  }, skip: skip);
}
