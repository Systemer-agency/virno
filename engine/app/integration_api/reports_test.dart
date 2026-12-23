// Every report of meta.reports runs with the parameters that the report viewer
// would send, and every drill-down link of the result resolves.
@Tags(['integration'])
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/decimal.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_logic.dart';

import 'support/live_server.dart';

/// Column types the report table knows how to format.
const _columnTypes = {
  'STRING',
  'TEXT',
  'AMOUNT',
  'QTY',
  'PRICE',
  'RATE',
  'DATE',
  'INT',
  'PERIOD',
  'DECIMAL',
};

Iterable<ReportRow> _allRows(List<ReportRow> rows) sync* {
  for (final r in rows) {
    yield r;
    yield* _allRows(r.children);
  }
}

Decimal _dec(Object? v) =>
    v == null ? Decimal.zero : Decimal.parse(v.toString());

Future<void> main() async {
  final server = await LiveServer.connect();
  final skip = server == null ? LiveServer.skipReason : false;

  group('reports', () {
    late String org;
    late Period period;
    late List<ReportMeta> reports;
    late Map<String, SubcontoKind> kinds;

    setUpAll(() async {
      org = await server!.orgId();
      // March of the demo year has sales, purchases, payroll, VAT and a closed
      // month with every closing step.
      period = Period(await server.demoYear(), 3);
      reports = await server.api.reports();
      kinds = {for (final k in await server.api.subcontoKinds()) k.code: k};
    });

    /// A value for a required parameter that the session does not fill; `null`
    /// if the demo database has nothing to choose (a report of a module whose
    /// data the demo template does not seed yet, e.g. production or ФОП).
    Future<Object?> requiredValue(
      ReportMeta r,
      FieldMeta p,
      JsonMap params,
    ) async {
      switch (p.kind) {
        case FieldKind.account:
          return r.code == 'account_analysis' ? '36' : '361';
        case FieldKind.enum_:
          return p.name == 'kind' ? 'counterparty' : p.enumValues.first.value;
        case FieldKind.ref:
          final resolved = p.resolveFor(params, const {}, kinds);
          if (resolved.isDocumentRef) {
            final docs = await server!.api.docList(
              org: org,
              types: resolved.refType == FieldMeta.anyDocumentRef
                  ? const ['trade.sales_invoice']
                  : [resolved.refType!],
              status: DocStatus.posted,
              from: period.fromIso,
              to: period.toIso,
              limit: 1,
            );
            return docs.items.firstOrNull?.id;
          }
          final type = (await server!.api.catalogTypes())
              .where((t) => t.code == resolved.refType)
              .firstOrNull;
          if (type == null) return null;
          final page = await server.api.catalogList(
            type: type.code,
            org: type.orgScoped ? org : null,
            limit: 50,
          );
          final items = page.items.where((i) => !i.isGroup);
          if (r.code == 'trade.reconciliation_act') {
            return items.firstWhere((i) => i.name.contains('Альфа')).id;
          }
          if (r.code == 'cash.bank_statement') {
            return items.firstWhere((i) => i.data['kind'] == 'CURRENT').id;
          }
          return items.firstOrNull?.id;
        case FieldKind.string ||
            FieldKind.text ||
            FieldKind.int_ ||
            FieldKind.decimal ||
            FieldKind.amount ||
            FieldKind.qty ||
            FieldKind.price ||
            FieldKind.rate ||
            FieldKind.date ||
            FieldKind.period ||
            FieldKind.bool_ ||
            FieldKind.composite ||
            FieldKind.analytics ||
            FieldKind.costAddress ||
            FieldKind.analyticsSplit:
          return null;
      }
    }

    Future<JsonMap?> paramsFor(ReportMeta r) async {
      final params = {
        for (final e in defaultReportParams(
          r,
          org: org,
          period: period,
        ).entries)
          if (!e.key.endsWith(r'$')) e.key: e.value,
      };
      for (final p in r.params) {
        if (!p.required || params[p.name] != null) continue;
        final value = await requiredValue(r, p, params);
        if (value == null) return null;
        params[p.name] = value;
      }
      // The report builder runs a spec: the first built-in template (the trial
      // balance); its cells drill down into `report_builder.custom_report_details`.
      if (r.code == 'report_builder.custom_report' ||
          r.code == 'report_builder.custom_report_details') {
        final templates = await server!.callList('reportBuilder.template.list');
        params['spec'] = asJsonMap(templates.first)['spec'];
      }
      return params;
    }

    void checkShape(String code, ReportResult result) {
      expect(result.title, isNotEmpty, reason: code);
      expect(result.columns, isNotEmpty, reason: code);
      final keys = {for (final c in result.columns) c.key};
      for (final c in result.columns) {
        expect(c.label, isNotEmpty, reason: '$code.${c.key}');
      }
      // Cells may carry hidden data (`recorder`, `value`); every drill-down
      // must sit on a visible column.
      for (final row in _allRows(result.rows)) {
        for (final k in row.drill.keys) {
          expect(
            keys,
            contains(k),
            reason: '$code: розшифровка $k без колонки',
          );
        }
      }
    }

    /// Opens up to [limit] distinct drill targets of [result].
    Future<int> followDrills(
      String code,
      JsonMap params,
      ReportResult result, {
      int limit = 12,
      int depth = 2,
    }) async {
      final seen = <String>{};
      var opened = 0;
      for (final row in _allRows(result.rows)) {
        for (final target in row.drill.values) {
          final key = target.toJson().toString();
          if (!seen.add(key) || opened >= limit) continue;
          opened++;
          switch (target) {
            case ReportDrill(:final code):
              final next = drillParams(params, target);
              final sub = await server!.api.reportRun(code, next);
              checkShape(code, sub);
              if (depth > 1) {
                await followDrills(code, next, sub, limit: 3, depth: depth - 1);
              }
            case DocumentDrill(:final id):
              final doc = await server!.api.docGet(id);
              expect(doc.id, id);
            case CatalogDrill(:final type, :final id):
              final item = await server!.api.catalogGet(type, id);
              expect(item.id, id);
            // A report row drops it (`ReportRow.fromJson`).
            case PolicyDrill():
              fail('a report cell leads to an option of the policy');
          }
        }
      }
      return opened;
    }

    test(
      'every report runs with session parameters and its drills resolve',
      () async {
        final raw = await server!.callList('meta.reports');
        expect(raw.length, reports.length);
        final drilled = <String>[];
        final skipped = <String>[];
        for (final r in reports) {
          final params = await paramsFor(r);
          if (params == null) {
            skipped.add(r.code);
            continue;
          }
          final rawResult = await server.callMap('report.run', {
            'code': r.code,
            'params': params,
          });
          for (final c in asJsonList(rawResult['columns'])) {
            expect(
              _columnTypes,
              contains(asJsonMap(c)['type']),
              reason: '${r.code}: тип колонки',
            );
          }
          final result = await server.api.reportRun(r.code, params);
          checkShape(r.code, result);
          if (await followDrills(r.code, params, result) > 0) {
            drilled.add(r.code);
          }
        }
        // The core reports and those of the demo trade template always run.
        expect(skipped, isNot(contains('trial_balance')));
        expect(
          skipped.length,
          lessThan(reports.length ~/ 2),
          reason: '$skipped',
        );
        // These reports are known to have rows that drill down in the demo
        // data.
        expect(
          drilled,
          containsAll(const [
            'trial_balance',
            'account_card',
            'entries_journal',
            'trade.sales_gross_profit',
            'inventory.stock_balance',
          ]),
        );
      },
    );

    test('trial balance: double entry and drill-down to a document', () async {
      final params = {'org': org, 'from': period.fromIso, 'to': period.toIso};
      final tb = await server!.api.reportRun('trial_balance', params);
      final t = tb.totals;
      expect(_dec(t['openDr']), _dec(t['openCr']));
      expect(_dec(t['turnDr']), _dec(t['turnCr']));
      expect(_dec(t['closeDr']), _dec(t['closeCr']));
      expect(_dec(t['turnDr']).isZero, isFalse);
      // ОСВ → картка рахунку 361 → документ.
      final row361 = _allRows(tb.rows)
          .firstWhere((r) => r.cells['account'] == '361');
      final drill = row361.drill.values.whereType<ReportDrill>().first;
      expect(drill.code, 'account_card');
      final cardParams = drillParams(params, drill);
      final card = await server.api.reportRun('account_card', cardParams);
      final docDrill = _allRows(card.rows)
          .expand((r) => r.drill.values)
          .whereType<DocumentDrill>()
          .first;
      final doc = await server.api.docGet(docDrill.id);
      expect(doc.date.startsWith(period.toString()), isTrue);
      // The card's turnovers are the trial balance row of 361.
      expect(_dec(card.totals['debit']), _dec(row361.cells['turnDr']));
      expect(_dec(card.totals['credit']), _dec(row361.cells['turnCr']));
    });

    test('gross profit: the unit of an item is a column of its own after '
        'the item, empty in the rows of the documents', () async {
      final year = await server!.demoYear();
      final result = await server.api.reportRun('trade.sales_gross_profit', {
        'org': org,
        'from': '$year-01-01',
        'to': '$year-12-31',
      });
      // The generic viewer shows the columns of the result as they are.
      expect(result.columns[1].key, 'unit');
      expect(result.columns[1].label, 'Од.');
      final items = [
        for (final r in result.rows)
          if (r.children.isNotEmpty) r,
      ];
      expect(items, isNotEmpty);
      expect({
        for (final r in items) r.cells['unit'],
      }, isNot(contains(anyOf(isNull, ''))));
      for (final r in items) {
        for (final d in _allRows(r.children)) {
          expect(d.cells['unit'] ?? '', '', reason: '${d.cells}');
        }
      }
    });

    test('subconto analysis by counterparty resolves the value type', () async {
      final analysis = reports.firstWhere((r) => r.code == 'subconto_analysis');
      final value = analysis.params.firstWhere((p) => p.name == 'value');
      final resolved = value.resolveFor(
        {'kind': 'counterparty'},
        const {},
        kinds,
      );
      expect(resolved.refType, 'counterparty');
      final alpha = await server!.findItem(
        'counterparty',
        (c) => c.name.contains('Альфа'),
      );
      final result = await server.api.reportRun('subconto_analysis', {
        'org': org,
        'from': period.fromIso,
        'to': period.toIso,
        'kind': 'counterparty',
        'value': alpha.id,
      });
      final values = {for (final r in result.rows) r.cells['subconto']};
      expect(values, {alpha.name});
    });
  }, skip: skip);
}
