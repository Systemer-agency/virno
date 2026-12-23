// Harness of «Журнал змін» (`AuditJournalPage`): the filters, the table of
// the operations, the details of the selected one (`AuditOpDetails`) and
// «Перевірити цілісність» (`AuditVerifyDialog`).
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/history/audit_journal_page/audit_journal_page.dart';

import '../../../harness_core/harness.dart';
import 'audit_verify_dialog/audit_verify_dialog_harness.dart';

export 'audit_verify_dialog/audit_verify_dialog_harness.dart';

class AuditJournalPageHarness extends Harness {
  AuditJournalPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AuditJournalPageHarness>(
    'журнал змін',
    _isPage,
    AuditJournalPageHarness.new,
  );

  static bool _isPage(Widget w) => w is AuditJournalPage;

  PageFrameHarness get page => first(PageFrameHarness.kind);

  // ---- title bar ----------------------------------------------------------

  /// «PDF (Ctrl+P)», «CSV (Ctrl+Shift+E)», «Перевірити цілісність»: the
  /// actions `print`, `csv`, `verify`.
  ButtonHarness get pdfButton => button(const Key('action-print'));
  ButtonHarness get csvButton => button(const Key('action-csv'));
  ButtonHarness get verifyButton => button(const Key('action-verify'));

  /// «Перевірити цілісність»: the dialog on the screen.
  Future<AuditVerifyDialogHarness> verify() async {
    await verifyButton.tap();
    return screen.first(AuditVerifyDialogHarness.kind);
  }

  // ---- filters ------------------------------------------------------------

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('audit-search'));

  /// The checkbox of user [userId].
  DsCheckboxHarness user(String userId) =>
      byKey(DsCheckboxHarness.kind, Key('audit-user-$userId'));

  /// The checkbox for the change kind [code] (`document`, `catalog`…).
  DsCheckboxHarness changeKind(String code) =>
      byKey(DsCheckboxHarness.kind, Key('audit-kind-$code'));

  /// «Робочий період / Довільний / Увесь час».
  DsDropdownHarness get periodMode =>
      byKey(DsDropdownHarness.kind, const Key('audit-period-mode'));

  /// «Період» of «Довільний» (`DsPeriodRangeField`).
  DsPeriodRangeFieldHarness get period => periodField;

  /// «Усі зміни» on the strip of an object filter.
  ButtonHarness get objectClearButton =>
      button(const Key('audit-object-clear'));

  // ---- table --------------------------------------------------------------

  DenseTableHarness get table =>
      byKey(DenseTableHarness.kind, const Key('audit-table'));

  /// The empty working period with «Показати за весь час».
  EmptyStateHarness get empty =>
      byKey(EmptyStateHarness.kind, const Key('audit-empty'));

  /// The filter button of the title (`audit-filters-toggle`).
  ButtonHarness get filtersToggle => button(const Key('audit-filters-toggle'));

  /// The filter panel (`audit-filters`).
  WidgetHarness get filters =>
      byKey(WidgetHarness.kind, const Key('audit-filters'));

  ButtonHarness get showAllButton => button(const Key('audit-show-all'));

  /// «Показати ще» (the cursor).
  ButtonHarness get moreButton => button(const Key('audit-more'));

  /// A click on the first operation with a cell [text] («Дія»).
  Future<void> selectOperation(String text) => table.rowWithText(text).select();

  /// The status line under the table (retention, counts).
  WidgetHarness get statusLine =>
      byKey(WidgetHarness.kind, const Key('audit-status'));

  // ---- details ------------------------------------------------------------

  /// The details of the selected operation.
  WidgetHarness get details =>
      byKey(WidgetHarness.kind, const Key('audit-details'));

  /// «Відкрити» of the changed object [entryId].
  ButtonHarness openButton(int entryId) => button(Key('audit-open-$entryId'));

  /// «Показати зміни» of the changed object [entryId].
  ButtonHarness diffButton(int entryId) => button(Key('audit-diff-$entryId'));

  /// «до/після» of the changed object.
  SimpleTableHarness get beforeAfter =>
      byKey(SimpleTableHarness.kind, const Key('before-after'));
}
