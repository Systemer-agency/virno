import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/payroll/payroll_api.dart';

import '../../support/fake_rpc.dart';

ReportMeta meta(List<String> names) => ReportMeta.fromJson({
  'code': 'r',
  'label': 'R',
  'module': 'payroll',
  'params': [
    for (final n in names) {'name': n, 'label': n, 'kind': 'STRING'},
  ],
});

void main() {
  final feb = Period(2028, 2);

  group('periodReportParams', () {
    test('without metadata falls back to org + month bounds', () {
      // 2028 is a leap year: February ends on the 29th.
      expect(periodReportParams(null, org: 'o', period: feb), {
        'org': 'o',
        'from': '2028-02-01',
        'to': '2028-02-29',
      });
    });

    test('fills only the parameters the report declares', () {
      expect(
        periodReportParams(meta(['org', 'period']), org: 'o', period: feb),
        {'org': 'o', 'period': '2028-02'},
      );
      expect(
        periodReportParams(
          meta(['org', 'date', 'year']),
          org: 'o',
          period: feb,
        ),
        {'org': 'o', 'date': '2028-02-29', 'year': 2028},
      );
    });

    test('never sends representation keys', () {
      final p = periodReportParams(meta(['org']), org: 'o', period: feb);
      expect(p.keys.where((k) => k.endsWith(r'$')), isEmpty);
    });
  });

  group('PayrollApi', () {
    test('preview and payslip send the contract parameters', () async {
      final rpc = FakeRpc()
        ..onValue('payroll.preview', {
          'id': 'd',
          'type': payrollAccrualType,
          'org': 'o',
          'date': '2028-02-29',
          'version': 0,
        })
        ..onValue('payroll.payslip.get', {
          'title': 'Лист',
          'columns': <Object?>[],
          'rows': <Object?>[],
        });
      final api = PayrollApi(rpc);
      final doc = await api.preview('o', feb);
      expect(doc.isNew, isTrue);
      expect(rpc.lastParams('payroll.preview'), {
        'org': 'o',
        'period': '2028-02',
      });
      final slip = await api.payslip('o', feb, 'e');
      expect(slip.title, 'Лист');
      expect(rpc.lastParams('payroll.payslip.get'), {
        'org': 'o',
        'period': '2028-02',
        'employee': 'e',
      });
    });
  });
}
