import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/grid_sort.dart';
import 'package:oblik/features/reports/report_logic.dart';

import '../../harness_core/harness.dart';
import '../../support/fake_rpc.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

const _amount = ReportColumn(key: 'sum', label: 'Сума', type: FieldKind.amount);
const _name = ReportColumn(key: 'name', label: 'Назва');

ReportRow _row(
  String? name,
  String? sum, {
  ReportRowStyle style = ReportRowStyle.normal,
  List<ReportRow> children = const [],
}) => ReportRow(
  cells: {'name': ?name, 'sum': ?sum},
  style: style,
  children: children,
);

/// Account card: chronological, and the server reports `sortable: false`.
List<JsonMap> _reportsMeta() => [
  for (final r in reportsMeta)
    if (r['code'] == 'account_card') {...r, 'sortable': false} else r,
];

FakeRpc _rpc() => standardRpc()
  ..onValue('meta.reports', _reportsMeta())
  ..on(
    'report.run',
    (p) => p['code'] == 'account_card' ? accountCardResult : trialBalanceResult,
  )
  ..onValue('ui.prefs.set', <String, Object?>{});

/// Top-level account codes of the trial balance in screen order.
List<String> _accountOrder(ReportViewerHarness report) {
  final cells = [
    for (final code in ['28', '361'])
      (code, report.table.rowTopOf('account', code)),
  ]..sort((a, b) => a.$2.compareTo(b.$2));
  return [for (final c in cells) c.$1];
}

/// A flat result with equal names and amounts: a second key decides.
final _ties = ReportResult.fromJson({
  'title': 'Відомість тестового модуля',
  'columns': [
    {'key': 'name', 'label': 'Назва', 'type': 'string'},
    {'key': 'sum', 'label': 'Сума', 'type': 'amount'},
    {'key': 'qty', 'label': 'Кількість', 'type': 'quantity'},
  ],
  'rows': [
    for (final (name, sum, qty) in [
      ('Б', '10.00', '2'),
      ('А', '20.00', '1'),
      ('В', '10.00', '1'),
      ('А', '10.00', '3'),
    ])
      {
        'cells': {'name': name, 'sum': sum, 'qty': qty},
      },
  ],
});

/// The names in [table], top to bottom.
List<String> _names(ReportTableHarness table) => [
  for (final path in table.rowPaths) table.cellAt(path, 'name').text,
];

