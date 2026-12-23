import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../../harness_core/harness.dart';

/// Drives `DsCompositeField`, a value of several parts (an address) shown in
/// one line: F4, Enter and a click open the dialog of its parts, while a typed
/// character or F2 starts typing the value as one line.
class DsCompositeFieldHarness extends Harness with DecoratedField {
  DsCompositeFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsCompositeFieldHarness>(
    'складене поле',
    _isComposite,
    DsCompositeFieldHarness.new,
  );

  static bool _isComposite(Widget w) => w is DsCompositeField;

  DsCompositeField get _field => widgetAs<DsCompositeField>();

  /// The name of the field (`meta.name`).
  String get name => _field.meta.name;

  /// The label as shown (« *» of a required field).
  String get label => _field.label ?? _field.meta.label;

  /// The wire value the field holds.
  Object? get value => _field.value;

  bool get isReadOnly => _field.readOnly;

  @override
  bool get isEnabled => exists && !isReadOnly;

  /// The line the field shows: the presentation of the value.
  @override
  String get text => first(DsFieldTextHarness.kind).text;

  /// «Заповнити (F4)» (read-only: «Переглянути (F4)») inside the field.
  DsFieldButtonHarness get openButton =>
      button(isReadOnly ? 'Переглянути (F4)' : 'Заповнити (F4)');

  /// «Очистити (Shift+F4)» of a field with a value.
  DsFieldButtonHarness get clearButton => button('Очистити (Shift+F4)');

  /// The dialog of the parts (`dialog:composite-<name>`): a form of the
  /// parts with «Застосувати» and «Скасувати».
  FormDialogHarness get partsDialog => screen.byKey(
    FormDialogHarness.kind,
    Key('${DsCompositeField.dialogIdOf(name)}-dialog'),
  );

  /// The dialog that shows the parts of a read-only value, with «Закрити».
  AppDialogHarness get viewDialog => screen.byKey(
    AppDialogHarness.kind,
    Key('${DsCompositeField.dialogIdOf(name)}-dialog'),
  );

  /// The read-only part [label] of [viewDialog].
  DsReadOnlyFieldHarness viewPart(String label) => viewDialog.where(
    DsReadOnlyFieldHarness.kind,
    (f) => f.label == label,
    what: 'з підписом «$label»',
  );

  /// The text box of the value typed as one line (a character typed in the
  /// field, F2), while the line is typed.
  TextFieldHarness get lineBox =>
      byKey(TextFieldHarness.kind, DsCompositeField.lineKeyOf(name));

  /// Focuses the field and types [text] as a user would: the first character as
  /// a key (it starts the line in the field), the rest into the text box at its
  /// caret.
  Future<void> typeLine(String text) async {
    await focus();
    await keys.typeKeys(text.substring(0, 1));
    if (text.length > 1) await keys.typeAtCaret(text.substring(1));
  }

  /// Focus, then F4: the dialog of the parts.
  Future<void> openParts() async {
    await focus();
    await keys.openPicker();
  }

  /// Focus, then Shift+F4: the field is cleared.
  Future<void> clear() async {
    await focus();
    await keys.clear();
  }
}
