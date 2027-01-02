// Drives the «Фінансова звітність» screen (`StatementsPage`): the approval of
// the package, the comparatives, the rounding residual, the category and the
// history of the runs. It finds the parts by the keys the page already has; the
// approval dialogs are in the overlay.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/statements/statements_page/statements_page.dart';

import '../../../harness_core/harness.dart';

class StatementsPageHarness extends Harness {
  StatementsPageHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatementsPageHarness>(
    'фінансова звітність',
    _isPage,
    StatementsPageHarness.new,
  );

  static bool _isPage(Widget w) => w is StatementsPage;

  // ---- period -------------------------------------------------------------

  /// «Період: …» (`statements-period`).
  WidgetHarness get periodButton =>
      byKey(WidgetHarness.kind, const Key('statements-period'));

  /// Opens the menu of the reporting periods (in the overlay).
  Future<MenuHarness> openPeriod() async {
    await periodButton.tap();
    return MenuHarness(tester);
  }

  /// The semantics node of «Період: …» of the title bar.
  static const periodId = 'action:statements-period';

  /// The semantics node of the page itself.
  static const pageId = 'page:/statements';

  // ---- tabs ---------------------------------------------------------------

  /// The tab [name] of the page (`statements-tab-<name>`: package,
  /// comparatives, rounding, category, history).
  WidgetHarness tab(String name) =>
      byKey(WidgetHarness.kind, Key('statements-tab-$name'));

  // ---- package and approval -----------------------------------------------

  /// «Затвердити звітність» / «Затвердити повторно».
  ButtonHarness get approveButton => button(const Key('action-approve'));

  /// The approval dialog (in the overlay).
  StatementsApproveDialogHarness get approveDialog => screen.byKey(
    StatementsApproveDialogHarness.kind,
    const Key('statements-approve-dialog'),
  );

  /// «Затвердити звітність»: opens [approveDialog].
  Future<StatementsApproveDialogHarness> openApprove() async {
    await approveButton.tap();
    return approveDialog;
  }

  // ---- comparatives -------------------------------------------------------

  /// The comparative input of line [code].
  FieldHarness comparative(String code) =>
      byKey(FieldHarness.kind, Key('comparative-$code'));

  ButtonHarness get saveComparativesButton => button(const Key('action-save'));

  ButtonHarness get importComparativesButton =>
      button(const Key('action-import'));

  /// Where the text [text] is on screen (a line of a table: its article, its
  /// code).
  Rect textRect(String text) => tester.getRect(inside(find.text(text)).first);

  /// «Форма» of the comparatives (`comparatives-form`).
  DsDropdownHarness get comparativesForm =>
      byKey(DsDropdownHarness.kind, const Key('comparatives-form'));

  // ---- rounding -----------------------------------------------------------

  /// The list of the lines of form [form] that can be corrected (the «Рядок»
  /// field shows the lines of the chosen form).
  FieldHarness roundingLine(String form) => field('line');

  FieldHarness get roundingReason => field('reason');

  ButtonHarness get roundingSubmitButton => button(const Key('action-submit'));

  // ---- category -----------------------------------------------------------

  /// The typed revenue of the category computation.
  FieldHarness get categoryRevenue => field('revenue');

  ButtonHarness get recordCategoryButton => button(const Key('action-record'));

  /// A finger moves over the page by [by].
  Future<void> swipe(Offset by) async {
    await tester.drag(root, by);
    await settle();
  }

  /// The table of the category criteria (assets, revenue, staff).
  WidgetHarness get categoryCriteria =>
      byKey(WidgetHarness.kind, const Key('category-criteria'));

  /// The notes from computing the category (`computation.notes`).
  ServerNoticesHarness get categoryNotes =>
      byKey(ServerNoticesHarness.kind, const Key('category-notes'));

  // ---- history ------------------------------------------------------------

  /// «Позначити поданою».
  ButtonHarness get markFiledButton => button(const Key('action-filed'));
}

/// The dialog «Затвердити фінансову звітність» (`statements-approve-dialog`):
/// the reason of a repeated approval and «Затвердити».
class StatementsApproveDialogHarness extends AppDialogHarness {
  StatementsApproveDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<StatementsApproveDialogHarness>(
    'затвердження звітності',
    _isDialog,
    StatementsApproveDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  /// «Затвердити».
  ButtonHarness get confirmButton =>
      button(const Key('statements-approve-save'));

  /// «Причина повторного затвердження *».
  FieldHarness get reason => field('reason');
}
