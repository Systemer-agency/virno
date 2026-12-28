import 'dart:async';

import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../../../models/composite_value.dart';
import '../../../../models/meta.dart';
import '../../../app_dialog/app_dialog.dart';
import '../../../data_display.dart';
import '../../../form_dialog/form_dialog.dart';
import '../../../typed_ahead.dart';
import '../../dialogs/app_dialog/app_dialog.dart';
import '../../icons/ds_icons.dart';
import '../../tokens/ds_tokens.dart';
import '../field_button/field_button.dart';
import '../field_style.dart';
import '../field_text/field_text.dart';
import '../read_only_field/read_only_field.dart';

/// A field for a value of several parts ([FieldKind.composite]: an address, a
/// full name). The form shows the value on one line (the `presentation` that
/// the server wrote for it; an old one-line value as it is), and the parts are
/// edited in a separate dialog, like «Ввод адреса» in BAS.
///
/// Keys:
/// * a typed character starts entering the value as one line of text right in
///   the field, and F2 edits the line that the field shows: the server accepts
///   an address as a line as well as by parts, and a foreign address is written
///   this way (otherwise the letters typed for a nonresident's address would go
///   into «Країна» in the dialog). Enter or leaving the field passes the line
///   to the form, Esc restores the value, F4 passes it and opens the parts;
/// * F4, Enter, Space, Alt+↓ and a click open the parts dialog
///   ([FieldMeta.parts], ordinary form fields): Enter moves from part to part
///   and from the last one to «Застосувати», Ctrl+Enter applies the parts, Esc
///   closes, asking first if parts were typed. When applied, the value goes to
///   the form and the focus to the next field; when closed without applying,
///   the field keeps its value and the focus;
/// * Shift+F4, Delete and Backspace clear the field;
/// * read-only: Enter moves on as in every field, F4 and a click show the parts
///   for reading;
/// * Ctrl+S, Ctrl+Enter, Ctrl+P and the other combinations belong to the form.
///
/// The value of [onChanged] has the form that the API takes: an object of the
/// filled parts (a reference part with its `<part>$`) without `presentation`,
/// which the server computes when it writes the value; for a typed line, the
/// string; `null` if neither a part nor a line is filled. An old line of text
/// stays as it is until a part is filled. The field takes the whole row of the
/// form (`FormLayoutPolicy`).
class DsCompositeField extends StatefulWidget {
  const DsCompositeField({
    super.key,
    required this.meta,
    required this.value,
    required this.onChanged,
    this.label,
    this.errorText,
    this.helperText,
    this.readOnly = false,
    this.autofocus = false,
    this.focusNode,
    this.org,
  });

  /// The field: its label, hint and [FieldMeta.parts].
  final FieldMeta meta;

  /// The wire value ([CompositeValue.of]).
  final Object? value;

  /// The new wire value: the parts the dialog applied, `null` once cleared.
  final ValueChanged<Object?> onChanged;

  /// The label as the form shows it (« *» of a required field); the label
  /// of [meta] without it.
  final String? label;
  final String? errorText;

  /// The line under the field that is not an error (the reason of its
  /// state).
  final String? helperText;
  final bool readOnly;
  final bool autofocus;
  final FocusNode? focusNode;

  /// The organization the pickers of reference parts are scoped to.
  final String? org;

  /// The `id` of the parts dialog of the field [name]: semantics
  /// `dialog:composite-<name>`, keys `composite-<name>-dialog`, `-save`,
  /// `-cancel`.
  static String dialogIdOf(String name) => 'composite-$name';

  /// The text of the main button of the parts dialog.
  static const applyLabel = 'Застосувати';

  /// The key of the text box for a value typed as one line.
  static Key lineKeyOf(String name) => Key('composite-$name-line');

  @override
  State<DsCompositeField> createState() => _DsCompositeFieldState();
}

class _DsCompositeFieldState extends State<DsCompositeField> {
  FocusNode? _ownFocus;
  FocusNode get _focus => widget.focusNode ?? (_ownFocus ??= FocusNode());

  /// The dialog is open: a second key does not open another one.
  bool _open = false;

  /// The value being typed as one line; `null` while the field shows the value.
  TextEditingController? _line;

  /// The text box of [_line]. It is not a Tab stop: the field is, so focus that
  /// moves on from the field never lands in the box being closed.
  late final FocusNode _lineFocus = FocusNode(skipTraversal: true)
    ..addListener(_onLineFocus);

  FieldMeta get _meta => widget.meta;
  String get _id => DsCompositeField.dialogIdOf(_meta.name);
  String get _label => widget.label ?? _meta.label;
  CompositeValue get _value => CompositeValue.of(widget.value);
  bool get _empty => _value.isEmptyFor(_meta.parts);

  @override
  void dispose() {
    _ownFocus?.dispose();
    _lineFocus.dispose();
    _line?.dispose();
    super.dispose();
  }

