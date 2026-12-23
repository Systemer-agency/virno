// Drives the filing strip (`RegFilingStrip`): the filing state of a report or a
// declaration document from the submission journal, «Позначити поданим…» and
// «Зняти позначку».
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/regforms/regforms_filing_strip/regforms_filing_strip.dart';

import '../../../harness_core/harness.dart';

class RegFilingStripHarness extends Harness {
  RegFilingStripHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<RegFilingStripHarness>(
    'стан подання',
    _isStrip,
    RegFilingStripHarness.new,
  );

  static bool _isStrip(Widget w) => w is RegFilingStrip;

  /// The strip's banner (its tone and text).
  NoticeBannerHarness get banner =>
      byKey(NoticeBannerHarness.kind, const Key('regforms-filing-strip'));

  /// «Позначити поданим…» / «Позначити поданою…».
  ButtonHarness get markButton =>
      byKey(ButtonHarness.kind, const Key('regforms-filing-mark'));

  /// «Зняти позначку».
  ButtonHarness get unmarkButton =>
      byKey(ButtonHarness.kind, const Key('regforms-filing-unmark'));

  /// Marks it as filed: the receipt date and number in the dialog, then
  /// «Позначити».
  Future<void> mark({String? receipt}) async {
    await markButton.tap();
    final dialog = screen.byKey(
      FormDialogHarness.kind,
      const Key('regforms-filing-mark-dialog'),
    );
    if (receipt != null) await dialog.field('receipt').commitText(receipt);
    await dialog.saveButton.tap();
  }

  /// Takes the mark off and confirms it.
  Future<void> unmark() async {
    await unmarkButton.tap();
    await screen
        .byKey(
          ConfirmDialogHarness.kind,
          const Key('regforms-filing-unmark-confirm'),
        )
        .confirmButton
        .tap();
  }
}

extension DocumentFormFiling on DocumentFormHarness {
  /// The filing state of a declaration (a strip above the header).
  RegFilingStripHarness get filingStrip => first(RegFilingStripHarness.kind);
}
