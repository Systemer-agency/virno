// Print does not follow the theme: the sheet of the report print preview is
// black ink on white paper (`DsPaper`) in every theme, and the marks on a
// screenshot keep their own red (`DsMarkup`). A scanner keeps the themes away
// from the paper and the marks, and the sheet away from the color scheme.
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/reports/report_viewer_page/report_print.dart';

import '../../architecture/source_scanner.dart';
import '../../features/reports/report_viewer_page/report_print_harness.dart';
import '../../support/fixtures.dart';
import '../ui/ds/gallery_harness.dart';

final _paper = {
  DsPaper.sheet,
  DsPaper.shadow,
  DsPaper.ink,
  DsPaper.inkMuted,
  DsPaper.rule,
  DsPaper.headBackground,
  DsPaper.groupBackground,
};

PrintDocument _doc() => PrintDocument(
  result: ReportResult.fromJson(trialBalanceResult),
  title: 'Оборотно-сальдова відомість',
  orgName: 'ТОВ «Приклад Трейд»',
  params: const [('Рахунок', '28')],
  generatedAt: DateTime(2026, 3, 20, 14, 5),
  collapsed: const {},
);

/// The references to [names] in [source] (with comments and strings blanked).
List<String> _mentions(String source, List<String> names) {
  final src = blankCommentsAndStrings(source);
  return [
    for (final n in names)
      if (RegExp('(?<![\\w.])$n\\b').hasMatch(src)) n,
  ];
}

void main() {
  for (final v in AppThemeVariant.values) {
    testWidgets('«${v.label}»: the sheet is painted with the paper only', (
      tester,
    ) async {
      final screen = await pumpComponent(
        tester,
        SizedBox(
          width: 1280,
          height: 700,
          child: ReportPrintPreview(doc: _doc(), fileName: 'tb.html'),
        ),
        theme: AppTheme.of(v),
      );
      final colours = screen.first(ReportPrintPreviewHarness.kind).sheetColours;
      expect(colours, contains(DsPaper.sheet));
      expect(colours, contains(DsPaper.ink));
      expect(colours.difference(_paper), isEmpty);
    });
  }

  test('the marks on a screenshot keep their own colours', () {
    expect(DsMarkup.color, const Color(0xFFDC2626));
    expect(DsMarkup.halo, const Color(0xD9FFFFFF));
  });

  test('the themes do not touch the paper and the marks; the sheet does not '
      'take the scheme', () {
    for (final f in Directory('lib/core/ui/ds/themes').listSync()) {
      if (f is! File || !f.path.endsWith('.dart')) continue;
      expect(
        _mentions(f.readAsStringSync(), ['DsPaper', 'DsMarkup']),
        isEmpty,
        reason: f.path,
      );
    }
    // The preview reads the scheme once, for the window around the sheet; the
    // sheet itself (`_PaperContent`) reads no theme.
    final print = File(
      'lib/features/reports/report_viewer_page/report_print.dart',
    ).readAsStringSync();
    final paper = print.substring(print.indexOf('class _PaperContent'));
    expect(
      _mentions(paper, ['Theme', 'ColorScheme', 'DsColors', 'DsTones']),
      isEmpty,
    );
  });

  test('the scanner itself', () {
    expect(_mentions('final c = DsPaper.ink;', ['DsPaper']), ['DsPaper']);
    expect(_mentions('// DsPaper.ink', ['DsPaper']), isEmpty);
    expect(_mentions("final s = 'DsPaper';", ['DsPaper']), isEmpty);
    expect(_mentions('final c = MyDsPaper.ink;', ['DsPaper']), isEmpty);
  });
}
