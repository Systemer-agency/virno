import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/localtax/localtax_api.dart';
import 'package:oblik/features/localtax/localtax_calendar_page/localtax_calendar_page.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';
import 'localtax_calendar_page_harness.dart';

/// The calendar of scenario `local-taxes/calendar-legal-entity-2026`.
FakeRpc _rpc() {
  final rpc = standardRpc();
  rpc.onValue('localtax.calendar.get', [
    {
      'key': 'declaration:J0602008:2026',
      'kind': 'DECLARATION',
      'tax': 'land_tax',
      'taxLabel': 'Земельний податок',
      'form': 'J0602008',
      'period': '2026',
      'label': 'Декларація з плати за землю на рік',
      'due': '2026-02-20',
      'dueNominal': '2026-02-20',
      'weekend': false,
      'dueNote': 'п. 286.2 ПКУ: щороку до 20 лютого',
      'accrued': '0.00',
      'paid': '0.00',
      'balance': '0.00',
      'status': 'DONE',
    },
    {
      'key': 'payment:land_tax:2026-02',
      'kind': 'PAYMENT',
      'tax': 'land_tax',
      'taxLabel': 'Земельний податок',
      'period': '2026-02',
      'label': 'Земельний податок за лютий 2026 р.',
      'due': '2026-03-30',
      'dueNominal': '2026-03-30',
      'weekend': false,
      'dueNote': 'п. 287.3 ПКУ: протягом 30 календарних днів',
      'accrued': '2520.00',
      'paid': '0.00',
      'balance': '2520.00',
      'status': 'OVERDUE',
      'communities': [
        {
          'community': 'c1',
          'name': 'Київська міська територіальна громада',
          'accrued': '2520.00',
          'paid': '0.00',
          'balance': '2520.00',
        },
      ],
    },
    {
      'key': 'payment:transport_tax:2026-Q4',
      'kind': 'PAYMENT',
      'tax': 'transport_tax',
      'taxLabel': 'Транспортний податок',
      'period': '2026-Q4',
      'label': 'Транспортний податок за 4 квартал 2026 р.',
      'due': '2027-02-01',
      'dueNominal': '2027-01-30',
      'weekend': true,
      'dueNote': 'пп. 267.8.1 «б» ПКУ; п. 57.1 ПКУ',
      'accrued': '0.00',
      'paid': '0.00',
      'balance': '0.00',
      'status': 'DUE',
    },
  ]);
  return rpc;
}

void main() {
  testWidgets('the calendar shows deadlines, debts and the state', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(
      tester,
      rpc,
      location: '/localtax/calendar',
      store: const {'session.period': '2026-04'},
    );
    expect(rpc.lastParams('localtax.calendar.get')['year'], 2026);
    final calendar = app.harness(LocalTaxCalendarPageHarness.kind);
    expect(calendar.table, isShown);
    expect(app.screen, showsText('Земельний податок за лютий 2026 р.'));
    expect(app.screen, showsText('прострочено'));
    expect(app.screen, showsText('подано'));
    expect(app.screen, showsText('01.02.2027'));
    expect(calendar.countTextMatching(RegExp(r'2.520,00')), greaterThan(0));
  });

  test('Enter opens the package of a declaration or a new payment', () {
    final decl = LocalTaxObligation.fromJson(const {
      'key': 'declaration:J0602008:2026',
      'kind': 'DECLARATION',
      'form': 'J0602008',
      'period': '2026',
      'due': '2026-02-20',
      'status': 'DUE',
    });
    expect(
      localTaxTarget(decl),
      '/regforms?module=localtax&form=J0602008&period=2026',
    );
    final pay = LocalTaxObligation.fromJson(const {
      'key': 'payment:land_tax:2026-01',
      'kind': 'PAYMENT',
      'period': '2026-01',
      'due': '2026-03-02',
      'status': 'DONE',
    });
    expect(localTaxTarget(pay), '/documents/new/cash.bank_payment');
    expect(pay.statusLabel, 'сплачено');
    expect(localTaxTone(LocalTaxObligationStatus.overdue), StatusTone.error);
    expect(dueMonthLabel('2026-03'), contains('2026'));
  });
}
