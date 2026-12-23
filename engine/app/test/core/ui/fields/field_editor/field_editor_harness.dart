// Drives the tests of a lone `FieldEditor` (field_editor_test,
// field_keyboard_test): the editor between plain text fields keyed `before`,
// `other`, `after`, and the parts of a field that the shared library does not
// cover yet.

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/fields/field_editor/field_editor.dart';
import 'package:oblik/core/ui/focus_action_guard.dart';

import '../../../../harness_core/harness.dart';

/// The host of a field test: one `FieldEditor` and the text fields around
/// it.
class FieldHostHarness extends ScreenHarness {
  FieldHostHarness(super.tester);

  /// The editor under test (the only `FieldEditor` on the screen).
  FieldHarness get editor => first(FieldHarness.kind);

  /// The plain text field keyed [key] (`before`, `other`, `after`).
  TextFieldHarness textFieldKeyed(String key) =>
      byKey(TextFieldHarness.kind, Key(key));

  TextFieldHarness get before => textFieldKeyed('before');
  TextFieldHarness get other => textFieldKeyed('other');
  TextFieldHarness get after => textFieldKeyed('after');
}

/// `EnterSubmits`: Enter in a one-line text field under it confirms the
/// dialog of one field instead of going to the next field.
class EnterSubmitsHarness extends Harness {
  EnterSubmitsHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<EnterSubmitsHarness>(
    'Enter підтверджує діалог',
    _isEnterSubmits,
    EnterSubmitsHarness.new,
  );

  static bool _isEnterSubmits(Widget w) => w is EnterSubmits;
}

/// Parts of a `FieldEditor` the shared `FieldHarness` does not expose.
extension FieldEditorParts on FieldHarness {
  /// The `TextField` of a typed field (string, number, date, month).
  TextFieldHarness get textField => first(TextFieldHarness.kind);

  /// The text field's current text and selection.
  TextEditingValue get editingValue =>
      textField.widgetAs<TextField>().controller!.value;

  /// The on-screen keyboard the field requests (`TextInputType.number` for
  /// digits); `null` means the text keyboard.
  TextInputType? get keyboardType =>
      textField.widgetAs<TextField>().keyboardType;

  /// Selects the whole text of the field, as the focus a form brings does.
  Future<void> selectAllText() async {
    final controller = textField.widgetAs<TextField>().controller!;
    controller.selection = TextSelection(
      baseOffset: 0,
      extentOffset: controller.text.length,
    );
    await settle();
  }

  /// Types [text] from a phone's on-screen keyboard in place of the selection:
  /// the text comes through the input method one character at a time, without
  /// the key events a keyboard sends. The field must have the focus.
  Future<void> typeOnScreen(String text) async {
    for (final ch in text.split('')) {
      final v = editingValue;
      final sel = v.selection.isValid
          ? v.selection
          : TextSelection.collapsed(offset: v.text.length);
      tester.testTextInput.updateEditingValue(
        TextEditingValue(
          text: v.text.replaceRange(sel.start, sel.end, ch),
          selection: TextSelection.collapsed(offset: sel.start + ch.length),
        ),
      );
      await tester.pump();
    }
    await settle();
  }

  /// «ⓘ» of the touch mode: its tap shows the whole hint of the field.
  DsFieldInfoButtonHarness get infoButton =>
      first(DsFieldInfoButtonHarness.kind);

  /// Whether the field has «ⓘ».
  bool get hasInfoButton => has(DsFieldInfoButtonHarness.kind);

  /// The tooltips of the in-field buttons as shown, in order.
  List<String> get buttonTooltips => [for (final b in buttons) b.tooltip];

  /// «Вибрати дату» of a date field in the touch mode: its menu has
  /// «Сьогодні», «Наступний день», «Попередній день» and «Календар…».
  DsFieldButtonHarness get dateMenuButton => button('Вибрати дату');

  /// The action the field requests from the keyboard (`next` for a single
  /// line).
  TextInputAction? get textInputAction =>
      textField.widgetAs<TextField>().textInputAction;

  /// Ends the typing with the input [action] (`done`, `next`), regardless of
  /// what the field requested from the keyboard.
  Future<void> commitWith(TextInputAction action) async {
    await tester.testTextInput.receiveAction(action);
    await settle();
  }

