// Tests «Встановити застосунок» on an iPhone and an iPad: Safari has no
// installation window, so the `⋮` menu item shows the steps «Поділитися → На
// початковий екран → Додати» with the picture of the «Поділитися» button.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pwa/install_instructions_dialog/install_instructions_dialog.dart';
import 'package:oblik/core/ui/pwa/pwa_install.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/test_app.dart';
import 'install_instructions_dialog_harness.dart';

Future<InstallInstructionsDialogHarness> _open(
  WidgetTester tester, {
  Size window = const Size(1600, 1000),
}) async {
  final pwa = FakePwaInstall(PwaInstallOffer.homeScreenSteps);
  final app = await pumpApp(
    tester,
    standardRpc(),
    overrides: [pwa.providerOverride],
    window: window,
  );
  final menu = await app.shell.openAppMenu();
  await menu.choose(const Key('app-menu-install'));
  expect(pwa.prompts, 0, reason: 'Safari has no installation window');
  return app.screen.first(InstallInstructionsDialogHarness.kind);
}

void main() {
  testWidgets('the steps for the home screen, with the button «Поділитися»; '
      '«Закрити» closes them', (tester) async {
    final steps = await _open(tester);
    expect(steps.dialog.title, 'Встановити застосунок');
    for (final step in InstallInstructionsDialog.steps) {
      expect(steps, showsText(step));
    }
    expect(steps, showsTextContaining('як chekchek'));
    expect(steps.shareIcon, isShown);
    await steps.close();
    expect(
      ScreenHarness(tester).has(InstallInstructionsDialogHarness.kind),
      isFalse,
    );
  });

  testWidgets('a phone: a short window inside the screen, as an alert', (
    tester,
  ) async {
    final steps = await _open(tester, window: WindowSize.phone);
    expect(steps.dialog.isPage, isFalse);
    final frame = steps.dialog.frameRect;
    expect(frame.left, greaterThanOrEqualTo(0));
    expect(frame.right, lessThanOrEqualTo(WindowSize.phone.width));
    expect(frame.bottom, lessThanOrEqualTo(WindowSize.phone.height));
    expect(steps.shareIcon, isShown);
    expect(steps.shareIcon.rect.right, lessThanOrEqualTo(frame.right));
    await steps.close();
    expect(
      ScreenHarness(tester).has(InstallInstructionsDialogHarness.kind),
      isFalse,
    );
  });
}
