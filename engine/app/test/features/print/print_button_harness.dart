// Harnesses of printing (`features/print/`): the split button «Друк ▾»
// (`PrintButton`, keys `<idPrefix>-default`, `-menu`, `-form-<code>`,
// `-form-<code>-<language>`, `-save`) and the question «Записати … перед
// друком?» of a document form.
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/features/print/print_button.dart';

import '../../harness_core/harness.dart';

/// `PrintButton`: the default form and the menu of all forms.
class PrintButtonHarness extends SplitButtonHarness {
  PrintButtonHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<PrintButtonHarness>(
    'кнопка друку',
    _isPrint,
    PrintButtonHarness.new,
  );

  static bool _isPrint(Widget w) => w is PrintButton;

  String get idPrefix => widgetAs<PrintButton>().idPrefix;

  /// The main part: prints the default form (`<idPrefix>-default`).
  ButtonHarness get defaultButton =>
      byKey(ButtonHarness.kind, Key('$idPrefix-default'));

  /// The entry for form [code] in the open menu (`<idPrefix>-form-<code>`).
  ButtonHarness form(String code) =>
      MenuHarness(tester).item(Key('$idPrefix-form-$code'));

  /// The entry of the form [code] in another [language] than its default
  /// one (`<idPrefix>-form-<code>-<language>`, a multilingual form).
  ButtonHarness formIn(String code, String language) =>
      MenuHarness(tester).item(Key('$idPrefix-form-$code-$language'));

  /// «Зберегти PDF» in the open menu (`<idPrefix>-save`, the web client).
  ButtonHarness get saveItem => MenuHarness(tester).item(Key('$idPrefix-save'));

  /// The key the open menu shows next to «Зберегти PDF» («Ctrl+Alt+P»), or
  /// `null` if none (touch mode).
  String? get saveItemKey {
    final key = find.byKey(Key('$idPrefix-save-key'));
    return key.evaluate().isEmpty ? null : tester.widget<Text>(key).data;
  }

  /// A finger opens the menu of the forms (`<idPrefix>-menu`).
  Future<MenuHarness> openMenuByFinger() async {
    await byKey(ButtonHarness.kind, Key('$idPrefix-menu')).touch();
    return MenuHarness(tester);
  }

  /// Opens the menu and saves the default form as a file.
  Future<void> savePdf() async {
    await openMenu();
    await saveItem.tap();
  }

  /// Opens the menu and prints the form [code].
  Future<void> printForm(String code) async {
    await openMenu();
    await form(code).tap();
  }
}

/// The print button with [key] (`doc-print`, `journal-print`, `report-pdf`).
extension PrintButtonLookup on Harness {
  PrintButtonHarness printButtonByKey(Key key) =>
      byKey(PrintButtonHarness.kind, key);

  /// The question before printing a new or changed document.
  SaveBeforePrintDialogHarness get saveBeforePrintDialog => screen.byKey(
    SaveBeforePrintDialogHarness.kind,
    const Key('confirm-save-before-print'),
  );
}

/// `askSaveBeforePrint`: «Скасувати», «Друкувати записану версію» (a
/// changed document only), «Записати і друкувати».
class SaveBeforePrintDialogHarness extends AppDialogHarness {
  SaveBeforePrintDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<SaveBeforePrintDialogHarness>(
    'питання «Записати перед друком?»',
    _isDialog,
    SaveBeforePrintDialogHarness.new,
  );

  static bool _isDialog(Widget w) => w is AppDialog;

  ButtonHarness get cancelButton =>
      byKey(ButtonHarness.kind, const Key('print-cancel'));
  ButtonHarness get printSavedButton =>
      byKey(ButtonHarness.kind, const Key('print-saved-version'));
  ButtonHarness get saveAndPrintButton =>
      byKey(ButtonHarness.kind, const Key('print-save-and-print'));

  Future<void> cancel() => cancelButton.tap();
  Future<void> printSaved() => printSavedButton.tap();
  Future<void> saveAndPrint() => saveAndPrintButton.tap();
}