void main() {
  group('sortRowIndexesBy', () {
    test('ties of the first key are ordered by the second', () {
      final rows = [
        _row('Б', '10.00'),
        _row('А', '20.00'),
        _row('В', '10.00'),
        _row('А', '10.00'),
      ];
      expect(sortRowIndexesBy(rows, [(_amount, true), (_name, true)]), [
        3,
        0,
        2,
        1,
      ]);
      expect(sortRowIndexesBy(rows, [(_amount, false), (_name, false)]), [
        1,
        2,
        0,
        3,
      ]);
    });
  });

  // The report sorts as a spreadsheet does
  group('several keys', () {
    testWidgets('a click on another column keeps the order of ties', (
      tester,
    ) async {
      final table = await pumpReportTable(tester, _ties, sorting: true);
      await table.sortBy('Назва');
      expect(table.sortRank('Назва'), isNull);
      await table.sortBy('Сума');
      expect(_names(table), ['А', 'Б', 'В', 'А']);
      expect(table.sort, const GridSort('sum', then: [GridSortKey('name')]));
      expect((table.sortRank('Сума'), table.sortRank('Назва')), (1, 2));
      expect(table.sortRank('Кількість'), isNull);
    });

    testWidgets('Shift+click adds the next key, turns it, drops it', (
      tester,
    ) async {
      final table = await pumpReportTable(tester, _ties, sorting: true);
      await table.sortBy('Сума');
      expect(_names(table), ['Б', 'В', 'А', 'А']);
      await table.sortByAdding('Кількість');
      // 10,00: В (1), Б (2), А (3)
      expect(_names(table), ['В', 'Б', 'А', 'А']);
      expect(table.sortRank('Кількість'), 2);
      await table.sortByAdding('Кількість');
      expect(_names(table), ['А', 'Б', 'В', 'А']);
      expect(table.sortArrowIcon('Кількість'), DsIcons.arrowDown);
      await table.sortByAdding('Кількість');
      expect(table.sort, const GridSort('sum'));
      expect(table.isSortedBy('Кількість'), isFalse);
    });

    testWidgets('Ctrl+F6: a choice with Shift is the next key', (tester) async {
      final table = await pumpReportTable(tester, _ties, sorting: true);
      await table.sortBy('Сума');
      await table.cellAt('0', 'name').tap();
      var menu = await table.openSortMenu();
      expect(
        table.screen,
        showsText('Сортувати за… (Shift — наступним ключем)'),
      );
      await menu
          .byKey(DrillMenuEntryHarness.kind, const Key('report-sort-name-desc'))
          .shiftTap();
      expect(
        table.sort,
        const GridSort('sum', then: [GridSortKey('name', ascending: false)]),
      );
      expect(_names(table), ['В', 'Б', 'А', 'А']);

      // Shift+Enter on the focused entry does the same.
      menu = await table.openSortMenu();
      expect(table.screen, showsText('Ключ 2'));
      await table.keys.arrowDown(); // «Назва ↓» → «Сума ↑»
      await table.keys.arrowDown(); // «Сума ↓»
      await table.keys.shift(LogicalKeyboardKey.enter);
      expect(
        table.sort,
        const GridSort(
          'sum',
          ascending: false,
          then: [GridSortKey('name', ascending: false)],
        ),
      );

      // Without Shift: the first key, the old ones follow.
      menu = await table.openSortMenu();
      await menu
          .byKey(DrillMenuEntryHarness.kind, const Key('report-sort-qty-asc'))
          .tap();
      expect(
        table.sort,
        const GridSort(
          'qty',
          then: [
            GridSortKey('sum', ascending: false),
            GridSortKey('name', ascending: false),
          ],
        ),
      );
    });
  });

  group('sortRowIndexes', () {
    test('sorts between total rows, which keep their places', () {
      final rows = [
        _row('Сальдо на початок', '50.00', style: ReportRowStyle.total),
        _row('В', '30.00'),
        _row('А', '10.00'),
        _row('Б', '20.00'),
        _row('Обороти за період', '60.00', style: ReportRowStyle.total),
        _row('Сальдо на кінець', '110.00', style: ReportRowStyle.total),
      ];
      expect(sortRowIndexes(rows, _amount), [0, 2, 3, 1, 4, 5]);
      expect(sortRowIndexes(rows, _amount, ascending: false), [
        0,
        1,
        3,
        2,
        4,
        5,
      ]);
      expect(sortRowIndexes(rows, _name), [0, 2, 3, 1, 4, 5]);
    });

    test('amounts compare as numbers, empty cells go last both ways', () {
      final rows = [
        _row('a', '9.50'),
        _row('b', null),
        _row('c', '10.00'),
        _row('d', '-1.00'),
        _row('e', ''),
      ];
      expect(sortRowIndexes(rows, _amount), [3, 0, 2, 1, 4]);
      expect(sortRowIndexes(rows, _amount, ascending: false), [2, 0, 3, 1, 4]);
    });

    test('text in the Ukrainian alphabet order, case-insensitive, stable', () {
      final rows = [
        for (final n in [
          'Їжак',
          'ґанок',
          'Гора',
          'Єнот',
          'есе',
          'Ірис',
          'иней',
        ])
          _row(n, null),
        _row('гора', null),
      ];
      final order = [
        for (final i in sortRowIndexes(rows, _name)) rows[i].cells['name'],
      ];
      expect(order, [
        'Гора',
        'гора',
        'ґанок',
        'есе',
        'Єнот',
        'иней',
        'Ірис',
        'Їжак',
      ]);
    });

    test('visibleRows sorts every level and keeps the server paths', () {
      final rows = [
        _row(
          '28',
          '1200.00',
          style: ReportRowStyle.group,
          children: [_row('282', '200.00'), _row('281', '1000.00')],
        ),
        _row('361', '1440.00'),
        _row('Разом', '2640.00', style: ReportRowStyle.total),
      ];
      final sorted = visibleRows(
        rows,
        const {},
        sort: const GridSort('sum', ascending: false),
        columns: const [_name, _amount],
      );
      expect(
        [for (final v in sorted) v.row.cells['name']],
        ['361', '28', '281', '282', 'Разом'],
      );
      expect([for (final v in sorted) v.path], ['1', '0', '0/1', '0/0', '2']);
      // An unknown column (another report's stored order) changes nothing.
      expect(
        [
          for (final v in visibleRows(
            rows,
            const {},
            sort: const GridSort('gone'),
            columns: const [_name, _amount],
          ))
            v.path,
        ],
        ['0', '0/0', '0/1', '1', '2'],
      );
    });
  });

  testWidgets(
    'a header click sorts ↑, then ↓, then back; the order is stored',
    (tester) async {
      final rpc = _rpc();
      final app = await pumpApp(
        tester,
        rpc,
        location: '/reports/trial_balance',
      );
      final report = app.report;
      await report.run();
      expect(_accountOrder(report), ['28', '361']);

      await report.table.sortBy('closeDr');
      expect(report.table.sortArrow('closeDr'), isShown);
      expect(_accountOrder(report), ['28', '361']);
      expect(
        app.store.getString('ui.pref.sort.report.trial_balance'),
        '{"key":"closeDr","asc":true}',
      );
      expect(rpc.lastParams('ui.prefs.set'), {
        'values': {
          'sort.report.trial_balance': {'key': 'closeDr', 'asc': true},
        },
      });

      await report.table.sortBy('closeDr');
      expect(_accountOrder(report), ['361', '28']);
      // The subaccount stays under its account; «Разом» stays at the bottom.
      expect(
        report.table.rowTopOf('account', '281'),
        greaterThan(report.table.rowTopOf('account', '28')),
      );

      await report.table.sortBy('closeDr');
      expect(_accountOrder(report), ['28', '361']);
      expect(report.table.sortArrow('closeDr'), isNotShown);
      expect(app.store.getString('ui.pref.sort.report.trial_balance'), isNull);
    },
  );

  testWidgets('a stored order is applied when the report is formed', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance?run=1',
      store: const {
        'session.period': '2026-03',
        'ui.pref.sort.report.trial_balance': '{"key":"turnDr","asc":false}',
      },
    );
    expect(_accountOrder(app.report), ['361', '28']);
    expect(app.report.table.sortArrow('turnDr'), isShown);
  });

  testWidgets('Ctrl+F6 opens «Сортувати за…»', (tester) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance?run=1',
    );
    final table = app.report.table;
    await table.cellAt('1', 'account').tap();
    final menu = await table.openSortMenu();
    expect(app.screen, showsText('Сортувати за… (Shift — наступним ключем)'));
    await menu
        .byKey(DrillMenuEntryHarness.kind, const Key('report-sort-turnDr-desc'))
        .tap();
    expect(_accountOrder(app.report), ['361', '28']);
  });

  testWidgets('a report with sortable: false has no clickable headers', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/account_card?account=281&run=1',
      store: const {
        'session.period': '2026-03',
        // A stale order must not apply to a chronological report.
        'ui.pref.sort.report.account_card': '{"key":"cr","asc":false}',
      },
    );
    final table = app.report.table;
    final header = table.header('cr');
    expect(header, isShown);
    expect(table.headerLabel('cr').text, 'Кредит');
    expect(table.isHeaderClickable('cr'), isFalse);
    await header.tap();
    expect(table.sortArrow('cr'), isNotShown);
    expect(
      app.store.getString('ui.pref.sort.report.account_card'),
      '{"key":"cr","asc":false}',
    );
  });
}
