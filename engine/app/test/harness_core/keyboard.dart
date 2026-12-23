// The test keyboard: keys go to the focused widget, and every action settles
// the frame before it returns. The named actions are the keys of the standard,
// so a test reads like the accountant's keystrokes: `keys.insertRow()`,
// `keys.openPicker()`, `keys.save()`.
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:oblik/core/ui/actions/app_commands.dart';
import 'package:oblik/core/ui/typed_ahead.dart'
    show browserTextFieldHasFocus, refKeepsTypedKeys;

/// How every harness action lets the frame settle. By default
/// `pumpAndSettle`; a test with an endless animation on the screen (a busy
/// button's spinner, a running `BusyBar`, `LoadingIndicator`) calls
/// [framesOnly] first: actions then pump a few frames instead.
abstract final class HarnessSettle {
  static Future<void> _pumpAndSettle(WidgetTester t) => t.pumpAndSettle();

  static Future<void> Function(WidgetTester) _settle = _pumpAndSettle;

  /// Lets [tester] settle the way the current test asked.
  static Future<void> run(WidgetTester tester) => _settle(tester);

  /// For the rest of the current test, actions pump a frame, half a
  /// second (route transitions, ink) and one more frame, instead of
  /// waiting for animations that never end.
  static void framesOnly() {
    _settle = (t) async {
      await t.pump();
      await t.pump(const Duration(milliseconds: 500));
      await t.pump();
    };
    addTearDown(() => _settle = _pumpAndSettle);
  }

  /// For the rest of the current test, actions pump only one frame: the test
  /// looks at what the action starts while it is midway (a page transition,
  /// `PageTransitionHarness`) and pumps the time itself.
  static void oneFrame() {
    _settle = (t) => t.pump();
    addTearDown(() => _settle = _pumpAndSettle);
  }

  /// Back to settling every frame (`pumpAndSettle`) after [oneFrame] or
  /// [framesOnly], within the same test.
  static void reset() => _settle = _pumpAndSettle;

  /// For the rest of the current test, on a real build (`integration_test`
  /// against a live `ledgerd`), pumps frames in real time until nothing is
  /// scheduled, for at most [limit], because a blinking cursor or a spinner
  /// never settles. Responses of the server arrive in their own time, so a test
  /// waits for them with a condition (`LiveApp.waitUntil`).
  static void live({Duration limit = const Duration(seconds: 2)}) {
    _settle = (t) async {
      final end = DateTime.now().add(limit);
      var frames = 0;
      do {
        await t.pump(const Duration(milliseconds: 50));
        frames++;
      } while ((frames < 3 || t.binding.hasScheduledFrame) &&
          DateTime.now().isBefore(end));
    };
    addTearDown(() => _settle = _pumpAndSettle);
  }
}

/// Logical keys for the printable characters a test types key by key.
final _keyOfChar = <String, LogicalKeyboardKey>{
  for (var i = 0; i <= 9; i++)
    '$i': LogicalKeyboardKey.findKeyByKeyId(
      LogicalKeyboardKey.digit0.keyId + i,
    )!,
  for (var i = 0; i < 26; i++)
    String.fromCharCode(0x61 + i): LogicalKeyboardKey.findKeyByKeyId(
      LogicalKeyboardKey.keyA.keyId + i,
    )!,
  ' ': LogicalKeyboardKey.space,
  '.': LogicalKeyboardKey.period,
  ',': LogicalKeyboardKey.comma,
  '-': LogicalKeyboardKey.minus,
  '+': LogicalKeyboardKey.add,
  '=': LogicalKeyboardKey.equal,
  '/': LogicalKeyboardKey.slash,
  '*': LogicalKeyboardKey.asterisk,
};

/// The logical key that a keyboard sends with [ch]: the named key of a digit, a
/// Latin letter (either case) or a sign. A Ukrainian letter is sent with the
/// key at its position on ЙЦУКЕН («т» on N, «с» on C), with its own character,
/// as Flutter reports a letter of a non-Latin layout: the logical key is that
/// of the US layout, so that Ctrl+C stays Ctrl+C.
LogicalKeyboardKey keyOfCharacter(String ch) {
  final key =
      _keyOfChar[ch] ??
      _keyOfChar[ch.toLowerCase()] ??
      _keyOfUkrainian[ch.toLowerCase()];
  if (key == null) {
    throw ArgumentError.value(ch, 'ch', 'немає клавіші для символу');
  }
  return key;
}

