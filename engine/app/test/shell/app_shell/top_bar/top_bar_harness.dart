// Harness for the top bar of the shell (`TopBar`): the database and its menu,
// the organization, the period, the wait for a busy database, the live status
// and the buttons at its right edge.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/shell/app_shell/top_bar/top_bar.dart';

import '../../../harness_core/harness.dart';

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
  StatusPillHarness get waitingNotice =>
      byKey(StatusPillHarness.kind, const Key('waiting-others'));

  /// «База оновлюється після оновлення програми…» (`waiting-upgrade`): a call
  /// is waiting for its database, which is being upgraded after a program
  /// update.
  StatusPillHarness get upgradeNotice =>
      byKey(StatusPillHarness.kind, const Key('waiting-upgrade'));

  /// «☰»: the side menu of a phone (`nav-menu`).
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
