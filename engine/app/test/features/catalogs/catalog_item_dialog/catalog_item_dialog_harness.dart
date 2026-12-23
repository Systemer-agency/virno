// Harness of `CatalogItemDialog`: the card of a catalog item in a dialog
// over a form or a picker («Створити», Ins, Ctrl+Shift+F4).
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/form_builder/form_builder.dart';
import 'package:oblik/features/catalogs/catalog_item_dialog/catalog_item_dialog.dart';

import '../../../harness_core/harness.dart';

/// Harness of `CatalogItemDialog`, the card of a catalog item in a dialog (over
/// a picker: «Створити», Ctrl+Shift+F4); its key `catalog-dialog:<type>` is on
/// the Material `Dialog`.
class CatalogItemDialogHarness extends Harness {
  CatalogItemDialogHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<CatalogItemDialogHarness>(
    'картка довідника в діалозі',
    _isCard,
    CatalogItemDialogHarness.new,
  );

  static bool _isCard(Widget w) => w is CatalogItemDialog;

  /// The catalog of the card (`counterparty`).
  String get type => widgetAs<CatalogItemDialog>().type;

  /// The form of the card: its fields by name, Ctrl+S, Ctrl+Enter, Esc.
  CatalogItemHarness get form => first(CatalogItemHarness.kind);

  // ---- the card as the content of an `AppCard` --------------------------

  /// The container of the card: its title, size and box on the screen.
  AppCardHarness get container => first(AppCardHarness.kind);

  /// Whether the card shows the field [name] (the quick card leaves the
  /// secondary ones out).
  bool showsField(String name) =>
      all(FieldHarness.kind).any((f) => f.name == name);

  /// «Усі реквізити (ще N)» / «Лише основні» (Alt+A).
  ButtonHarness get allFieldsButton =>
      byKey(ButtonHarness.kind, FormBuilder.allFieldsKey);

  /// Alt+A: the full card and back.
  Future<void> toggleAllFields() => keys.alt(LogicalKeyboardKey.keyA);

  /// «Скасувати» of the button row.
  ButtonHarness get cancelButton =>
      byKey(ButtonHarness.kind, const Key('catalog-cancel'));
}

/// The cards of catalog items on the screen.
extension CatalogCardLookup on Harness {
  /// The top-most card.
  CatalogItemDialogHarness get card => last(CatalogItemDialogHarness.kind);

  /// The card of [type] (`catalog-dialog:<type>`).
  CatalogItemDialogHarness cardOf(String type) =>
      byKey(CatalogItemDialogHarness.kind, ValueKey('catalog-dialog:$type'));
}
