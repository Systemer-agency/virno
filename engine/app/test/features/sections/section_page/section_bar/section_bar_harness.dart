// Drives the row «Усе в розділі» of a section's page (`SectionBar`): the button
// that opens the index over the page and the starred reports beside it.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/sections/section_page/section_bar/section_bar.dart';

import '../../../../harness_core/harness.dart';

class SectionBarHarness extends Harness {
  SectionBarHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SectionBarHarness>(
    'рядок «Усе в розділі»',
    _isBar,
    SectionBarHarness.new,
  );

  static bool _isBar(Widget w) => w is SectionBar;

  /// The button «Усе в розділі» (`ws-index-toggle`).
  ButtonHarness get toggle =>
      byKey(ButtonHarness.kind, const Key('ws-index-toggle'));

  /// Whether the index is open over the page.
  bool get isOpen => stateAs<SectionBarState>().isOpen;

  /// The starred report [code] in the row.
  ButtonHarness favourite(String code) =>
      byKey(ButtonHarness.kind, Key('ws-fav-$code'));

  /// The line that tells how a report gets into the row.
  WidgetHarness get hint => byKey(WidgetHarness.kind, const Key('ws-fav-hint'));

  /// The card with the index, over the page.
  WidgetHarness get contents =>
      byKey(WidgetHarness.kind, const Key('ws-contents'));

  /// A tap on the dimmed page under the card.
  Future<void> tapBeside() async {
    final scrim = byKey(WidgetHarness.kind, const Key('ws-index-scrim'));
    await tester.tapAt(scrim.rect.bottomRight - const Offset(2, 2));
    await settle();
  }

  /// Opens the index, if it is not open.
  Future<void> open() async {
    if (!isOpen) await toggle.tap();
  }
}
