// Harness of «Про програму» (`AboutProgramDialog`) and of the version line
// at the top of the menu `⋮`; fakes of the link opener and the clipboard.
import 'package:flutter/services.dart';
import 'package:flutter_riverpod/misc.dart' show Override;
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/url_opener.dart';
import 'package:oblik/shell/app_shell/top_bar/about_dialog/about_dialog.dart';

import '../../../../harness_core/harness.dart';

class AboutProgramDialogHarness extends Harness {
  AboutProgramDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AboutProgramDialogHarness>(
    'діалог «Про програму»',
    _isDialog,
    AboutProgramDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AboutProgramDialog;

  AppDialogHarness get dialog => first(AppDialogHarness.kind);

  /// The pairs «Версія», «Збірка», «Формат даних», …
  KeyValueListHarness get facts => first(KeyValueListHarness.kind);

  /// The program's one-line logo at the top.
  BrandWordmarkHarness get logo =>
      byKey(BrandWordmarkHarness.kind, const Key('about-logo'));

  ButtonHarness get releasesButton => button(const Key('about-releases'));

  ToolbarIconButtonHarness get copyButton =>
      byKey(ToolbarIconButtonHarness.kind, const Key('about-copy'));

  /// Whether «Нові версії» is there: only when the server names the page.
  bool get hasReleases => releasesButton.exists;

  /// «Нові версії».
  Future<void> openReleases() => releasesButton.tap();

  /// «Копіювати».
  Future<void> copy() => copyButton.tap();

  /// «Нові версії» of a build for download; absent in another build.
  ProgramUpdatesSectionHarness get updates =>
      first(ProgramUpdatesSectionHarness.kind);

  /// «Код програми»: the source of the program.
  ButtonHarness get source => button(const Key('about-source'));

  /// «Текст ліцензії»: the licence of the program.
  ButtonHarness get license => button(const Key('about-license'));

  /// Whose the program is and on what terms it is given.
  WidgetHarness get rights =>
      byKey(WidgetHarness.kind, const Key('about-rights'));

  bool get hasUpdates => has(ProgramUpdatesSectionHarness.kind);
}

/// «Нові версії» of «Про програму» (`ProgramUpdatesSection`): what the check
/// found, the link to download, the switch of the check.
class ProgramUpdatesSectionHarness extends Harness {
  ProgramUpdatesSectionHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProgramUpdatesSectionHarness>(
    'нові версії в «Про програму»',
    _isSection,
    ProgramUpdatesSectionHarness.new,
  );

  static bool _isSection(Widget w) => w is ProgramUpdatesSection;

  /// «Доступна нова версія …», «У вас остання версія», …
  String get status =>
      byKey(WidgetHarness.kind, const Key('about-update-status')).value;

  /// «Що нового і завантажити …»; absent without a newer version.
  ButtonHarness get download => button(const Key('about-update-download'));

  WidgetHarness get _switch => byKey(
    WidgetHarness.ofType<CheckboxListTile>(),
    const Key('about-update-switch'),
  );

  /// Whether the check is on.
  bool get isOn => _switch.widgetAs<CheckboxListTile>().value ?? false;

  /// Whether this caller may switch it (the computer of the program).
  bool get canSwitch => _switch.widgetAs<CheckboxListTile>().onChanged != null;

  /// Switches the check with a click.
  Future<void> toggle() => _switch.tap();
}

/// `ProgramVersionLine`: «virno 0.4.0» and, under it, «Збірка …».
class ProgramVersionLineHarness extends Harness {
  ProgramVersionLineHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ProgramVersionLineHarness>(
    'рядок версії',
    _isLine,
    ProgramVersionLineHarness.new,
  );

  static bool _isLine(Widget w) => w is ProgramVersionLine;

  /// «virno 0.4.0».
  String get title => texts.first;

  /// «Збірка …»; `null` when the build is unknown.
  String? get build => texts.length > 1 ? texts[1] : null;
}

/// The menu `⋮` of the top bar with its version line.
class AppMenuVersionHarness {
  AppMenuVersionHarness(this.tester);

  final WidgetTester tester;

  ScreenHarness get _screen => ScreenHarness(tester);

  /// Opens the menu `⋮`.
  Future<MenuHarness> open() =>
      _screen.first(AppShellHarness.kind).openAppMenu();

  /// The first line of the open menu: «virno …» and its build.
  ButtonHarness get versionLine =>
      MenuHarness(tester).item(const Key('app-menu-version'));

  /// The version and the build the line shows.
  ProgramVersionLineHarness get version =>
      _screen.first(ProgramVersionLineHarness.kind);

  /// Clicks «Про програму» in the open menu.
  Future<AboutProgramDialogHarness> chooseAbout() async {
    await MenuHarness(tester).entry('Про програму').tap();
    return aboutDialog;
  }

  AboutProgramDialogHarness get aboutDialog =>
      _screen.first(AboutProgramDialogHarness.kind);

  bool get isAboutOpen => _screen.has(AboutProgramDialogHarness.kind);
}

/// Records the addresses «opened» through [urlOpenerProvider].
class FakeUrlOpener {
  final opened = <String>[];

  Override get override => urlOpenerProvider.overrideWithValue((url) async {
    opened.add(url);
    return true;
  });
}

/// Records what the app puts on the clipboard.
class ClipboardCapture {
  ClipboardCapture(WidgetTester tester) {
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') {
        copied.add((call.arguments as Map)['text'] as String);
      }
      return null;
    });
    addTearDown(
      () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
    );
  }

  final copied = <String>[];
}
