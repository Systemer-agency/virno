// Drives `EmbeddedReport`, a formed report inside a page: its title, the
// buttons «Розгорнути все», «Згорнути все», «CSV» and the table.
// [pumpEmbeddedReport] pumps a report on its own.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/models.dart';
import 'package:oblik/core/theme/app_theme.dart';
import 'package:oblik/core/ui/input_mode/input_mode.dart';
import 'package:oblik/features/reports/embedded_report.dart';

import '../../harness_core/harness.dart';

class EmbeddedReportHarness extends Harness {
  EmbeddedReportHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<EmbeddedReportHarness>(
    'вбудований звіт',
    _isReport,
    EmbeddedReportHarness.new,
  );

  static bool _isReport(Widget w) => w is EmbeddedReport;

  String get _code => widgetAs<EmbeddedReport>().code;

  /// The title of the report (its first text).
  WidgetHarness get title => child(
    WidgetHarness.kind,
    inside(find.text(widgetAs<EmbeddedReport>().result.title)),
    'заголовок',
  );

  /// «CSV».
  ButtonHarness get csvButton => button(Key('$_code-csv'));

  /// «Розгорнути все» (only for a report with a hierarchy).
  ButtonHarness get expandAllButton => buttonWithTooltip('Розгорнути все');

  /// «Згорнути все» (only for a report with a hierarchy).
  ButtonHarness get collapseAllButton => buttonWithTooltip('Згорнути все');

  /// The server's notices above the table (`notices` of the result).
  ServerNoticesHarness get notices =>
      byKey(ServerNoticesHarness.kind, Key('$_code-notices'));
}

/// Pumps [result] in a bare `EmbeddedReport` (code `test.report`) on a
/// [size] window and returns its harness.
Future<EmbeddedReportHarness> pumpEmbeddedReport(
  WidgetTester tester,
  ReportResult result, {
  required Size size,
}) async {
  tester.view.physicalSize = size;
  tester.view.devicePixelRatio = 1.0;
  addTearDown(tester.view.reset);
  await tester.pumpWidget(
    MaterialApp(
      theme: AppTheme.of(),
      builder: (context, child) => InputModeScope(child: child!),
      home: Scaffold(
        body: EmbeddedReport(
          code: 'test.report',
          params: const {},
          result: result,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return ScreenHarness(tester).first(EmbeddedReportHarness.kind);
}
