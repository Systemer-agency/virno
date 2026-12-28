import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:oblik/core/ui/ds/ds.dart';

import '../../../../harness_core/harness.dart';

/// The name of the field drawn with [decoration]: the one over its box
/// ([DsFieldLabel]), or a plain label.
String? fieldLabelOf(InputDecoration? decoration) =>
    switch (decoration?.label) {
      final DsFieldLabel label => label.text,
      _ => decoration?.labelText,
    };

/// `DsFieldLabel`: the name of a field over its box.
class DsFieldLabelHarness extends Harness {
  DsFieldLabelHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<DsFieldLabelHarness>(
    'назва поля',
    _isFieldLabel,
    DsFieldLabelHarness.new,
  );

  static bool _isFieldLabel(Widget w) => w is DsFieldLabel;

  @override
  String get text => widgetAs<DsFieldLabel>().text;

  RenderParagraph get _line => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.widget is RichText && e.renderObject is RenderParagraph)
        e.renderObject! as RenderParagraph,
  ].first;

  /// The size at which the name is painted: the decorator scales it down.
  double get paintedFontSize =>
      _line.text.style!.fontSize! * DsForm.floatingLabelScale;

  /// The bottom of the name as it is painted, in the window.
  double get paintedBottom =>
      _line.localToGlobal(Offset(0, _line.size.height)).dy;
}

/// The decoration shown by an `InputDecorator` inside [root] (for a
/// `TextField`, the effective one, with its error and hint).
InputDecoration? fieldDecorationUnder(Element root) {
  for (final e in [root, ...descendantsOf(root)]) {
    final w = e.widget;
    if (w is InputDecorator) return w.decoration;
  }
  return null;
}

EditableText? fieldEditableUnder(Element root) {
  for (final e in [root, ...descendantsOf(root)]) {
    final w = e.widget;
    if (w is EditableText) return w;
  }
  return null;
}

Finder fieldEditableFinder(Harness h) =>
    firstOf(h.inside(find.byType(EditableText)));

/// The text under a field as it is laid out ([DecoratedField.message]).
final class FieldMessageLayout {
  const FieldMessageLayout({
    required this.text,
    required this.cut,
    required this.rect,
    required this.lines,
  });

  final String text;

  /// It does not fit its lines and ends with an ellipsis.
  final bool cut;

  /// Its box on the screen.
  final Rect rect;

  /// The number of lines it takes.
  final int lines;
}

/// Shared by every field harness: the label, error, hint and helper of its
/// decoration, and typing into its text field.
mixin DecoratedField on Harness {
  InputDecoration? get _decoration => fieldDecorationUnder(element);

  /// The error shown under the field (also a local one: «Формат дати»).
  String? get errorText => _decoration?.errorText;
  String? get hintText => _decoration?.hintText;
  String? get helperText => _decoration?.helperText;

  /// The fill of the field: a clean sheet, or the grey of a read-only field.
  Color? get fill => _decoration?.fillColor;

  /// The laid-out text under the field (the error, else the helper, which gives
  /// the reason for the state): its text, whether it is cut to its lines (an
  /// ellipsis), and its box on screen. `null` if there is nothing under the
  /// field.
  FieldMessageLayout? get message {
    final text = errorText ?? helperText;
    if (text == null || text.isEmpty) return null;
    for (final e in [element, ...descendantsOf(element)]) {
      final r = e.renderObject;
      if (e.widget is RichText &&
          r is RenderParagraph &&
          r.text.toPlainText() == text) {
        final box = r.localToGlobal(Offset.zero) & r.size;
        final line = r.getFullHeightForCaret(const TextPosition(offset: 0));
        return FieldMessageLayout(
          text: text,
          cut: r.didExceedMaxLines,
          rect: box,
          lines: (r.size.height / line).round(),
        );
      }
    }
    throw HarnessFailure('$description: текст «$text» під полем не показано.');
  }

  /// The field's text selection (the caret when collapsed); `null` for a field
  /// without text input.
  TextSelection? get selection =>
      fieldEditableUnder(element)?.controller.selection;

  /// The caret position in the text; `null` without text input.
  int? get caret => selection?.extentOffset;

  /// The buttons inside the field (calendar, «…», clear).
  List<DsFieldButtonHarness> get buttons => all(DsFieldButtonHarness.kind);

  /// The in-field button with [tooltip] («Вибрати (F4)»).
  DsFieldButtonHarness button(String tooltip) => where(
    DsFieldButtonHarness.kind,
    (b) => b.tooltip == tooltip,
    what: 'з підказкою «$tooltip»',
  );

  /// Ends the typing as Enter on a keyboard does: the text field receives its
  /// input action (`next`: the field commits and the focus moves on). An Enter
  /// key event does not reach a text field in a test.
  Future<void> commit() async {
    final editable = fieldEditableUnder(element);
    if (editable == null) {
      throw HarnessFailure('$description: у полі не можна набирати текст.');
    }
    await tester.testTextInput.receiveAction(
      editable.textInputAction ?? TextInputAction.done,
    );
    await settle();
  }

  /// Replaces the text being typed (no commit: the field commits on Enter
  /// or when it loses the focus).
  Future<void> enterText(String text) async {
    if (fieldEditableUnder(element) == null) {
      throw HarnessFailure('$description: у полі не можна набирати текст.');
    }
    await tester.enterText(fieldEditableFinder(this), text);
    await settle();
  }
}

