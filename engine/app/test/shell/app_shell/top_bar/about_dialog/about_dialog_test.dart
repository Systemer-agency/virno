// The program version in the `⋮` menu and in «Про програму»: the version and
// the build from `system.info.get`, the data format, «Нові версії» (the
// releases page the server names; no link if there is none) and «Копіювати» for
// a bug report. A build for download checks for new versions (the server does,
// `server.updateCheck.get`): «Нові версії» says what it found, links the page
// of a newer release, and holds the switch of the check; any other build checks
// nothing. Every build names the authors and the licence and links its source
// («Код програми») and the text of the licence.
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/community_links.dart';
import 'package:oblik/features/program_updates/updates_api.dart';
import 'package:oblik/shell/app_shell/top_bar/about_dialog/about_dialog.dart';

import '../../../../harness_core/harness.dart';
import '../../../../support/fake_rpc.dart';
import '../../../../support/fixtures.dart';
import '../../../../support/program_updates_fixtures.dart';
import '../../../../support/test_app.dart';

const _releases = 'https://example.com/oblik/releases';

FakeRpc _rpc({bool releasesUrl = true}) =>
    standardRpc()..onValue('system.info.get', {
      'version': '0.4.0',
      'appVersion': '0.4.0',
      'build': 'v0.4.0-3-gabc1234 2026-11-07',
      'formatEpoch': 2,
      'releasesUrl': ?(releasesUrl ? _releases : null),
      'dbPath': 'demo.db',
      'modules': [
        {'code': 'engine', 'label': 'Ядро'},
      ],
      'today': '2026-03-20',
    });