/// The places of the Ukrainian letters on the keyboard (ЙЦУКЕН) as the
/// logical keys of the US layout.
final _keyOfUkrainian = <String, LogicalKeyboardKey>{
  for (final (letters, keys) in [
    (
      'йцукенгшщзхї',
      [
        LogicalKeyboardKey.keyQ,
        LogicalKeyboardKey.keyW,
        LogicalKeyboardKey.keyE,
        LogicalKeyboardKey.keyR,
        LogicalKeyboardKey.keyT,
        LogicalKeyboardKey.keyY,
        LogicalKeyboardKey.keyU,
        LogicalKeyboardKey.keyI,
        LogicalKeyboardKey.keyO,
        LogicalKeyboardKey.keyP,
        LogicalKeyboardKey.bracketLeft,
        LogicalKeyboardKey.bracketRight,
      ],
    ),
    (
      'фівапролджє',
      [
        LogicalKeyboardKey.keyA,
        LogicalKeyboardKey.keyS,
        LogicalKeyboardKey.keyD,
        LogicalKeyboardKey.keyF,
        LogicalKeyboardKey.keyG,
        LogicalKeyboardKey.keyH,
        LogicalKeyboardKey.keyJ,
        LogicalKeyboardKey.keyK,
        LogicalKeyboardKey.keyL,
        LogicalKeyboardKey.semicolon,
        LogicalKeyboardKey.quote,
      ],
    ),
    (
      'ячсмитьбю',
      [
        LogicalKeyboardKey.keyZ,
        LogicalKeyboardKey.keyX,
        LogicalKeyboardKey.keyC,
        LogicalKeyboardKey.keyV,
        LogicalKeyboardKey.keyB,
        LogicalKeyboardKey.keyN,
        LogicalKeyboardKey.keyM,
        LogicalKeyboardKey.comma,
        LogicalKeyboardKey.period,
      ],
    ),
    ('ґ', [LogicalKeyboardKey.backslash]),
    ('№', [LogicalKeyboardKey.digit3]),
  ])
    for (var i = 0; i < keys.length; i++) letters[i]: keys[i],
};

/// The keyboard: primitives ([press], [ctrl], [shift], [alt], [chord],
/// [typeText], [typeKeys]) and the named keys of the program. Each one
/// settles (`pumpAndSettle`); [down], [up] and [send] do not, for tests of
/// keys that arrive within one frame.
class HarnessKeyboard {
  HarnessKeyboard(this.tester);

  final WidgetTester tester;

  // ---- primitives -----------------------------------------------------

  /// Key down without a frame.
  Future<void> down(LogicalKeyboardKey key, {String? character}) =>
      tester.sendKeyDownEvent(key, character: character);

  /// Key up without a frame.
  Future<void> up(LogicalKeyboardKey key) => tester.sendKeyUpEvent(key);

  /// The repeat of a held key without a frame (between [down] and [up]).
  Future<void> repeat(LogicalKeyboardKey key) => tester.sendKeyRepeatEvent(key);

  /// Down and up without a frame («3⏎» within one frame).
  Future<void> send(LogicalKeyboardKey key) => tester.sendKeyEvent(key);

  /// Presses and releases [key].
  Future<void> press(LogicalKeyboardKey key) async {
    await tester.sendKeyEvent(key);
    await HarnessSettle.run(tester);
  }

  /// Presses [key] with no frame after it, so what the program does on the next
  /// frame has not happened yet (Esc and «назад» of the browser together).
  Future<void> pressBeforeFrame(LogicalKeyboardKey key) =>
      tester.sendKeyEvent(key);

  /// [modifiers] held (in order) while [key] is pressed.
  Future<void> chord(
    List<LogicalKeyboardKey> modifiers,
    LogicalKeyboardKey key,
  ) async {
    for (final m in modifiers) {
      await tester.sendKeyDownEvent(m);
    }
    await tester.sendKeyEvent(key);
    for (final m in modifiers.reversed) {
      await tester.sendKeyUpEvent(m);
    }
    await HarnessSettle.run(tester);
  }

