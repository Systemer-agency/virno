import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/auth/user_chip.dart';
import 'package:oblik/shell/app_shell/side_panel/side_panel.dart';

import '../../../harness_core/harness.dart';

/// `SidePanelHead`: whose books are open, which month, and the search.
class SidePanelHeadHarness extends Harness {
  SidePanelHeadHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SidePanelHeadHarness>(
    'верх бічної панелі',
    _isHead,
    SidePanelHeadHarness.new,
  );

  static bool _isHead(Widget w) => w is SidePanelHead;

  /// Whether it has the working period to choose.
  bool get hasPeriod =>
      byKey(WidgetHarness.kind, const Key('period-selector')).exists;

  /// «Пошук і команди».
  ButtonHarness get search =>
      byKey(ButtonHarness.kind, const Key('palette-button'));
}

/// `SidePanelFoot`: who works here and the link with the server.
class SidePanelFootHarness extends Harness {
  SidePanelFootHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SidePanelFootHarness>(
    'низ бічної панелі',
    _isFoot,
    SidePanelFootHarness.new,
  );

  static bool _isFoot(Widget w) => w is SidePanelFoot;

  /// Who is signed in.
  WidgetHarness get user => first(WidgetHarness.ofType<UserChip>());

  /// The live connection dot.
  StatusDotHarness get liveStatus =>
      byKey(StatusDotHarness.kind, const Key('live-status'));
}

/// `SidePanelExit`: «Вийти» at the bottom of the strip of icons.
class SidePanelExitHarness extends Harness {
  SidePanelExitHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SidePanelExitHarness>(
    '«Вийти» смуги значків',
    _isExit,
    SidePanelExitHarness.new,
  );

  static bool _isExit(Widget w) => w is SidePanelExit;

  /// The press area; absent without a session.
  WidgetHarness get button =>
      byKey(WidgetHarness.kind, const Key('rail-logout'));

  /// «Вийти: Анна Коваль».
  String? get tooltip => tooltipMessages.firstOrNull;
}