  /// Starts the value as one line with [text], the caret at its end.
  void _startLine(String text) {
    if (widget.readOnly || _line != null) return;
    setState(() {
      _line = TextEditingController.fromValue(
        TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        ),
      );
    });
    // The box is there after this frame.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && _line != null) _lineFocus.requestFocus();
    });
  }

  /// Ends line entry. With [apply], the typed line goes to the form (a blank
  /// line clears the field; unchanged text changes nothing); otherwise the
  /// value stays.
  void _endLine({required bool apply}) {
    final line = _line;
    if (line == null) return;
    // Before the focus moves: the box going away is no leaving of the field.
    _line = null;
    setState(() {});
    WidgetsBinding.instance.addPostFrameCallback((_) => line.dispose());
    if (!apply) return;
    final text = line.text.trim();
    if (text == compositeText(_meta, widget.value).trim()) return;
    widget.onChanged(text.isEmpty ? null : text);
  }

  /// The focus left the box (a click elsewhere, Tab): the line is passed on, as
  /// a text field passes on its text.
  void _onLineFocus() {
    if (!_lineFocus.hasFocus && _line != null) _endLine(apply: true);
  }

  /// A key pressed while the line is being typed: Enter passes the line on and
  /// moves to the next field, Esc restores the value, F4 passes it on and opens
  /// the parts. The rest belongs to the text box (Space, Delete and Backspace
  /// edit the text).
  KeyEventResult _onLineKey(KeyEvent event) {
    final line = _line!;
    if (!_lineFocus.hasFocus) {
      // Typed before the box took the focus: no character is lost.
      if (typedCharacter(event) case final ch?) {
        final v = line.value;
        final at = v.selection.isValid
            ? v.selection
            : TextSelection.collapsed(offset: v.text.length);
        line.value = TextEditingValue(
          text: v.text.replaceRange(at.start, at.end, ch),
          selection: TextSelection.collapsed(offset: at.start + ch.length),
        );
        return KeyEventResult.handled;
      }
    } else {
      keepTypedKey(
        event,
        controller: line,
        typing: () => mounted && identical(_line, line) && _lineFocus.hasFocus,
      );
    }
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    if (hw.isControlPressed || hw.isMetaPressed || hw.isAltPressed) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      _endLine(apply: true);
      _focus.requestFocus();
      _focus.nextFocus();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.escape) {
      _endLine(apply: false);
      _focus.requestFocus();
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.f4 && !hw.isShiftPressed) {
      _endLine(apply: true);
      _focus.requestFocus();
      // The dialog shows the line the form has after this frame.
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(_show());
      });
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  Future<void> _show() async {
    if (_open) return;
    _open = true;
    try {
      if (widget.readOnly) {
        await _view();
      } else {
        await _edit();
      }
    } finally {
      _open = false;
    }
  }

  /// The parts dialog; when applied, the value goes to the form and the focus
  /// to the next field.
  Future<void> _edit() async {
    final current = _value;
    final parts = _meta.parts;
    final applied = await showAppDialog<Map<String, Object?>>(
      context,
      builder: (_) => FormDialog<Map<String, Object?>>(
        id: _id,
        title: _meta.label,
        fields: parts,
        initial: current.parts,
        saveLabel: DsCompositeField.applyLabel,
        org: widget.org,
        message: switch (current.oldTextFor(parts)) {
          final text? =>
            'Записано одним рядком: «$text». Заповніть частини — '
                'після запису значення зберігатиметься частинами.',
          null => null,
        },
        save: (values) async => Map.of(values),
      ),
    );
    if (!mounted) return;
    _focus.requestFocus();
    if (applied == null) return;
    final next = CompositeValue.wireOf(parts, applied);
    final unchanged =
        // Nothing was typed over an old line, so it stays as it is.
        (next == null && current.oldTextFor(parts) != null) ||
        mapEquals(next, CompositeValue.wireOf(parts, current.parts));
    if (!unchanged) widget.onChanged(next);
    _focus.nextFocus();
  }

  /// Shows the parts of a read-only value.
  Future<void> _view() async {
    final current = _value;
    await showAppDialog<void>(
      context,
      builder: (_) => AppDialog(
        key: Key('$_id-dialog'),
        semanticsId: _id,
        title: _meta.label,
        dismiss: DialogDismiss.close,
        dismissKey: Key('$_id-close'),
        fitContent: true,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (current.oldTextFor(_meta.parts) case final text?) ...[
              Text('Записано одним рядком: «$text».'),
              const SizedBox(height: DsSpace.lg),
            ],
            for (final p in _meta.parts)
              if (p.isVisibleIn(current.parts))
                Padding(
                  padding: const EdgeInsets.only(bottom: DsSpace.md),
                  child: DsReadOnlyField(
                    label: p.label,
                    text: displayFieldValue(p, current.parts),
                  ),
                ),
          ],
        ),
      ),
    );
    if (mounted) _focus.requestFocus();
  }

  void _clear() {
    if (widget.readOnly || _empty) return;
    widget.onChanged(null);
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (_line != null) return _onLineKey(event);
    // A typed character starts the value as one line (Space opens the parts,
    // below).
    if (!widget.readOnly && !_open) {
      if (typedCharacter(event) case final ch? when ch != ' ') {
        _startLine(ch);
        return KeyEventResult.handled;
      }
    }
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    final key = event.logicalKey;
    // Ctrl+S, Ctrl+Enter, Ctrl+P… belong to the form.
    if (hw.isControlPressed || hw.isMetaPressed) return KeyEventResult.ignored;
    if (hw.isAltPressed) {
      if (key != LogicalKeyboardKey.arrowDown) return KeyEventResult.ignored;
      unawaited(_show());
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.f4) {
      if (hw.isShiftPressed) {
        _clear();
      } else {
        unawaited(_show());
      }
      return KeyEventResult.handled;
    }
    final enter =
        key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter;
    if (widget.readOnly) {
      // Nothing to change here: Enter goes on as in every field.
      if (!enter) return KeyEventResult.ignored;
      node.nextFocus();
      return KeyEventResult.handled;
    }
    if (enter || key == LogicalKeyboardKey.space) {
      unawaited(_show());
      return KeyEventResult.handled;
    }
    // F2: the line the field shows, to correct it
    if (key == LogicalKeyboardKey.f2 && !hw.isShiftPressed) {
      _startLine(compositeText(_meta, widget.value));
      return KeyEventResult.handled;
    }
    // Del has nothing to delete in an empty field, so the key passes on to
    // whatever holds the field (a row of `DsFieldRows` deletes itself), as from
    // a reference field (`RefEditor`).
    if (key == LogicalKeyboardKey.delete && _empty) {
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.delete ||
        key == LogicalKeyboardKey.backspace) {
      _clear();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  void _tap() {
    _focus.requestFocus();
    unawaited(_show());
  }

  /// The value typed as one line: a text box in place of the line shown.
  Widget _lineBox(TextEditingController line) => TextField(
    key: DsCompositeField.lineKeyOf(_meta.name),
    controller: line,
    focusNode: _lineFocus,
    // The box opens with the typed character and the caret after it: selecting
    // all on focus (the web and the desktop) would let the next key replace the
    // character, leaving «arszawa» of «Warszawa».
    selectAllOnFocus: false,
    decoration: DsFieldStyle.labelled(
      context,
      _label,
      InputDecoration(
        helperText: widget.helperText,
        hintText: _meta.hint,
        errorText: widget.errorText,
      ),
    ),
    onSubmitted: (_) {
      if (_line == null) return;
      _endLine(apply: true);
      _focus.requestFocus();
      _focus.nextFocus();
    },
  );

  @override
  Widget build(BuildContext context) {
    if (_line case final line?) {
      return Focus(
        focusNode: _focus,
        onKeyEvent: _onKey,
        child: _lineBox(line),
      );
    }
    final text = compositeText(_meta, widget.value);
    final empty = text.isEmpty;
    final readOnly = widget.readOnly;
    // The buttons are for the mouse; F4 and Shift+F4 do the same from the
    // keyboard, so Tab and Enter skip them.
    var decoration = DsFieldStyle.labelled(
      context,
      _label,
      InputDecoration(
        helperText: widget.helperText,
        hintText: _meta.hint,
        errorText: widget.errorText,
        suffixIcon: DsFieldActions(
          children: [
            if (!readOnly && !_empty)
              DsFieldButton(
                id: '${_meta.name}-clear',
                tooltip: 'Очистити',
                shortcut: const SingleActivator(
                  LogicalKeyboardKey.f4,
                  shift: true,
                ),
                icon: DsIcons.close,
                onPressed: _clear,
              ),
            DsFieldButton(
              id: '${_meta.name}-fill',
              tooltip: readOnly ? 'Переглянути' : 'Заповнити',
              shortcut: const SingleActivator(LogicalKeyboardKey.f4),
              icon: DsIcons.more,
              onPressed: _tap,
            ),
          ],
        ),
      ),
    ).readOnly(context, when: readOnly);
    // An empty required field is marked before a save asks for it.
    if (_meta.required && empty && !readOnly) {
      decoration = DsFieldStyle.requiredEmpty(context, decoration);
    }
    return Focus(
      focusNode: _focus,
      autofocus: widget.autofocus,
      onKeyEvent: _onKey,
      child: ListenableBuilder(
        listenable: _focus,
        builder: (context, _) => GestureDetector(
          onTap: _tap,
          child: InputDecorator(
            isFocused: _focus.hasFocus,
            isEmpty: empty,
            decoration: decoration,
            child: DsFieldText(text),
          ),
        ),
      ),
    );
  }
}
