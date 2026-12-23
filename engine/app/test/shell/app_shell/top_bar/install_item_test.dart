// «Встановити застосунок» in the `⋮` menu of the top bar: the browser's install
// window in Chrome, Edge and Samsung Internet, the home screen steps on an
// iPhone and an iPad, and no item where there is nothing to install (the native
// build, the program already opened as an app, a page over HTTP). The same item
// appears on a desktop and in a phone's `⋮`.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pwa/pwa_install.dart';

import '../../../core/ui/pwa/install_instructions_dialog/install_instructions_dialog_harness.dart';
import '../../../harness_core/harness.dart';
import '../../../support/fixtures.dart';
import '../../../support/test_app.dart';

const _item = 'Встановити застосунок';
const _key = Key('app-menu-install');

void main() {
  testWidgets('the native build has nothing to install: no item', (
    tester,
  ) async {
    // Widget tests run on the native platform.
    final app = await pumpApp(tester, standardRpc());
    final menu = await app.shell.openAppMenu();
    expect(menu.labels, contains('Налаштування'));
    expect(menu.labels, isNot(contains(_item)));
  });

  testWidgets('a browser with nothing to offer — opened as an app already, '
      'a page over HTTP, Firefox: no item', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      overrides: [FakePwaInstall(PwaInstallOffer.none).providerOverride],
    );
    final menu = await app.shell.openAppMenu();
    expect(menu.labels, contains('Налаштування'));
    expect(menu.labels, isNot(contains(_item)));
  });

  for (final (name, window) in [
    ('a desktop', const Size(1600, 1000)),
    ('a phone', WindowSize.phone),
  ]) {
    testWidgets('$name, Chrome: the item shows the browser\'s window once; '
        'the used offer takes the item away', (tester) async {
      final pwa = FakePwaInstall(PwaInstallOffer.prompt);
      final app = await pumpApp(
        tester,
        standardRpc(),
        overrides: [pwa.providerOverride],
        window: window,
      );
      var menu = await app.shell.openAppMenu();
      final labels = menu.labels;
      // After «Налаштування», before «Завершити роботу» of the app mode.
      expect(
        labels.indexOf(_item),
        labels.indexOf('Налаштування') + 1,
        reason: '$labels',
      );
      await menu.choose(_key);
      expect(pwa.prompts, 1);
      expect(app.screen.has(InstallInstructionsDialogHarness.kind), isFalse);

      menu = await app.shell.openAppMenu();
      expect(menu.labels, isNot(contains(_item)));
    });
  }

  testWidgets('iPhone and iPad: the item shows the steps, not a window', (
    tester,
  ) async {
    final pwa = FakePwaInstall(PwaInstallOffer.homeScreenSteps);
    final app = await pumpApp(
      tester,
      standardRpc(),
      overrides: [pwa.providerOverride],
      window: WindowSize.phone,
    );
    final menu = await app.shell.openAppMenu();
    await menu.choose(_key);
    expect(pwa.prompts, 0);
    final steps = app.screen.first(InstallInstructionsDialogHarness.kind);
    expect(steps.dialog.title, _item);
    // The steps are still offered: the program is installed manually.
    await steps.close();
    expect((await app.shell.openAppMenu()).labels, contains(_item));
  });

  testWidgets('the browser offers the installation after the page started: '
      'the item is there on the next opening of the menu', (tester) async {
    final pwa = FakePwaInstall(PwaInstallOffer.none);
    final app = await pumpApp(
      tester,
      standardRpc(),
      overrides: [pwa.providerOverride],
    );
    var menu = await app.shell.openAppMenu();
    expect(menu.labels, isNot(contains(_item)));
    await menu.keys.escape();

    pwa.offer = PwaInstallOffer.prompt;
    menu = await app.shell.openAppMenu();
    expect(menu.labels, contains(_item));
    await menu.choose(_key);
    expect(pwa.prompts, 1);
  });
}
