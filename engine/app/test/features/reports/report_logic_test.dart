import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/format/period.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_logic.dart';

import '../../support/fixtures.dart';

void main() {
  final tb = ReportResult.fromJson(trialBalanceResult);
  final tbMeta = ReportMeta.fromJson(reportsMeta.first);

  group('hierarchy', () {
    test('visibleRows flattens and respects collapsed paths', () {
      expect(visibleRows(tb.rows, {}).map((v) => v.path), ['0', '0/0', '1']);
      expect(visibleRows(tb.rows, {'0'}).map((v) => v.row.cells['account']), [
        '28',
        '361',
      ]);
      expect(visibleRows(tb.rows, {}).map(rowLevel), [0, 1, 0]);
    });

    test('expandablePaths lists rows with children only', () {
      expect(expandablePaths(tb.rows), {'0'});
    });
  });

  group('params', () {
    test('defaults from session and metadata', () {
      final p = defaultReportParams(
        tbMeta,
        org: orgId,
        orgName: 'ТОВ «Приклад Трейд»',
        period: Period(2026, 2),
      );
      expect(p, {
        'org': orgId,
        r'org$': 'ТОВ «Приклад Трейд»',
        'from': '2026-02-01',
        'to': '2026-02-28',
        'showSubaccounts': true,
      });
    });

    test('query string overrides are coerced to the param kind', () {
      final p = initialReportParams(
        tbMeta,
        org: orgId,
        period: Period(2026, 3),
        query: {'account': '281', 'showSubaccounts': 'false', 'run': '1'},
      );
      expect(p['account'], '281');
      expect(p['showSubaccounts'], false);
      expect(p.containsKey('run'), isFalse);
      expect(
        coerceParam(
          const FieldMeta(name: 'n', label: 'n', kind: FieldKind.int_),
          '2',
        ),
        2,
      );
    });

    test('drill inherits org and dates, drill params win', () {
      final p = drillParams(
        {
          'org': orgId,
          'from': '2026-03-01',
          'to': '2026-03-31',
          'account': '28',
          'showSubaccounts': true,
        },
        const ReportDrill(
          code: 'account_card',
          params: {'account': '281', 'to': '2026-03-15'},
        ),
      );
      expect(p, {
        'org': orgId,
        'from': '2026-03-01',
        'to': '2026-03-15',
        'account': '281',
      });
    });

    test('the name of the inherited organization goes along', () {
      final current = {
        'org': orgId,
        r'org$': 'ТОВ «Приклад Трейд»',
        'from': '2025-03-01',
        'to': '2025-03-31',
      };
      final same = drillParams(
        current,
        ReportDrill(
          code: 'entries_journal',
          params: {'org': orgId, 'account': '36'},
        ),
      );
      expect(same[r'org$'], 'ТОВ «Приклад Трейд»');
      final other = drillParams(
        current,
        const ReportDrill(code: 'entries_journal', params: {'org': 'org-2'}),
      );
      expect(other.containsKey(r'org$'), isFalse);
    });
  });

  group('CSV', () {
    test('exact export of the trial balance fixture', () {
      final csv = reportToCsv(tb);
      final expected = [
        'Оборотно-сальдова відомість',
        '01.03.2026–31.03.2026',
        'Рахунок;Сальдо на початок Дт;Оборот Дт;Оборот Кт;Сальдо на кінець Дт',
        '28;1000,00;500,00;300,00;1200,00',
        '  281;1000,00;500,00;300,00;1200,00',
        '361;0,00;1440,00;0,00;1440,00',
        'Разом;1000,00;1940,00;300,00;2640,00',
      ].join('\r\n');
      expect(csv, '$expected\r\n');
    });

    test('quotes separators and quotes, formats dates', () {
      final r = ReportResult.fromJson({
        'title': '',
        'columns': [
          {'key': 'name', 'label': 'Назва; повна', 'type': 'string'},
          {'key': 'd', 'label': 'Дата', 'type': 'date'},
        ],
        'rows': [
          {
            'cells': {'name': 'ТОВ "Альфа"', 'd': '2026-03-05'},
          },
        ],
      });
      expect(
        reportToCsv(r),
        '"Назва; повна";Дата\r\n"ТОВ ""Альфа""";05.03.2026\r\n',
      );
    });

    test('a text a spreadsheet would run as a formula gets a quote', () {
      final r = ReportResult.fromJson({
        'title': '=Звіт',
        'columns': [
          {'key': 'name', 'label': '@Назва', 'type': 'string'},
          {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
        ],
        'rows': [
          for (final name in [
            '=HYPERLINK("http://example.com";"x")',
            '+380441234567',
            '-2+3',
            '@SUM(A1)',
            '\tтаб',
            '\rCR',
            'ТОВ "Альфа"',
          ])
            {
              'cells': {'name': name, 'sum': '-1500.00'},
            },
        ],
      });
      expect(reportToCsv(r).split('\r\n'), [
        "'=Звіт",
        "'@Назва;Сума",
        '"\'=HYPERLINK(""http://example.com"";""x"")";-1500,00',
        "'+380441234567;-1500,00",
        "'-2+3;-1500,00",
        "'@SUM(A1);-1500,00",
        "'\tтаб;-1500,00",
        '"\'\rCR";-1500,00',
        '"ТОВ ""Альфа""";-1500,00',
        '',
      ]);
    });

    test('file name', () {
      expect(
        csvFileName('trial_balance', {'to': '2026-03-31'}),
        'trial_balance_2026-03-31.csv',
      );
      expect(csvFileName('assets.list', {}), 'assets.list.csv');
    });
  });

  test('the group of «Звіти» is the one the module declares', () {
    const modules = [
      ModuleInfo(
        code: 'engine',
        label: 'Ядро',
        reportGroup: 'Бухгалтерський облік',
      ),
      ModuleInfo(code: 'vat', label: 'ПДВ', reportGroup: 'ПДВ'),
      ModuleInfo(
        code: 'closing',
        label: 'Закриття періоду',
        reportGroup: 'Закриття і фінзвітність',
      ),
      ModuleInfo(
        code: 'statements',
        label: 'Фінансова звітність',
        reportGroup: 'Закриття і фінзвітність',
      ),
      ModuleInfo(
        code: 'report_builder',
        label: 'Конструктор звітів',
        reportGroup: 'Бухгалтерський облік',
      ),
    ];
    expect(reportGroupOf('engine', modules), 'Бухгалтерський облік');
    expect(reportGroupOf('vat', modules), 'ПДВ');
    // The closing and the financial statements share one group.
    expect(reportGroupOf('closing', modules), 'Закриття і фінзвітність');
    expect(reportGroupOf('statements', modules), 'Закриття і фінзвітність');
    // The report builder lists its reports with the core ones.
    expect(reportGroupOf('report_builder', modules), 'Бухгалтерський облік');
    // A module the server does not list: never its code.
    expect(reportGroupOf('custom', modules), 'Інші');
    expect(reportGroupOf('', modules), 'Інші');
  });
}
