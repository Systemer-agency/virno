// Checks that the report viewer takes module-specific buttons, keys and cell
// menu entries from the `reportViewer` slot. With the modules of
// `lib/modules.dart` (none of them adds to the viewer) it is the viewer of the
// ready reports with parameter variants, and module additions go where the
// viewer puts them, in module order. The report builder in the viewer is tested
// in the package of the Enterprise edition.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:go_router/go_router.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/report.dart';
import 'package:oblik/core/modules/client_module.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_slots.dart';

import '../../../harness_core/harness.dart';
import '../../../support/fake_rpc.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

/// A result: the measure drills into a report, the row into a document.
Map<String, Object?> _result() => {
  'title': 'Покупці',
  'columns': [
    {'key': 'row', 'label': 'Рахунок', 'type': 'string'},
    {'key': 'm1', 'label': 'Оборот Дт', 'type': 'amount'},
  ],
  'rows': [
    {
      'level': 0,
      'cells': {'row': '36', 'm1': '1200.00'},
      'drill': {
        'm1': {
          'kind': 'REPORT',
          'code': 'account_card',
          'params': {'account': '361'},
        },
        'row': {'kind': 'DOCUMENT', 'id': 'd1'},
      },
    },
  ],
};

/// The bar of a ready report when no module adds to it. The result is flat, so
/// there is no «Розгорнути все / Згорнути все».
const _readyBar = [
  'Додати до обраного',
  'Варіанти',
  'Сховати параметри',
  'CSV',
  'XLSX',
  'PDF',
  'Усі друковані форми',
  'Сформувати (Ctrl+Enter)',
];

/// The fake server of the reports, without saved variants.
FakeRpc _rpc() =>
    standardRpc()..onValue('report.variant.list', const <Object>[]);

/// A module that adds a button (shown or not) and a cell menu entry to every
/// report, and a button to report [only].
ClientModule _module(String code, {String? only, bool shown = true}) =>
    ClientModule(
      code,
      label: code,
      contributes: [
        reportViewer.add(
          ReportExtension(
            buttons: (ctx) => [
              ReportViewerButton(
                id: code,
                tooltip: 'Кнопка $code',
                icon: DsIcons.starred,
                shortcut: shown
                    ? null
                    : const SingleActivator(LogicalKeyboardKey.f8),
                shown: shown,
                run: () => ctx.context.go('/reports/$code-ran'),
              ),
            ],
            cellOptions: (ctx) => [
              ReportCellOption(
                id: code,
                label: 'Пункт $code',
                icon: DsIcons.starred,
                open: () async =>
                    const ReportDrill(code: 'account_card', params: {}),
              ),
            ],
          ),
        ),
        if (only != null)
          reportViewer.on(
            only,
            ReportExtension(
              buttons: (ctx) => [
                ReportViewerButton(
                  id: '$code-$only',
                  tooltip: 'Кнопка $code для $only',
                  icon: DsIcons.starred,
                  run: () {},
                ),
              ],
            ),
          ),
      ],
    );

void main() {
  testWidgets('a ready report: the same bar, no «Налаштувати…»', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      _rpc(),
      location: '/reports/trial_balance',
    );
    expect(app.report.barLabels, _readyBar);
    await app.report.keys.ctrlShift(LogicalKeyboardKey.keyE);
    expect(app.location, '/reports/trial_balance');
  });

  testWidgets('the variants of parameters work; no builder in the bar', (
    tester,
  ) async {
    final rpc = _rpc();
    final app = await pumpApp(tester, rpc, location: '/reports/trial_balance');
    final report = app.report;
    expect(report.barLabels, _readyBar);
    expect(rpc.lastParams('report.variant.list'), {
      'report': 'trial_balance',
      'kind': 'PARAMS',
    });
    final save = await report.openSaveVariant();
    await save.nameField.enterText('Каса');
    await save.save();
    expect(
      rpc.lastParams('report.variant.save'),
      containsPair('kind', 'PARAMS'),
    );
    expect(rpc.lastParams('report.variant.save')['report'], 'trial_balance');
  });

  testWidgets('the additions stand in the order of the modules: those for '
      'every report, then those of the report', (tester) async {
    final rpc = _rpc()..on('report.run', (_) => _result());
    final app = await pumpApp(
      tester,
      rpc,
      location: '/reports/trial_balance',
      modules: [
        _module('alpha', only: 'trial_balance'),
        _module('beta'),
        _module('gamma', shown: false),
      ],
    );
    final report = app.report;
    expect(report.barLabels, [
      ..._readyBar.take(3),
      'Кнопка alpha',
      'Кнопка beta',
      'Кнопка alpha для trial_balance',
      ..._readyBar.skip(3),
    ]);
    await report.generate();
    final menu = await report.openCellMenu(0, 'Оборот Дт');
    expect(menu.labels, [
      'Розшифрувати',
      'Пункт alpha',
      'Пункт beta',
      'Пункт gamma',
      'Відкрити документ рядка',
      'Копіювати в буфер (Ctrl+C)',
      'Копіювати з заголовками (Ctrl+Shift+C)',
      'Копіювати рядок',
      'Копіювати таблицю (Ctrl+A, Ctrl+Shift+C)',
    ]);
    // An entry opens the frame it names.
    await menu.choose('Пункт beta');
    expect(rpc.lastParams('report.run')['code'], 'account_card');
    // The shortcut of a hidden button still works.
    expect(report.moduleButton('gamma'), isNotShown);
    await report.keys.press(LogicalKeyboardKey.f8);
    expect(app.location, '/reports/gamma-ran');
  });
}
