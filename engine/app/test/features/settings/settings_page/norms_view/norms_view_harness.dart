// The harness of «Норми законодавства» (`NormsView`): the list of the norms
// with the area, the search and «На дату».
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/settings/settings_page/norms_view/norms_view.dart';

import '../../../../harness_core/harness.dart';
import 'norm_card_page/norm_card_page_harness.dart';
import 'norm_version_dialog/norm_version_dialog_harness.dart';

class NormsViewHarness extends Harness {
  NormsViewHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<NormsViewHarness>(
    'норми законодавства',
    _isView,
    NormsViewHarness.new,
  );

  static bool _isView(Widget w) => w is NormsView;

  /// «Ділянка» over the list (`norms-area`).
  DsDropdownHarness get area =>
      byKey(DsDropdownHarness.kind, const Key('norms-area'));

  /// «Пошук» over the list (`norms-search`).
  DsSearchFieldHarness get search =>
      byKey(DsSearchFieldHarness.kind, const Key('norms-search'));

  /// «На дату» for the states in the list.
  FieldHarness get onDate => field('asOf');

  ListBuilderHarness get list => first(ListBuilderHarness.kind);

  DenseTableHarness get table => list.table;

  /// «Відкрити картку (F2)».
  ButtonHarness get openButton => list.action('open');

  /// «Нова версія (Ins)».
  ButtonHarness get newVersionButton => list.action('create');

  /// The row of the norm named [label].
  DenseRowHarness row(String label) => table.rowWithText(label);

  /// Enter on the norm [label]: the page of its card is on the screen.
  Future<NormCardPageHarness> openCard(String label) async {
    await row(label).select();
    await keys.enter();
    return screen.first(NormCardPageHarness.kind);
  }

  /// Ins on the norm [label]: the dialog of a new version.
  Future<NormVersionDialogHarness> newVersion(String label) async {
    await row(label).select();
    await keys.insertRow();
    return screen.first(NormVersionDialogHarness.kind);
  }
}