  /// The colour of the field's own unfocused border
  /// (`InputDecoration.enabledBorder`); `null` means the theme's border. «chek
  /// chek» gives an empty required field its own border.
  Color? get ownBorderColor {
    final decorator = first(WidgetHarness.ofType<InputDecorator>())
        .widgetAs<InputDecorator>();
    return decorator.decoration.enabledBorder?.borderSide.color;
  }

  /// The `CheckboxListTile` of a yes/no field (its focus stop).
  WidgetHarness get checkboxTile =>
      first(WidgetHarness.ofType<CheckboxListTile>());

  /// The text field hides what is typed (a password).
  bool get isObscured => textField.widgetAs<TextField>().obscureText;

  /// The keyboard may suggest and correct words in the field.
  bool get offersSuggestions {
    final field = textField.widgetAs<TextField>();
    return field.enableSuggestions || (field.autocorrect ?? true);
  }

  /// «Показати пароль» / «Сховати пароль» of a password field.
  DsFieldButtonHarness get revealButton =>
      isObscured ? button('Показати пароль') : button('Сховати пароль');

  /// The hint inside the field when it is empty (`ДД.ММ.РРРР` of a date).
  String? get placeholder =>
      first(WidgetHarness.ofType<InputDecorator>())
          .widgetAs<InputDecorator>()
          .decoration
          .hintText;

  /// The field's tooltip, its whole hint; `null` if none.
  String? get hintTooltip {
    final tips = all(WidgetHarness.ofType<Tooltip>());
    for (final t in tips) {
      final message = t.widgetAs<Tooltip>().message;
      if (message == meta.hint) return message;
    }
    return null;
  }

  /// Whether the semantics tree has the node `field:<name>` (the test
  /// turns semantics on).
  bool get inSemanticsTree =>
      find.bySemanticsIdentifier('field:$name').evaluate().isNotEmpty;
}

/// Simulates a typist faster than the browser moves its input. After Enter the
/// framework focuses the next field immediately, but the web engine moves the
/// DOM focus to that field's `input` only with the semantics update of a later
/// frame; until then the browser types into the `input` of the field just left
/// ([left]), where nothing takes the text.
///
/// The keys of [text] arrive one after another before the page runs its next
/// task (no frame or timer between them). The key goes through the framework's
/// focus tree. The text of the keys at positions [keyOnly] goes to the `input`
/// of [left] and never arrives; the text of the others reaches the field the
/// framework focuses, through the text input connection. Pumps one frame at the
/// end.
Future<void> typeWhileTheInputLags(
  ScreenHarness screen,
  String text, {
  required String left,
  Set<int> keyOnly = const {},
}) => typeWhileTheInputLagsAt(
  screen,
  text,
  leftId: 'field:$left',
  keyOnly: keyOnly,
);

/// [typeWhileTheInputLags] for any text box on screen (a core field or a
/// feature's own text field), identified by the semantics identifier of its
/// field. [leftId] is the box just left (`field:<name>`,
/// `table:<tab>/<row>/field:<name>`); the box with the keyboard focus is where
/// the key goes. A `null` [leftId] means the focus came from something other
/// than a text box (a list, a button): no `input` has the DOM focus, and the
/// browser types the text of the keys [keyOnly] nowhere.
Future<void> typeWhileTheInputLagsAt(
  ScreenHarness screen,
  String text, {
  required String? leftId,
  Set<int> keyOnly = const {},
}) async {
  final keepsFocus = browserTextFieldHasFocus;
  final keepsField = browserFocusedFieldId;
  try {
    for (final (i, ch) in text.split('').indexed) {
      final lost = keyOnly.contains(i);
      final focusedId = _fieldIdOf(_focusedEditable());
      browserTextFieldHasFocus = () => !lost || leftId != null;
      browserFocusedFieldId = () => lost ? leftId : focusedId;
      final key = keyOfCharacter(ch);
      await screen.keys.down(key, character: ch);
      await screen.keys.up(key);
      // The box the framework focuses now, after the key.
      final focused = _focusedEditable();
      if (!lost && focused != null) {
        screen.tester.testTextInput.updateEditingValue(
          _typed(focused.textEditingValue, ch),
        );
      }
    }
  } finally {
    browserTextFieldHasFocus = keepsFocus;
    browserFocusedFieldId = keepsField;
  }
  await screen.tester.pump();
}

