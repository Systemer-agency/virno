// Harness for the top bar (`TopBar`): the organization, the period, the search,
// the wait for a busy database, the live status and the buttons of the shell. On a
// phone held upright the search is on the bar under the page (`PhoneBar`).
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/top_bar/top_bar.dart';

import '../../../harness_core/harness.dart';

/// The notice of a waiting call: a `StatusPill` on the bar.
class WaitingNoticeHarness extends Harness {
  WaitingNoticeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WaitingNoticeHarness>(
    'повідомлення про очікування',
    _isNotice,
    WaitingNoticeHarness.new,
  );

  static bool _isNotice(Widget w) => w is StatusPill;

  String get label => widgetAs<StatusPill>().label;

  /// What becomes of the call that waits.
  String? get tooltip => widgetAs<StatusPill>().tooltip;
}

class TopBarHarness extends Harness {
  TopBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TopBarHarness>(
    'верхня панель',
    _isTopBar,
    TopBarHarness.new,
  );

  static bool _isTopBar(Widget w) => w is TopBar;

  /// The widget with [key] itself (its own box, for layout checks).
  WidgetHarness part(Key key) => byKey(WidgetHarness.kind, key);

  /// The bar button with [key]: its label and tooltip.
  ButtonHarness button(Key key) => byKey(ButtonHarness.kind, key);

  /// «База: demo.db» (`base-button`); an icon in a narrow window.
  ButtonHarness get baseButton => button(const Key('base-button'));

  /// The «База: …» menu: its extra entries are `base-menu-name` (the open
  /// database), `base-menu-admin` («Ця база») and `base-menu-leave` («Вийти й
  /// обрати іншу базу»).
  Future<ActionMenuHarness> openBaseMenu() async {
    await baseButton.tap();
    return screen.first(ActionMenuHarness.kind);
  }

  /// The organization selector (`org-selector`).
  WidgetHarness get organization => part(const Key('org-selector'));

  /// The working period (`period-selector`).
  WidgetHarness get period => part(const Key('period-selector'));

  /// The live connection dot (`live-status`).
  StatusDotHarness get liveStatus =>
      byKey(StatusDotHarness.kind, const Key('live-status'));

  /// «Чекаємо на завершення операції іншого користувача…» (`waiting-others`): a
  /// call is waiting for the busy database.
  WaitingNoticeHarness get waitingNotice =>
      byKey(WaitingNoticeHarness.kind, const Key('waiting-others'));

  /// «База оновлюється після оновлення програми…» (`waiting-upgrade`): a call
  /// is waiting for its database, which is being upgraded after a program
  /// update.
  WaitingNoticeHarness get upgradeNotice =>
      byKey(WaitingNoticeHarness.kind, const Key('waiting-upgrade'));

  /// «☰»: the side menu of a phone held landscape (`nav-menu`).
  ButtonHarness get navMenu => button(const Key('nav-menu'));

  WidgetHarness get appMenu => part(const Key('app-menu'));

  /// The tooltips (or labels) of the bar buttons, in order: what is on the bar
  /// rather than in `⋮`.
  List<String> get buttonNames => [
    for (final b in all(ButtonHarness.kind))
      b.label.isEmpty ? (b.tooltip ?? '') : b.label,
  ];

  /// «Пошук і команди»; an icon in a narrow window.
  ButtonHarness get paletteButton => button(const Key('palette-button'));
  ButtonHarness get bugReportButton => button(const Key('bug-report-button'));
}
