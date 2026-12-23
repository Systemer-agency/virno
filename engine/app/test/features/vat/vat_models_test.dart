import 'dart:math';

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/vat/vat_page/vat_deadlines_view.dart';
import 'package:oblik/features/vat/vat_models.dart';

void main() {
  group('the state in ЄРПН', () {
    test('mod-vat codes; no state is not submitted; a state of a newer '
        'server is null and reads as sent', () {
      expect(erpnStatusOf('NOT_SUBMITTED'), VatErpnStatus.notSubmitted);
      expect(erpnStatusOf('REGISTERED'), VatErpnStatus.registered);
      expect(erpnStatusOf('SUSPENDED'), VatErpnStatus.suspended);
      expect(erpnStatusOf('REJECTED'), VatErpnStatus.rejected);
      expect(erpnStatusOf('AWAITING_BUYER'), VatErpnStatus.awaitingBuyer);
      expect(erpnStatusOf(null), VatErpnStatus.notSubmitted);
      expect(erpnStatusOf(''), VatErpnStatus.notSubmitted);
      expect(erpnStatusOf('awaitingBuyer'), isNull);
      expect(erpnStatusOf('QUARANTINE'), isNull);
      expect(erpnStatusOf('QUARANTINE').labelOr('QUARANTINE'), 'QUARANTINE');
      expect(erpnStatusOf('REJECTED').labelOr('REJECTED'), 'Відмовлено');
    });

    test('only unsent and rejected invoices can be (re)sent', () {
      expect(
        [
          for (final s in VatErpnStatus.values)
            if (s.canSubmit) s,
        ],
        [VatErpnStatus.notSubmitted, VatErpnStatus.rejected],
      );
      expect(VatErpnStatus.registered.isOpen, isFalse);
      expect(VatErpnStatus.awaitingBuyer.isOpen, isFalse);
      expect(VatErpnStatus.suspended.isOpen, isTrue);
      // A state from a newer server: there is nothing to send, and the deadline
      // is running.
      expect(erpnStatusOf('QUARANTINE').canSubmit, isFalse);
      expect(erpnStatusOf('QUARANTINE').isOpen, isTrue);
    });
  });

  group('classifyDeadline', () {
    final today = DateTime(2026, 4, 16, 15, 30);

    ({DeadlineState state, int days}) c(String d, [String? s]) =>
        classifyDeadline(deadline: d, status: erpnStatusOf(s), today: today);

    test('overdue, today, soon and in time for open invoices', () {
      expect(c('2026-04-05'), (state: DeadlineState.overdue, days: 11));
      expect(c('2026-04-15'), (state: DeadlineState.overdue, days: 1));
      expect(c('2026-04-16'), (state: DeadlineState.dueToday, days: 0));
      expect(c('2026-04-18'), (state: DeadlineState.dueSoon, days: 2));
      expect(c('2026-04-19'), (state: DeadlineState.dueSoon, days: 3));
      expect(c('2026-04-20'), (state: DeadlineState.pending, days: 4));
      // 16.04 → 18.05: 14 days of April + 18 of May.
      expect(c('2026-05-18'), (state: DeadlineState.pending, days: 32));
    });

    test('registered invoices are done whatever the date', () {
      expect(c('2026-04-05', 'REGISTERED').state, DeadlineState.done);
      expect(c('2026-04-30', 'AWAITING_BUYER').state, DeadlineState.done);
    });

    test('counts calendar days across the DST switch (29.03.2026)', () {
      final r = classifyDeadline(
        deadline: '2026-04-05',
        status: VatErpnStatus.notSubmitted,
        today: DateTime(2026, 3, 28),
      );
      expect(r, (state: DeadlineState.pending, days: 8));
    });

    test('unparsable deadlines are not flagged', () {
      expect(c('—').state, DeadlineState.pending);
    });

    test('property: days equal the calendar distance', () {
      final rnd = Random(7);
      for (var i = 0; i < 300; i++) {
        final offset = rnd.nextInt(400) - 200;
        final d = DateTime(2026, 4, 16 + offset);
        final iso =
            '${d.year}-${d.month.toString().padLeft(2, '0')}-'
            '${d.day.toString().padLeft(2, '0')}';
        final r = c(iso);
        expect(r.days, offset.abs(), reason: iso);
        expect(
          r.state,
          offset < 0
              ? DeadlineState.overdue
              : offset == 0
              ? DeadlineState.dueToday
              : offset <= 3
              ? DeadlineState.dueSoon
              : DeadlineState.pending,
        );
      }
    });
  });

  group('registry models', () {
    TaxInvoiceEntry entry(String status, String? penalty, [String id = 'x']) =>
        TaxInvoiceEntry.fromJson({
          'docId': id,
          'number': 'ПН-1',
          'date': '2026-03-05',
          r'counterparty$': 'ТОВ «Альфа»',
          'status': status,
          'deadline': '2026-04-05',
          'penalty': ?penalty,
        });

    test('the statuses are counted; the totals are the server\'s '
        '(vat.erpnStatusTotals.get)', () {
      expect(
        countByStatus([
          entry('REGISTERED', '0.10'),
          entry('REGISTERED', '0.20'),
          entry('SUSPENDED', null),
          entry('NOT_SUBMITTED', '1999.70'),
        ]),
        {
          VatErpnStatus.registered: 2,
          VatErpnStatus.suspended: 1,
          VatErpnStatus.notSubmitted: 1,
        },
      );
      final t = VatErpnTotals.fromJson({
        'count': 4,
        'total': '3900.00',
        'vat': '650.00',
        'penalties': '52.50',
      });
      expect(
        [t.count, t.total, t.vat, t.penalties],
        [4, '3900.00', '650.00', '52.50'],
      );
      expect(t.hasPenalties, isTrue);
      expect(VatErpnTotals.fromJson({'penalties': '0.00'}).hasPenalties, false);
    });

    test('hasPenalty ignores zero and missing penalties', () {
      expect(entry('NOT_SUBMITTED', '0.00').hasPenalty, isFalse);
      expect(entry('NOT_SUBMITTED', null).hasPenalty, isFalse);
      expect(entry('NOT_SUBMITTED', '0.01').hasPenalty, isTrue);
    });

    test('missing docId is a format error, not a silent default', () {
      expect(
        () => TaxInvoiceEntry.fromJson({'number': 'ПН-1'}),
        throwsFormatException,
      );
    });

    test('generate result accepts structured and plain skipped items', () {
      final r = GenerateResult.fromJson({
        'created': const <Object?>[],
        'skipped': [
          {'reason': 'Немає першої події', r'counterparty$': 'ТОВ «Альфа»'},
          'Договір без контрагента',
        ],
      });
      expect(r.skipped.first.subject, 'ТОВ «Альфа»');
      expect(r.skipped.first.reason, 'Немає першої події');
      expect(r.skipped.last.subject, '');
      expect(r.skipped.last.reason, 'Договір без контрагента');
    });

    test('SEA balance: the server\'s balance and components as given; '
        'malformed amounts fail parsing', () {
      final ok = SeaBalance.fromJson({
        'balance': '1500.00',
        'components': {
          'opening': '100.00',
          'incoming': '3000.00',
          'customs': '200.00',
          'topups': '500.00',
          'overdraft': '50.00',
          'outgoing': '2200.00',
          'refund': '100.00',
          'excess': '50.00',
        },
      });
      expect(ok.balance, '1500.00');
      expect(
        [ok.opening, ok.incoming, ok.customs, ok.topups],
        ['100.00', '3000.00', '200.00', '500.00'],
      );
      expect(
        [ok.overdraft, ok.outgoing, ok.refund, ok.excess],
        ['50.00', '2200.00', '100.00', '50.00'],
      );
      final missing = SeaBalance.fromJson({'balance': '10.00'});
      expect(missing.balance, '10.00');
      expect(missing.incoming, '0');
      expect(missing.excess, '0');
      expect(
        () => SeaBalance.fromJson({'balance': 'n/a'}),
        throwsFormatException,
      );
    });
  });

  group('buildDeadlineRows', () {
    VatDeadline d(String id, String deadline, String status) =>
        VatDeadline.fromJson({
          'docId': id,
          'number': id,
          'deadline': deadline,
          'status': status,
        });

    test('sorts by urgency then date; the penalty is of the row', () {
      final rows = buildDeadlineRows([
        d('done', '2026-04-01', 'REGISTERED'),
        d('later', '2026-04-30', 'NOT_SUBMITTED'),
        d('soon', '2026-04-18', 'SUSPENDED'),
        d('late2', '2026-04-10', 'NOT_SUBMITTED'),
        VatDeadline.fromJson({
          'docId': 'late1',
          'number': 'late1',
          'deadline': '2026-04-05',
          'status': 'REJECTED',
          'penalty': '120.00',
        }),
        d('today', '2026-04-16', 'NOT_SUBMITTED'),
      ], DateTime(2026, 4, 16));
      expect(
        [for (final r in rows) r.item.docId],
        ['late1', 'late2', 'today', 'soon', 'later', 'done'],
      );
      expect(rows.first.penalty, '120.00');
      expect(rows.first.days, 11);
      expect(rows[1].penalty, isNull);
    });
  });

  group('ПН / РК у реєстрі', () {
    TaxInvoiceEntry entry(
      String type,
      String? kind,
      String total,
      String vat,
    ) => TaxInvoiceEntry.fromJson({
      'docId': 'x',
      'type': type,
      'kind': ?kind,
      'status': 'REGISTERED',
      'total': total,
      'vat': vat,
    });

    test('kind labels; the signed amounts are those of the server', () {
      final ti = entry('vat.tax_invoice', null, '1200.00', '200.00');
      final dec = entry('vat.tax_adjustment', 'DECREASE', '240.00', '40.00');
      final inc = entry('vat.tax_adjustment', 'INCREASE', '120.00', '20.00');
      final same = entry('vat.tax_adjustment', 'NO_CHANGE', '0', '0');
      final nom = entry('vat.tax_adjustment', 'NOMENCLATURE', '60.00', '10');
      expect([ti, dec, inc, same, nom].map((e) => e.kindLabel), [
        'ПН',
        'РК (зменш.)',
        'РК (збільш.)',
        'РК (без зміни суми)',
        'РК (номенклатура)',
      ]);
      // An adjustment without a kind decreases (the server default).
      expect(
        entry('vat.tax_adjustment', null, '10', '2').kindLabel,
        'РК (зменш.)',
      );
      expect([ti.shortType, dec.shortType], ['ПН', 'РК']);
      // A nomenclature change takes the sign of its rows: «+» here, as the
      // server says, not the «−» of a decreasing adjustment.
      final signed = TaxInvoiceEntry.fromJson({
        'docId': 'n1',
        'type': 'vat.tax_adjustment',
        'kind': 'NOMENCLATURE',
        'status': 'REGISTERED',
        'total': '60.00',
        'vat': '10.00',
        'signedTotal': '60.00',
        'signedVat': '10.00',
      });
      expect([signed.signedTotal, signed.signedVat], ['60.00', '10.00']);
    });

    test('submission result carries the СЕА shortage and receipts parse', () {
      final r = ErpnSubmitResult.fromJson({
        'status': 'REJECTED',
        'seaShortage': '50.00',
        'registeredAt': null,
      });
      expect(r.status, VatErpnStatus.rejected);
      expect(r.seaShortage, '50.00');
      expect(r.registeredAt, isNull);
      final receipt = ErpnReceipt.fromJson({
        'date': '2026-03-14',
        'action': 'BUYER_REGISTER',
        'status': 'REGISTERED',
        'reason': 'Зареєстровано покупцем',
      });
      expect(receipt.actionLabel, 'Реєстрація покупцем');
      expect(receipt.statusLabel, 'Зареєстровано');
      expect(ErpnReceipt.fromJson({'action': 'OTHER'}).actionLabel, 'OTHER');
    });
  });

  test('ЄРПН data of a tax invoice comes from `extra.erpn`', () {
    final doc = Document.fromJson({
      'id': 'd1',
      'type': 'vat.tax_invoice',
      'org': 'o',
      'date': '2027-01-12',
      'status': 'POSTED',
      'version': 2,
      'extra': {
        'erpn': {
          'status': 'NOT_SUBMITTED',
          'statusLabel': 'Не подано на реєстрацію',
          'deadline': '2027-02-05',
          'daysLeft': 24,
          'daysLate': 0,
          'penalty': '0.00',
        },
      },
    });
    final erpn = doc.erpn!;
    expect(erpn.status, VatErpnStatus.notSubmitted);
    expect(erpn.statusLabel, 'Не подано на реєстрацію');
    expect(erpn.deadline, '2027-02-05');
    expect(erpn.daysLeft, 24);
    expect(erpn.isRegistered, isFalse);
    // `extra` is sent back unchanged (the server ignores it on save).
    expect(doc.toJson()['extra'], isA<Map<String, Object?>>());
    final plain = Document.fromJson({
      'type': 'trade.sales_invoice',
      'date': '',
    });
    expect(plain.erpn, isNull);
    expect(plain.serverExtra, isEmpty);
  });
}