/// The text box with the keyboard focus.
EditableTextState? _focusedEditable() => FocusManager
    .instance
    .primaryFocus
    ?.context
    ?.findAncestorStateOfType<EditableTextState>();

/// The semantics-tree identifier of [editable]'s field, as the browser reports
/// the field of its `input`: the nearest `field:<name>` or
/// `table:<name>/<row>/field:<name>` above it.
String? _fieldIdOf(EditableTextState? editable) {
  String? id;
  editable?.context.visitAncestorElements((e) {
    final w = e.widget;
    final candidate = w is Semantics ? w.properties.identifier : null;
    if (candidate != null &&
        (candidate.startsWith('field:') || candidate.contains('/field:'))) {
      id = candidate;
      return false;
    }
    return true;
  });
  return id;
}

/// [value] with [ch] typed over its selection.
TextEditingValue _typed(TextEditingValue value, String ch) {
  final sel = value.selection.isValid
      ? value.selection
      : TextSelection.collapsed(offset: value.text.length);
  return TextEditingValue(
    text: value.text.replaceRange(sel.start, sel.end, ch),
    selection: TextSelection.collapsed(offset: sel.start + ch.length),
  );
}

/// Sends an Enter that reaches the framework as a bare key, with its action
/// lost: the browser still has its focus in the `input` of box [leftId] (the
/// one the previous Enter left; `null` means no `input` has the DOM focus,
/// because the focus came from a list or a check box), and the engine no longer
/// edits that `input`, so no «next» comes. The text field with the keyboard
/// focus gets only the key.
Future<void> enterWhileTheInputLags(
  ScreenHarness screen, {
  required String? leftId,
}) async {
  final keepsFocus = browserTextFieldHasFocus;
  final keepsField = browserFocusedFieldId;
  try {
    browserTextFieldHasFocus = () => leftId != null;
    browserFocusedFieldId = () => leftId;
    await screen.keys.down(LogicalKeyboardKey.enter);
    await screen.keys.up(LogicalKeyboardKey.enter);
  } finally {
    browserTextFieldHasFocus = keepsFocus;
    browserFocusedFieldId = keepsField;
  }
  await screen.tester.pump();
}

/// The node of the semantics tree that answers «focus» for the box
/// [fieldId] (`field:<name>`): the node with that identifier or the first
/// one under it with the action `focus`.
int? focusNodeIdOf(String fieldId) {
  for (final view in RendererBinding.instance.renderViews) {
    final root = view.owner?.semanticsOwner?.rootSemanticsNode;
    if (root == null) continue;
    SemanticsNode? named;
    void find(SemanticsNode n) {
      if (named != null) return;
      if (n.identifier == fieldId) {
        named = n;
        return;
      }
      n.visitChildren((c) {
        find(c);
        return named == null;
      });
    }

    find(root);
    SemanticsNode? focusable;
    void down(SemanticsNode n) {
      if (focusable != null) return;
      if (n.getSemanticsData().hasAction(SemanticsAction.focus)) {
        focusable = n;
        return;
      }
      n.visitChildren((c) {
        down(c);
        return focusable == null;
      });
    }

    if (named case final n?) down(n);
    if (focusable case final f?) return f.id;
  }
  return null;
}

/// Makes the browser focus the element of box [fieldId], which the framework
/// already focuses: the semantics update moves the DOM focus there, or
/// `SemanticsFocusKeeper` gives it back. The keeper notes that the engine's
/// upcoming «focus» for that node asks for nothing
/// ([FocusActionGuard.noteRedundant]); the engine sends it later
/// ([lateFocusActionOf]).
void browserFocusesFocusedBox(String fieldId) {
  final id = focusNodeIdOf(fieldId);
  if (id != null) FocusActionGuard.noteRedundant(id);
}

/// Delivers the engine's «focus this node» for box [fieldId] now, late: it was
/// reported in a zero-delay timer that Chrome ran after the keys and the
/// frames. It is sent as the engine sends it, through
/// `PlatformDispatcher.onSemanticsActionEvent`.
Future<void> lateFocusActionOf(ScreenHarness screen, String fieldId) async {
  final id = focusNodeIdOf(fieldId);
  if (id == null) return;
  screen.tester.binding.platformDispatcher.onSemanticsActionEvent?.call(
    SemanticsActionEvent(
      type: SemanticsAction.focus,
      viewId: screen.tester.view.viewId,
      nodeId: id,
    ),
  );
  await screen.tester.pump();
}
