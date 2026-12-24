part of 'field_editor.dart';

/// The characters a number is typed with: digits, a comma or a point,
/// a minus, spaces (a pasted «100 000,00»), «/» of a common fraction
/// («1/4», `Fmt.normalizeNumberInput`).
final _numberChars = RegExp(r'[0-9.,\-  /]');

/// Text and numeric kinds. A password ([FieldMeta.masked]) hides what is typed;
/// the eye button shows it (for the mouse only: Tab and Enter skip it), and the
/// keyboard offers no suggestions for it.
class _TextEditor extends StatefulWidget {
  const _TextEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  State<_TextEditor> createState() => _TextEditorState();
}

class _TextEditorState extends State<_TextEditor> with PausableEditor {
  late final TextEditingController _controller = TextEditingController(
    text: _display(widget.editor.value),
  );
  FocusNode? _ownFocus;
  String? _localError;
  bool _dirty = false;

  /// A password is shown as typed (the eye button; from the start under
  /// [RevealedPasswords]).
  late bool _revealed = RevealedPasswords.peek(context);

  FieldEditor get e => widget.editor;
  FieldKind get kind => e.meta.kind;
  bool get _password => e.meta.masked;

  /// A code of digits only (РНОКПП, ЄДРПОУ, ІПН, a code by a pattern of
  /// digits): letters are not typed, a paste keeps its digits.
  DigitCode? get _digits => DigitCode.of(e.meta);
  FocusNode get _focus => e.focusNode ?? (_ownFocus ??= FocusNode());

  /// The field text for [v]. A number is typed without thousands separators and
  /// shown with them after the field is left («100 000,00», like the totals of
  /// the same form and as in BAS); a plain number (a year, a code) never has
  /// them.
  String _display(Object? v) {
    if (v == null) return '';
    if (kind.isNumeric) {
      return _focus.hasFocus || e.meta.plain
          ? Fmt.numberForEditing(v)
          : Fmt.byKind(kind, v);
    }
    return v.toString();
  }

