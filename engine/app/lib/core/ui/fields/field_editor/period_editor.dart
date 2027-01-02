part of 'field_editor.dart';

/// Month `YYYY-MM`, shown and typed as `ММ.РРРР`; the button opens a
/// month picker.
/// The characters a month is typed with (`12.2025`, `12/2025`,
/// `12 2025`, `2025-12`).
final _periodChars = RegExp(r'[0-9./\- ]');

class _PeriodEditor extends StatefulWidget {
  const _PeriodEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  State<_PeriodEditor> createState() => _PeriodEditorState();
}

class _PeriodEditorState extends State<_PeriodEditor> with PausableEditor {
  late final _controller = TextEditingController(
    text: Fmt.period(widget.editor.value?.toString()),
  );
  FocusNode? _ownFocus;
  String? _localError;
  bool _dirty = false;

  /// The text left in the field is a day and not a month: the field has no
  /// value, and [_localError] says what to type.
  bool _refused = false;

  FieldEditor get e => widget.editor;
  FocusNode get _focus => e.focusNode ?? (_ownFocus ??= FocusNode());

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
    watchPause(_focus);
  }

  @override
  void didUpdateWidget(_PeriodEditor old) {
    super.didUpdateWidget(old);
    if (_refused && e.value != null) {
      // The form gave a month of its own.
      _refused = false;
      _localError = null;
    }
    if (!_focus.hasFocus && !paused && !_refused) {
      final text = Fmt.period(e.value?.toString());
      if (text != _controller.text) _controller.text = text;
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

  @override
  void onLeave() => _onFocus();

  @override
  bool get holdsTyping => _dirty;

  void _onFocus() {
    // [paused]: the keyboard is in a panel for a while.
    if (!_focus.hasFocus && !paused) _commit();
  }

  Period? get _current => Period.tryParse(e.value?.toString());

  /// Completes a short month (`12`): the year of the working period.
  DateTime get _reference => inputReferenceOf(context);

  void _onChanged(String text) {
    _dirty = true;
    _refused = false;
    if (text.trim().isEmpty) {
      setState(() => _localError = null);
      e.onChanged(null, null, commit: false);
      return;
    }
    final wire = Fmt.parsePeriodInput(text, reference: _reference);
    setState(
      () => _localError = wire == null && !Fmt.isPeriodInputPrefix(text)
          ? Fmt.periodInputIsDay(text, reference: _reference) ?? _periodFormat
          : null,
    );
    // As in the date field: `12.20` on the way to `12.2025` would be December
    // 2020, and a bare `1` on the way to `12` would be January. While typing,
    // only a whole month is reported; short forms are reported on commit.
    if (wire != null && Fmt.isCompletePeriodInput(text)) {
      e.onChanged(wire, null, commit: false);
    }
  }

  /// A form command key commits a short form being typed (`12.25`).
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (_dirty && _isFormCommand(event)) _commit();
    // A character whose text the browser typed into the field just left
    // ([keepTypedKey]).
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
        accepts: _periodChars.hasMatch,
      );
    }
    return KeyEventResult.ignored;
  }

  void _commit() {
    if (widget.readOnly || !_dirty) return;
    _dirty = false;
    final text = _controller.text;
    final wire = text.trim().isEmpty
        ? null
        : Fmt.parsePeriodInput(text, reference: _reference);
    final day = Fmt.periodInputIsDay(text, reference: _reference);
    if (day != null) {
      // What is typed stays, with what is wrong with it; the month the field
      // had before is not the one the user means.
      _refused = true;
      setState(() => _localError = day);
      e.onChanged(null, null, commit: true);
      return;
    }
    if (wire == null && text.trim().isNotEmpty) {
      setState(() {
        _localError = null;
        _controller.text = Fmt.period(e.value?.toString());
      });
      if (mounted) _rejected(context, _periodFormat);
      return;
    }
    final shown = Fmt.period(wire);
    // The field may keep the focus (Ctrl+S): move the caret to the end.
    _controller.value = TextEditingValue(
      text: shown,
      selection: TextSelection.collapsed(offset: shown.length),
    );
    setState(() => _localError = null);
    e.onChanged(wire, null, commit: true);
  }

  Future<void> _pick() async {
    final picked = await showMonthPicker(
      context,
      _current ?? Period.ofDate(DateTime.now()),
    );
    if (picked == null || !mounted) return;
    final wire = picked.toString();
    _dirty = false;
    _refused = false;
    setState(() => _localError = null);
    _controller.text = Fmt.period(wire);
    e.onChanged(wire, null, commit: true);
  }

  /// The hint of a field that takes no input; the read view has none.
  String? get _readHint =>
      DsReadView.of(context) ? null : widget.editor.meta.hint;

  @override
  Widget build(BuildContext context) {
    // A finger: the screen keyboard of digits (`122025` is 12.2025).
    final touch = InputModeScope.of(context) == InputMode.touch;
    // F4 opens the calendar, as in BAS.
    return CallbackShortcuts(
      bindings: {
        if (!widget.readOnly)
          const SingleActivator(LogicalKeyboardKey.f4): _pick,
      },
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onKeyEvent: _onKey,
        child: TextField(
          controller: _controller,
          focusNode: _focus,
          autofocus: e.autofocusNow(context),
          readOnly: widget.readOnly,
          keyboardType: touch ? TextInputType.number : null,
          inputFormatters: [
            if (touch) _TouchKeepsValue(_periodChars),
            FilteringTextInputFormatter.allow(_periodChars),
          ],
          decoration:
              _decoration(
                    context,
                    e,
                    readOnly: widget.readOnly,
                    error: _localError,
                    suffix: widget.readOnly
                        ? null
                        // Not a Tab / Enter stop: F4 opens it from the keyboard.
                        : DsFieldButton(
                            id: e.buttonIdIn(context, 'calendar'),
                            tooltip: 'Вибрати місяць',
                            shortcut: const SingleActivator(
                              LogicalKeyboardKey.f4,
                            ),
                            icon: DsIcons.calendarRange,
                            onPressed: _pick,
                          ),
                  )
                  .copyWith(
                    // A read-only field shows no input format.
                    hintText: widget.readOnly ? _readHint : 'ММ.РРРР',
                  )
                  .readOnly(context, when: widget.readOnly),
          textInputAction: TextInputAction.next,
          onChanged: _onChanged,
          // Enter commits, then moves on after the answer to the edit
          // ([enterNext]).
          onEditingComplete: () {
            _commit();
            enterNext(context, _focus);
          },
        ),
      ),
    );
  }
}
