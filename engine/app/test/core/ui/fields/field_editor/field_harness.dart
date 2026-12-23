import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/models/meta.dart';
import 'package:oblik/core/ui/ds/ds.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';

import '../../../../harness_core/harness.dart';

/// Drives a `FieldEditor`, a form field built from its metadata, found by
/// `meta.name`: `form.field('counterparty')` ([FieldLookup.field]).
///
/// [text] is the value the field shows (typed text, the representation of a
/// reference, the chosen option); [texts] includes the label too.
class FieldHarness extends Harness with DecoratedField {
  FieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<FieldHarness>(
    'поле',
    _isField,
    FieldHarness.new,
  );

  static bool _isField(Widget w) => w is FieldEditor;

  FieldEditor get _editor => widgetAs<FieldEditor>();

  /// «?» inside the field: its value has an explanation
  /// (`action:explain-<field>`).
  ExplainButtonHarness get explainButton =>
      byId(ExplainButtonHarness.kind, 'action:explain-$name');

  /// Whether the field offers the explanation of its value («?» and
  /// Shift+F1).
  bool get isExplained => _editor.onExplain != null;

  /// Presses Shift+F1 in the field (after giving it the focus).
  Future<void> explain() async {
    await focus();
    await keys.explain();
  }

  FieldMeta get meta => _editor.meta;
  String get name => meta.name;
  FieldKind get fieldKind => meta.kind;

  /// The label as shown: with « *» when the field is required.
  String get label => _editor.label;
  bool get isRequired => meta.required;

  /// The line under the field that is not an error: the reason of its state
  /// or a warning of the server (`FieldEditor.stateHint`).
  String? get stateHint => _editor.stateHint;

  /// The value the form holds (wire form: id, ISO date, decimal string).
  Object? get value => _editor.value;

  bool get isReadOnly => _editor.readOnly || meta.readOnly;

  @override
  bool get isEnabled => exists && !isReadOnly;

  @override
  String get text {
    final e = element;
    final editable = fieldEditableUnder(e);
    if (editable != null) return editable.controller.text;
    switch (meta.kind) {
      case FieldKind.enum_:
        return dropdown.value;
      case FieldKind.bool_:
        return checkbox.label;
      case FieldKind.string ||
          FieldKind.text ||
          FieldKind.int_ ||
          FieldKind.decimal ||
          FieldKind.amount ||
          FieldKind.qty ||
          FieldKind.price ||
          FieldKind.rate ||
          FieldKind.date ||
          FieldKind.period ||
          FieldKind.ref ||
          FieldKind.account ||
          FieldKind.composite ||
          FieldKind.analytics ||
          FieldKind.costAddress ||
          FieldKind.analyticsSplit:
        for (final d in descendantsOf(e)) {
          final w = d.widget;
          if (w is DsFieldText) return w.text;
        }
        return '';
    }
  }

  /// The list of an enum field.
  DsDropdownHarness get dropdown => first(DsDropdownHarness.kind);

  /// The radio buttons of an enum field shown as a group
  /// (`FieldEditor.enumAsRadio`).
  DsRadioGroupHarness get radio => first(DsRadioGroupHarness.kind);

  /// The box of a yes/no field.
  DsCheckboxHarness get checkbox => first(DsCheckboxHarness.kind);

  bool get isChecked => checkbox.isChecked;

  /// Chooses [label] in the list of an enum field.
  Future<void> choose(String label) => dropdown.choose(label);

  /// Toggles a yes/no field (Space, like a user).
  Future<void> toggle() => checkbox.toggle();

  /// [enterText] and [commit]: the field commits and the focus moves on.
  Future<void> commitText(String text) async {
    await enterText(text);
    await commit();
  }

  /// Focus, then F4: the picker, the calendar, the month, the list.
  Future<void> openPicker() async {
    await focus();
    await keys.openPicker();
  }

  /// Focus, then Shift+F4: clears a reference or a list with «—».
  Future<void> clear() async {
    await focus();
    await keys.clear();
  }

  /// Focus, then Ctrl+Shift+F4: the card of the chosen element.
  Future<void> openItem() async {
    await focus();
    await keys.openItem();
  }

  /// «Вибрати (F4)» in the field (the mouse way to the picker).
  DsFieldButtonHarness get chooseButton => button('Вибрати (F4)');

  /// «Очистити (Shift+F4)» of a reference field with a value.
  DsFieldButtonHarness get clearButton => button('Очистити (Shift+F4)');

  /// «Відкрити (Ctrl+Shift+F4)» of a reference to a catalog item.
  DsFieldButtonHarness get openButton => button('Відкрити (Ctrl+Shift+F4)');

  /// The «Відкрити» button of a reference field, whatever its hint says: the
  /// hint gives the reason for a missing right when the chosen value does not
  /// open (`refAccess`).
  DsFieldButtonHarness get openItemButton => where(
    DsFieldButtonHarness.kind,
    (b) => b.icon == Icons.open_in_new,
    what: '«Відкрити»',
  );

  /// «Календар (F4)» of a date field.
  DsFieldButtonHarness get calendarButton => button('Календар (F4)');
}

/// Lookups of fields by name, in any harness.
extension FieldLookup on Harness {
  /// The `FieldEditor` whose `meta.name` is [name], found by its semantics
  /// identifier `field:<name>`, or without semantics by `meta.name`.
  FieldHarness field(String name) {
    final byName = firstOf(
      inside(
        find.byWidgetPredicate(
          (w) => w is FieldEditor && w.meta.name == name,
          description: 'поле «$name»',
        ),
      ),
    );
    final finder = byId(
      FieldHarness.kind,
      'field:$name',
      fallback: byName,
    ).root;
    final made = child(FieldHarness.kind, finder, '«$name»');
    setAbsentHint(finder, () {
      if (!exists) return '(Немає й $description.)';
      final names = [for (final f in all(FieldHarness.kind)) f.name];
      return names.isEmpty
          ? '(Тут немає жодного поля.)'
          : '(Поля тут: ${shortList(names)}.)';
    });
    return made;
  }

  /// Every `FieldEditor`, in order.
  List<FieldHarness> get fields => all(FieldHarness.kind);

  /// The plain `TextField` with the label [label] (dialogs with a name, a
  /// password).
  TextFieldHarness textField(String label) => where(
    TextFieldHarness.kind,
    (f) => f.label == label,
    what: 'з підписом «$label»',
  );
}

/// What has the keyboard focus, read from the focused widget upwards.
extension FocusProbe on ScreenHarness {
  BuildContext? get _focused => FocusManager.instance.primaryFocus?.context;

  /// The tooltip of the focused button («Закрити (Esc)»).
  String? get focusedTooltip =>
      _focused?.findAncestorWidgetOfExactType<Tooltip>()?.message;

  FieldEditor? get _focusedField =>
      _focused?.findAncestorWidgetOfExactType<FieldEditor>();

  /// The `meta.name` of the focused field, `null` when no field is focused.
  String? get focusedFieldName => _focusedField?.meta.name;

  /// The kind of the focused field.
  FieldKind? get focusedFieldKind => _focusedField?.meta.kind;
}