/// A Material `TextField` (a field of a dialog, the search of a list).
class TextFieldHarness extends Harness with DecoratedField {
  TextFieldHarness(super.tester, super.root, super.description);

  static const kind = HarnessKind<TextFieldHarness>(
    'текстове поле',
    _isTextField,
    TextFieldHarness.new,
  );

  static bool _isTextField(Widget w) => w is TextField;

  String? get label => fieldLabelOf(widgetAs<TextField>().decoration);

  @override
  String get text => fieldEditableUnder(element)?.controller.text ?? '';

  bool get isReadOnly => widgetAs<TextField>().readOnly;

  @override
  bool get isEnabled =>
      exists && widgetAs<TextField>().enabled != false && !isReadOnly;

  /// [enterText] and [commit] (`onSubmitted`).
  Future<void> commitText(String text) async {
    await enterText(text);
    await commit();
  }
}

/// Text measurements for the design system's guard tests: the font sizes and
/// line boxes of every piece of text under a harness.
extension TextMetrics on Harness {
  /// The font size of every text: typed text, values, labels, hints. Icons,
  /// which are also text, are left out.
  List<double?> get fontSizes => [
    for (final p in _paragraphs)
      if (!_nameParagraphs.contains(p)) p.text.style?.fontSize,
    for (final e in _editables) e.text?.style?.fontSize,
  ];

  /// Whether every typed text is shown whole: its line fits its field and is
  /// not scrolled sideways (no character is cut off at the left or right edge).
  bool get typedTextWhole => _editables.every(
    (e) =>
        e.offset.pixels <= 0.5 &&
        e.getMaxIntrinsicWidth(double.infinity) <= e.size.width + 0.5,
  );

  /// The line heights of every text (a field's line box is 16).
  List<double> get lineHeights => [
    for (final p in _paragraphs) p.size.height,
    for (final e in _editables) e.size.height,
  ];

  /// The size at which the name over the box is painted, `null` without one.
  double? get nameFontSize {
    final size = _nameParagraphs.firstOrNull?.text.style?.fontSize;
    return size == null ? null : size * DsForm.floatingLabelScale;
  }

  /// The paragraphs of the name of the field ([DsFieldLabel], or the plain
  /// `labelText` of a `TextField`), which the decorator paints scaled down.
  Set<RenderParagraph> get _nameParagraphs {
    final plain = fieldDecorationUnder(element)?.labelText;
    return {
      for (final e in [element, ...descendantsOf(element)])
        if (e.widget is DsFieldLabel)
          for (final d in descendantsOf(e))
            if (d.widget is RichText && d.renderObject is RenderParagraph)
              d.renderObject! as RenderParagraph,
      for (final p in _paragraphs)
        if (plain != null && p.text.toPlainText() == plain) p,
    };
  }

  List<RenderParagraph> get _paragraphs => [
    for (final e in [element, ...descendantsOf(element)])
      if (e.widget is RichText && e.renderObject is RenderParagraph)
        if ((e.renderObject! as RenderParagraph).text.style?.fontFamily !=
                'MaterialIcons' &&
            (e.renderObject! as RenderParagraph).text.style?.fontFamily !=
                'VirnoIcons')
          e.renderObject! as RenderParagraph,
  ];

  List<RenderEditable> get _editables {
    final found = <RenderEditable>[];
    void visit(RenderObject o) {
      if (o is RenderEditable) {
        found.add(o);
        return;
      }
      o.visitChildren(visit);
    }

    for (final e in [element, ...descendantsOf(element)]) {
      if (e.widget is EditableText && e.renderObject != null) {
        visit(e.renderObject!);
      }
    }
    return found;
  }

  /// The rectangle of a field's value line relative to the harness: the typed
  /// text, else the value `Text` with the field's line box ([lineHeight] /
  /// [fontSize] as its height). `null` for an empty field without a hint.
  Rect? valueLineRect({
    double lineHeight = DsLineHeight.body,
    double fontSize = DsFontSize.body,
  }) {
    final origin = tester.getTopLeft(root);
    final editable = inside(find.byType(EditableText));
    final Finder value = editable.evaluate().isNotEmpty
        ? editable
        : inside(
            find.byWidgetPredicate(
              (w) =>
                  w is RichText &&
                  w.text.style?.height == lineHeight / fontSize &&
                  w.text.toPlainText().isNotEmpty,
            ),
          );
    if (value.evaluate().isEmpty) return null;
    return tester.getRect(value.first).shift(-origin);
  }

  /// `IconButton`s inside the frames of fields (`InputDecorator`): each
  /// must come from a `DsFieldButton`.
  int get iconButtonsInFields => inside(
    find.descendant(
      of: find.byType(InputDecorator),
      matching: find.byType(IconButton),
    ),
  ).evaluate().length;
}
