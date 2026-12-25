// Checks the report viewer on a phone: the parameters fold once the report is
// formed, so the table has the whole screen, in portrait and landscape. The bar
// keeps the parameters, «Варіанти» and «Сформувати»; the rest, including the
// buttons a module adds to the viewer (`reportViewer.buttons`), is in «⋮». The
// host shows the shortcut of such a button (`ReportViewerButton.shortcut`) for
// the mouse but not for a finger. The module is made up for the test.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/json.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_slots.dart';
import 'package:oblik/modules.dart';

import '../../../core/ui/table_selection/table_selection_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

var _pressed = 0;

final _module = ClientModule(
  'test_phone',
  label: 'Тестовий модуль',
  contributes: [
    reportViewer.add(
      ReportExtension(
        buttons: (ctx) => [
          ReportViewerButton(
            id: 'test-phone-send',
            tooltip: 'Надіслати звіт',
            icon: DsIcons.send,
            shortcut: const SingleActivator(LogicalKeyboardKey.f8),
            run: () => _pressed++,
          ),
        ],
      ),
    ),
  ],
);

Future<TestApp> _open(
  WidgetTester tester,
  Size window, {
  List<JsonMap> forms = const [],
}) {
  _pressed = 0;
  return pumpApp(
    tester,
    standardRpc()
      ..onValue('meta.reports', [
        for (final r in reportsMeta)
          r['code'] == 'trial_balance' ? {...r, 'printForms': forms} : r,
      ])
      ..onValue('report.variant.list', const <Object>[])
      ..on('report.run', (_) => trialBalanceResult),
    location: '/reports/trial_balance',
    modules: [...clientModules, _module],
    window: window,
  );
}

void main() {
  for (final (name, window) in [
    ('upright', WindowSize.phone),
    ('sideways', WindowSize.phoneLandscape),
  ]) {
    testWidgets('a phone $name: the parameters fold once the report is '
        'formed', (tester) async {
      final app = await _open(tester, window);
      final report = app.report;
      expect(report.paramsShown, isTrue);
      await report.run();
      expect(report.hasResult, isTrue);
      expect(report.paramsShown, isFalse);
      // And come back by the toggle.
      await report.paramsToggle.tap();
      expect(report.paramsShown, isTrue);
    });
  }

  testWidgets('a phone: the button of the module is an entry of «⋮» and '
      'runs from there; a finger reads no key', (tester) async {
    final app = await _open(tester, WindowSize.phone);
    final report = app.report;
    expect(report.moduleButton('test-phone-send'), isNotShown);
    expect(report.runButton, isShown);
    var menu = await report.openMore();
    expect(menu.labels, contains('Надіслати звіт (F8)'));
    expect(menu.labels, containsAll(['CSV', 'XLSX', 'Друк таблиці з екрана…']));
    await report.moreButton.tap();
    await report.moreButton.touch();
    menu = MenuHarness(tester);
    expect(menu.labels, contains('Надіслати звіт'));
    await menu.entry('Надіслати звіт').tap();
    expect(_pressed, 1);
  });

  // A «PDF» submenu of «⋮» would not open on touch.
  testWidgets('a phone: every printed form of the report is an entry of «⋮»', (
    tester,
  ) async {
    final app = await _open(
      tester,
      WindowSize.phone,
      forms: const [
        {'code': 'register', 'label': 'Регістр обліку'},
        {'code': 'generic_report', 'label': 'Звіт (загальна форма)'},
      ],
    );
    final report = app.report;
    await report.run();
    await report.moreButton.touch();
    expect(
      [
        for (final l in MenuHarness(tester).labels)
          if (l.startsWith('PDF')) l,
      ],
      ['PDF: Регістр обліку', 'PDF: Звіт (загальна форма)'],
    );
  });

  testWidgets('a desktop: the button of the module stands in the bar with '
      'its key in the tooltip; the parameters stay after forming', (
    tester,
  ) async {
    final app = await _open(tester, const Size(1600, 1000));
    final report = app.report;
    expect(
      report.moduleButton('test-phone-send').tooltip,
      'Надіслати звіт (F8)',
    );
    await report.run();
    expect(report.paramsShown, isTrue);
    expect(report.moreButton, isNotShown);
  });

  // Copies the whole table to the clipboard without picking a row: from «⋮» on
  // a phone, from «PDF ▾» on a desktop (a separate «⋮» in the bar of a desktop
  // would wrap the title of a report at 1280 px).
  testWidgets('a phone: «⋮» has «Копіювати таблицю»; it copies the table '
      'with the headers and says how many rows', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await _open(tester, WindowSize.phone);
    final report = app.report;
    await report.run();
    await report.moreButton.touch();
    final menu = MenuHarness(tester);
    expect(menu.labels, contains('Копіювати таблицю'));
    expect(report.moreActions.isShown, isFalse); // one «⋮»
    await menu.entry('Копіювати таблицю').tap();
    final rows = report.table.rowCount;
    expect(clipboard.cells.first.first, 'Рахунок');
    expect(clipboard.cells.length, greaterThan(rows));
    expect(app.screen.snack.message, startsWith('Скопійовано $rows'));
  });

  testWidgets('a desktop: «Копіювати таблицю» is an entry of «PDF ▾» with '
      'the keys of the table after it; the bar has no «⋮»', (tester) async {
    final clipboard = CopiedText(tester);
    final app = await _open(tester, const Size(1600, 1000));
    final report = app.report;
    await report.run();
    expect(report.moreActions.isShown, isFalse);
    final menu = await report.openPdfMenu();
    final entry = menu.item(const Key('report-copy-table'));
    expect(entry.label, 'Копіювати таблицю Ctrl+A, Ctrl+Shift+C');
    await entry.tap();
    final rows = report.table.rowCount;
    expect(clipboard.cells.first.first, 'Рахунок');
    expect(clipboard.cells.length, greaterThan(rows));
    expect(app.screen.snack.message, startsWith('Скопійовано $rows'));
  });
}