  Future<void> ctrl(LogicalKeyboardKey key) =>
      chord([LogicalKeyboardKey.controlLeft], key);

  /// The primary modifier of `PrimaryActivator`: ⌘ on a Mac
  /// (`debugDefaultTargetPlatformOverride` = macOS), Ctrl elsewhere.
  static LogicalKeyboardKey get primaryModifier => AppCommands.commandKey
      ? LogicalKeyboardKey.metaLeft
      : LogicalKeyboardKey.controlLeft;

  /// [key] with the primary modifier: Ctrl+[key], ⌘[key] on a Mac.
  Future<void> primary(LogicalKeyboardKey key) => chord([primaryModifier], key);

  /// [key] with the primary modifier and Shift.
  Future<void> primaryShift(LogicalKeyboardKey key) =>
      chord([primaryModifier, LogicalKeyboardKey.shiftLeft], key);

  /// Presses the chord [key] as the current platform of the test has it: its
  /// modifiers are held while its trigger is pressed (`AppCommands.save` is ⌘S
  /// on a Mac).
  Future<void> activator(SingleActivator key) => chord([
    if (key.control) LogicalKeyboardKey.controlLeft,
    if (key.alt) LogicalKeyboardKey.altLeft,
    if (key.shift) LogicalKeyboardKey.shiftLeft,
    if (key.meta) LogicalKeyboardKey.metaLeft,
  ], key.trigger);

  Future<void> shift(LogicalKeyboardKey key) =>
      chord([LogicalKeyboardKey.shiftLeft], key);

  Future<void> alt(LogicalKeyboardKey key) =>
      chord([LogicalKeyboardKey.altLeft], key);

  Future<void> ctrlShift(LogicalKeyboardKey key) => chord([
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.shiftLeft,
  ], key);

  Future<void> altShift(LogicalKeyboardKey key) =>
      chord([LogicalKeyboardKey.altLeft, LogicalKeyboardKey.shiftLeft], key);

