import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/features/reports/report_viewer_page/report_print.dart';

import '../../../harness_core/harness.dart';
import '../../../support/dialog_host.dart';
import '../../../support/fixtures.dart';

const _nb = ' ';

PrintDocument _doc({Set<String> collapsed = const {}, String? org}) =>
    PrintDocument(
      result: ReportResult.fromJson(trialBalanceResult),
      title: 'Оборотно-сальдова відомість',
      orgName: org ?? 'ТОВ «Приклад Трейд»',
      params: const [('Рахунок', '28'), ('За субрахунками', 'Так')],
      generatedAt: DateTime(2026, 3, 20, 14, 5),
      collapsed: collapsed,
    );

void main() {
  group('HTML print version', () {
    test('contains header, parameters, rows, totals and signature', () {
      final html = reportToHtml(_doc());
      expect(html, startsWith('<!DOCTYPE html>'));
      expect(html, contains('<meta charset="utf-8">'));
      expect(html, contains('@page { size: A4 portrait;'));
      expect(html, contains('<div class="org">ТОВ «Приклад Трейд»</div>'));
      expect(html, contains('<h1>Оборотно-сальдова відомість</h1>'));
      expect(
        html,
        contains('<div class="subtitle">01.03.2026–31.03.2026</div>'),
      );
      expect(
        html,
        contains('<div class="params">Рахунок: 28; За субрахунками: Так</div>'),
      );
      expect(
        html,
        contains('<th>Рахунок</th><th class="num">Сальдо на початок Дт</th>'),
      );
      // Group row 28, child 281 indented one level (1.5 + 4 mm), row 361.
      expect(
        html,
        contains(
          '<tr class="group"><td>28</td><td class="num">1${_nb}000,00</td>',
        ),
      );
      expect(html, contains('<tr><td style="padding-left: 5.5mm">281</td>'));
      expect(html, contains('<tr><td>361</td><td class="num">0,00</td>'));
      // Totals: 1000 + 0; 500 + 1440 = 1940; 300 + 0; 1200 + 1440 = 2640.
      expect(
        html,
        contains(
          '<tfoot><tr><td>Разом</td><td class="num">1${_nb}000,00</td>'
          '<td class="num">1${_nb}940,00</td><td class="num">300,00</td>'
          '<td class="num">2${_nb}640,00</td></tr></tfoot>',
        ),
      );
      expect(html, contains('Головний бухгалтер'));
      expect(html, contains('Сформовано: 20.03.2026 14:05'));
    });

    test('collapsed groups are printed collapsed', () {
      final html = reportToHtml(_doc(collapsed: {'0'}));
      expect(html, contains('<td>28</td>'));
      expect(html, isNot(contains('>281<')));
      expect(html, contains('<td>361</td>'));
    });

    test('markup in data is escaped', () {
      final html = reportToHtml(_doc(org: 'ТОВ <b>"Тест" & Ко\'</b>'));
      expect(
        html,
        contains('ТОВ &lt;b&gt;&quot;Тест&quot; &amp; Ко&#39;&lt;/b&gt;'),
      );
      expect(html, isNot(contains('<b>')));
    });

    test('landscape orientation for wide reports', () {
      expect(
        reportToHtml(_doc().copyWith(landscape: true)),
        contains('size: A4 landscape'),
      );
      final wide = ReportResult(
        title: 'x',
        columns: [
          for (var i = 0; i < 7; i++) ReportColumn(key: 'c$i', label: 'C$i'),
        ],
      );
      expect(prefersLandscape(wide), isTrue);
      expect(
        prefersLandscape(ReportResult.fromJson(trialBalanceResult)),
        isFalse,
      );
    });
  });

  test('printable parameters skip organization and interval', () {
    final meta = ReportMeta.fromJson(reportsMeta[0]);
    expect(
      printableParams(meta, {
        'org': orgId,
        r'org$': 'ТОВ «Приклад Трейд»',
        'from': '2026-03-01',
        'to': '2026-03-31',
        'account': '281',
        'showSubaccounts': false,
      }),
      [('Рахунок', '281'), ('За субрахунками', 'Ні')],
    );
    expect(printableParams(null, const {'account': '281'}), isEmpty);
  });

  test('file name of the print version', () {
    expect(
      htmlFileName('trial_balance', const {'to': '2026-03-31'}),
      'trial_balance_2026-03-31.html',
    );
  });

  testWidgets('the preview has «Зберегти HTML» and the main «Друкувати» '
      'with its key', (tester) async {
    await openDialog<void>(
      tester,
      (c) => showPrintPreview(c, doc: _doc(), fileName: 'tb.html'),
    );
    final preview = ScreenHarness(tester).first(ReportPrintPreviewHarness.kind);
    expect(preview.saveButton.label, 'Зберегти HTML');
    expect(preview.saveButton.look, ButtonLook.outlined);
    expect(preview.printButton.label, 'Друкувати');
    expect(preview.printButton.tooltip, contains('(Ctrl+P)'));
    expect(preview.printButton.look, ButtonLook.filled);
    expect(preview.printButton.isEnabled, isTrue);
  });

  // On a phone the orientation and «Зберегти HTML» go into «⋮», and «Друкувати»
  // stays a button. Otherwise «Закрити» would run over «Альбомна», the title
  // would disappear and «Друкувати» would be cut off.
  testWidgets('on a phone the title bar fits: «Друкувати» stays, «Зберегти '
      'HTML» and the orientation are in «⋮»', (tester) async {
    await openDialog<void>(
      tester,
      (c) => showPrintPreview(c, doc: _doc(), fileName: 'tb.html'),
      window: WindowSize.phone,
    );
    final screen = ScreenHarness(tester);
    final preview = screen.first(ReportPrintPreviewHarness.kind);
    expect(preview.hasLandscapeSwitch, isFalse);
    expect(preview.printButton.look, ButtonLook.filled);
    var menu = await preview.more.touchOpen();
    expect(menu.ids, ['landscape', 'saveHtml']);
    expect(menu.labelOf('landscape'), 'Альбомна орієнтація');
    await menu.touchEntry('landscape');
    // A finger: the labels without their keys, as on a phone (the square glyphs
    // of the test font are wider than the real ones).
    expect(preview.printButton.label, 'Друкувати');
    expect(preview.titleBarFits, isTrue);
    menu = await preview.more.touchOpen();
    expect(menu.labelOf('landscape'), 'Книжкова орієнтація');
    await screen.keys.escape();
  });

  testWidgets('on a desktop the switch «Альбомна» and both buttons stay in '
      'the title bar', (tester) async {
    await openDialog<void>(
      tester,
      (c) => showPrintPreview(c, doc: _doc(), fileName: 'tb.html'),
      window: const Size(1440, 900),
    );
    final preview = ScreenHarness(tester).first(ReportPrintPreviewHarness.kind);
    expect(preview.titleBarFits, isTrue);
    expect(preview.hasLandscapeSwitch, isTrue);
    expect(preview.more.isShown, isFalse);
    expect(preview.saveButton.label, 'Зберегти HTML');
  });
}
