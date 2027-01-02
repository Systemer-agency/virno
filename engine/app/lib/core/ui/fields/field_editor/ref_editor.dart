part of 'field_editor.dart';

/// Reference (catalog, document) and account fields.
///
/// The field is a text field; while not searching, it shows the representation
/// of the value. Typing, pasting, Alt+↓, Enter or Space on an empty field, or a
/// click opens the list under the field ([RefSuggestList]): up to
/// [RefSuggestList.maxRows] matches from the same server search and choice
/// conditions as the picker, «Створити „текст“» (Ins) if the catalog allows
/// creating items, and «Відкрити список» (F4). While the list is open, the
/// field holds the typed text as a real text field: the caret, ← →, Home / End,
/// the selection, paste and input methods work, and no typed character is lost
/// while the list loads.
///
/// ↑ ↓ move the cursor of the list, Enter takes the row under it (an Enter
/// typed before the list arrived waits for it and takes only a real match), Tab
/// takes the match and moves on, and Esc closes the list and keeps the value.
/// After a choice (from the list, the picker or a newly created card) the focus
/// goes to the next field.
///
/// F4 and «…» open the full picker with the typed text. Shift+F4, Delete or
/// Backspace clear the field. Enter on a filled field, or on an empty one that
/// is not required, moves on. Ctrl+Shift+F4 or the «Відкрити» button opens the
/// chosen catalog item in its card, and a rename made there shows in the field.
/// A chosen document opens in its form (in a read-only field also by F4).
///
/// A catalog item code (`codeOf`: «Країна реєстрації» is `IE`) uses the same
/// field: the list and the picker search the catalog, the code of the chosen
/// item is the value, and the field shows it; there is nothing to create or
/// open.
class _RefEditor extends ConsumerStatefulWidget {
  const _RefEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  ConsumerState<_RefEditor> createState() => _RefEditorState();
}

class _RefEditorState extends ConsumerState<_RefEditor> with PausableEditor {
  FocusNode? _ownFocus;
  bool _picking = false;

  FieldEditor get e => widget.editor;
  FocusNode get _focus => e.focusNode ?? (_ownFocus ??= FocusNode());

  /// The text of the field: the representation of the value or, while the
  /// list is open, the typed text.
  late final _controller = TextEditingController(text: _text);

