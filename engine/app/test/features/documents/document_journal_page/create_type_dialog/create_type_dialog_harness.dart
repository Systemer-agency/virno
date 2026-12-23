// Harness of «Вид документа» (`CreateTypeDialog`) of «Створити» in the
// journal of all types: the search and the kinds grouped by section.
import 'package:material_ui/material_ui.dart';
import 'package:oblik/features/documents/document_journal_page/create_type_dialog/create_type_dialog.dart';

import '../../../../harness_core/harness.dart';

/// «Вид документа» of «Створити»: a search and the kinds by group.
class CreateTypeDialogHarness extends AppDialogHarness {
  CreateTypeDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CreateTypeDialogHarness>(
    'вибір виду документа',
    _isCreateType,
    CreateTypeDialogHarness.new,
  );

  static bool _isCreateType(Widget w) => w is CreateTypeDialog;

  DsSearchFieldHarness get searchField =>
      byKey(DsSearchFieldHarness.kind, const Key('create-type-search'));

  /// The kinds shown.
  List<String> get labels => [
    for (final e in all(DrillMenuEntryHarness.kind)) e.label,
  ];

  /// The entry for the kind [code].
  DrillMenuEntryHarness entry(String code) =>
      byKey(DrillMenuEntryHarness.kind, ValueKey('create-type:$code'));

  Future<void> search(String text) async {
    await searchField.enterText(text);
  }

  Future<void> choose(String code) => entry(code).tap();
}
