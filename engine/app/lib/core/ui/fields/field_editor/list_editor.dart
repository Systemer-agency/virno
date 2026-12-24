part of 'field_editor.dart';

/// The characters a list of account codes is typed with: digits and the
/// separators (a comma, a semicolon, spaces).
final _accountListChars = RegExp(r'[0-9,;  ]');

/// The separators of codes in a list.
final _listSeparators = RegExp(r'[,;\s]+');

/// A list of accounts (a [FieldMeta.multiple] field of [FieldKind.account]: the
/// accounts of the non-operating items for exchange differences, the
/// sub-accounts of 94 excluded from the expense elements). The value is a JSON
/// list of codes (`["14", "35"]`), shown on one line as «14, 35».
///
/// Keys:
/// * digits, a comma, a semicolon or a space: the codes are typed as they are;
///   Enter or leaving the field commits them (a repeated code is kept once),
///   and Enter moves on to the next field;
/// * F4 and the «…» button open the chart of accounts: the chosen account is
///   added at the end of the list, and the focus stays in the field;
/// * Shift+F4 clears the list (`null`: the option is not set, so its default
///   applies).
///
/// The server checks every code against the chart when the form is saved.
class _AccountListEditor extends StatefulWidget {
  const _AccountListEditor({required this.editor, required this.readOnly});

  final FieldEditor editor;
  final bool readOnly;

  @override
  State<_AccountListEditor> createState() => _AccountListEditorState();
}

/// The codes in the API value of a list field, which is a list or a single
/// value.
List<String> accountListCodes(Object? value) => switch (value) {
  null => const [],
  final List<Object?> list => [
    for (final v in list)
      if (v != null && v.toString().trim().isNotEmpty) v.toString().trim(),
  ],
  final Object one when one.toString().trim().isEmpty => const [],
  final Object one => [one.toString().trim()],
};

/// The codes typed in a list field, in their order, each once.
List<String> parseAccountList(String text) {
  final out = <String>[];
  for (final code in text.split(_listSeparators)) {
    if (code.isNotEmpty && !out.contains(code)) out.add(code);
  }
  return out;
}

/// The text of a list field: «14, 35».
String accountListText(Object? value) => accountListCodes(value).join(', ');

class _AccountListEditorState extends State<_AccountListEditor>
    with PausableEditor {
  late final TextEditingController _controller = TextEditingController(
    text: accountListText(widget.editor.value),
  );
  FocusNode? _ownFocus;
  bool _dirty = false;
  bool _picking = false;

  FieldEditor get e => widget.editor;
  FocusNode get _focus => e.focusNode ?? (_ownFocus ??= FocusNode());

  @override
  void initState() {
    super.initState();
    _focus.addListener(_onFocus);
    watchPause(_focus);
  }

  @override
  void didUpdateWidget(_AccountListEditor old) {
    super.didUpdateWidget(old);
    if (old.editor.focusNode != e.focusNode) {
      (old.editor.focusNode ?? _ownFocus)?.removeListener(_onFocus);
      _focus.addListener(_onFocus);
      watchPause(_focus);
    }
    if ((!_focus.hasFocus && !paused) || !_dirty) {
      final text = accountListText(e.value);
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
    if (!_focus.hasFocus && _dirty && !_picking && !paused) _commit();
  }

  /// The wire value of [codes]: `null` for none.
  static Object? _wire(List<String> codes) => codes.isEmpty ? null : codes;

  void _onChanged(String text) {
    _dirty = true;
    e.onChanged(_wire(parseAccountList(text)), null, commit: false);
  }

  void _commit() {
    if (widget.readOnly) return;
    _dirty = false;
    final codes = parseAccountList(_controller.text);
    final text = codes.join(', ');
    if (text != _controller.text) {
      _controller.value = TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      );
    }
    e.onChanged(_wire(codes), null, commit: true);
  }

  /// F4: an account from the chart, added at the end of the list.
  Future<void> _pick() async {
    if (widget.readOnly || _picking) return;
    _picking = true;
    try {
      final acc = await pickAccount(context, choice: e.choice?.call());
      if (acc == null || !mounted) return;
      final codes = parseAccountList(_controller.text);
      if (!codes.contains(acc.code)) codes.add(acc.code);
      final text = codes.join(', ');
      _controller.value = TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      );
      _dirty = false;
      e.onChanged(_wire(codes), null, commit: true);
    } finally {
      _picking = false;
      if (mounted) _focus.requestFocus();
    }
  }

  /// Shift+F4 clears the list, so the option is not set.
  void _clear() {
    if (widget.readOnly) return;
    _controller.clear();
    _dirty = false;
    e.onChanged(null, null, commit: true);
  }

  KeyEventResult _onKey(FocusNode node, KeyEvent event) {
    if (widget.readOnly) return KeyEventResult.ignored;
    if (keepEnterKey(event, focus: _focus, fieldId: e.semanticsIdIn(context))) {
      return KeyEventResult.handled;
    }
    keepTypedKey(
      event,
      controller: _controller,
      typing: () => mounted && _focus.hasFocus && !_picking,
      onText: _onChanged,
      fieldId: e.semanticsIdIn(context),
      accepts: _accountListChars.hasMatch,
    );
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final field = Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onKeyEvent: _onKey,
      child: TextField(
        controller: _controller,
        focusNode: _focus,
        autofocus: e.autofocusNow(context),
        readOnly: widget.readOnly,
        keyboardType: TextInputType.number,
        inputFormatters: [FilteringTextInputFormatter.allow(_accountListChars)],
        decoration: _decoration(
          context,
          e,
          readOnly: widget.readOnly,
          suffix: widget.readOnly
              ? null
              // Not a Tab / Enter stop: F4 opens it from the keyboard.
              : DsFieldButton(
                  id: e.buttonIdIn(context, 'add'),
                  tooltip: 'Додати рахунок',
                  shortcut: const SingleActivator(LogicalKeyboardKey.f4),
                  icon: Icons.more_horiz,
                  onPressed: () => unawaited(_pick()),
                ),
        ).readOnly(context, when: widget.readOnly),
        // Enter commits and moves to the next field.
        textInputAction: TextInputAction.next,
        onChanged: _onChanged,
        // Enter commits, then moves on after the answer to the edit
        // ([enterNext]).
        onEditingComplete: () {
          _commit();
          enterNext(context, _focus);
        },
      ),
    );
    if (widget.readOnly) return field;
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.f4): () => unawaited(_pick()),
        const SingleActivator(LogicalKeyboardKey.f4, shift: true): _clear,
      },
      child: field,
    );
  }
}