  /// On gaining or losing focus, a number switches between the typed and the
  /// grouped form. A selection of the whole text stays whole (Tab and Enter
  /// select the value they land on).
  void _redisplay() {
    if (!kind.isNumeric || _dirty) return;
    final text = _display(e.value);
    final old = _controller.value;
    if (text == old.text) return;
    final all =
        old.selection.start == 0 && old.selection.end == old.text.length;
    _controller.value = TextEditingValue(
      text: text,
      selection: all && old.text.isNotEmpty
          ? TextSelection(baseOffset: 0, extentOffset: text.length)
          : TextSelection.collapsed(offset: text.length),
    );
  }

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
    watchPause(_focus);
  }

  @override
  void didUpdateWidget(_TextEditor old) {
    super.didUpdateWidget(old);
    if (old.editor.focusNode != e.focusNode) {
      (old.editor.focusNode ?? _ownFocus)?.removeListener(_onFocus);
      _focus.addListener(_onFocus);
      watchPause(_focus);
    }
    // Server recalculation may change the value, so refresh the text unless the
    // user is typing in this very field (also from a panel, [paused]). If
    // nothing was typed into it, a value set from elsewhere (a change of a
    // module, a link of the server) shows immediately, even with the focus here
    // or in a panel, and the next key continues from it, not from text the
    // field no longer has.
    final outside = !_dirty && old.editor.value != e.value;
    if ((!_focus.hasFocus && !paused) || outside) {
      final text = _display(e.value);
      if (text != _controller.text && (_focus.hasFocus || paused)) {
        _controller.value = TextEditingValue(
          text: text,
          selection: TextSelection.collapsed(offset: text.length),
        );
      } else if (text != _controller.text) {
        _controller.text = text;
      }
    }
  }

  @override
  void dispose() {
    _focus.removeListener(_onFocus);
    unwatchPause();
    _ownFocus?.dispose();
    _controller.dispose();
    super.dispose();
  }

  /// Whether the autofocus has selected the text once ([_selectSuggested]).
  bool _selected = false;

  @override
  void onLeave() => _onFocus();

  @override
  bool get holdsTyping => _dirty;

  void _onFocus() {
    if (!_focus.hasFocus) {
      // The keyboard is in a panel for a while, so the field has not been left
      // yet.
      if (paused) return;
      // A commit shows the committed number grouped itself.
      if (_dirty) {
        _commit();
      } else {
        _redisplay();
      }
      return;
    }
    _redisplay();
    _selectSuggested();
  }

  /// The first focus of an autofocused field of a dialog selects its text
  /// (`FieldEditor.selectOnAutofocus`), so typing replaces the suggested value
  /// from the moment of focus, even before the next frame ([_Suggested]).
  /// Flutter selects all on focus itself, but the web engine leaves the caret
  /// at the end after an autofocus («Нова база» would give «Моє підприємствоМій
  /// ТОВ»).
  void _selectSuggested() {
    if (_selected || !e.autofocus || !e.selectOnAutofocus) return;
    _selected = true;
    if (widget.readOnly || kind == FieldKind.text) return;
    _suggested.take(
      _controller,
      keeps: () => mounted && _focus.hasFocus && !_dirty,
    );
  }

  final _suggested = _Suggested();

  /// Parses the current text; returns `(ok, value)`.
  (bool, Object?) _parse(String text) {
    if (!kind.isNumeric) return (true, text);
    try {
      final normalized = Fmt.normalizeNumberInput(text, kind);
      if (normalized == null) return (true, null);
      return (
        true,
        kind == FieldKind.int_ ? int.parse(normalized) : normalized,
      );
    } on FormatException catch (err) {
      return (false, err.message);
    }
  }

  void _onChanged(String text) {
    _dirty = true;
    final (ok, value) = _parse(text);
    if (!ok) {
      setState(() => _localError = value as String);
      return;
    }
    if (_localError != null) setState(() => _localError = null);
    e.onChanged(value, null, commit: false);
  }

  void _commit() {
    if (widget.readOnly || !_dirty) return;
    _dirty = false;
    final (ok, value) = _parse(_controller.text);
    if (!ok) {
      // Restore the last valid value instead of keeping garbage.
      setState(() {
        _localError = null;
        _controller.text = _display(e.value);
      });
      return;
    }
    if (kind.isNumeric) {
      final text = _display(value);
      if (text != _controller.text) _controller.text = text;
    }
    e.onChanged(value, null, commit: true);
  }

  /// A code from a catalog (`codeOf`, the timesheet letter code): F4 or
  /// the button opens the catalog picker; the item's code is the value.
  Future<void> _pickCode() async {
    final type = e.meta.codeOf;
    if (type == null || widget.readOnly) return;
    final typed = _controller.text.trim();
    final item = await pickCatalogItem(
      context,
      type: type,
      org: e.org,
      currentCode: typed.isEmpty ? null : typed,
    );
    if (item == null || !mounted) return;
    if (item.code == typed) {
      // Enter on the code the field holds: nothing changes.
      _focus.requestFocus();
      return;
    }
    _controller.value = TextEditingValue(
      text: item.code,
      selection: TextSelection.collapsed(offset: item.code.length),
    );
    _dirty = false;
    if (_localError != null) setState(() => _localError = null);
    e.onChanged(item.code, null, commit: true);
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final field = _field();
    if (e.meta.codeOf == null || widget.readOnly) return field;
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.f4): _pickCode},
      child: field,
    );
  }

  /// The hint inside the field: the one from the metadata or, for an editable
  /// time of day, its format, as a date field shows «ДД.ММ.РРРР».
  String? get _hint {
    final hint = e.meta.hint;
    if (hint != null && hint.isNotEmpty) return hint;
    return e.meta.semantic == FieldSemantic.time && !widget.readOnly
        ? 'ГГ:ХВ'
        : null;
  }

  /// Handles a character whose key arrived here but whose text the browser
  /// typed into the field the Enter has just left, before the engine moved its
  /// input here ([keepTypedKey]): «м. Київ» typed right after Enter in a date
  /// stays «м. Київ», not «. Київ».
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (!widget.readOnly) {
      // Handles an Enter that the browser delivers to the field just left
      // ([keepEnterKey]).
      if (keepEnterKey(
        event,
        focus: _focus,
        fieldId: e.semanticsIdIn(context),
      )) {
        return KeyEventResult.handled;
      }
      keepTypedKey(
        event,
        controller: _controller,
        typing: () => mounted && _focus.hasFocus,
        onText: _onChanged,
        fieldId: e.semanticsIdIn(context),
        accepts: kind.isNumeric
            ? _numberChars.hasMatch
            : switch (_digits) {
                final code? => (ch) => code.accepts(
                  _controller.text,
                  ch,
                  selected: _controller.selection.isValid
                      ? _controller.selection.end - _controller.selection.start
                      : 0,
                ),
                null => null,
              },
      );
    } else if (_typesInto(event)) {
      // A field that cannot be changed here (computed by the server, or on a
      // view-only form) still takes the keyboard for Tab and Enter, but never
      // silently swallows a typed character: it says why it does not change and
      // where it does («Код за КВЕД (основний)» must not take «14.13» and show
      // nothing).
      showSnack(
        context,
        readOnlyReason(e.meta, e.stateHint),
        tone: StatusTone.info,
        replace: true,
      );
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  /// Whether [event] would type a character: a printable key without Ctrl, Alt
  /// or ⌘ (those are commands; the field's own Ctrl+C copies).
  static bool _typesInto(KeyEvent event) {
    if (event is! KeyDownEvent) return false;
    final keyboard = HardwareKeyboard.instance;
    if (keyboard.isControlPressed ||
        keyboard.isAltPressed ||
        keyboard.isMetaPressed) {
      return false;
    }
    final ch = event.character;
    if (ch == null || ch.runes.length != 1 || ch.trim().isEmpty) return false;
    final code = ch.runes.single;
    return code >= 0x20 && code != 0x7f;
  }

  Widget _field() => Focus(
    canRequestFocus: false,
    skipTraversal: true,
    includeSemantics: false,
    onKeyEvent: _onKey,
    child: _textField(),
  );

  Widget _textField() {
    final multiline = kind == FieldKind.text && !_password;
    final pickable = e.meta.codeOf != null && !widget.readOnly;
    final submit = EnterSubmits.maybeOf(context);
    final touch = InputModeScope.of(context) == InputMode.touch;
    return TextField(
      controller: _controller,
      focusNode: _focus,
      autofocus: e.autofocusNow(context),
      readOnly: widget.readOnly,
      minLines: multiline ? 2 : 1,
      maxLines: multiline ? 4 : 1,
      textAlign: kind.isNumeric ? TextAlign.right : TextAlign.start,
      // The screen keyboard of a number: digits and the decimal separator
      // (a comma and a point are both taken); a whole number
      // has no separator.
      keyboardType: kind.isNumeric
          ? TextInputType.numberWithOptions(
              decimal: kind != FieldKind.int_,
              signed: true,
            )
          : _digits != null
          ? TextInputType.number
          : (_password ? TextInputType.visiblePassword : null),
      obscureText: _password && !_revealed,
      enableSuggestions: !_password,
      autocorrect: !_password,
      autofillHints: _password ? const [] : null,
      inputFormatters: kind.isNumeric
          ? [
              if (touch) _TouchKeepsValue(_numberChars),
              FilteringTextInputFormatter.allow(_numberChars),
              _suggested,
            ]
          : [?_digits?.formatter, _suggested],
      decoration: _decoration(
        context,
        e,
        readOnly: widget.readOnly,
        error: _localError,
        suffix: pickable
            // Not a Tab / Enter stop: F4 opens it from the keyboard.
            ? DsFieldButton(
                id: e.buttonIdIn(context, 'pick'),
                tooltip: 'Вибрати',
                shortcut: const SingleActivator(LogicalKeyboardKey.f4),
                icon: Icons.more_horiz,
                onPressed: () => unawaited(_pickCode()),
              )
            : _password
            // Not a Tab / Enter stop either.
            ? DsFieldButton(
                id: e.buttonIdIn(context, 'reveal'),
                tooltip: _revealed ? 'Сховати пароль' : 'Показати пароль',
                icon: _revealed
                    ? Icons.visibility_off_outlined
                    : Icons.visibility_outlined,
                onPressed: () => setState(() => _revealed = !_revealed),
              )
            : null,
      ).copyWith(hintText: _hint).readOnly(context, when: widget.readOnly),
      // Enter commits and moves to the next field, after the answer to the edit
      // ([enterNext]); in a dialog of one field it confirms the dialog
      // ([EnterSubmits]).
      textInputAction: multiline
          ? null
          : (submit != null ? TextInputAction.done : TextInputAction.next),
      onChanged: _onChanged,
      // With [submit] the focus stays in the field, so a rejected name leaves
      // it there.
      onEditingComplete: multiline
          ? null
          : submit != null
          ? () {}
          : () {
              _commit();
              enterNext(context, _focus);
            },
      onSubmitted: multiline
          ? null
          : (_) {
              _commit();
              submit?.call();
            },
    );
  }
}
