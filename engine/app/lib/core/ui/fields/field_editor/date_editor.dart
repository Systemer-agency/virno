part of 'field_editor.dart';

/// The characters a date is typed with (`31.12.2025`, `31/12/25`,
/// `2025-12-31`).
final _dateChars = RegExp(r'[0-9./\-]');

/// The characters a period end accepts ([PeriodPart]): those of a date and
/// those of a short period, namely the letters of a quarter (`1кв2026`) and of
/// a year (`2010р`) and a space ([parsePeriodShorthand]).
final _periodEndChars = RegExp(r'[0-9./\-квКВqQрР ]');

class _DateEditor extends StatefulWidget {
  const _DateEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  State<_DateEditor> createState() => _DateEditorState();
}

class _DateEditorState extends State<_DateEditor> with PausableEditor {
  late final _controller = TextEditingController(
    text: Fmt.date(widget.editor.value?.toString()),
  );
  FocusNode? _ownFocus;
  String? _localError;
  bool _dirty = false;

  FieldEditor get e => widget.editor;

  /// One end of a period field; `null` for a standalone date field.
  PeriodPart? get _part => e.periodPart;

  /// The characters the field accepts.
  RegExp get _chars => _part == null ? _dateChars : _periodEndChars;
  FocusNode get _focus => e.focusNode ?? (_ownFocus ??= FocusNode());

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
    watchPause(_focus);
  }

  @override
  void didUpdateWidget(_DateEditor old) {
    super.didUpdateWidget(old);
    if (!_focus.hasFocus && !paused) {
      final text = Fmt.date(e.value?.toString());
      if (text != _controller.text) _controller.text = text;
    } else if (_part != null && !_dirty && !paused) {
      // A focused period end with nothing typed: the other end has just set the
      // whole period (`03.2026` and Enter, which brings the focus here). The
      // new date is shown selected, so the date typed next replaces it.
      final text = Fmt.date(e.value?.toString());
      if (text != _controller.text) {
        _controller.value = TextEditingValue(
          text: text,
          selection: TextSelection(baseOffset: 0, extentOffset: text.length),
        );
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

  @override
  void onLeave() => _onFocus();

  @override
  bool get holdsTyping => _dirty;

  void _onFocus() {
    if (!_focus.hasFocus) {
      // The keyboard is in a panel for a while, so the field has not been left
      // yet.
      if (paused) return;
      _commit();
      return;
    }
    _selectAutofocused();
  }

  /// Whether the autofocus has selected the date once.
  bool _autoSelected = false;
  final _suggested = _Suggested();

  /// When the form focuses the field itself (`FieldEditor.autofocus`: «Дата» of
  /// a new document after Ins), the date is selected, as with Tab, and the
  /// typed date replaces it. Otherwise the caret stays after the date and the
  /// digits are appended («13.11.20260511»). No typed digit is lost, including
  /// digits typed before the next frame ([_Suggested]).
  void _selectAutofocused() {
    if (_autoSelected || !e.autofocus || widget.readOnly) return;
    _autoSelected = true;
    _suggested.take(
      _controller,
      keeps: () => mounted && _focus.hasFocus && !_dirty,
    );
  }

  /// What completes a short date (`31`, `3112`): the working period, or, for
  /// the end of a period, the start of that period ([PeriodPart.reference]).
  DateTime get _reference =>
      _part?.reference?.call() ?? inputReferenceOf(context);

  /// A date key typed on the screen keyboard ([_TouchDateKeys]) has just
  /// changed the date: it is committed as the key of a keyboard does.
  bool _keyed = false;

  void _onChanged(String text) {
    _dirty = true;
    if (_keyed) {
      _keyed = false;
      _commit();
      return;
    }
    if (text.trim().isEmpty) {
      _setLocalError(null);
      e.onChanged(null, null, commit: false);
      return;
    }
    final iso = Fmt.parseDateInput(text, reference: _reference);
    // Only text that no typing can complete is flagged: `15112` on the way
    // to `151125` is not an error; in an end of a period also
    // `1кв` on the way to `1кв2026`.
    _setLocalError(
      iso == null &&
              !Fmt.isDateInputPrefix(text) &&
              !(_part != null && isPeriodShorthandPrefix(text))
          ? _dateFormat
          : null,
    );
    // A partly typed date is not reported: `22.12.20`, on the way to
    // `22.12.2025`, would mean 22.12.2020, and a form that reacts to it (a
    // locked period makes the document read-only) loses the remaining digits.
    // Short forms are reported on commit.
    if (iso != null && Fmt.isCompleteDateInput(text)) {
      e.onChanged(iso, null, commit: false);
    }
  }

  /// «Формат дати» of the text being typed: under the field, or under the
  /// frame of the period the field is an end of.
  void _setLocalError(String? error) {
    setState(() => _localError = error);
    _part?.onError(error);
  }

  /// A form command key commits a short form being typed (`221225`);
  /// `+`, `-` and `т` change the date ([Fmt.dateKeyInput]).
  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (_dirty && _isFormCommand(event)) _commit();
    // Handles an Enter that the browser delivers to the field just left
    // ([keepEnterKey]).
    if (!widget.readOnly &&
        keepEnterKey(event, focus: _focus, fieldId: e.semanticsIdIn(context))) {
      return KeyEventResult.handled;
    }
    if (!widget.readOnly &&
        (event is KeyDownEvent || event is KeyRepeatEvent) &&
        !_hasModifier()) {
      final next = switch (event.character) {
        final String ch => Fmt.dateKeyInput(
          _controller.text,
          ch,
          today: businessTodayOf(context),
        ),
        null => null,
      };
      if (next == _controller.text) return KeyEventResult.handled;
      if (next != null) {
        _controller.value = TextEditingValue(
          text: next,
          selection: TextSelection.collapsed(offset: next.length),
        );
        _dirty = true;
        _commit();
        return KeyEventResult.handled;
      }
    }
    if (!widget.readOnly) _keepTypedChar(event);
    return KeyEventResult.ignored;
  }

  /// A character whose key arrived here but whose text the browser typed
  /// elsewhere, into the field the Enter has just left ([keepTypedKey]): a date
  /// typed right after Enter in the previous field is kept.
  void _keepTypedChar(KeyEvent event) => keepTypedKey(
    event,
    controller: _controller,
    typing: () => mounted && _focus.hasFocus,
    onText: _onChanged,
    fieldId: e.semanticsIdIn(context),
    accepts: _chars.hasMatch,
  );

  void _commit() {
    if (widget.readOnly || !_dirty) return;
    _dirty = false;
    final text = _controller.text;
    final iso = text.trim().isEmpty
        ? null
        : Fmt.parseDateInput(text, reference: _reference);
    // A short period typed into either end of a period field sets the whole
    // period (`03.2026` is March), both ends at once.
    final part = _part;
    final range = iso == null && part != null
        ? parsePeriodShorthand(text, reference: _reference)
        : null;
    if (part != null && range != null) {
      final shown = Fmt.date(part.start ? range.fromIso : range.toIso);
      _controller.value = TextEditingValue(
        text: shown,
        selection: TextSelection.collapsed(offset: shown.length),
      );
      _setLocalError(null);
      part.onRange(range);
      return;
    }
    if (iso == null && text.trim().isNotEmpty) {
      setState(() {
        _localError = null;
        _controller.text = Fmt.date(e.value?.toString());
      });
      part?.onError(null);
      if (mounted) {
        _rejected(
          context,
          Fmt.dateInputNoSuchDay(text, reference: _reference) ?? _dateFormat,
        );
      }
      return;
    }
    final shown = Fmt.date(iso);
    // The field may keep the focus (Ctrl+S): move the caret to the end.
    _controller.value = TextEditingValue(
      text: shown,
      selection: TextSelection.collapsed(offset: shown.length),
    );
    _setLocalError(null);
    e.onChanged(iso, null, commit: true);
  }

  /// Applies [char] (`т`, `+` or `-`) as its key would ([Fmt.dateKeyInput]),
  /// for the buttons of the touch mode ([_menu]).
  void _apply(String char) {
    if (widget.readOnly) return;
    final next = Fmt.dateKeyInput(
      _controller.text,
      char,
      today: businessTodayOf(context),
    );
    if (next == null || next == _controller.text) return;
    _controller.value = TextEditingValue(
      text: next,
      selection: TextSelection.collapsed(offset: next.length),
    );
    _dirty = true;
    _commit();
  }

  /// The date button in the touch mode: it does what the keys `т`, `+` and `-`
  /// do on a keyboard («Сьогодні», «Наступний день», «Попередній день»), and
  /// has «Календар…» (F4). A finger has no such keys, and the on-screen
  /// keyboard for a date has only digits. The field keeps a single button and
  /// its width.
  Future<void> _menu(BuildContext button) async {
    final box = button.findRenderObject();
    final overlay = Overlay.of(button).context.findRenderObject();
    if (box is! RenderBox || overlay is! RenderBox) return;
    final at = Rect.fromPoints(
      box.localToGlobal(Offset.zero, ancestor: overlay),
      box.localToGlobal(box.size.bottomRight(Offset.zero), ancestor: overlay),
    );
    final text = _controller.text;
    // A day forth or back: from a whole date (`-` before it is a separator).
    final whole = Fmt.isCompleteDateInput(text);
    PopupMenuItem<VoidCallback> item(
      String id,
      String label,
      IconData icon,
      VoidCallback run,
    ) => PopupMenuItem(
      value: run,
      child: Semantics(
        identifier: 'action:$id',
        child: Row(
          spacing: DsSpace.md,
          children: [
            Icon(icon, size: DsSize.iconSm),
            Text(label),
          ],
        ),
      ),
    );
    final run = await showMenu<VoidCallback>(
      context: button,
      position: RelativeRect.fromRect(at, Offset.zero & overlay.size),
      items: [
        item('date-today', 'Сьогодні', DsIcons.calendarDay, () => _apply('т')),
        if (whole) ...[
          item(
            'date-next',
            'Наступний день',
            DsIcons.chevronRight,
            () => _apply('+'),
          ),
          item(
            'date-previous',
            'Попередній день',
            DsIcons.chevronLeft,
            () => _apply('-'),
          ),
        ],
        item(
          'date-calendar',
          'Календар…',
          DsIcons.calendarMonth,
          () => unawaited(_pick()),
        ),
      ],
    );
    if (run != null && mounted) run();
  }

  Future<void> _pick() async {
    final initial = Fmt.parseIso(e.value?.toString()) ?? DateTime.now();
    final picked = await showAppDatePicker(
      context: context,
      initialDate: initial,
      // Closes when the page changes under it (browser «Назад»).
      builder: (_, child) => ClosesWithPage(child: child!),
    );
    if (picked == null || !mounted) return;
    final iso = Fmt.iso(picked);
    _controller.text = Fmt.date(iso);
    e.onChanged(iso, null, commit: true);
  }

  /// The hint of a field that takes no input; the read view has none.
  String? get _readHint =>
      DsReadView.of(context) ? null : widget.editor.meta.hint;

  @override
  Widget build(BuildContext context) {
    // Touch: the on-screen digit keyboard (a date is typed without dots,
    // `311225`); `т` `+` `-` come from the button ([_menu]) or from an
    // on-screen keyboard that has these keys ([_TouchDateKeys]).
    final touch = InputModeScope.of(context) == InputMode.touch;
    final part = _part;
    // F4 opens the calendar, as in BAS; in a period end it opens the period
    // window.
    return CallbackShortcuts(
      bindings: {
        if (!widget.readOnly)
          const SingleActivator(LogicalKeyboardKey.f4): part?.onPick ?? _pick,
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
            if (touch)
              _TouchDateKeys(
                today: () => businessTodayOf(context),
                onKey: () => _keyed = true,
              ),
            FilteringTextInputFormatter.allow(_chars),
            _suggested,
          ],
          // An end of a period: the frame draws the box, the label, the
          // button and the message.
          decoration: part != null
              ? DsFieldStyle.periodEndDecoration(
                  hint: widget.readOnly ? null : dateInputHint,
                )
              : _decoration(
                      context,
                      e,
                      readOnly: widget.readOnly,
                      error: _localError,
                      suffix: widget.readOnly
                          ? null
                          : touch
                          ? Builder(
                              builder: (button) => DsFieldButton(
                                id: e.buttonIdIn(context, 'calendar'),
                                tooltip: 'Вибрати дату',
                                icon: DsIcons.calendarMonth,
                                onPressed: () => unawaited(_menu(button)),
                              ),
                            )
                          // Not a Tab / Enter stop: F4 opens it from the keyboard.
                          : DsFieldButton(
                              id: e.buttonIdIn(context, 'calendar'),
                              tooltip: 'Календар',
                              shortcut: const SingleActivator(
                                LogicalKeyboardKey.f4,
                              ),
                              icon: DsIcons.calendarMonth,
                              onPressed: _pick,
                            ),
                    )
                    .copyWith(
                      // A read-only field shows no input format.
                      hintText: widget.readOnly ? _readHint : dateInputHint,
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

/// What the on-screen keyboard types into a date in the touch mode: its text
/// arrives through the input method, not as the key events that
/// `_DateEditor._onKey` reads.
///
/// * `т`, `+` and `-` (on a keyboard that has them) do what their keys do
///   ([Fmt.dateKeyInput]): today, the next day, the day before. `-` does this
///   only after a whole date; before that it is a separator. [onKey] tells the
///   field to commit the new date;
/// * input that the date field does not accept (a letter, a comma) leaves the
///   value unchanged: the selected date is not replaced by nothing (the first
///   letter from an on-screen keyboard must not erase the date of a new
///   document). A digit replaces the selection as on a keyboard.
class _TouchDateKeys extends TextInputFormatter {
  _TouchDateKeys({required this.today, required this.onKey});

  final DateTime Function() today;
  final VoidCallback onKey;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final typed = _typedOver(oldValue, newValue);
    if (typed == null || typed.isEmpty) return newValue;
    if (typed.runes.length == 1) {
      final next = Fmt.dateKeyInput(oldValue.text, typed, today: today());
      if (next == oldValue.text) return oldValue;
      if (next != null) {
        onKey();
        return TextEditingValue(
          text: next,
          selection: TextSelection.collapsed(offset: next.length),
        );
      }
    }
    return _dateChars.hasMatch(typed) ? newValue : oldValue;
  }
}

/// What an on-screen keyboard types, in the touch mode, into a field that takes
/// only [allowed] characters (a month, a number): text with none of them leaves
/// the value unchanged, so the selected value is not replaced by nothing
/// ([_TouchDateKeys] does this for a date).
class _TouchKeepsValue extends TextInputFormatter {
  _TouchKeepsValue(this.allowed);

  final RegExp allowed;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final typed = _typedOver(oldValue, newValue);
    if (typed == null || typed.isEmpty) return newValue;
    return allowed.hasMatch(typed) ? newValue : oldValue;
  }
}

/// The text typed over the selection of [oldValue] (or at its caret) that gives
/// [newValue]; `null` for any other edit (a deletion before the caret, a
/// replacement elsewhere).
String? _typedOver(TextEditingValue oldValue, TextEditingValue newValue) {
  final old = oldValue.text;
  final sel = oldValue.selection.isValid
      ? oldValue.selection
      : TextSelection.collapsed(offset: old.length);
  final head = old.substring(0, sel.start);
  final tail = old.substring(sel.end);
  final text = newValue.text;
  if (text.length < head.length + tail.length ||
      !text.startsWith(head) ||
      !text.endsWith(tail)) {
    return null;
  }
  return text.substring(head.length, text.length - tail.length);
}
