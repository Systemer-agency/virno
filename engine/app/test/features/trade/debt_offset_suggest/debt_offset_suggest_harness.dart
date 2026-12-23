// Harness of «Підібрати суму заліку» of «Взаємозалік заборгованостей»
// (`trade/debt_offset_suggest/`): the button of the form and the dialog of
// the mutual debts.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../harness_core/harness.dart';

extension DebtOffsetForm on DocumentFormHarness {
  /// «Підібрати суму заліку».
  ButtonHarness get suggestOffsetButton =>
      byKey(ButtonHarness.kind, const Key('action-suggestOffset'));

  /// Clicks «Підібрати суму заліку»; the dialog (if any) is on the screen.
  Future<DebtOffsetDialogHarness> suggestOffset() async {
    await suggestOffsetButton.tap();
    return screen.byKey(
      DebtOffsetDialogHarness.kind,
      const Key('debt-offset-suggestion'),
    );
  }
}

/// «Взаємні борги: …»: the debts of both sides and «Заповнити документ».
class DebtOffsetDialogHarness extends AppDialogHarness {
  DebtOffsetDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DebtOffsetDialogHarness>(
    'взаємні борги',
    _isDialog,
    DebtOffsetDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Заповнити документ» (only with a suggestion).
  ButtonHarness get applyButton =>
      screen.button(const Key('debt-offset-apply'));

  Future<void> apply() => applyButton.tap();
}