  /// Alt+Shift and the key at [place] in a Cyrillic layout, as a browser sends
  /// it: the logical key and the character of the letter there ([character],
  /// «Ь» on M), and the physical key of that position.
  Future<void> altShiftByPlace(
    PhysicalKeyboardKey place,
    String character,
  ) async {
    final soft = LogicalKeyboardKey(character.toLowerCase().codeUnitAt(0));
    const web = 'web';
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft, platform: web);
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft, platform: web);
    await tester.sendKeyDownEvent(
      soft,
      platform: web,
      physicalKey: place,
      character: character,
    );
    await tester.sendKeyUpEvent(soft, platform: web, physicalKey: place);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft, platform: web);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft, platform: web);
    await HarnessSettle.run(tester);
  }

  /// Replaces the text of the focused text field, as the platform's input
  /// method does (`tester.testTextInput.enterText`).
  Future<void> typeText(String text) async {
    tester.testTextInput.enterText(text);
    await HarnessSettle.run(tester);
  }

  /// Types [text] into the focused text field as a user does: it replaces the
  /// selection, or is inserted at the caret when nothing is selected, unlike
  /// [typeText], which sets the whole text. A field that opens without its
  /// value selected keeps that value, and the digits are appended to it
  /// («20.03.202605032026»). Without [settle] no frame follows, like a user
  /// typing before the next frame.
  Future<void> typeAtCaret(String text, {bool settle = true}) async {
    // The value that the platform holds is the one it typed last. The test
    // input keeps only what the framework sent it, so after the harness has
    // typed itself (with no frame since), it is the field's value.
    final focused = FocusManager.instance.primaryFocus?.context
        ?.findAncestorStateOfType<EditableTextState>()
        ?.textEditingValue;
    final state = focused == null
        ? tester.testTextInput.editingState
        : {
            'text': focused.text,
            'selectionBase': focused.selection.baseOffset,
            'selectionExtent': focused.selection.extentOffset,
          };
    final old = state?['text'] as String? ?? '';
    final base = state?['selectionBase'] as int? ?? -1;
    final extent = state?['selectionExtent'] as int? ?? -1;
    var start = base < extent ? base : extent;
    var end = base < extent ? extent : base;
    if (start < 0 || end > old.length) start = end = old.length;
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: old.replaceRange(start, end, text),
        selection: TextSelection.collapsed(offset: start + text.length),
      ),
    );
    if (settle) await HarnessSettle.run(tester);
  }

  /// Does what the web engine does to a field that the program has just
  /// focused: it tells the field that the caret is at the end of its text
  /// («Нова база» would give «Моє підприємствоМій ТОВ»). No frame follows.
  void caretToEndByPlatform() {
    final field = FocusManager.instance.primaryFocus?.context
        ?.findAncestorStateOfType<EditableTextState>();
    if (field == null) return;
    final text = field.textEditingValue.text;
    tester.testTextInput.updateEditingValue(
      TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: text.length),
      ),
    );
  }

  /// Types [text] key by key, sending a key event with the character for each
  /// one ([keyOfCharacter]: a Ukrainian letter is sent with the key at its
  /// position on ЙЦУКЕН and its own character). Grids, lists, pickers and
  /// reference fields react to these; a `TextField` takes its text from the
  /// input method ([typeText]). With [settle] `false` all of them are sent
  /// within one frame.
  Future<void> typeKeys(String text, {bool settle = true}) async {
    for (final ch in text.split('')) {
      await sendCharacter(keyOfCharacter(ch), ch);
      if (settle) await tester.pump();
    }
    if (settle) await HarnessSettle.run(tester);
  }

  /// Sends [key] (with [modifiers] held) and then [text] key by key, all within
  /// one frame, like a fast typist right after a key that moves the keyboard
  /// into a field (Ctrl+F and «єсв» immediately, a letter that starts a search,
  /// F4 and the name). Then the frames settle.
  Future<void> keyThenType(
    LogicalKeyboardKey key,
    String text, {
    List<LogicalKeyboardKey> modifiers = const [],
  }) async {
    for (final m in modifiers) {
      await tester.sendKeyDownEvent(m);
    }
    await tester.sendKeyEvent(key);
    for (final m in modifiers.reversed) {
      await tester.sendKeyUpEvent(m);
    }
    await typeKeys(text, settle: false);
    await HarnessSettle.run(tester);
  }

  /// Ctrl+[key] and then [text] within one frame ([keyThenType]).
  Future<void> ctrlThenType(LogicalKeyboardKey key, String text) =>
      keyThenType(key, text, modifiers: [LogicalKeyboardKey.controlLeft]);

  /// Sends [key] with [character] within the current frame (a fast typist: keys
  /// within one frame) and returns whether a widget handled it (`false`: the
  /// text input types it). [typeKeys] picks the key with [keyOfCharacter]; pass
  /// it here to use another one («+» of the numpad).
  Future<bool> sendCharacter(LogicalKeyboardKey key, String character) =>
      tester.sendKeyEvent(key, character: character);

  /// [sendCharacter], then the frame settles.
  Future<bool> pressCharacter(LogicalKeyboardKey key, String character) async {
    final handled = await sendCharacter(key, character);
    await HarnessSettle.run(tester);
    return handled;
  }

  // ---- named keys --------------------------------

  Future<void> enter() => press(LogicalKeyboardKey.enter);

  /// Presses Enter as the browser does. The key comes first (the web engine
  /// listens to the keys on the window, in the capture phase). Then, if the key
  /// left the keyboard focus where it was and an editable text field has it,
  /// the action of the page's text input follows («next», «done»), which is how
  /// a text field moves on. A field that takes Enter as a key (a reference, a
  /// list, a check box) moves on by the key alone; in a text of several lines
  /// Enter is a new line, typed at the caret. A key that the client handled
  /// never reaches the text input, because the engine stops it on the window
  /// (`stopPropagation` of a handled key, `raw_keyboard.dart` of the web
  /// engine), so the input sends no action for it.
  Future<void> enterAsTheBrowser() async {
    await _enterAsTheBrowser(frame: true);
    await HarnessSettle.run(tester);
  }

  /// Presses Enter [count] times as the browser does ([enterAsTheBrowser]),
  /// with no frame between presses, like a fast typist (the keys of
  /// `o.pressRaw` of the driver, nopause.test.js): the frames of the screen
  /// come only after the last one.
  Future<void> entersAsTheBrowserAtOnce(int count) async {
    for (var i = 0; i < count; i++) {
      await _enterAsTheBrowser(frame: false);
    }
    await HarnessSettle.run(tester);
  }

  /// Sends [keys] as the browser does, with no frame between them (a fast
  /// typist, `o.pressRaw` of the driver). `⏎` is Enter ([enterAsTheBrowser]);
  /// for any other character its key ([keyOfCharacter]) goes first and then, if
  /// the client did not handle the key, its text, which the text input of the
  /// page types into the text field with the keyboard focus (at its caret,
  /// [typeAtCaret]). A key that the client handled never reaches that input
  /// (the web engine stops it on the window, and the desktop gives the input
  /// only the keys the client left), and on the web the browser types nothing
  /// while no text input of the page has the DOM focus
  /// (`browserTextFieldHasFocus`, the semantics tree on). The frames come after
  /// the last key.
  Future<void> typeAsTheBrowserAtOnce(String keys) async {
    for (final ch in keys.characters) {
      if (ch == '⏎') {
        await _enterAsTheBrowser(frame: false);
        continue;
      }
      final handled = await sendCharacter(keyOfCharacter(ch), ch);
      if (handled) continue;
      if (refKeepsTypedKeys && !browserTextFieldHasFocus()) continue;
      final focus = FocusManager.instance.primaryFocus;
      final editable = focus?.context
          ?.findAncestorStateOfType<EditableTextState>();
      if (editable == null ||
          !identical(editable.widget.focusNode, focus) ||
          editable.widget.readOnly) {
        continue;
      }
      await typeAtCaret(ch, settle: false);
    }
    await HarnessSettle.run(tester);
  }

  Future<void> _enterAsTheBrowser({required bool frame}) async {
    final before = FocusManager.instance.primaryFocus;
    final handled = await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    if (frame) await tester.pump();
    final now = FocusManager.instance.primaryFocus;
    final editable = now?.context?.findAncestorStateOfType<EditableTextState>();
    if (!handled &&
        identical(now, before) &&
        editable != null &&
        identical(editable.widget.focusNode, now) &&
        !editable.widget.readOnly) {
      final action = editable.widget.textInputAction;
      if (editable.widget.maxLines == 1) {
        await tester.testTextInput.receiveAction(
          action ?? TextInputAction.done,
        );
      } else if (action == null || action == TextInputAction.newline) {
        // A text area: a new line at the caret.
        await typeAtCaret('\n', settle: false);
      }
    }
  }

  Future<void> escape() => press(LogicalKeyboardKey.escape);

  /// Alt+←: the «Назад» of the page.
  Future<void> back() => alt(LogicalKeyboardKey.arrowLeft);
  Future<void> tab() => press(LogicalKeyboardKey.tab);
  Future<void> shiftTab() => shift(LogicalKeyboardKey.tab);
  Future<void> space() => press(LogicalKeyboardKey.space);
  Future<void> backspace() => press(LogicalKeyboardKey.backspace);
  Future<void> arrowUp() => press(LogicalKeyboardKey.arrowUp);
  Future<void> arrowDown() => press(LogicalKeyboardKey.arrowDown);
  Future<void> arrowLeft() => press(LogicalKeyboardKey.arrowLeft);
  Future<void> arrowRight() => press(LogicalKeyboardKey.arrowRight);
  Future<void> home() => press(LogicalKeyboardKey.home);
  Future<void> end() => press(LogicalKeyboardKey.end);
  Future<void> pageUp() => press(LogicalKeyboardKey.pageUp);
  Future<void> pageDown() => press(LogicalKeyboardKey.pageDown);

  /// F2 — open the row / start editing a cell.
  Future<void> edit() => press(LogicalKeyboardKey.f2);

  /// Ins — a new row, a new element; in a picker — create.
  Future<void> insertRow() => press(LogicalKeyboardKey.insert);

  /// Alt+= (⌥= on a Mac, whose keyboard has no Ins) — the same as
  /// [insertRow].
  Future<void> insertRowByPair() => alt(LogicalKeyboardKey.equal);

  /// F9 — copy the row / the current document.
  Future<void> copyRow() => press(LogicalKeyboardKey.f9);

  /// Del — delete the row / mark for deletion.
  Future<void> deleteRow() => press(LogicalKeyboardKey.delete);

  /// F4: open the choices of a field or cell (calendar, month, picker).
  Future<void> openPicker() => press(LogicalKeyboardKey.f4);

  /// Shift+F4 — clear a reference field or a list with «—».
  Future<void> clear() => shift(LogicalKeyboardKey.f4);

  /// Ctrl+Shift+F4 — open the chosen element in its card.
  Future<void> openItem() => ctrlShift(LogicalKeyboardKey.f4);

  /// Alt+↓ — open a list.
  Future<void> openList() => alt(LogicalKeyboardKey.arrowDown);

  /// Ctrl+S (⌘S on a Mac) — save (записати).
  Future<void> save() => primary(LogicalKeyboardKey.keyS);

  /// Ctrl+Enter (⌘↵ on a Mac) — submit a dialog, run a report or a
  /// processor.
  Future<void> submit() => primary(LogicalKeyboardKey.enter);

  /// Ctrl+Enter on a document: post and close («Провести і закрити»; with
  /// «Після проведення лишатися в документі», post and keep the form open).
  Future<void> post() => submit();

  /// Ctrl+Shift+Enter on a document, «Провести»: post it and keep the form open
  /// with its entries (a type that is not posted is saved).
  Future<void> postAndStay() => primaryShift(LogicalKeyboardKey.enter);

  /// Ctrl+P (⌘P on a Mac) — print.
  Future<void> printForm() => primary(LogicalKeyboardKey.keyP);

  /// Alt+B: «Ввести на підставі» on a document form, which opens the menu of
  /// the kinds.
  Future<void> basedOn() => alt(LogicalKeyboardKey.keyB);

  /// Ctrl+C (⌘C on a Mac): the cell under the cursor or the range of a
  /// table as TSV.
  Future<void> copyCells() => primary(LogicalKeyboardKey.keyC);

  /// Ctrl+Ins: the same as [copyCells].
  Future<void> copyCellsIns() => ctrl(LogicalKeyboardKey.insert);

  /// Ctrl+Shift+C: the range with the line of headers.
  Future<void> copyWithHeaders() => primaryShift(LogicalKeyboardKey.keyC);

  /// Ctrl+A (⌘A on a Mac): the whole table.
  Future<void> selectAll() => primary(LogicalKeyboardKey.keyA);

  /// Ctrl+Alt+P (⌥⌘P on a Mac): «Зберегти PDF» for the default form (the web
  /// client).
  Future<void> savePdf() => chord([
    primaryModifier,
    LogicalKeyboardKey.altLeft,
  ], LogicalKeyboardKey.keyP);

  /// Ctrl+K (⌘K on a Mac) — the command palette.
  Future<void> palette() => primary(LogicalKeyboardKey.keyK);

  /// F1: help for the screen.
  Future<void> help() => press(LogicalKeyboardKey.f1);

  /// Shift+F1: «Пояснення розрахунку» for the focused value.
  Future<void> explain() => shift(LogicalKeyboardKey.f1);

  /// Ctrl+Shift+F5 — refresh the data.
  Future<void> refresh() => ctrlShift(LogicalKeyboardKey.f5);

  /// Ctrl+PgDn / Ctrl+PgUp — the next / previous tab.
  Future<void> nextTab() => ctrl(LogicalKeyboardKey.pageDown);
  Future<void> previousTab() => ctrl(LogicalKeyboardKey.pageUp);

  /// Ctrl+↑ / Ctrl+↓ (⌘↑ / ⌘↓ on a Mac) — move the row.
  Future<void> moveRowUp() => primary(LogicalKeyboardKey.arrowUp);
  Future<void> moveRowDown() => primary(LogicalKeyboardKey.arrowDown);

  /// Ctrl+Shift+D: the entries panel of a document.
  Future<void> togglePostings() => ctrlShift(LogicalKeyboardKey.keyD);

  /// Ctrl+F6 — «Сортувати за…» of a grid.
  Future<void> sortMenu() => ctrl(LogicalKeyboardKey.f6);

  /// Alt+F: the first command of a document form; in a list, the extended
  /// search.
  Future<void> firstCommand() => alt(LogicalKeyboardKey.keyF);

  /// Ctrl+H — the history of a catalog item.
  Future<void> history() => ctrl(LogicalKeyboardKey.keyH);

  /// Alt+[digit] — the section of the side menu (Alt+0 is free).
  Future<void> section(int digit) => alt(_keyOfChar['$digit']!);
}
