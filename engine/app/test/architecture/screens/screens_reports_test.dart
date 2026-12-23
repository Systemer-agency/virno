// The screen run over every report of the build that a database can run with
// the parameters a bookkeeper leaves unchanged: each is formed, with the result
// of the demo database (test/support/meta/reports_run.json, screen_run.dart).
import '../../harness_core/harness.dart';
import '../../support/screen_fixtures.dart';
import 'screen_run.dart';

void main() {
  runScreens([
    for (final code in dumpedReportRuns.keys)
      ScreenCase(
        'report:$code',
        '/reports/$code',
        open: (app) => app.report.generate(),
      ),
  ], screenRpc);
}
