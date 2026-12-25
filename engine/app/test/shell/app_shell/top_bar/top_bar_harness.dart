// Harness for the parts of the shell every page has at hand: the database and
// its menu, the organization, the period, the search, the wait for a busy
// database, the live status and the buttons of the shell. On a phone and in a
// narrow window they stand on the bar (`TopBar`); in a wide one the side panel
// holds the first of them (`SidePanelHead`, `SidePanelFoot`) and the line of
// the page's title the buttons (`PageTools`). A test asks for a part without
// saying where the window has it.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/shell/app_shell/page_tools/page_tools.dart';
import 'package:oblik/shell/app_shell/top_bar/bar_parts.dart';
import 'package:oblik/shell/app_shell/top_bar/top_bar.dart';

import '../../../harness_core/harness.dart';

/// The notice of a waiting call: a `StatusPill` on the bar, a `PanelNote` (the
/// words in full, on their own lines) over the foot of the side panel.
class WaitingNoticeHarness extends Harness {
  WaitingNoticeHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<WaitingNoticeHarness>(
    'повідомлення про очікування',
    _isNotice,
    WaitingNoticeHarness.new,
  );

  static bool _isNotice(Widget w) => w is StatusPill || w is PanelNote;

  String get label => switch (widgetAs<Widget>()) {
    final StatusPill w => w.label,
    final PanelNote w => w.text,
    _ => '',
  };

  /// What becomes of the call that waits.
  String? get tooltip => switch (widgetAs<Widget>()) {
    final StatusPill w => w.tooltip,
    final PanelNote w => w.tooltip,
    _ => null,
  };
}

class TopBarHarness extends Harness {
  TopBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TopBarHarness>(
    'верхня панель',
    _isTopBar,
    TopBarHarness.new,
  );

  static bool _isTopBar(Widget w) => w is TopBar || (w is PageTools && w.shown);

  /// Whether the window is wide: no bar over the page, its parts stand in the
  /// side panel and on the line of the page's title.
  bool get isInPanel => widgetAs<Widget>() is PageTools;

  /// The bar, or the line of the page's title that the buttons lie on.
  @override
  Rect get rect {
    final box = super.rect;
    return isInPanel
        ? Rect.fromLTWH(box.left, box.top, box.width, DsPage.titleBarHeight)
        : box;
  }

  Harness get _parts => exists && isInPanel ? screen : this;

  /// The widget with [key] itself (its own box, for layout checks).
  WidgetHarness part(Key key) => _parts.byKey(WidgetHarness.kind, key);

  /// The bar button with [key]: its label and tooltip.
  ButtonHarness button(Key key) => _parts.byKey(ButtonHarness.kind, key);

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
      _parts.byKey(StatusDotHarness.kind, const Key('live-status'));

  /// «Чекаємо на завершення операції іншого користувача…» (`waiting-others`): a
  /// call is waiting for the busy database.
  WaitingNoticeHarness get waitingNotice =>
      _parts.byKey(WaitingNoticeHarness.kind, const Key('waiting-others'));

  /// «База оновлюється після оновлення програми…» (`waiting-upgrade`): a call
  /// is waiting for its database, which is being upgraded after a program
  /// update.
  WaitingNoticeHarness get upgradeNotice =>
      _parts.byKey(WaitingNoticeHarness.kind, const Key('waiting-upgrade'));

  /// «☰»: the side menu of a phone (`nav-menu`).
  ButtonHarness get navMenu => button(const Key('nav-menu'));

  WidgetHarness get appMenu => part(const Key('app-menu'));

  /// The tooltips (or labels) of the bar buttons, in order: what is on the bar
  /// rather than in `⋮`.
  List<String> get buttonNames => [
    for (final b in (isInPanel ? part(PageTools.toolsKey) : this).all(
      ButtonHarness.kind,
    ))
      b.label.isEmpty ? (b.tooltip ?? '') : b.label,
  ];

  /// «Пошук і команди»; an icon in a narrow window.
  ButtonHarness get paletteButton => button(const Key('palette-button'));
  ButtonHarness get bugReportButton => button(const Key('bug-report-button'));
}
