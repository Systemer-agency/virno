// «Звітність → Фінансова звітність»: the client models read the live
// `statements.*` and `profitTax.regime.get` / `profitTax.taxLoss.get` of the
// demo organization (ПКУ пп. 134.1.1, п. 140.4.4).
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/server_enums.g.dart';
import 'package:oblik/features/profit_tax/profit_tax_api.dart';
import 'package:oblik/features/statements/statements_api.dart';
import 'package:oblik/features/statements/statements_models.dart';

import 'support/live_server.dart';

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('financial statements of the demo year', () {
    late StatementsApi api;
    late String org;
    late int year;

    setUpAll(() async {
      api = StatementsApi(server!.rpc);
      org = await server.orgId();
      year = await server.demoYear();
    });

    test('the package of the year: forms, columns, lines, controls', () async {
      final p = await api.package(org, '$year-12-31');
      expect(p.to, '$year-12-31');
      expect(p.framework, isNotNull);
      final balance = p.forms.firstWhere((f) => f.isBalance);
      expect(balance.columns.map((c) => c.key), ['begin', 'end']);
      expect(balance.valueLines.map((l) => l.code), contains('1300'));
      expect(p.controls, isNotEmpty);
      expect(p.approvable, p.blocking.isEmpty);
    });

    test('comparatives typed in the screen are stored and read back', () async {
      final p = await api.package(org, '$year-12-31');
      final income = p.forms.firstWhere(
        (f) => f.kind == StatementsFormKind.income,
      );
      final r = comparativeLines(income, {'2000': '125 000,50'});
      await api.setComparatives(
        org: org,
        form: income,
        year: year,
        month: 12,
        lines: r.lines,
      );
      final stored = comparativesOf(
        await api.comparatives(org, year),
        income,
        12,
      );
      expect(stored['2000']?.exact, '125000.50');
      // An empty list removes them.
      await api.setComparatives(
        org: org,
        form: income,
        year: year,
        month: 12,
        lines: const [],
      );
      expect(
        comparativesOf(await api.comparatives(org, year), income, 12),
        isEmpty,
      );
    });

    test('approval history and the run status', () async {
      final runs = await api.runs(org, year);
      for (final r in runs) {
        expect(r.periodYear, year);
        expect(r.status.label, isNotEmpty);
      }
    });

    test('the profit tax regime and the tax loss of the year', () async {
      final profitTax = ProfitTaxApi(server!.rpc);
      final regime = await profitTax.profitTaxRegime(org, year);
      expect(regime.year, year);
      expect(regime.limit, '40000000.00');
      expect(ProfitTaxPeriod.values, contains(regime.period));
      final loss = await profitTax.taxLoss(org, year);
      expect(loss.year, year);
    });
  }, skip: skip);
}
