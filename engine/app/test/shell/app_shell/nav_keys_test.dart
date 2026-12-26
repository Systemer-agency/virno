// The keys of the side menu (no Alt+1… shortcuts visible all the time: they are
// in the tooltips, or shown only while Alt is held). By default the entries
// show no keys; the tooltip of an entry has it («Продаж · Alt+2»). While Alt
// alone is held, the digits of Alt+1…9 appear over the entries immediately and
// disappear when Alt is released; Alt+1…9 always work. A finger sees none; a
// screen reader reads the key once.
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/shell/app_shell/app_shell.dart';

import '../../features/settings/settings_page/settings_page_harness.dart';
import '../../harness_core/harness.dart';
import '../../support/fixtures.dart';
import '../../support/test_app.dart';

void main() {
  const longer = Duration(milliseconds: 300);

  testWidgets('no keys in the menu; held Alt shows the digits of the first '
      'nine sections, let go — gone', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final sections = app.shell.sections;
    expect(sections.length, greaterThan(9));
    for (final code in sections) {
      expect(nav.keyTipOf(code), isNull, reason: code);
    }

    await app.shell.holdAlt(longer);
    for (final (i, code) in sections.take(9).indexed) {
      expect(nav.keyTipOf(code), '${i + 1}', reason: code);
    }
    for (final code in sections.skip(9)) {
      expect(nav.keyTipOf(code), isNull, reason: code);
    }

    await app.shell.releaseAlt();
    for (final code in sections) {
      expect(nav.keyTipOf(code), isNull, reason: code);
    }
  });

  testWidgets('the digits come over the entry: nothing moves', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final first = nav.listed.first;
    final before = nav.labelRectOf(first);
    final logo = nav.logo.rect;
    await app.shell.holdAlt(longer);
    expect(nav.keyTipOf('main'), '1');
    expect(nav.logo.rect, logo);
    expect(nav.keyTipRectOf('main').overlaps(logo), isFalse);
    expect(
      nav.keyTipRectOf('main').overlaps(app.shell.pinMenuButton.rect),
      isFalse,
    );
    expect(nav.keyTipOf(first), '2');
    expect(nav.labelRectOf(first), before);
    // A small box inside the entry, not a bar over its height (live 1440×900
    // showed the first build stretched to the whole entry).
    final tip = nav.keyTipRectOf(first);
    final entry = nav.entryRectOf(first);
    expect(tip.height, lessThan(entry.height * 0.6));
    expect(
      entry.contains(tip.topLeft) &&
          entry.contains(tip.bottomRight - const Offset(1, 1)),
      isTrue,
      reason: '$tip in $entry',
    );
    await app.shell.releaseAlt();
  });

  testWidgets('Alt shows the digits at once; another key with it hides '
      'them; Ctrl+Alt (AltGr) shows nothing', (tester) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final first = app.shell.sections.first;
    // Immediately, not after a wait.
    await app.shell.holdAlt(Duration.zero);
    expect(app.shell.sideNavigation.keyTipOf(first), isNotNull);
    await app.shell.releaseAlt();
    await tester.pump(longer);
    expect(app.shell.sideNavigation.keyTipOf(first), isNull);

    // Alt with another key (Alt+Tab): the digits disappear and stay hidden.
    await app.shell.holdAlt(Duration.zero);
    await app.shell.keys.send(LogicalKeyboardKey.tab);
    await tester.pump(longer);
    expect(app.shell.sideNavigation.keyTipOf(first), isNull);
    await app.shell.releaseAlt();

    // Ctrl held first (Ctrl+Alt, AltGr): not a held Alt.
    await app.shell.keys.down(LogicalKeyboardKey.controlLeft);
    await app.shell.holdAlt(longer);
    expect(app.shell.sideNavigation.keyTipOf(first), isNull);
    await app.shell.releaseAlt();
    await app.shell.keys.up(LogicalKeyboardKey.controlLeft);
  });

  testWidgets('Alt held, then 2: the second section opens, the digits go', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final sections = app.shell.sections;
    await app.shell.holdAlt(longer);
    expect(app.shell.sideNavigation.keyTipOf(sections[1]), '2');
    await app.shell.digitWithAltHeld(2);
    expect(app.shell.sideNavigation.selected, sections[1]);
    expect(app.shell.sideNavigation.keyTipOf(sections[1]), isNull);
    await app.shell.releaseAlt();
    // And a quick Alt+3 works as before, with no digits on the way.
    await app.shell.sectionByKey(3);
    expect(app.shell.sideNavigation.selected, sections[2]);
  });

  testWidgets('the tooltip of an entry has its key after a dot', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final sections = app.shell.sections;
    for (final (i, code) in sections.take(9).indexed) {
      expect(nav.tooltipOf(code), endsWith(' · Alt+${i + 1}'), reason: code);
    }
    expect(nav.tooltipOf(sections[9]), isNot(contains('Alt+')));
  });

  testWidgets('a Mac: «⌥2» in the tooltip', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    expect(AppCommands.commandKey, isTrue);
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final second = app.shell.sections[1];
    expect(app.shell.sideNavigation.tooltipOf(second), endsWith(' · ⌥2'));
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('a screen reader hears the key once, with held Alt too', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final first = app.shell.sections.first;
    var spoken = app.screen.semanticsTextOf('section:$first');
    expect('Alt+1'.allMatches(spoken), hasLength(1), reason: spoken);
    await app.shell.holdAlt(longer);
    expect(app.shell.sideNavigation.keyTipOf(first), '1');
    spoken = app.screen.semanticsTextOf('section:$first');
    expect('Alt+1'.allMatches(spoken), hasLength(1), reason: spoken);
    await app.shell.releaseAlt();
    semantics.dispose();
  });

  testWidgets('the panel of icons: the digits too, the key in the tooltip', (
    tester,
  ) async {
    final app = await pumpApp(
      tester,
      standardRpc(),
      window: const Size(1000, 700),
      pinnedMenu: true,
    );
    final nav = app.shell.sideNavigation;
    final first = app.shell.sections.first;
    expect(nav.width, SideNavigation.railWidth);
    expect(nav.keyTipOf(first), isNull);
    expect(nav.tooltipOf(first), endsWith(' · Alt+1'));
    await app.shell.holdAlt(longer);
    expect(nav.keyTipOf(first), '1');
    await app.shell.releaseAlt();
  });

  testWidgets('«Налаштування → Інтерфейс» has no «Показувати клавіші в '
      'меню»; its value kept in the base is ignored', (tester) async {
    final rpc = standardRpc()
      ..onValue('ui.prefs.get', {
        'values': {'showMenuKeys': false},
      });
    final app = await pumpApp(
      tester,
      rpc,
      location: '/settings?tab=interface',
      window: const Size(1440, 900),
      pinnedMenu: true,
    );
    final view = app.harness(InterfaceSettingsViewHarness.kind);
    expect(view, isNot(showsText('Показувати клавіші в меню')));
    await app.shell.holdAlt(longer);
    expect(app.shell.sideNavigation.keyTipOf(app.shell.sections.first), '1');
    await app.shell.releaseAlt();
  });

  testWidgets('a finger sees no digits in the drawer of a phone; the tooltip '
      'has no key', (tester) async {
    final app = await pumpApp(tester, standardRpc(), window: WindowSize.phone);
    final shell = app.shell;
    await shell.navMenuButton.touch();
    final first = shell.sections.first;
    expect(shell.sideNavigation.tooltipOf(first), isNot(contains('Alt')));
    await shell.holdAlt(longer);
    expect(shell.sideNavigation.keyTipOf(first), isNull);
    await shell.releaseAlt();
  });
}