  /// The list under the field (one logic with a reference cell).
  late final _suggest = RefSuggestController(
    text: _controller,
    onChoose: _chooseRow,
    onCreate: (name) => unawaited(_createNew(name)),
    onOpenPicker: (query) => unawaited(_open(query)),
    onClosed: () {
      if (mounted) _showValue();
    },
    // Enter in a list opened without typing moves on to the next field; the
    // empty value stays.
    onPass: () {
      if (mounted) enterNext(context, _focus);
    },
  );

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocusChange);
    // The keyboard is in a panel for a while: the search being typed and its
    // list stay (`core/ui/editor_pause.dart`).
    watchPause(_focus);
  }

  @override
  void onLeave() => _onFocusChange();

  /// A search typed into the field: its text is not the representation of
  /// the value (the list open for it, or kept while the keyboard is in a
  /// panel).
  @override
  bool get holdsTyping =>
      (_focus.hasFocus || paused || _listOpen) && _controller.text != _text;

  @override
  void didUpdateWidget(_RefEditor old) {
    super.didUpdateWidget(old);
    if (old.editor.focusNode != e.focusNode) {
      (old.editor.focusNode ?? _ownFocus)?.removeListener(_onFocusChange);
      _focus.addListener(_onFocusChange);
      watchPause(_focus);
    }
    // A new value (chosen, recalculated, renamed in its card) shows unless
    // the user is typing a search in this very field.
    if (!_listOpen && !paused && _controller.text != _text) _showValue();
  }

  @override
  void dispose() {
    (e.focusNode ?? _ownFocus)?.removeListener(_onFocusChange);
    unwatchPause();
    _ownFocus?.dispose();
    _suggest.dispose();
    _controller.dispose();
    super.dispose();
  }

  bool get _listOpen => _suggest.isOpen;

  /// The catalog whose item code is the value (`codeOf`); `null` for a
  /// reference or an account.
  String? get _codeOf => e.meta.codeOf;

  /// Shows the value again, fully selected while the field has the focus, so
  /// the next typed letter starts a new search.
  void _showValue() {
    final text = _text;
    _controller.value = TextEditingValue(
      text: text,
      selection: _focus.hasFocus
          ? TextSelection(baseOffset: 0, extentOffset: text.length)
          : TextSelection.collapsed(offset: text.length),
    );
  }

  /// The focus left the field (a click elsewhere, Tab): the list closes and the
  /// field shows its value.
  void _onFocusChange() {
    if (!_focus.hasFocus && _listOpen && !_picking && !paused) _suggest.close();
  }

  /// Opens the list under the field for [query]. A filled field opens it on its
  /// value, which is under the cursor if it is among the rows: the same list as
  /// for an empty field and for a table cell (`TableSectionGrid`).
  void _openList(String query) {
    if (widget.readOnly || _picking) return;
    _suggest.open(
      context,
      (meta: e.meta, org: e.org, choice: e.choice, dataIn: e.dataIn),
      query,
      current: e.value,
    );
  }

  /// The text of the field changed (typed, pasted, an input method) while
  /// the list is closed: it opens for the new text (an open list follows
  /// the text by itself).
  void _onTextChanged(String text) {
    if (!widget.readOnly && !_listOpen) _openList(text);
  }

  /// Takes a row of the list: the value goes into the field and the focus moves
  /// on, in a header field as in a table cell.
  void _chooseRow(RefSuggestion row, {required bool advance}) {
    if (!isSameChoice(row.id, e.value)) {
      // A code has no separate representation, so the code itself is shown.
      e.onChanged(row.id, _codeOf == null ? row.display : null, commit: true);
    }
    if (advance) {
      _focus.requestFocus();
      enterNext(context, _focus);
    }
  }

  /// Returns to the field from a picker or a card: the focus comes back and, if
  /// [chosen], moves on to the next field. The route of the dialog is still
  /// closing at this point, and the navigator gives the focus back to the field
  /// it was on, so the move waits for that.
  void _backFrom({required bool chosen}) {
    _focus.requestFocus();
    if (!chosen) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (!mounted) return;
        _focus.requestFocus();
        enterNext(context, _focus);
        _stayInPlace();
      })
      ..scheduleFrame();
  }

  /// Moving on from the last field of a page or a dialog must not leave it:
  /// outside is the shell (or nothing, if the closing picker held the next
  /// stop), and the keys of the page would be lost. In that case the focus
  /// stays in the field.
  void _stayInPlace() {
    final place = _focus.enclosingScope;
    if (place == null) return;
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        if (!mounted) return;
        final now = FocusManager.instance.primaryFocus;
        final inside =
            now != null &&
            now.context != null &&
            (identical(now, place) || now.ancestors.contains(place));
        if (!inside || identical(now, place)) _focus.requestFocus();
      })
      ..scheduleFrame();
  }

  /// «Створити „текст“» (Ins) opens the quick card of a new item with the typed
  /// text as its name. What is saved there goes into the field, and the focus
  /// moves on. Esc in the card returns to the field.
  Future<void> _createNew(String name) async {
    if (_picking) return;
    _picking = true;
    var chosen = false;
    try {
      final saved = await _suggest.createItem(context, name);
      if (saved != null && mounted) {
        e.onChanged(saved.id, saved.display, commit: true);
        chosen = true;
      }
    } finally {
      _picking = false;
      if (mounted) _backFrom(chosen: chosen);
    }
  }

  /// The value as its catalog presents it («31.09 Виробництво інших меблів»;
  /// [refPresentationProvider]), once it is read; `null` means the server's
  /// representation is shown ([FieldEditor.repr], the name).
  String? _presented;

  /// The value [_presented] is of.
  ({String type, String id})? _presentedFor;

  /// The key of [refPresentationProvider] for the value of a reference to
  /// a catalog, `null` for an empty field, a document or an account.
  ({String type, String id})? get _presentationKey {
    final type = e.meta.refType;
    final id = e.value?.toString() ?? '';
    if (e.meta.kind != FieldKind.ref ||
        type == null ||
        id.isEmpty ||
        e.meta.refKind == FieldMeta.documentRefKind ||
        type == FieldMeta.anyDocumentRef) {
      return null;
    }
    return (type: type, id: id);
  }

  String get _text {
    if (e.value == null || e.value.toString().isEmpty) return '';
    final presented = _presented;
    if (presented != null &&
        presented.isNotEmpty &&
        _presentedFor == _presentationKey) {
      return presented;
    }
    final repr = e.repr;
    if (repr != null && repr.isNotEmpty) {
      return e.meta.kind == FieldKind.account && repr != e.value.toString()
          ? '${e.value} $repr'
          : repr;
    }
    return e.value.toString();
  }

  Future<void> _open([String initialSearch = '']) async {
    if (widget.readOnly || _picking) return;
    _picking = true;
    // The full picker replaces the list under the field; a value chosen in
    // it moves the focus on, as in a table cell.
    if (_listOpen) _suggest.close();
    var chosen = false;
    try {
      // The form's values of this very moment.
      final request = e.choice?.call();
      // Opened without typing, the picker starts on the value the field holds;
      // Enter on it changes nothing.
      final current = initialSearch.isEmpty && _text.isNotEmpty
          ? e.value?.toString()
          : null;
      if (_codeOf case final type?) {
        final typed = e.value?.toString() ?? '';
        final item = await pickCatalogItem(
          context,
          type: type,
          org: e.org,
          initialSearch: initialSearch,
          currentCode: initialSearch.isEmpty && typed.isNotEmpty ? typed : null,
        );
        chosen = item != null;
        if (item != null && mounted && item.code != typed) {
          e.onChanged(item.code, null, commit: true);
        }
      } else if (e.meta.kind == FieldKind.account) {
        final acc = await pickAccount(
          context,
          initialSearch: initialSearch,
          choice: request,
          current: current,
        );
        // The form may be gone (the page changed under the dialog).
        chosen = acc != null;
        if (acc != null && mounted && !isSameChoice(acc.code, e.value)) {
          e.onChanged(acc.code, acc.name, commit: true);
        }
      } else {
        final type = e.meta.refType;
        if (type == null) return;
        final choice = await pickReference(
          context,
          refType: type,
          refKind: e.meta.refKind,
          org: e.org,
          initialSearch: initialSearch,
          choice: request,
          dataIn: e.dataIn,
          current: current,
          // F2 of the list: the card only when the form lets open it
          openRefused: RefAccessScope.peek(context).openRefusal(type),
          withGroups: e.meta.choosesGroups,
          subtype: e.meta.subtype,
        );
        chosen = choice != null;
        if (choice != null && mounted && !isSameChoice(choice.id, e.value)) {
          e.onChanged(choice.id, choice.display, commit: true);
        }
      }
    } finally {
      _picking = false;
      if (mounted) _backFrom(chosen: chosen);
    }
  }

  void _clear() {
    if (widget.readOnly) return;
    e.onChanged(null, null, commit: true);
  }

  /// The card opener if the chosen value is a catalog item that can be opened:
  /// a `ref` field to a catalog type (not a document, and not a subconto whose
  /// type the account decides).
  CatalogCardOpener? _cardOpener() {
    final type = e.meta.refType;
    if (e.meta.kind != FieldKind.ref ||
        type == null ||
        e.meta.refKind == FieldMeta.documentRefKind ||
        _text.isEmpty) {
      return null;
    }
    final types = ref.read(catalogTypesProvider).value ?? const [];
    if (!types.any((t) => t.code == type)) return null;
    return ref.read(catalogCardOpenerProvider);
  }

  /// The form opener when the chosen value is a document (a field that
  /// references a document: «Документ першої події» of a tax invoice).
  DocumentOpener? _documentOpener() {
    final value = e.value?.toString() ?? '';
    if (!e.meta.isDocumentRef || value.isEmpty || _text.isEmpty) return null;
    return ref.read(documentOpenerProvider);
  }

  /// Whether Ctrl+Shift+F4 (and «Відкрити») opens the chosen value: an item
  /// in its card or a document in its form.
  bool get _canOpen => _cardOpener() != null || _documentOpener() != null;

  /// Why the chosen value does not open (the user may not view objects of its
  /// kind: `refAccess` of the form, [RefAccessScope]); `null` if it opens.
  /// «Відкрити» stays in place, disabled with the reason, and its keys report
  /// it (the value is shown and chosen).
  String? _openRefused(RefAccess access) =>
      _canOpen ? access.openRefusal(e.meta.refType) : null;

  /// Ctrl+Shift+F4: opens the card of the chosen item over the form
  /// ([openChosen], as in a cell of a table part). What is saved there (a new
  /// name) comes back into the field. A chosen document opens in its form, also
  /// from a read-only field.
  Future<void> _openItem() async {
    if (_picking || !_canOpen) return;
    _picking = true;
    try {
      final saved = await openChosen(
        context,
        e.meta,
        e.value.toString(),
        org: e.org,
      );
      if (saved != null &&
          mounted &&
          !widget.readOnly &&
          saved.id == e.value.toString()) {
        final shown = chosenPresentation(context, e.meta.refType!, saved);
        if (shown != _text) {
          // A new name or code: the presentation is read again.
          final key = _presentationKey;
          if (key != null) ref.invalidate(refPresentationProvider(key));
          e.onChanged(saved.id, shown, commit: true);
        }
      }
    } finally {
      _picking = false;
      if (mounted) _focus.requestFocus();
    }
  }

  /// A letter whose key arrived without its text ([keepTypedKey]) is typed
  /// here, and the list searches for it.
  void _keepTypedChar(KeyEvent event) {
    if (widget.readOnly) return;
    keepTypedKey(
      event,
      controller: _controller,
      typing: () => mounted && _focus.hasFocus && !_picking,
      onText: _onTextChanged,
      fieldId: e.semanticsIdIn(context),
    );
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    _keepTypedChar(event);
    if (!widget.readOnly && _listOpen) {
      // The open list takes its keys first.
      final result = _suggest.handleKey(event);
      if (result != null) return result;
      return KeyEventResult.ignored;
    }
    if (event is! KeyDownEvent) return KeyEventResult.ignored;
    final hw = HardwareKeyboard.instance;
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.f4 &&
        hw.isControlPressed &&
        hw.isShiftPressed &&
        !hw.isAltPressed &&
        !hw.isMetaPressed) {
      if (!_canOpen) return KeyEventResult.ignored;
      unawaited(_openItem());
      return KeyEventResult.handled;
    }
    // Alt+↓ opens the list.
    if (key == LogicalKeyboardKey.arrowDown &&
        hw.isAltPressed &&
        !hw.isControlPressed &&
        !hw.isMetaPressed &&
        !widget.readOnly) {
      _openList('');
      return KeyEventResult.handled;
    }
    // Ctrl/Alt combinations (Ctrl+Enter, Ctrl+S, Ctrl+V…) belong to the
    // form and the text field.
    if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) {
      return KeyEventResult.ignored;
    }
    final enter =
        key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter;
    if (widget.readOnly) {
      // Nothing to choose: Enter moves on as in every other field, and F4 opens
      // the chosen item for viewing (as Ctrl+Shift+F4 does).
      if (enter) {
        enterNext(context, node);
        return KeyEventResult.handled;
      }
      if (key == LogicalKeyboardKey.f4 && !hw.isShiftPressed && _canOpen) {
        unawaited(_openItem());
        return KeyEventResult.handled;
      }
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.f4) {
      if (hw.isShiftPressed) {
        _clear();
      } else {
        unawaited(_open());
      }
      return KeyEventResult.handled;
    }
    // Enter on a filled field moves to the next field, as in every other field,
    // and so does Enter on an empty field that may stay empty: «Склад» of a
    // sale of services is passed with the first Enter, as in BAS (otherwise it
    // would open «Нічого не знайдено / Створити» and need a second Enter). An
    // empty required field opens the list.
    if (enter && (_text.isNotEmpty || !e.meta.required)) {
      enterNext(context, _focus);
      return KeyEventResult.handled;
    }
    if (enter || key == LogicalKeyboardKey.space) {
      _openList('');
      return KeyEventResult.handled;
    }
    // Del and Backspace delete the chosen value in one step, because it is one
    // unit, not letters. An empty field has nothing to delete, so Del passes on
    // to the field's container, as from a text field with nothing after the
    // caret: a row of `DsFieldRows` asks to delete itself, while from a field
    // of a form or a filter it reaches nothing (`ActionHost` does not act on
    // Del from a field).
    if (key == LogicalKeyboardKey.delete && _text.isEmpty) {
      return KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.delete ||
        key == LogicalKeyboardKey.backspace) {
      _clear();
      return KeyEventResult.handled;
    }
    // A typed letter starts a new search: it replaces the whole value
    // (the text field types it, an input method too).
    final ch = event.character;
    if (ch != null && ch.runes.length == 1 && ch.runes.single >= 0x20) {
      _controller.selection = TextSelection(
        baseOffset: 0,
        extentOffset: _controller.text.length,
      );
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    // A catalog shown with its code («{code} {name}»): the field shows the
    // value so, also when the server's representation is only the name
    // (an opened document, a value the server put in).
    final key = _presentationKey;
    final presented = key == null
        ? null
        : ref.watch(refPresentationProvider(key)).value;
    if (presented != _presented || key != _presentedFor) {
      _presented = presented;
      _presentedFor = key;
      if (!_listOpen && _controller.text != _text) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted && !_listOpen && _controller.text != _text) {
            _showValue();
          }
        });
      }
    }
    final hasValue = _text.isNotEmpty;
    // The «Відкрити» button appears once the catalog types are known.
    ref.watch(catalogTypesProvider);
    ref.watch(catalogCardOpenerProvider);
    ref.watch(documentOpenerProvider);
    final canOpen = _canOpen;
    final refused = _openRefused(RefAccessScope.of(context));
    // The buttons are for the mouse; F4 / Shift+F4 / Ctrl+Shift+F4 do the
    // same from the keyboard, so Tab and Enter skip them.
    final open = DsFieldButton(
      id: e.buttonIdIn(context, 'open'),
      tooltip: refused ?? 'Відкрити',
      shortcut: refused != null
          ? null
          : const SingleActivator(
              LogicalKeyboardKey.f4,
              control: true,
              shift: true,
            ),
      icon: DsIcons.open,
      onPressed: refused != null ? null : () => unawaited(_openItem()),
    );
    if (widget.readOnly) {
      // In the read view a reference reads as a link: it is underlined, a press
      // opens the item and «Відкрити» stands right after the name.
      final inline = DsReadView.of(context) && hasValue && canOpen;
      final link = inline && refused == null;
      return Focus(
        focusNode: _focus,
        autofocus: e.autofocusNow(context),
        onKeyEvent: _onKey,
        child: ListenableBuilder(
          listenable: _focus,
          builder: (context, _) => GestureDetector(
            onTap: link
                ? () {
                    _focus.requestFocus();
                    unawaited(_openItem());
                  }
                : _focus.requestFocus,
            child: _decorated(
              focused: _focus.hasFocus,
              empty: !hasValue,
              decoration: _decoration(
                context,
                e,
                readOnly: true,
                suffix: canOpen && !inline
                    ? DsFieldActions(children: [open])
                    : null,
              ).readOnly(context),
              child: inline
                  ? Row(
                      children: [
                        Flexible(child: DsFieldText(_text, link: link)),
                        const SizedBox(width: DsSpace.xs),
                        // The button is taller than the line of the value and
                        // takes no more height than it.
                        SizedBox(
                          width: DsSize.fieldButton,
                          height: DsLineHeight.body,
                          child: OverflowBox(
                            maxHeight: DsSize.fieldButton,
                            child: open,
                          ),
                        ),
                      ],
                    )
                  : DsFieldText(hasValue ? _text : ''),
            ),
          ),
        ),
      );
    }
    return _suggest.anchor(
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        onKeyEvent: _onKey,
        child: TextField(
          controller: _controller,
          focusNode: _focus,
          autofocus: e.autofocusNow(context),
          groupId: _suggest.tapGroup,
          selectAllOnFocus: true,
          autocorrect: false,
          enableSuggestions: false,
          textInputAction: TextInputAction.next,
          // The field handles Enter itself ([_onKey]), so the input action does
          // nothing more.
          onEditingComplete: () {},
          decoration: _decoration(
            context,
            e,
            readOnly: false,
            suffix: DsFieldActions(
              children: [
                if (canOpen) open,
                if (hasValue)
                  DsFieldButton(
                    id: e.buttonIdIn(context, 'clear'),
                    tooltip: 'Очистити',
                    shortcut: const SingleActivator(
                      LogicalKeyboardKey.f4,
                      shift: true,
                    ),
                    icon: DsIcons.close,
                    onPressed: _clear,
                  ),
                DsFieldButton(
                  id: e.buttonIdIn(context, 'pick'),
                  tooltip: 'Вибрати',
                  shortcut: const SingleActivator(LogicalKeyboardKey.f4),
                  icon: DsIcons.more,
                  onPressed: () => unawaited(_open()),
                ),
              ],
            ),
          ),
          onTap: () {
            if (!_listOpen) _openList('');
          },
          onChanged: _onTextChanged,
        ),
      ),
    );
  }
}
