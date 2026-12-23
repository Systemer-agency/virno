// Drives the first-start consent of a downloadable build (`ConsentPage`): the
// text, the checkbox, «Далі».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/program_updates/consent_page/consent_page.dart';

import '../../../harness_core/harness.dart';

class ConsentPageHarness extends Harness {
  ConsentPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<ConsentPageHarness>(
    'згода першого запуску',
    _isPage,
    ConsentPageHarness.new,
  );

  static bool _isPage(Widget w) => w is ConsentPage;

  /// The tick («Зрозуміло: …»).
  WidgetHarness get tick => byKey(
    WidgetHarness.ofType<CheckboxListTile>(),
    const Key('consent-tick'),
  );

  /// Whether the box is ticked.
  bool get isTicked => tick.widgetAs<CheckboxListTile>().value ?? false;

  /// Whether the tick has the focus (the screen starts on it).
  bool get tickHasFocus => tick.hasFocus;

  /// «Далі».
  ButtonHarness get next => button(const Key('action-consent-next'));

  /// The sentence about the check for new versions; absent if the build has no
  /// check.
  WidgetHarness get updatesText =>
      byKey(WidgetHarness.kind, const Key('consent-updates'));

  /// Where to follow the new versions.
  CommunityLinksLineHarness get links => first(CommunityLinksLineHarness.kind);

  /// Ticks or unticks the box with a click.
  Future<void> toggle() => tick.tap();
}

/// The consent on any harness.
extension ConsentPageLookup on Harness {
  ConsentPageHarness get consent => screen.first(ConsentPageHarness.kind);
}
