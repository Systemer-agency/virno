// VAT: registry, declaration, SEA balance, deadlines and the ЄРПН simulator.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/decimal_arithmetic.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/vat/vat_api.dart';
import 'package:oblik/features/vat/vat_models.dart';

import 'support/live_server.dart';
import 'support/trade_fixture.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('vat', () {
    late VatApi api;
    late String org;
    late Period march;

    setUpAll(() async {
      api = VatApi(server!.rpc);
      org = await server.orgId();
      march = Period(await server.demoYear(), 3);
    });

    test('registry of the demo month: every status is known', () async {
      final entries = await api.erpnStatus(org, march.toString());
      expect(entries, isNotEmpty);
      for (final e in entries) {
        expect(e.status, isNotNull, reason: e.rawStatus);
        expect(e.number, startsWith('П'));
        expect(e.date.startsWith(march.toString()), isTrue);
        expect(e.counterparty, isNotEmpty);
      }
      // The demo registers every invoice of a closed year.
      expect(
        entries.every((e) => e.status == VatErpnStatus.registered),
        isTrue,
      );
    });

    test('declaration: totals add up and the XML is produced', () async {
      final d = await api.declaration(org, march.toString());
      Decimal vat(String code) => Decimal.parse(
        d.lines.where((l) => l.code == code).firstOrNull?.vat ?? '0',
      );
      // р. 9 = р. 1.1 + 1.2 + 1.3 + 4.1 + 4.2 + 4.3 + 6.1 + 7.1 (форма в ред.
      // наказу МФУ від 09.08.2024 № 400).
      expect(
        vat('9'),
        [
          '1.1',
          '1.2',
          '1.3',
          '4.1',
          '4.2',
          '4.3',
          '6.1',
          '7.1',
        ].map(vat).fold(Decimal.zero, (a, b) => a + b),
      );
      expect(vat('1.1').isZero, isFalse);
      // At most one of payable / refundable is non-zero.
      expect(
        Decimal.parse(d.payable).isZero || Decimal.parse(d.refundable).isZero,
        isTrue,
      );
      expect(d.xml, contains('<?xml'));
    });

    test('SEA balance equals its components', () async {
      final sea = await api.seaBalance(org, march.toIso);
      // ΣНакл = opening + ΣНаклВип + ΣМитн + ΣПоповн + ΣОвердрафт
      // − ΣНаклОтр − ΣВідшкод − ΣПеревищ (п. 200¹.3 ПКУ): the server's
      // balance agrees with its own components (the client shows both).
      Decimal d(String v) => Decimal.parse(v);
      expect(
        d(sea.opening) +
            d(sea.incoming) +
            d(sea.customs) +
            d(sea.topups) +
            d(sea.overdraft) -
            d(sea.outgoing) -
            d(sea.refund) -
            d(sea.excess),
        d(sea.balance),
      );
    });

    test('generate → submit → registry of the open month', () async {
      final f = await TradeFixture.create(server!);
      await server.api.docSave(
        await server.api.docRecalc(
          await f.purchaseDraft(qty: '5', price: '120', dayOfMonth: 11),
        ),
        post: true,
      );
      final sale = await server.api.docSave(
        await server.api.docRecalc(
          await f.saleDraft(qty: '2', price: '300', dayOfMonth: 12),
        ),
        post: true,
      );
      final month = f.month.toString();
      final generated = await api.generateTaxInvoices(org, month);
      final mine = [
        for (final g in generated.created)
          if (g.doc.basedOn == sale.id) g.doc,
      ];
      expect(mine, hasLength(1), reason: 'одна ПН на першу подію реалізації');
      final tax = mine.single;
      expect(tax.type, 'vat.tax_invoice');
      // 2 × 300.00 = 600.00 with VAT; VAT = 600 × 20/120 = 100.00.
      expect(Decimal.parse(tax.totals['vat']!), Decimal.parse('100'));
      expect(Decimal.parse(tax.totals['total']!), Decimal.parse('600'));
      for (final s in generated.skipped) {
        expect(s.reason, isNotEmpty);
      }

      final before = await api.erpnStatus(org, month);
      final entry = before.firstWhere((e) => e.docId == tax.id);
      expect(entry.status, VatErpnStatus.notSubmitted);
      expect(entry.status.canSubmit, isTrue);
      // Generated invoices are drafts: the registry posts them before sending.
      expect(entry.posted, isFalse);
      expect(entry.typeLabel, 'Податкова накладна');
      expect(Decimal.parse(entry.vat!), Decimal.parse('100'));
      await server.api.docPost(tax.id!);

      // The open month is after the server's business date, so submit on the
      // invoice date, as the registry does.
      final submitted = await api.submit(tax.id!, date: tax.date);
      expect([
        VatErpnStatus.registered,
        VatErpnStatus.suspended,
        VatErpnStatus.rejected,
      ], contains(submitted.status));
      expect(submitted.deadline, isNotNull);
      if (submitted.status == VatErpnStatus.suspended) {
        final explained = await api.explain(
          tax.id!,
          'Надано договір і накладну',
          date: tax.date,
        );
        expect(explained.status, isNotNull, reason: explained.raw);
      }
      final after = await api.erpnStatus(org, month);
      expect(
        after.firstWhere((e) => e.docId == tax.id).status,
        isNot(VatErpnStatus.notSubmitted),
      );

      final deadlines = await api.deadlines(
        org,
        f.month.fromIso,
        f.month.toIso,
      );
      final d = deadlines.firstWhere((x) => x.docId == tax.id);
      expect(d.status, isNotNull);
      expect(DateTime.tryParse(d.deadline), isNotNull);
    });
  }, skip: skip);
}
