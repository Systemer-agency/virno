// Harness for the picker tests (picker_*_test): the catalog picker found by its
// type, and letters typed the way a browser delivers them. The shared library
// does not have these parts yet.
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/pickers/pickers.dart';
import 'package:oblik/features/documents/table_section_grid.dart'
    show typedInto;

import '../../../harness_core/harness.dart';

/// `CatalogPickerDialog`: the picker of a catalog item (not of a document
/// or an account).
class CatalogPickerDialogHarness extends PickerDialogHarness {
  CatalogPickerDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogPickerDialogHarness>(
    'вікно вибору елемента довідника',
    _isCatalogPicker,
    CatalogPickerDialogHarness.new,
  );

  static bool _isCatalogPicker(Widget w) => w is CatalogPickerDialog;
}

/// `DocumentPickerDialog`: the picker of a document (a «На підставі» or a
/// reference of any document kind).
class DocumentPickerDialogHarness extends PickerDialogHarness {
  DocumentPickerDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DocumentPickerDialogHarness>(
    'вікно вибору документа',
    _isDocumentPicker,
    DocumentPickerDialogHarness.new,
  );

  static bool _isDocumentPicker(Widget w) => w is DocumentPickerDialog;
}

/// `AccountPickerDialog`: the picker of an account of the chart.
class AccountPickerDialogHarness extends PickerDialogHarness {
  AccountPickerDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<AccountPickerDialogHarness>(
    'вікно вибору рахунку',
    _isAccountPicker,
    AccountPickerDialogHarness.new,
  );

  static bool _isAccountPicker(Widget w) => w is AccountPickerDialog;
}

/// The catalog picker on the screen (the card lookups are in
/// `features/catalogs/catalog_item_dialog/catalog_item_dialog_harness.dart`).
extension CatalogPickerLookup on Harness {
  /// The top-most `CatalogPickerDialog`.
  CatalogPickerDialogHarness get catalogPicker =>
      last(CatalogPickerDialogHarness.kind);
}

/// The order of rows as painted.
extension RowOrder on DenseTableHarness {
  /// Whether the row with a cell [above] is shown above the row with a
  /// cell [below].
  bool isAbove(String above, String below) =>
      rowWithText(above).rect.top < rowWithText(below).rect.top;
}

/// Types letters the way a browser delivers them: the key event goes through
/// the focus tree, and if a text field has the focus (the search of a picker, a
/// reference field), the character then reaches it through the text input
/// connection.
extension BrowserLetters on HarnessKeyboard {
  /// [key] with [character]; [frame] `false` sends it within the current
  /// frame.
  Future<void> browserLetter(
    LogicalKeyboardKey key,
    String character, {
    bool frame = true,
  }) async {
    await tester.sendKeyEvent(key, character: character);
    final focus = FocusManager.instance.primaryFocus;
    for (final element in find.byType(EditableText).evaluate()) {
      final field = element.widget as EditableText;
      if (focus != null && field.focusNode == focus) {
        tester.testTextInput.updateEditingValue(
          typedInto(field.controller.value, character),
        );
        break;
      }
    }
    if (frame) await tester.pump();
  }
}