void main() {
  testWidgets('the menu ⋮ starts with the version and the build', (
    tester,
  ) async {
    await pumpApp(tester, _rpc());
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    expect(
      menu.versionLine.label,
      'virno 0.4.0 Збірка v0.4.0-3-gabc1234 від 07.11.2026',
    );
    final ProgramVersionLineHarness version = menu.version;
    expect(version.title, 'virno 0.4.0');
    expect(version.build, 'Збірка v0.4.0-3-gabc1234 від 07.11.2026');
    // A line to read, not an item to choose.
    expect(menu.versionLine.isEnabled, isFalse);
    await menu.versionLine.tap();
    expect(menu.isAboutOpen, isFalse);
  });

  testWidgets('«Про програму» shows the version, the build and the format', (
    tester,
  ) async {
    await pumpApp(tester, _rpc());
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    final AboutProgramDialogHarness about = await menu.chooseAbout();
    expect(about.dialog.title, 'Про програму');
    // The brand identity logo heads the dialog.
    expect(about.logo.exists, isTrue);
    expect(about.facts.value('Версія'), 'virno 0.4.0');
    expect(about.facts.value('Збірка'), 'v0.4.0-3-gabc1234 від 07.11.2026');
    expect(about.facts.value('Формат даних'), '2');
    // The embedded client of the same build: no second build line.
    expect(about.facts.labels, isNot(contains('Збірка клієнта')));
    expect(about, showsTextContaining(_releases));
    // Esc closes it.
    await about.dialog.close();
    expect(menu.isAboutOpen, isFalse);
  });

  testWidgets('«Нові версії» opens the page the server names', (tester) async {
    final opener = FakeUrlOpener();
    await pumpApp(tester, _rpc(), overrides: [opener.override]);
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    final about = await menu.chooseAbout();
    await about.openReleases();
    expect(opener.opened, [_releases]);
  });

  testWidgets('a build without a page of releases: no link, no address', (
    tester,
  ) async {
    // The open build names no releases page (`releasesUrl: null`); the client
    // stores no address itself.
    await pumpApp(tester, _rpc(releasesUrl: false));
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    final about = await menu.chooseAbout();
    expect(about.facts.value('Версія'), 'virno 0.4.0');
    expect(about.hasReleases, isFalse);
    expect(about, isNot(showsTextContaining('Нові версії публікуються')));
    expect(about, isNot(showsTextContaining('github.com')));
  });

  testWidgets('«Копіювати» puts the version and the build on the clipboard', (
    tester,
  ) async {
    final clipboard = ClipboardCapture(tester);
    final app = await pumpApp(tester, _rpc());
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    final about = await menu.chooseAbout();
    expect(about.copyButton.tooltip, 'Копіювати версію і збірку');
    await about.copy();
    expect(clipboard.copied, [
      'virno 0.4.0, збірка v0.4.0-3-gabc1234 2026-11-07\nФормат даних: 2',
    ]);
    expect(app.screen.snack.message, 'Версію і збірку скопійовано');
  });

  testWidgets('a client of another build than the server shows both', (
    tester,
  ) async {
    final clipboard = ClipboardCapture(tester);
    await pumpApp(
      tester,
      _rpc(),
      overrides: [clientBuildProvider.overrideWithValue('v0.3.1')],
    );
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    final about = await menu.chooseAbout();
    expect(
      about.facts.value('Збірка сервера'),
      'v0.4.0-3-gabc1234 від 07.11.2026',
    );
    expect(about.facts.value('Збірка клієнта'), 'v0.3.1');
    expect(about, showsText('Клієнт і сервер — з різних збірок.'));
    await about.copy();
    expect(clipboard.copied.single, contains('\nЗбірка клієнта: v0.3.1\n'));
  });

  testWidgets('the menu is driven from the keyboard past the version line', (
    tester,
  ) async {
    await pumpApp(tester, _rpc());
    final menu = AppMenuVersionHarness(tester);
    final open = await menu.open();
    // ↓ skips the version line and lands on «Тема», then «Можливості програми»
    // (the first items at any width) and «Про програму»; Enter opens it.
    await open.keys.arrowDown();
    await open.keys.arrowDown();
    await open.keys.arrowDown();
    await open.keys.enter();
    expect(menu.aboutDialog.facts.value('Версія'), 'virno 0.4.0');
  });

  Future<AboutProgramDialogHarness> about(WidgetTester tester) async {
    final menu = AppMenuVersionHarness(tester);
    await menu.open();
    return menu.chooseAbout();
  }

  testWidgets('a build for download: a newer version with the link to '
      'download it, the switch', (tester) async {
    final opener = FakeUrlOpener();
    final rpc = _rpc()
      ..downloadBuild(accepted: consentVersion, status: 'NEWER');
    await pumpApp(tester, rpc, overrides: [opener.override]);
    final dialog = await about(tester);
    final ProgramUpdatesSectionHarness updates = dialog.updates;
    expect(updates.status, 'Доступна нова версія 0.23.0');
    await updates.download.tap();
    expect(opener.opened, [releasePage]);
    expect(updates.isOn, isTrue);
    expect(updates.canSwitch, isTrue);
    expect(updates, showsTextContaining('раз на добу'));
    // In the open build «Нові версії» reports the check, not «не перевіряє».
    expect(dialog, isNot(showsTextContaining('не перевіряє оновлення сама')));
  });

  testWidgets('«Код програми» opens the source of the program in any build', (
    tester,
  ) async {
    for (final rpc in [
      _rpc(releasesUrl: false),
      _rpc()..downloadBuild(accepted: consentVersion, status: 'LATEST'),
    ]) {
      final opener = FakeUrlOpener();
      await pumpApp(tester, rpc, overrides: [opener.override]);
      final source = (await about(tester)).source;
      // With the offer of a new version the dialog scrolls.
      await source.ensureVisible();
      await source.tap();
      expect(opener.opened, [sourceCodeUrl]);
    }
    expect(sourceCodeUrl, 'https://github.com/Systemer-agency/virno');
  });

  testWidgets('the authors of the original and of the changes, the licence, no '
      'warranty', (tester) async {
    final opener = FakeUrlOpener();
    await pumpApp(
      tester,
      _rpc(releasesUrl: false),
      overrides: [opener.override],
    );
    final dialog = await about(tester);
    for (final part in [
      '© 2026 автори chekchek (оригінальна програма)',
      '© 2026 автори virno (зміни)',
      'змінена версія chekchek Community Edition',
      'AGPL-3.0',
      'Жодних гарантій немає',
    ]) {
      expect(dialog.rights.value, contains(part));
    }
    await dialog.license.tap();
    expect(opener.opened, ['$sourceCodeUrl/blob/main/LICENSE']);
  });

  testWidgets('the links are in the ink of the page, not of the dark bar the '
      'dialog is opened from', (tester) async {
    await pumpApp(tester, _rpc());
    final dialog = await about(tester);
    // The dialog is a white sheet.
    for (final link in [dialog.source, dialog.license, dialog.releasesButton]) {
      expect(
        link.foregroundColor!.computeLuminance(),
        lessThan(0.2),
        reason: link.label,
      );
    }
  });

  testWidgets('the latest version, a failed check, the check switched off', (
    tester,
  ) async {
    final states = {
      'LATEST': 'У вас остання версія',
      'FAILED': 'Не вдалося перевірити нові версії',
      'WAITING': 'Перевіряємо нові версії…',
    };
    for (final MapEntry(key: status, value: text) in states.entries) {
      final rpc = _rpc()
        ..downloadBuild(accepted: consentVersion, status: status);
      await pumpApp(tester, rpc);
      final dialog = await about(tester);
      expect(dialog.updates.status, text, reason: status);
      expect(dialog.updates.download, isNotShown, reason: status);
    }
  });

  testWidgets('the switch turns the check off and on (privacy)', (
    tester,
  ) async {
    final rpc = _rpc()
      ..downloadBuild(accepted: consentVersion, status: 'LATEST');
    await pumpApp(tester, rpc);
    final dialog = await about(tester);
    await dialog.updates.toggle();
    expect(rpc.lastParams('server.updateCheck.set'), {'enabled': false});
    expect(dialog.updates.isOn, isFalse);
    expect(dialog.updates.status, 'Перевірку нових версій вимкнено');
    await dialog.updates.toggle();
    expect(rpc.lastParams('server.updateCheck.set'), {'enabled': true});
    expect(dialog.updates.isOn, isTrue);
  });

  testWidgets('a colleague over the network sees the state but does not '
      'switch it', (tester) async {
    final rpc = _rpc()
      ..onValue(
        'server.updateCheck.get',
        updateCheckJson('LATEST', mayChange: false),
      );
    await pumpApp(tester, rpc);
    final dialog = await about(tester);
    expect(dialog.updates.status, 'У вас остання версія');
    expect(dialog.updates.canSwitch, isFalse);
  });

  testWidgets('another build: no «Нові версії» of the check', (tester) async {
    await pumpApp(tester, _rpc());
    final dialog = await about(tester);
    expect(dialog.hasUpdates, isFalse);
    expect(dialog.hasReleases, isTrue);
  });
}
