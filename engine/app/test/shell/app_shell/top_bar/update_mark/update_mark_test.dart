// The new-version mark in the header is shown while the server knows of a newer
// release; a click opens «Про програму» with the download link.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/features/program_updates/updates_api.dart';
import 'package:oblik/shell/app_shell/top_bar/update_mark/update_mark.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/program_updates_fixtures.dart';
import '../../../../support/test_app.dart';

void main() {
  testWidgets('the mark opens «Про програму» at the new version', (
    tester,
  ) async {
    final rpc = standardRpc()
      ..downloadBuild(accepted: consentVersion, status: 'NEWER');
    final app = await pumpApp(tester, rpc);
    final UpdateMarkHarness mark = app.screen.updateMark;
    expect(mark.button, isShown);
    expect(mark.button.hasTooltip(UpdateMark.tooltipOf('0.23.0')), isTrue);
    await mark.open();
    final about = AppMenuVersionHarness(tester).aboutDialog;
    expect(about.updates.status, 'Доступна нова версія 0.23.0');
    expect(about.updates.download, isShown);
  });

  testWidgets('no newer version — no mark', (tester) async {
    final rpc = standardRpc()
      ..downloadBuild(accepted: consentVersion, status: 'LATEST');
    final app = await pumpApp(tester, rpc);
    expect(app.screen.updateMark.button, isNotShown);
  });
}
