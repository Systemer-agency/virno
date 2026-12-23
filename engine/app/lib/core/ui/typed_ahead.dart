// Keeps what is typed before its field exists, so no typed digit is lost.
//
// A form opens with a request to the server (`doc.new`, `catalog.get`, the
// names of the references of a prepared body), and until the response arrives
// the page has no field. Without this, a date typed right after Ins goes into
// the journal under the form and is lost, and an Enter typed there opens a
// journal row instead. [TypedWhileLoading] keeps what is typed for the opening
// page and gives it to the page once it is there, in the order typed: the text
// into the field the page focuses itself, Enter and Tab as keys.
//
// The keys come through one door ([_Door], an early handler of the focus
// manager, before any widget):
// * keys typed right after a key that may open a page (Ins, Enter, F9, F2 in a
//   list) are held for a few frames: the new page's spinner takes them,
//   otherwise they go on to where they were going, a frame or two later;
// * keys typed while a page of the shell loads and nothing else holds the
//   keyboard belong to that page: none reaches the page under it.
// Another keyboard receiver keeps its own keys: the panel of a module, the
// picker, the command palette, a dialog.
//
// The other receivers of the same kind are the picker opened by a letter
// (`PickerTypeAhead`, the letters go into its search), the panel of a module
// (`ShellDockArea`, the characters after its key go into its field) and a text
// field that a key takes the keyboard into ([TypedIntoField]: Ctrl+F into a
// search, a letter that starts the search of a list). They share what counts as
// a typed character ([typedCharacter]) and how typed text goes into a field
// ([giveTyped]).
library;

import 'dart:async';

import 'package:flutter/foundation.dart' show kIsWeb, visibleForTesting;
import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import 'actions/app_commands.dart';
import 'app_dialog/app_dialog.dart' show DialogHost;
import 'ds/ds.dart' show StatusTone, showSnack;
import 'editor_pause.dart';
import 'page_transition/page_transition.dart' show MenuPage;
import 'pickers/pickers.dart' show PickerTypeAhead;
import 'semantics_focus_keeper.dart';

/// Whether a field types a character whose key came without its text
/// (`keepTypedKey`: a reference field, a text, number, date or month field, a
/// cell editor; [TypedIntoField]): true on the web. A test of the web behaviour
/// turns it on.
@visibleForTesting
bool refKeepsTypedKeys = kIsWeb;

/// Whether a text field of the page has the DOM focus, so the browser types the
/// text of a key ([SemanticsFocusKeeper.textFieldHasFocus]). A test of the web
/// behaviour sets what the browser would report.
@visibleForTesting
bool Function() browserTextFieldHasFocus = () =>
    SemanticsFocusKeeper.textFieldHasFocus;

/// The field whose text input has the DOM focus
/// ([SemanticsFocusKeeper.focusedFieldId]): `field:<name>` or the address of a
/// cell; `null` if unknown. A test of the web behaviour sets what the browser
/// would report.
@visibleForTesting
String? Function() browserFocusedFieldId = () =>
    SemanticsFocusKeeper.focusedFieldId;

/// The printable character a key press types, or `null`: a key with Ctrl, Alt
/// or Meta, a key with no character (an arrow, F4) and the control characters
/// some platforms give Esc, Enter or Tab are not typing.
String? typedCharacter(KeyEvent event) {
  if (event is! KeyDownEvent && event is! KeyRepeatEvent) return null;
  final hw = HardwareKeyboard.instance;
  if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) return null;
  final ch = event.character;
  if (ch == null || ch.runes.length != 1) return null;
  final code = ch.runes.single;
  if (code < 0x20 || code == 0x7f || (code >= 0x80 && code <= 0x9f)) {
    return null;
  }
  return ch;
}

/// Types [typed] into [field] as the keyboard would now: in place of its
/// selection, or at its caret (the end if it has none). The text goes through
/// the field's own input formatters and `onChanged`, as a change made by the
/// user.
void giveTyped(EditableTextState field, String typed) {
  if (typed.isEmpty || !field.mounted) return;
  final value = field.textEditingValue;
  final selection = value.selection.isValid
      ? value.selection
      : TextSelection.collapsed(offset: value.text.length);
  field.userUpdateTextEditingValue(
    TextEditingValue(
      text: value.text.replaceRange(selection.start, selection.end, typed),
      selection: TextSelection.collapsed(
        offset: selection.start + typed.length,
      ),
    ),
    SelectionChangedCause.keyboard,
  );
}

/// Types a character whose key reached a text field but whose text never did.
/// On the web the text comes from the page's own text input, which the browser
/// focuses a moment after Flutter focuses the field; with the semantics tree on
/// (a screen reader), only after the engine has moved the input. A key typed in
/// between is lost: «мак» instead of «Смак» in a reference field, «Свчук»
/// instead of «Савчук» in a reference cell typed fast.
///
/// When no text field of the page has the DOM focus at the key (semantics tree
/// on: the cell node still has it, and the engine focuses the `input` of the
/// editor a frame later), the browser types nothing for it, so the character is
/// typed here immediately ([browserTextFieldHasFocus]). Waiting for the next
/// task would lose it: a busy page runs that task after the next keys have
/// arrived with their text, and «62.01» becomes «6.01». The same applies when
/// the text field with the DOM focus belongs to another field ([fieldId] is the
/// identifier of this one, `field:<name>`). After Enter the framework focuses
/// the next field immediately, the engine moves the DOM focus to its input only
/// with the semantics update of a later frame, and until then the browser types
/// into the input of the field just left, where nothing takes it. When Enter
/// changes a date, the form rebuilds before that frame, and «м. Київ» typed
/// right after it would become «. Київ».
///
/// Otherwise the browser types the text of the key before the next task; if
/// [controller] still has the same text then, the character is typed here.
/// [onText] is told of text typed here. Not on the desktop, where the text
/// arrives later than a task, as a platform message ([refKeepsTypedKeys]).
/// [typing] says whether the field still takes the text; [accepts] says which
/// characters it lets in (its input filter).
void keepTypedKey(
  KeyEvent event, {
  required TextEditingController controller,
  required bool Function() typing,
  ValueChanged<String>? onText,
  String? fieldId,
  bool Function(String ch)? accepts,
}) {
  if (!refKeepsTypedKeys || event is! KeyDownEvent) return;
  final ch = event.character;
  final hw = HardwareKeyboard.instance;
  if (ch == null ||
      ch.runes.length != 1 ||
      ch.runes.single < 0x20 ||
      ch.runes.single == 0x7f ||
      hw.isControlPressed ||
      hw.isAltPressed ||
      hw.isMetaPressed ||
      (accepts != null && !accepts(ch))) {
    return;
  }
  TextEditingValue type(TextEditingValue at) {
    final sel = at.selection.isValid
        ? at.selection
        : TextSelection.collapsed(offset: at.text.length);
    final text = at.text.replaceRange(sel.start, sel.end, ch);
    final value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: sel.start + ch.length),
    );
    controller.value = value;
    // A text set here is no `onChanged` of the field.
    onText?.call(text);
    return value;
  }

  if (!browserTextFieldHasFocus() || _inputOfAnotherField(fieldId)) {
    if (typing()) type(controller.value);
    return;
  }
  final before = controller.value;
  final ownBefore = _typedLater[controller];
  Timer.run(() {
    if (!typing()) return;
    final now = controller.value;
    // Unchanged text means the browser typed the key elsewhere. If the only
    // change is an earlier key of these tasks, typed here meanwhile (keys with
    // no gap all arrive before the first of the tasks, and the tasks run in
    // order), the browser typed this one elsewhere too. A change by anything
    // else (the browser, a key typed here immediately) is not such a change, so
    // nothing is typed.
    final ours =
        now != before &&
        identical(_typedLater[controller], now) &&
        !identical(ownBefore, now);
    if (now != before && !ours) return;
    _typedLater[controller] = type(now);
  });
}

/// The value [keepTypedKey] last set on a field in the task after a key: a
/// field that still has this value was changed by typing an earlier key here,
/// not by the browser.
final _typedLater = Expando<TextEditingValue>('typed later');

/// Handles an Enter that reached the text field with the keyboard focus while
/// the browser's focus is elsewhere: the field moves on now ([focus] is the
/// focus node of its text field, [fieldId] is `field:<name>` of the field).
/// Returns `true` if the Enter is taken here.
///
/// A text field moves on by the action of the page's text input (the web engine
/// reports «next» on Enter in its `input`), not by the key. After Enter the
/// framework focuses the next field immediately, but the engine moves the DOM
/// focus to its `input` only with the semantics update of a later frame. Until
/// then it no longer edits the `input` of the field just left (the next field
/// has taken over the text input), and a second Enter typed in between reaches
/// the framework as a bare key. The field it comes to ignores it, the focus
/// stays, and what is typed next goes there: «1500» of the debt into the empty
/// «Валюта» of a row (two Enter 14 ms apart moved one field). The same happens
/// to an Enter after a list or a check box (no `input` has the DOM focus). So
/// the field makes the move the action would have made
/// (`EditableTextState.performAction`), at the key, at any pace. When the
/// browser's `input` is this field's, the action of the page does it, and the
/// key is left alone. Not on the desktop (the platform sends the action), and
/// not for multi-line text (Enter is a new line).
bool keepEnterKey(KeyEvent event, {required FocusNode focus, String? fieldId}) {
  if (!refKeepsTypedKeys || event is! KeyDownEvent) return false;
  final key = event.logicalKey;
  if (key != LogicalKeyboardKey.enter &&
      key != LogicalKeyboardKey.numpadEnter) {
    return false;
  }
  final hw = HardwareKeyboard.instance;
  if (hw.isControlPressed ||
      hw.isAltPressed ||
      hw.isMetaPressed ||
      hw.isShiftPressed) {
    return false;
  }
  if (!focus.hasPrimaryFocus) return false;
  if (browserTextFieldHasFocus() && !_inputOfAnotherField(fieldId)) {
    return false;
  }
  final editable = focus.context?.findAncestorStateOfType<EditableTextState>();
  if (editable == null || !editable.mounted) return false;
  final field = editable.widget;
  if (field.readOnly || field.maxLines != 1) return false;
  editable.performAction(field.textInputAction ?? TextInputAction.done);
  return true;
}

/// Whether the text input with the DOM focus belongs to a field other than
/// [fieldId]: the browser types the text of a key there, not here.
bool _inputOfAnotherField(String? fieldId) {
  if (fieldId == null) return false;
  final focused = browserFocusedFieldId();
  return focused != null && focused != fieldId;
}

/// Who holds the keyboard for a page.
abstract final class PageKeyboard {
  /// Whether the keyboard belongs to the pages of the navigator of [context],
  /// or to nobody: no focus, or the focus in a page of that navigator. Not in a
  /// panel of a module beside the pages, not in a dialog over them, not in a
  /// field of the top bar. A page a module opens while the user types in its
  /// panel does not take the keyboard by its autofocus; it takes it when the
  /// user comes back to the pages.
  static bool isWithPages(BuildContext context) {
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null) return true;
    final pages = Navigator.maybeOf(context)?.focusNode;
    if (pages == null) return true;
    return identical(focus, pages) || focus.ancestors.contains(pages);
  }

  /// [focus] if it is the node of a text field the user types in (the caller,
  /// `PagesFocusScope`, passes nodes outside the pages: the panel of a module,
  /// a dialog over the shell); `null` for any other node.
  static FocusNode? fieldOutside(FocusNode focus) {
    if (focus is FocusScopeNode) return null;
    final field = EditorPause.editableOf(focus);
    if (field == null || !field.mounted) return null;
    return focus;
  }

  /// Records that the page navigator did not take the keyboard from [field] for
  /// a page it pushed (`PagesFocusScope`). If the page then focuses one of its
  /// nodes by itself in the next moment (an autofocus that does not check
  /// [isWithPages]), the keyboard goes back to [field] too, unless the user
  /// moves it by their own click or key (`_Keeper`).
  static void keptFrom(FocusNode field) => _Keeper.keep(field);
}

/// What a key does while a page opens.
enum _Kind {
  /// A modifier alone: nothing.
  modifier,

  /// A character, Backspace, Enter, Tab, Shift+Tab: kept and replayed in order.
  typed,

  /// Esc closes the opening page; nothing is kept.
  escape,

  /// Ctrl+S, Ctrl+Enter, Ctrl+P, F-keys, Del, Ins, the arrows: never performed
  /// from keys kept for a form (no save, posting or print of a form the user
  /// has not seen), and nothing typed after one is kept. A page of a section
  /// gets one pressed on its own as its key ([TypedWhileLoading.section]).
  action,

  /// Another shortcut (Ctrl+K, the key of a panel, Alt+digit) passes through,
  /// since the user means it: the keyboard goes where it takes it.
  shortcut,
}

_Kind _kindOf(KeyEvent event) {
  final key = event.logicalKey;
  if (_modifiers.contains(key)) return _Kind.modifier;
  if (key == LogicalKeyboardKey.escape) return _Kind.escape;
  final hw = HardwareKeyboard.instance;
  if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) {
    final action =
        AppCommands.primaryHeld &&
        !hw.isAltPressed &&
        (key == LogicalKeyboardKey.keyS ||
            key == LogicalKeyboardKey.keyP ||
            key == LogicalKeyboardKey.enter ||
            key == LogicalKeyboardKey.numpadEnter);
    return action ? _Kind.action : _Kind.shortcut;
  }
  if (key == LogicalKeyboardKey.backspace ||
      key == LogicalKeyboardKey.enter ||
      key == LogicalKeyboardKey.numpadEnter ||
      key == LogicalKeyboardKey.tab ||
      typedCharacter(event) != null) {
    return _Kind.typed;
  }
  return _Kind.action;
}

final _modifiers = {
  LogicalKeyboardKey.shiftLeft,
  LogicalKeyboardKey.shiftRight,
  LogicalKeyboardKey.controlLeft,
  LogicalKeyboardKey.controlRight,
  LogicalKeyboardKey.altLeft,
  LogicalKeyboardKey.altRight,
  LogicalKeyboardKey.metaLeft,
  LogicalKeyboardKey.metaRight,
  LogicalKeyboardKey.capsLock,
  LogicalKeyboardKey.numLock,
  LogicalKeyboardKey.altGraph,
};

/// Shift+Tab in the queue.
const _backTab = Object();

/// A key as it arrived: the held modifiers and the typed character are read
/// then, not when the key is passed on.
final class _Key {
  _Key._(
    this.event,
    this.kind,
    this.char, {
    required this.shift,
    required this.control,
    required this.alt,
    required this.meta,
  });

  factory _Key.of(KeyEvent event) {
    final hw = HardwareKeyboard.instance;
    return _Key._(
      event,
      _kindOf(event),
      typedCharacter(event),
      shift: hw.isShiftPressed,
      control: hw.isControlPressed,
      alt: hw.isAltPressed,
      meta: hw.isMetaPressed,
    );
  }

  final KeyEvent event;
  final _Kind kind;
  final String? char;

  /// The modifiers held when the key was pressed (a key the door passes on
  /// later is read as it was pressed).
  final bool shift;
  final bool control;
  final bool alt;
  final bool meta;

  /// The key with the modifiers held when it was pressed (not a modifier
  /// itself).
  SingleActivator get chord => SingleActivator(
    logical,
    control: control,
    alt: alt,
    shift: shift,
    meta: meta,
  );

  LogicalKeyboardKey get logical => event.logicalKey;
  PhysicalKeyboardKey get physical => event.physicalKey;

  /// Pressed with no modifier held, so it is the same key when passed on later.
  /// A chord is not: widgets read the modifiers held when they receive it, and
  /// Ctrl may be up by then.
  bool get alone => !shift && !control && !alt && !meta;
}

/// The keys typed while a page of [route] loads.
///
/// * **Kept**, in the order typed: characters, Backspace, Enter, Tab and
///   Shift+Tab. This covers keys typed right after the one that opened the page
///   (the door held them) and keys typed while a spinner of the page
///   ([LoadingIndicator]) is on the screen and nothing else holds the keyboard:
///   no focus, the focus on a scope (a page just opened), or the focus in a
///   page of the same navigator under this one (the journal the form came
///   from). None of them reaches that page under it. At most [limit] keys.
/// * **Given**, once the last spinner of the page is gone, from the text field
///   the page focuses itself within [settle]: the text goes where its selection
///   is (a field of a suggested value selects it on that focus, so the typed
///   text replaces it), Enter and Tab as their keys, one a frame
///   («15112026⏎Альфа» is the date, the next field, its search). What is typed
///   while they are being given joins them, after them.
/// * **Dropped:** when the first focus of the page is not a text field (unless
///   the page is a section page, below), is read-only or hides what is typed (a
///   password, a token, as for the panel); when the page fails to load or is
///   left; on Esc (it closes the page) or a click. Nothing is ever written
///   anywhere else: not into another field, not into a log.
/// * **Actions** (Ctrl+S, Ctrl+Enter, Ctrl+P, F-keys, Del, Ins, the arrows) are
///   never performed from what was kept for a form, and what is typed after
///   them is not kept; they do not reach the page under either. The user is
///   told so at the key.
/// * **A page of a section** ([section]: a catalog list, a journal, a report)
///   has no form to save or post: the keys pressed while it loads are its own,
///   and it gets them as keys, in order, at the focus it takes itself when that
///   is not a text field (the grid of the list). Ins right after the list was
///   opened opens the card of a new item once the rows are there, what is typed
///   after it goes into that card, and ↓ and Enter open a row. A chord
///   (Ctrl+Enter, Shift+F4) is not given later, since the modifiers it was
///   pressed with may be up by then, and is reported as not done at the key, as
///   on a form. When the page focuses a text field itself, what is typed goes
///   in as into a form and an action is not performed; an action the page never
///   gets (a click, Esc, no focus within [settle]) is reported as not done,
///   never dropped silently.
/// * **Shortcuts** (Ctrl+K, the key of a panel) pass through: the keyboard is
///   where they take it, and the page keeps nothing more.
final class TypedWhileLoading {
  TypedWhileLoading._(this.route, this.scope)
    : section = route.settings is MenuPage {
    GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
  }

  /// The focus scope of the route of [context]: the outermost scope above it
  /// and below its navigator.
  static FocusScopeNode? routeScopeOf(BuildContext context) {
    final navigator = ModalRoute.of(context)?.navigator?.focusNode;
    if (navigator == null) return null;
    FocusScopeNode? scope;
    for (final node in [
      FocusScope.of(context),
      ...FocusScope.of(context).ancestors,
    ]) {
      if (identical(node, navigator)) return scope;
      if (node is FocusScopeNode) scope = node;
    }
    return null;
  }

  /// The focus scope of [route] ([routeScopeOf]).
  final FocusScopeNode scope;

  static TypedWhileLoading? _current;

  /// How long the page may take to focus its field after its last spinner.
  static const settle = Duration(seconds: 1);

  /// The keys a page keeps at most.
  static const limit = 256;

  final ModalRoute<Object?> route;

  /// Whether [route] is the page of a menu section ([MenuPage]: a list, a
  /// journal, a report) rather than the page of an object over it (a form, a
  /// card): the keys pressed while it loads are then given to it as keys.
  final bool section;

  /// The presses kept, in the order pressed: the typing, and on a page of
  /// a [section] an action pressed alone ([_Key.alone]).
  final _presses = <_Key>[];
  int _loaders = 0;

  /// Set once nothing more is kept (after an action or a shortcut, or at the
  /// limit).
  bool _closed = false;
  bool _done = false;
  Timer? _timer;
  bool _listening = false;

  /// A spinner of [route] has started: returns the collection of the page,
  /// either the one already running for it (a catalog card loads its type, then
  /// the item) or a new one.
  static TypedWhileLoading? join(BuildContext context) {
    final route = ModalRoute.of(context);
    final scope = routeScopeOf(context);
    // A page under another one (the journal an address builds under its
    // form) loads for nobody's keyboard.
    if (route == null || scope == null || !route.isCurrent) return null;
    final running = _current;
    if (running != null && !running._done && identical(running.route, route)) {
      running._loaders++;
      running._stopWaiting();
      return running;
    }
    running?._drop();
    final typed = _current = TypedWhileLoading._(route, scope).._loaders = 1;
    // What the door held since the key that opened this page, what was
    // typed for the dialog it loads in ([TypedIntoField.dialog]).
    _Door.claim(typed);
    _IntoField.toPage(typed);
    return typed;
  }

  /// A key has just opened a page or a card from a place the door does not
  /// watch by itself (a text field, a dialog): Ins in the search of a picker
  /// opens the card of a new item over it once `catalog.new` responds. What is
  /// typed after it waits a few frames for that card, as after Ins in a list
  /// ([_Door]): the card's spinner takes it ([join]) and gives it to the field
  /// the card focuses («Назва»), not to the search of the picker under it. If
  /// no card comes (the server rejected the call), the keys go on where they
  /// were going, in their order. Call it in the handler of the key, after it.
  static void opening() {
    _Door.ensure();
    _Door._hold(FocusManager.instance.primaryFocus);
  }

  /// Whether keys typed earlier are being passed on now: kept for a page that
  /// opened ([_give]), typed into a field a key moved the keyboard into
  /// ([TypedIntoField]), or released by the door in order. An Enter among them
  /// moves on immediately (`enterNext`): it was typed before the response it
  /// would wait for, and the keys after it are already on their way to the
  /// field it leaves, not held for the next one.
  static bool get replaying =>
      _giving != null || _IntoField._current != null || _Door._delivering > 0;

  /// Holds the keys while a screen command runs, until [running] completes
  /// (`ActionHost`: a click on its button, its key). The command may open a
  /// dialog once the server has responded («Скинути…» reads the demo templates
  /// first). What is typed meanwhile where the keyboard is waits for that
  /// dialog ([TypedIntoField.dialog]) instead of going to the list under it,
  /// which would lose the first letters of «abc12345» typed immediately after
  /// the click. If no dialog comes, the keys go on where they were going, in
  /// their order, once the command is done, at most [settle] after it began.
  /// Does nothing while the keyboard is in a text field (the user types on
  /// there) or a picker collects its search, unless [inField] is set: then the
  /// field itself waits for [running] before moving the keyboard on (Enter of a
  /// header field while the response to its edit is on its way, `enterNext`),
  /// and what is typed meanwhile belongs to the field the keyboard comes to,
  /// not to the one it leaves.
  static void openingWhile(Future<void> running, {bool inField = false}) {
    _Door.ensure();
    _Door.holdWhile(running, inField: inField);
  }

  /// A menu has just closed (`BackMenuAnchor`). A chosen entry runs only after
  /// the next frame (`MenuItemButton` calls `onPressed` post-frame) and may
  /// open a dialog after that («⋮ → Змінити номер» saves first). What is typed
  /// meanwhile waits a few frames for that dialog, and for the command the
  /// entry starts ([openingWhile]), instead of going to the entry or to the
  /// field the keyboard returns to ([back]). If nothing opens (Esc, a click
  /// beside the menu), the keys go on to wherever the keyboard is, in their
  /// order: into [back] when it is a text field.
  static void menuClosed(FocusNode? back) {
    _Door.ensure();
    _Door.holdAfterMenu(back);
  }

  /// Starts the key door and the keyboard keeper; every client start calls it
  /// (`clientApp`).
  static void watch() {
    _Door.install();
    _Keeper.install();
    _ClickInto.install();
  }

  /// A spinner of the page is gone: with the last one, the kept keys wait for
  /// the page field.
  void leave() {
    if (_done || --_loaders > 0) return;
    if (_presses.isEmpty || !route.isActive) {
      _drop();
      return;
    }
    _listening = true;
    FocusManager.instance.addListener(_onFocus);
    _timer = Timer(settle, _drop);
    // The field may have the focus already.
    scheduleMicrotask(_onFocus);
  }

  bool get _loading => !_done && _loaders > 0;

  /// Handles the key press [key]; `true` if the collection takes it, so it goes
  /// no further.
  bool _onKey(_Key key) {
    switch (key.kind) {
      case _Kind.modifier:
        return false;
      case _Kind.escape:
        _drop();
        // The page that opens closes; under it, the page it came from.
        final focus = FocusManager.instance.primaryFocus;
        if (focus != null &&
            !identical(focus, scope) &&
            !focus.ancestors.contains(scope)) {
          unawaited(route.navigator?.maybePop());
          return true;
        }
        return false;
      case _Kind.shortcut:
        _closed = true;
        return false;
      case _Kind.action:
        if (section && key.alone && !_closed) {
          _keep(key);
          return true;
        }
        _closed = true;
        _tellNotDone(key);
        return true;
      case _Kind.typed:
        if (!_closed) _keep(key);
        return true;
    }
  }

  /// An action pressed while the page loads is not performed, and nothing typed
  /// after it is kept: the user is told so, never silently.
  void _tellNotDone(_Key key) {
    final context = route.subtreeContext;
    if (context == null || !context.mounted) return;
    final chord = AppCommands.hint(key.chord);
    showSnack(
      context,
      '$chord не виконано: сторінка ще відкривалася. '
      'Набране після цієї клавіші не введено — повторіть, коли сторінка '
      'відкриється.',
      tone: StatusTone.warning,
      replace: true,
    );
  }

  void _keep(_Key pressed) {
    if (_presses.length >= limit) {
      _closed = true;
      return;
    }
    _presses.add(pressed);
  }

  /// [presses] as they are given to a text field: the typing up to the first
  /// action; neither the action nor what is typed after it happens there.
  static List<Object> _typedOf(Iterable<_Key> presses) {
    final queue = <Object>[];
    for (final key in presses) {
      if (key.kind != _Kind.typed) break;
      _append(queue, key);
    }
    return queue;
  }

  /// Appends [typed] (a character, Backspace, Enter, Tab or Shift+Tab) to
  /// [queue].
  static void _append(List<Object> queue, _Key typed) {
    final key = typed.logical;
    final last = queue.isEmpty ? null : queue.last;
    if (key == LogicalKeyboardKey.backspace) {
      if (last is String && last.isNotEmpty) {
        final shorter = last.substring(0, last.length - 1);
        if (shorter.isEmpty) {
          queue.removeLast();
        } else {
          queue.last = shorter;
        }
      }
      return;
    }
    if (key == LogicalKeyboardKey.enter ||
        key == LogicalKeyboardKey.numpadEnter) {
      queue.add(LogicalKeyboardKey.enter);
      return;
    }
    if (key == LogicalKeyboardKey.tab) {
      queue.add(typed.shift ? _backTab : LogicalKeyboardKey.tab);
      return;
    }
    final ch = typed.char;
    if (ch == null) return;
    if (last is String) {
      queue.last = last + ch;
    } else {
      queue.add(ch);
    }
  }

  void _onPointer(PointerEvent event) {
    // The user went elsewhere: what was typed is theirs to type again there.
    if (event is PointerDownEvent) _drop();
  }

  void _onFocus() {
    if (_done) return;
    if (!route.isActive) {
      _drop();
      return;
    }
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || focus is FocusScopeNode) return;
    if (!focus.ancestors.contains(scope)) {
      // A page hidden under this one took the focus; this page may still take
      // it back (its own keeping of the focus), unless it is not on top.
      if (!route.isCurrent) _drop();
      return;
    }
    final field = EditorPause.editableOf(focus);
    final presses = [..._presses];
    _presses.clear();
    _drop();
    if (section &&
        (field == null || !identical(field.widget.focusNode, focus))) {
      // A section page focused its grid (not a text field): the keys are its
      // own and reach it as they would have had the grid been there, through
      // the door, so that an Ins opening a card holds what is typed after it
      // for that card.
      scheduleMicrotask(
        () => _Door._inTurn([for (final key in presses) key.event]),
      );
      return;
    }
    final action = presses.where((key) => key.kind == _Kind.action);
    if (action.isNotEmpty) _tellNotDone(action.first);
    final queue = _typedOf(presses);
    if (field == null ||
        field.widget.readOnly ||
        EditorPause.hidesInput(focus) ||
        !identical(field.widget.focusNode, focus)) {
      return;
    }
    // After the field has taken the focus and selected what it selects.
    scheduleMicrotask(() => _give(queue));
  }

  /// Gives [queue] to whatever has the focus, one step a frame: text into the
  /// focused text field, Enter and Tab as their keys, Shift+Tab to the field
  /// before. A Space that reaches a check box or a list (no text field has the
  /// focus) is its key and toggles the box, as if typed there. Otherwise, in a
  /// new sick leave typed fast, «⏎ » after a number whose response was late
  /// (`enterNext`) would give the Space to nobody and lose the «45» and «7» of
  /// the fields after it (the driver's nopause.test.js). If other text finds no
  /// text field, the rest is dropped.
  ///
  /// Keys typed while the queue is being given join it ([_join]). Given
  /// straight to the focus, they would reach a field the queue has not left
  /// yet, such as the date of a new form, which takes no letter: «Ins,
  /// 15112026⏎Смак» at 20 ms a key on a busy machine would keep «Сма», «С» or
  /// nothing. Another key (Esc, an action, a shortcut) stops the joining; a
  /// click drops what is left.
  ///
  /// With [afterFrame], the first step comes after the next frame, so that the
  /// text just typed into the field reaches the browser's input first
  /// ([_IntoField]: Tab of a dialog).
  static void _give(List<Object> queue, {bool afterFrame = false}) {
    _stopGiving();
    if (queue.isEmpty) return;
    _giving = queue;
    _joining = true;
    GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointerGiving);
    if (!afterFrame) {
      _step();
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) => _step());
    WidgetsBinding.instance.scheduleFrame();
  }

  /// What is still to be given ([_give]); `null` if nothing.
  static List<Object>? _giving;

  /// Whether the keys typed now join [_giving].
  static bool _joining = false;

  static void _step() {
    final queue = _giving;
    if (queue == null) return;
    if (queue.isEmpty) {
      _stopGiving();
      return;
    }
    final item = queue.removeAt(0);
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null) {
      _stopGiving();
      return;
    }
    if (item is String) {
      final field = EditorPause.editableOf(focus);
      if (field == null && item.startsWith(' ')) {
        // The Space of a check box or a list; the text after it goes after the
        // frame into wherever the key took the keyboard.
        _Door.press(LogicalKeyboardKey.space);
        if (item.length > 1) queue.insert(0, item.substring(1));
      } else if (field == null ||
          !field.mounted ||
          field.widget.readOnly ||
          EditorPause.hidesInput(focus) ||
          !identical(field.widget.focusNode, focus)) {
        _stopGiving();
        return;
      } else {
        giveTyped(field, item);
      }
    } else if (identical(item, _backTab)) {
      focus.previousFocus();
    } else if (item is LogicalKeyboardKey) {
      _Door.press(item);
    }
    if (!identical(_giving, queue)) return;
    if (queue.isEmpty) {
      _stopGiving();
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) => _step());
    WidgetsBinding.instance.scheduleFrame();
  }

  /// A key press while the kept keys are being given; `true` if it joined them
  /// and goes no further.
  static bool _join(_Key key) {
    final queue = _giving;
    if (queue == null || !_joining) return false;
    switch (key.kind) {
      case _Kind.modifier:
        return false;
      case _Kind.typed:
        _append(queue, key);
        return true;
      case _Kind.escape:
      case _Kind.action:
      case _Kind.shortcut:
        // A key the user presses to move on acts on the current focus, and what
        // was kept before it is still given.
        _joining = false;
        return false;
    }
  }

  static void _onPointerGiving(PointerEvent event) {
    // The user went elsewhere: the rest is theirs to type again there.
    if (event is PointerDownEvent) _stopGiving();
  }

  static void _stopGiving() {
    if (_giving == null) return;
    _giving = null;
    _joining = false;
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointerGiving);
  }

  void _stopWaiting() {
    _timer?.cancel();
    _timer = null;
    if (_listening) {
      _listening = false;
      FocusManager.instance.removeListener(_onFocus);
    }
  }

  void _drop() {
    if (_done) return;
    _done = true;
    // An action kept for a section page that never received it: reported after
    // the frame or the handler that drops it (a spinner gone, a new one built),
    // when the snack can be shown.
    final action = _presses.where((key) => key.kind == _Kind.action);
    if (action.isNotEmpty) {
      final first = action.first;
      scheduleMicrotask(() => _tellNotDone(first));
    }
    _presses.clear();
    _stopWaiting();
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
    if (identical(_current, this)) _current = null;
  }

  /// Whether the keys typed now belong to the page: nothing on the page holds
  /// the keyboard (a grid of the page, a field of a panel that has already
  /// loaded), nothing beside or above the pages does (a module panel, a dialog,
  /// the palette, the shell's own fields), and no picker is collecting its
  /// search ([PickerTypeAhead]). The page may itself be a dialog: a card opened
  /// over a picker loads on top of it.
  bool get _takesKeys {
    // A dialog over the page holds the keyboard, unless the page is that
    // dialog, on top (the card of a new item opened from a picker).
    if (!route.isCurrent ||
        PickerTypeAhead.collecting ||
        (DialogHost.openCount.value > 0 && route is! PopupRoute)) {
      return false;
    }
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null) return true;
    if (identical(focus, scope) || focus.ancestors.contains(scope)) {
      return focus is FocusScopeNode;
    }
    // A page of the same navigator under this one: the page it came from.
    final navigator = route.navigator?.focusNode;
    if (navigator == null) return false;
    if (identical(focus, navigator)) return true;
    return focus.ancestors.contains(navigator) &&
        EditorPause.editableOf(focus) == null;
  }
}

/// Handles what is typed right after a key that moves the keyboard into a text
/// field («жодна набрана цифра не губиться»): Ctrl+F into the search of a
/// screen (`DsFindScope`), of the help or of the JSON tree, a letter that
/// starts the search of a list, the search of a picker after F4
/// (`PickerTypeAhead`).
///
/// Keys keep coming before the field can take their text. The field the key
/// focuses may appear only with the next frame (the search on the help page
/// opens with Ctrl+F). And on the web the text of a key comes from the page's
/// own text input, which the browser focuses a frame or two after Flutter
/// focused the field; until then a key reaches the field as a bare key, with
/// nobody to type it. «єсв» typed immediately after Ctrl+F would become «св» or
/// nothing, «ндфо» would become «дфо».
///
/// From [begin], called in the handler of the key, before the field has the
/// focus:
/// * **until the field has the focus** (at most a few frames, [_wait]):
///   characters, Backspace and Enter are kept, along with the keys the door has
///   held since the key that opened the field (Ins and a dialog with a search).
///   Once the field has the focus it gets them: the text in place of its
///   selection (Ctrl+F selects the query, so what is typed replaces it) or
///   after its text ([atEnd]: a letter that starts a search goes on), and Enter
///   acts as the key does;
/// * **then, on the web, until the browser's text input is the field's** (at
///   least two frames and the DOM focus on a text input that is not another
///   field's ([browserFocusedFieldId]), at most [TypedWhileLoading.settle]):
///   each character goes into the field at its key, through its formatters and
///   `onChanged`, Backspace takes one off, Ctrl+A selects the whole field, and
///   Enter does what Enter of the field does (its own key handlers first, else
///   the action of the field). The browser types nothing for such a key,
///   because the client handled it.
///
/// A click (a tap) that moves the keyboard into a text field also begins it, by
/// itself ([_ClickInto]): on the web the browser's input becomes the field's
/// only a frame or two after the click, and the keys typed immediately after it
/// would be lost the same way.
///
/// Any other key (Esc, Tab, an arrow, a shortcut), a click or the keyboard
/// going elsewhere ends it. The keys kept for a field that never got the focus
/// go on where they were going, in their order; nothing is ever typed into
/// another field. A field that is read-only or hides what is typed (a password,
/// a token) gets nothing, unless it is the field of [beginIn].
///
/// With [beginIn], the field comes with a new form of a choice (the user chosen
/// in «Хто ви?» on the login screen: a click, ↓ or ↑ rebuilds that user's
/// password field, and it takes the keyboard a frame later). The text field
/// that gets the focus inside the area after the call is the target, even a
/// password, because it was built for this very typing. The field that has the
/// keyboard at the call never is: it is the old one, going away with the old
/// form, and the keys typed while it still has the keyboard wait for the new
/// field instead of going into it. (A screen that keeps the same field calls
/// [begin] with it.) The keyboard elsewhere in the area (the list) waits for
/// the field too. What was kept there never goes anywhere else: if the field
/// never comes, the keyboard is outside the area, or there is another key or a
/// click, it is dropped (a password is not typed into another field, nor given
/// to a list as keys). A password gets the text up to the first Enter, then
/// that Enter as its key, and nothing kept after it.
///
/// With [dialog], a dialog has just opened (`showAppDialog`, `showAppCard`) by
/// a click, a key or the program. Its field takes the keyboard with the first
/// frame of the dialog or later (a form in it focuses its first field after the
/// frame), and on the web with the semantics tree on, the browser's input
/// becomes the field's later still: «abc12345» typed immediately after a click
/// on «Скинути…» would be lost or become «bc12345». The area is the dialog:
/// what is typed goes into its first text field that gets the keyboard, as
/// [begin] gives it. Not into a password: a password in a dialog (the server
/// administrator's, «Змінити пароль…») gets nothing typed before it had the
/// keyboard, and what was kept is dropped; the exception is for the login
/// screen only ([beginIn]). Unlike [beginIn], a dialog that focuses no text
/// field (a question, a list) gets what was kept as its keys, in their order:
/// Enter immediately after «Видалити…» belongs to the dialog. If the keyboard
/// is outside the dialog (it closed), the keys are dropped: nothing typed for a
/// dialog goes to the page under it.
abstract final class TypedIntoField {
  /// The key being handled moves the keyboard into the text field of [field],
  /// now or once the field is built. [typed] is what the key typed itself (the
  /// letter that starts a search); with [atEnd], what is typed goes after the
  /// text of the field instead of in place of its selection (on the web and the
  /// desktop a field selects all of itself when it gets the focus).
  static void begin(FocusNode field, {String typed = '', bool atEnd = false}) =>
      _IntoField.begin(field, typed: typed, atEnd: atEnd);

  /// The key or the click being handled moves the keyboard into a text field
  /// inside [area] that is built only later: the first text field that gets the
  /// focus inside it after this call, even a password, but never the one that
  /// has the focus now (see above).
  static void beginIn(FocusNode area) => _IntoField.begin(null, area: area);

  /// The dialog of [route] was just pushed: what is typed until its text
  /// field has the keyboard is that field's (see above). Not for a picker
  /// that collects its search itself ([PickerTypeAhead]).
  static void dialog(ModalRoute<Object?> route) {
    if (PickerTypeAhead.collecting) return;
    _IntoField.begin(null, dialog: route);
  }

  /// Whether typing into a field is in progress (a test reads it).
  @visibleForTesting
  static bool get active => _IntoField._current != null;
}

/// What [_IntoField.onKey] did with a key.
enum _Into {
  /// Not taken: the key goes on.
  passed,

  /// Taken: neither the key nor its release goes further.
  taken,

  /// Passed on by it, in order after the keys it kept: the release goes on as
  /// usual.
  given,
}

final class _IntoField {
  _IntoField._(this._target, this.atEnd, this.typed, this._area, {this.dialog});

  static _IntoField? _current;

  /// How many frames a field may take to get the focus after the key.
  static const _wait = 5;

  /// Frames after the focus before the browser's text input may be the
  /// field's: the engine moves it with a later frame.
  static const _frames = 2;

  /// The field the keys go into; with [area], the text field that gets the
  /// focus there first, `null` until then.
  FocusNode? _target;
  FocusNode? get target => _target;

  /// For [TypedIntoField.beginIn], the area whose text field is the target.
  /// Nothing kept goes anywhere but into that field or, for a [dialog], into
  /// the dialog.
  FocusNode? get area {
    final known = _area;
    if (known != null) return known;
    // The focus scope of the dialog, once its route has built its page.
    final context = dialog?.subtreeContext;
    if (context == null || !context.mounted) return null;
    return _area = FocusScope.of(context, createDependency: false);
  }

  FocusNode? _area;

  /// For [TypedIntoField.dialog], the route of the dialog, which is the area.
  /// With no text field to type into, the dialog gets what was kept as its
  /// keys; a text field there that does not hide what is typed gets it as
  /// [TypedIntoField.begin] gives it; a password gets nothing, and what was
  /// kept is dropped.
  final ModalRoute<Object?>? dialog;

  /// Whether the target is a text field that appears in an area: [area] or
  /// [dialog].
  bool get _inAreaMode => _area != null || dialog != null;

  /// For [TypedIntoField.beginIn], the focus at the call: the old field of the
  /// area, never the target.
  FocusNode? _old;

  final bool atEnd;

  /// What the key typed itself.
  final String typed;

  /// The presses kept until the field has the focus.
  final _held = <_Key>[];

  /// The keys held down when it began, including the key that began it. A
  /// handler of the hardware keyboard (Ctrl+F of the JSON tree) begins it
  /// before the key reaches the door, so that key and its repeats are not
  /// typing that ends it.
  final _down = HardwareKeyboard.instance.physicalKeysPressed.toSet();

  /// The field has the focus: what was kept is given, the keys go in one by
  /// one.
  bool _focused = false;
  bool _done = false;
  int _frame = 0;
  final _since = Stopwatch()..start();

  static void begin(
    FocusNode? field, {
    String typed = '',
    bool atEnd = false,
    FocusNode? area,
    ModalRoute<Object?>? dialog,
  }) {
    _current?._end();
    // Starts the key door for a host that has not started it (a standalone
    // component); the client starts it once (`TypedWhileLoading.watch`).
    _Door.ensure();
    final into = _current = _IntoField._(
      field,
      atEnd,
      typed,
      area,
      dialog: dialog,
    );
    if (into._inAreaMode) into._old = FocusManager.instance.primaryFocus;
    // Typed after the key that opened the field (Ins and a dialog with a
    // search), so it goes before what comes now.
    into._held.addAll(_Door.takeHeld());
    FocusManager.instance.addListener(into._onFocus);
    GestureBinding.instance.pointerRouter.addGlobalRoute(into._onPointer);
    into._tick();
    final now = FocusManager.instance.primaryFocus;
    if ((field != null && field.hasPrimaryFocus) ||
        (now != null && into._inArea(now))) {
      scheduleMicrotask(into._onFocus);
    }
  }

  /// Handles a key press or repeat before any widget gets it.
  static _Into key(KeyEvent event) {
    final into = _current;
    if (into == null) return _Into.passed;
    if (into._since.elapsed > TypedWhileLoading.settle) {
      into._end(release: true);
      return _Into.passed;
    }
    return into._onKey(_Key.of(event));
  }

  /// The key [physical] is up.
  static void released(PhysicalKeyboardKey physical) =>
      _current?._down.remove(physical);

  _Into _onKey(_Key key) {
    if (key.kind == _Kind.modifier) return _Into.passed;
    if (_down.contains(key.physical)) return _Into.passed;
    if (!_focused) {
      final logical = key.logical;
      // A dialog keeps Tab too: its form moves on by it, and «Іван⇥
      // Бухгалтер» typed before its first field had the keyboard lost
      // «Іван».
      final kept =
          key.kind == _Kind.typed &&
          (logical != LogicalKeyboardKey.tab || dialog != null);
      if (kept) {
        _held.add(key);
        return _Into.taken;
      }
      // Esc, Tab, a shortcut or an arrow means the user moves on; what was kept
      // goes first, then this key.
      _end(release: true, then: key.event);
      return _Into.given;
    }
    final field = _field();
    if (field == null || _ready() || field.textEditingValue.composing.isValid) {
      _end();
      return _Into.passed;
    }
    final hw = HardwareKeyboard.instance;
    final plain = !hw.isControlPressed && !hw.isAltPressed && !hw.isMetaPressed;
    final ch = key.char;
    if (ch != null) {
      giveTyped(field, ch);
      return _Into.taken;
    }
    // Ctrl+A selects the whole field here too: the web leaves it to the
    // browser's input, which is not the field's yet, so «click, Ctrl+A, the new
    // date» would keep the old date and lose the new one. What is typed next
    // replaces the selection.
    if ((hw.isControlPressed || hw.isMetaPressed) &&
        !hw.isAltPressed &&
        !hw.isShiftPressed &&
        key.logical == LogicalKeyboardKey.keyA) {
      final value = field.textEditingValue;
      field.userUpdateTextEditingValue(
        value.copyWith(
          selection: TextSelection(
            baseOffset: 0,
            extentOffset: value.text.length,
          ),
        ),
        SelectionChangedCause.keyboard,
      );
      return _Into.taken;
    }
    if (plain && key.logical == LogicalKeyboardKey.backspace) {
      _backspace(field);
      return _Into.taken;
    }
    if (plain &&
        !hw.isShiftPressed &&
        (key.logical == LogicalKeyboardKey.enter ||
            key.logical == LogicalKeyboardKey.numpadEnter)) {
      _end();
      // The field's own handlers go first (the next hit of a search, the row of
      // a picker); otherwise the action the browser's input would send.
      if (!_Door._toFocus(key.event) &&
          !field.widget.readOnly &&
          field.widget.maxLines == 1) {
        field.performAction(
          field.widget.textInputAction ?? TextInputAction.done,
        );
      }
      return _Into.taken;
    }
    if (plain && dialog != null && key.logical == LogicalKeyboardKey.tab) {
      // Tab of a dialog before the browser's input is the field's would move
      // the keyboard on in the frame the text was typed in, before the
      // browser's input has that text, and leave the field empty
      // («Іван⇥Бухгалтер» at 5–10 ms a key gave «» in «Ім'я»). So it goes after
      // a frame, as the keys kept before the field do ([_give]); what is typed
      // meanwhile follows it.
      _end();
      TypedWhileLoading._give([
        key.shift ? _backTab : LogicalKeyboardKey.tab,
      ], afterFrame: true);
      return _Into.taken;
    }
    _end();
    return _Into.passed;
  }

  /// The text field of [target] while it has the keyboard and accepts typing. A
  /// field that hides what is typed counts only if it is the one of [area].
  EditableTextState? _field() {
    final target = _target;
    if (target == null || !target.hasPrimaryFocus) return null;
    final field = EditorPause.editableOf(target);
    if (field == null ||
        !field.mounted ||
        field.widget.readOnly ||
        (!_inAreaMode && EditorPause.hidesInput(target)) ||
        !identical(field.widget.focusNode, target)) {
      return null;
    }
    return field;
  }

  /// The keyboard is in [area], not in a field that hides what is typed.
  bool _focusInArea() {
    final focus = FocusManager.instance.primaryFocus;
    return focus != null && _inArea(focus) && !EditorPause.hidesInput(focus);
  }

  /// A page is loading in the dialog this waits in ([TypedWhileLoading.join]:
  /// the card of an item opened by a click or by Ins), so what was kept belongs
  /// to that page, which gives it to the field it focuses once it is there.
  static void toPage(TypedWhileLoading page) {
    final into = _current;
    if (into == null || into.dialog == null || into._focused) return;
    final area = into.area;
    if (area == null) return;
    final scope = page.scope;
    if (!identical(scope, area) && !scope.ancestors.contains(area)) return;
    for (final key in into._held) {
      page._onKey(key);
    }
    into._held.clear();
    into._end();
  }

  /// [focus] is [area] or inside it.
  bool _inArea(FocusNode focus) {
    final area = this.area;
    return area != null &&
        (identical(focus, area) || focus.ancestors.contains(area));
  }

  /// [focus] is a text field one can type into, a password too.
  static bool _textField(FocusNode focus) {
    if (focus is FocusScopeNode) return false;
    final field = EditorPause.editableOf(focus);
    return field != null &&
        field.mounted &&
        !field.widget.readOnly &&
        identical(field.widget.focusNode, focus);
  }

  /// The browser's text input is the field's: it types the next keys.
  bool _ready() {
    if (_frame < _frames || !browserTextFieldHasFocus()) return false;
    final dom = browserFocusedFieldId();
    final own = _fieldId();
    return dom == null || own == null || dom == own;
  }

  /// The identifier of the field in the semantics tree (`field:<name>`).
  String? _fieldId() {
    String? id;
    _target?.context?.visitAncestorElements((element) {
      final widget = element.widget;
      if (widget is Semantics) {
        final value = widget.properties.identifier;
        if (value != null &&
            (value.startsWith('field:') || value.contains('/field:'))) {
          id = value;
          return false;
        }
      }
      return true;
    });
    return id;
  }

  void _backspace(EditableTextState field) {
    final value = field.textEditingValue;
    final sel = value.selection.isValid
        ? value.selection
        : TextSelection.collapsed(offset: value.text.length);
    if (sel.isCollapsed && sel.start == 0) return;
    final start = sel.isCollapsed
        ? sel.start - _lastCharLength(value.text.substring(0, sel.start))
        : sel.start;
    field.userUpdateTextEditingValue(
      TextEditingValue(
        text: value.text.replaceRange(start, sel.end, ''),
        selection: TextSelection.collapsed(offset: start),
      ),
      SelectionChangedCause.keyboard,
    );
  }

  static int _lastCharLength(String text) =>
      text.isEmpty ? 0 : text.characters.last.length;

  void _onFocus() {
    if (_done || _focused) return;
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || focus is FocusScopeNode) return;
    // The dialog is not built yet: the keyboard moves before it comes (a
    // clicked button takes it with the semantics tree on, the busy button of a
    // command gives it up), which does not mean it has left the dialog.
    if (dialog != null && area == null) return;
    if (_target == null && _inArea(focus)) {
      // The list of the area, or the old field still, holds the keyboard
      // until the new field comes.
      if (identical(focus, _old) || !_textField(focus)) return;
      if (dialog != null && EditorPause.hidesInput(focus)) {
        // The password of a dialog gets nothing typed before it had the
        // keyboard, and what was kept goes nowhere else (the exception is
        // for the login screen only).
        _end();
        return;
      }
      _target = focus;
    }
    if (!identical(focus, target)) {
      // The keyboard went elsewhere (a page that keeps its own): what was kept
      // goes on there, as it would have, but never into another text field,
      // since it was not typed for that one.
      _end(release: !_Door._typesInto(focus));
      return;
    }
    _focused = true;
    _frame = 0;
    // After the field has taken the focus and made its own selection, and the
    // screen has set the selection it wants (Ctrl+F: all of it).
    scheduleMicrotask(_give);
  }

  /// Puts what was kept into the field: the text, then Enter as its key.
  void _give() {
    if (_done) return;
    final field = _field();
    if (field == null) {
      _end();
      return;
    }
    if (atEnd) {
      final value = field.textEditingValue;
      field.userUpdateTextEditingValue(
        value.copyWith(
          selection: TextSelection.collapsed(offset: value.text.length),
        ),
        SelectionChangedCause.keyboard,
      );
    }
    final queue = <Object>[];
    var text = typed;
    for (final key in _held) {
      if (key.logical == LogicalKeyboardKey.backspace) {
        if (text.isNotEmpty) {
          text = text.substring(0, text.length - _lastCharLength(text));
        } else if (queue.isEmpty) {
          // Nothing has been typed into the field yet, so the key removes from
          // what the field already has: the query Ctrl+F selected, or the
          // character before the caret (otherwise «Ctrl+F, Backspace» keeps the
          // query).
          _backspace(field);
        }
      } else if (key.logical == LogicalKeyboardKey.enter ||
          key.logical == LogicalKeyboardKey.numpadEnter) {
        if (text.isNotEmpty) queue.add(text);
        text = '';
        queue.add(LogicalKeyboardKey.enter);
      } else if (key.logical == LogicalKeyboardKey.tab) {
        // A Tab held for a dialog ([_onKey]) or by the door while its command
        // ran moves to the next field; otherwise «ab⇥cd» merges into «abcd» in
        // the first one.
        if (text.isNotEmpty) queue.add(text);
        text = '';
        queue.add(key.shift ? _backTab : LogicalKeyboardKey.tab);
      } else if (key.char != null) {
        text += key.char!;
      }
    }
    if (text.isNotEmpty) queue.add(text);
    _held.clear();
    if (_inAreaMode && dialog == null) {
      _giveOwn(field, queue);
      return;
    }
    final moves = queue.any(
      (item) => item is LogicalKeyboardKey || identical(item, _backTab),
    );
    if (moves || !refKeepsTypedKeys) {
      // Enter or Tab moves the keyboard on (the next hit, the first result,
      // the next field): the keys after it are the browser's again. The
      // desktop types the next keys itself.
      _end();
      TypedWhileLoading._give(queue);
      return;
    }
    if (text.isNotEmpty) giveTyped(field, text);
    _tick();
  }

  /// Gives [queue] to the field of [area] (a password) and nowhere else: the
  /// text up to the first Enter, then that Enter as its key. Nothing kept after
  /// it goes on, because it was not typed for the screen that Enter opens.
  void _giveOwn(EditableTextState field, List<Object> queue) {
    for (final item in queue) {
      if (item is String) {
        giveTyped(field, item);
        continue;
      }
      _end();
      _Door.press(LogicalKeyboardKey.enter);
      return;
    }
    if (!refKeepsTypedKeys) {
      // The desktop types the next keys itself.
      _end();
      return;
    }
    _tick();
  }

  /// Counts frames: until the field has the focus ([_wait], after which what
  /// was kept goes on where it was going), then until the browser may have
  /// moved its text input ([_frames]). Only one count runs at a time; otherwise
  /// a field that has the focus immediately ([begin], then [_give]) counts
  /// every frame twice and takes the browser's input for the field's a frame
  /// early.
  void _tick() {
    if (_ticking) return;
    _ticking = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _ticking = false;
      if (_done) return;
      // The area is not on the screen yet: its form waits for the server (the
      // people of the database chosen in «Керування базами…»). Its frames do
      // not count, up to [TypedWhileLoading.settle].
      final coming =
          _inAreaMode &&
          !(area?.context?.mounted ?? false) &&
          _since.elapsed < TypedWhileLoading.settle;
      if (!coming) _frame++;
      if (!_focused) {
        if (_frame >= _wait) {
          _end(release: true);
          return;
        }
      } else if (_frame >= _frames) {
        return;
      }
      _tick();
    });
    WidgetsBinding.instance.scheduleFrame();
  }

  /// A frame is being waited for ([_tick]).
  bool _ticking = false;

  void _onPointer(PointerEvent event) {
    if (event is PointerDownEvent) _end(release: !_focused);
  }

  /// Ends it. With [release], the kept presses (and then [then]) go on to the
  /// current focus, in their order.
  void _end({bool release = false, KeyEvent? then}) {
    if (_done) return;
    _done = true;
    FocusManager.instance.removeListener(_onFocus);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
    if (identical(_current, this)) _current = null;
    // What was typed for the field of [area] (a password) is never given
    // elsewhere; for a [dialog], it goes to the dialog only, not to a field of
    // it that hides what is typed.
    final events = [
      if (release && (!_inAreaMode || (dialog != null && _focusInArea())))
        for (final key in _held) key.event,
      ?then,
    ];
    _held.clear();
    if (events.isNotEmpty) _Door._inTurn(events);
  }
}

/// The key door: an early handler of the focus manager
/// (`FocusManager.addEarlyKeyEventHandler`), so a key it keeps reaches no
/// widget of the focus tree.
abstract final class _Door {
  static FocusManager? _manager;

  /// The keys whose press stayed here: their release stays here too.
  static final _kept = <PhysicalKeyboardKey>{};

  /// Keys held since one that may open a page; `null` if nothing is held.
  static List<_Key>? _held;
  static int _frames = 0;
  static TypedWhileLoading? _claimed;

  /// How many frames the keys typed after such a key wait for a page.
  static const _wait = 3;

  /// Once per start (in tests, each test binding has its own focus manager).
  static void install() {
    final manager = FocusManager.instance;
    _held = null;
    _claimed = null;
    _running = false;
    _anywhere = false;
    _kept.clear();
    TypedWhileLoading._stopGiving();
    if (identical(_manager, manager)) return;
    _manager?.removeEarlyKeyEventHandler(_early);
    _manager = manager;
    manager.addEarlyKeyEventHandler(_early);
  }

  /// [install], unless the door already watches the current focus manager.
  static void ensure() {
    if (!identical(_manager, FocusManager.instance)) install();
  }

  static KeyEventResult _early(KeyEvent event) =>
      _handle(event) ? KeyEventResult.handled : KeyEventResult.ignored;

  /// Returns `true` if the door keeps [event], so no widget gets it (now).
  static bool _handle(KeyEvent event) {
    _Keeper.key(event);
    if (event is KeyUpEvent) {
      _IntoField.released(event.physicalKey);
      if (_kept.remove(event.physicalKey)) return true;
      if (_held case final held? when _holdsUp(event)) {
        held.add(_Key.of(event));
        return true;
      }
      return false;
    }
    // A key has just moved the keyboard into a text field, so what is typed
    // goes there ([TypedIntoField]).
    switch (_IntoField.key(event)) {
      case _Into.taken:
        _kept.add(event.physicalKey);
        return true;
      case _Into.given:
        return true;
      case _Into.passed:
        break;
    }
    final key = _Key.of(event);
    // Typed while the keys kept for a page are being given: it goes after them.
    if (TypedWhileLoading._join(key)) {
      _kept.add(event.physicalKey);
      return true;
    }
    if (_held case final held?) {
      // A field waiting to move on ([holdWhile] `inField`) limits its wait
      // itself and moves on first (`enterNext`), so what was held never goes to
      // the field Enter left, however long it takes.
      if (_running &&
          !_inField &&
          _runningSince.elapsed > TypedWhileLoading.settle) {
        // The command is still running, and nothing has come for the keys.
        _running = false;
        _release(then: event);
        return true;
      }
      // Typed where the keyboard was when the door started holding: the page
      // that opens may be the one it was typed for. While a command runs
      // ([holdWhile]), an action (Ctrl+S, Ctrl+Enter, an F-key) is not kept to
      // be performed after it: it goes on now, as it would have, and what was
      // held before it goes first.
      if (_stillThere() &&
          key.kind != _Kind.shortcut &&
          key.kind != _Kind.escape &&
          !(_running && key.kind == _Kind.action)) {
        held.add(key);
        return true;
      }
      // A shortcut, Esc, or the keyboard went elsewhere (the opening page took
      // it): what was held goes on first, in its order, then this key.
      _release(then: event);
      return true;
    }
    final page = TypedWhileLoading._current;
    if (page != null && page._loading && page._takesKeys) {
      if (page._onKey(key)) {
        _kept.add(event.physicalKey);
        return true;
      }
      return false;
    }
    // The key goes on to the focus; what is typed after it waits a few
    // frames for the page it may open.
    if (_opensPage(event)) _hold(FocusManager.instance.primaryFocus);
    return false;
  }

  /// Gives [event] to the focus tree as the focus manager does: from the
  /// primary focus up, until a widget handles it.
  static bool _toFocus(KeyEvent event) {
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null) return false;
    for (final node in [focus, ...focus.ancestors]) {
      final result = node.onKeyEvent?.call(node, event);
      if (result == KeyEventResult.handled) return true;
      if (result == KeyEventResult.skipRemainingHandlers) return false;
    }
    return false;
  }

  /// Passes [event] through the door and then, if the door does not keep it, to
  /// the focus, as the keyboard would ([_submitUnhandled]).
  ///
  /// The door kept every key passed on here, so the client has handled its
  /// press. The web engine stops a handled key on the window: the text input of
  /// the page never gets it and sends no action for it (`raw_keyboard.dart` of
  /// the engine). A text field moves on by that action, not by the key. So an
  /// Enter held after Enter in a check box or a list (a key that may open a
  /// page) and passed on to the text field it moved to would do nothing, and
  /// the next Enter would go to the field it should have left: in a new sick
  /// leave «Коментар» typed fast landed in «Номер (квитанція) заяви-розрахунку»
  /// (nopause.test.js).
  ///
  /// The same applies to the text of a key: the first character typed
  /// immediately after Enter in a list or a check box is passed on to the text
  /// field the keyboard has moved to, and neither the browser nor the desktop
  /// types it. In a new sick leave «ЛН-778899» became «Н-778899», and «45» of
  /// «Страховий стаж» became «5» (a tab with no semantics tree; the Linux
  /// client behaves the same, since GTK types only the keys the client left). A
  /// field that types such a key itself after a task (`keepTypedKey`) would
  /// find its text changed by the next key, which the door no longer holds, and
  /// take the change for this key's.
  static void _deliver(KeyEvent event) {
    if (_handle(event)) return;
    final typing = _Typing.at(event);
    if (_toFocus(event)) return;
    if (typing != null) {
      typing.typeUnlessTyped();
    } else {
      _submitUnhandled(event);
    }
  }

  /// Gives an Enter press that no widget took to the focused text field as its
  /// input would take it. A single-line field gets its action («next», «done»),
  /// as the browser's text input does with every Enter it gets
  /// (`maybeSendAction` of the web engine, for a read-only field too). A
  /// multi-line field one can type into gets a new line (its action `newline`;
  /// none with Ctrl, Alt or ⌘). The key itself never reaches that input when
  /// the door passes it on ([_deliver], [press]).
  static void _submitUnhandled(KeyEvent event) {
    if (event is! KeyDownEvent) return;
    final key = event.logicalKey;
    if (key != LogicalKeyboardKey.enter &&
        key != LogicalKeyboardKey.numpadEnter) {
      return;
    }
    final focus = FocusManager.instance.primaryFocus;
    final field = EditorPause.editableOf(focus);
    if (focus == null ||
        field == null ||
        !field.mounted ||
        !identical(field.widget.focusNode, focus)) {
      return;
    }
    final action = field.widget.textInputAction;
    if (field.widget.maxLines == 1) {
      field.performAction(action ?? TextInputAction.done);
      return;
    }
    if (action != null && action != TextInputAction.newline) return;
    // A new line, as Enter and Shift+Enter give it in a text area.
    final hw = HardwareKeyboard.instance;
    if (hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed) return;
    if (_typesInto(focus)) giveTyped(field, '\n');
  }

  /// The focus when the door began to hold.
  static FocusNode? _at;

  /// Whether the keyboard is still where it was when the door started holding.
  /// While a command runs ([holdWhile]), anywhere outside a text field counts:
  /// the busy button of the command gives the keyboard up, and the keys typed
  /// for its dialog would otherwise go to nobody.
  static bool _stillThere() {
    final focus = FocusManager.instance.primaryFocus;
    if (identical(focus, _at)) return true;
    return (_running || _anywhere) &&
        (focus == null || EditorPause.editableOf(focus) == null);
  }

  /// The release of a key whose press the door holds.
  static bool _holdsUp(KeyUpEvent event) =>
      _held?.any(
        (k) => k.event is! KeyUpEvent && k.physical == event.physicalKey,
      ) ??
      false;

  /// A key that may open a page, pressed where the pages hold the
  /// keyboard: Ins (a new one), Enter, F9 (a copy), F2 in a list.
  static bool _opensPage(KeyEvent event) {
    if (event is! KeyDownEvent) return false;
    final key = event.logicalKey;
    if (_modifiers.contains(key)) return false;
    final hw = HardwareKeyboard.instance;
    // A shortcut may open a page too (an action of a module, Alt+digit): what
    // is typed after it also waits a few frames, and follows the keyboard where
    // it goes (a palette, a panel) if no page opens.
    final shortcut = hw.isControlPressed || hw.isAltPressed || hw.isMetaPressed;
    if (!shortcut &&
        key != LogicalKeyboardKey.insert &&
        key != LogicalKeyboardKey.enter &&
        key != LogicalKeyboardKey.numpadEnter &&
        key != LogicalKeyboardKey.f9 &&
        key != LogicalKeyboardKey.f2) {
      return false;
    }
    if (DialogHost.openCount.value > 0 || PickerTypeAhead.collecting) {
      return false;
    }
    final focus = FocusManager.instance.primaryFocus;
    return focus == null || EditorPause.editableOf(focus) == null;
  }

  static void _hold(FocusNode? at) {
    _held = [];
    _inField = false;
    _at = at;
    _frames = 0;
    _claimed = null;
    _running = false;
    _anywhere = false;
    _holds++;
    WidgetsBinding.instance.addPostFrameCallback(_tick);
    WidgetsBinding.instance.scheduleFrame();
  }

  /// The hold is of a field that moves on once [holdWhile]'s future is done
  /// (`enterNext`): no release by [TypedWhileLoading.settle] before that.
  static bool _inField = false;

  /// Counts the holds, so that [holdWhile] ends only its own.
  static int _holds = 0;

  /// [holdAfterMenu]: the keys are held wherever the keyboard is, but in
  /// a text field other than [_at].
  static bool _anywhere = false;

  /// [TypedWhileLoading.menuClosed].
  static void holdAfterMenu(FocusNode? back) {
    if (PickerTypeAhead.collecting) return;
    final held = _held;
    if (held == null) {
      _hold(back ?? FocusManager.instance.primaryFocus);
    } else {
      // The key that chose the entry (Enter) began a hold already.
      _at = back ?? _at;
      _frames = 0;
    }
    _anywhere = true;
  }

  /// A command the keys wait for is still running ([holdWhile]): the frames
  /// do not count.
  static bool _running = false;

  /// [TypedWhileLoading.openingWhile]: the keys wait while [running] runs (at most [TypedWhileLoading.settle]), then a few frames more, as after a key that may open a page; a dialog that opens meanwhile takes them ([takeHeld]). A hold begun by the key of the command continues this way too.
  static void holdWhile(Future<void> running, {bool inField = false}) {
    if (_held == null) {
      // A dialog may still be open: the menu «⋮» the command was chosen
      // from closes with its animation, and the command opens its dialog
      // after it.
      if (PickerTypeAhead.collecting) return;
      final focus = FocusManager.instance.primaryFocus;
      if (!inField && focus != null && EditorPause.editableOf(focus) != null) {
        return;
      }
      _hold(focus);
    }
    if (inField) _inField = true;
    final hold = _holds;
    _running = true;
    _runningSince = Stopwatch()..start();
    unawaited(
      running.catchError((Object _) {}).whenComplete(() {
        if (hold != _holds || !_running) return;
        _running = false;
        if (_held == null) return;
        _frames = 0;
        WidgetsBinding.instance.addPostFrameCallback(_tick);
        WidgetsBinding.instance.scheduleFrame();
      }),
    );
  }

  /// When [holdWhile] started waiting: a key typed more than
  /// [TypedWhileLoading.settle] later goes on, after the held ones (there is no
  /// timer, since a command may wait for a dialog for minutes).
  static Stopwatch _runningSince = Stopwatch();

  static void _tick(Duration _) {
    if (_held == null) return;
    if (_claimed case final page?) {
      _handTo(page);
      return;
    }
    // The command runs: [holdWhile] counts the frames once it is done.
    if (_running) return;
    if (++_frames < _wait) {
      WidgetsBinding.instance.addPostFrameCallback(_tick);
      WidgetsBinding.instance.scheduleFrame();
      return;
    }
    // No page opened: the keys go on where they were going.
    _release();
  }

  /// Passes on what the door held to where it was going, in order: one key at a
  /// time, after any focus move a key makes (a microtask each).
  ///
  /// When the key opened no page but moved the keyboard into a text field
  /// (Enter or F2 on a cell starts its editor, «⏎4567» of a scanner), what was
  /// held is typing for that field and goes in through [TypedIntoField]. Passed
  /// on as keys, the field would get them as bare keys: the browser never types
  /// their text (the client has kept the keys), and a field that types such a
  /// key itself (`keepTypedKey`) waits a task for the browser first and then,
  /// finding its text changed by the key before, types only the first one:
  /// «⏎4567» gives «4».
  static void _release({KeyEvent? then}) {
    final held = _held ?? const <_Key>[];
    final focus = FocusManager.instance.primaryFocus;
    // After a menu ([holdAfterMenu]) the keyboard may be back in the text field
    // it was in ([_at]), so what was held is typing for that field too. Passed
    // on as bare keys, the web would lose a Backspace, which only the browser's
    // input takes.
    if (held.any((k) => k.event is! KeyUpEvent) &&
        (!identical(focus, _at) || _anywhere) &&
        focus != null &&
        _typesInto(focus) &&
        held.every(
          (k) =>
              k.event is KeyUpEvent ||
              (k.kind == _Kind.typed && k.logical != LogicalKeyboardKey.tab),
        )) {
      // It takes the held presses ([takeHeld]); the key after them follows.
      TypedIntoField.begin(focus);
      if (then != null) {
        // Down now, but typed after the held ones, so not the key that began
        // it.
        _IntoField.released(then.physicalKey);
        _inTurn([then]);
      }
      return;
    }
    _held = null;
    _claimed = null;
    _inTurn([for (final k in held) k.event, ?then]);
  }

  /// [focus] is a text field one can type into.
  static bool _typesInto(FocusNode focus) {
    if (focus is FocusScopeNode) return false;
    final field = EditorPause.editableOf(focus);
    return field != null &&
        field.mounted &&
        !field.widget.readOnly &&
        !EditorPause.hidesInput(focus) &&
        identical(field.widget.focusNode, focus);
  }

  /// Nonzero while the door passes on the keys it held ([_inTurn]):
  /// [TypedWhileLoading.replaying].
  static int _delivering = 0;

  static void _inTurn(List<KeyEvent> events) {
    if (events.isEmpty) return;
    _delivering++;
    try {
      _deliver(events.removeAt(0));
    } finally {
      _delivering--;
    }
    if (events.isNotEmpty) scheduleMicrotask(() => _inTurn(events));
  }

  /// Takes the presses held since a key that may open a page, for a text field
  /// that key opened ([TypedIntoField]); their releases, still to come, stay
  /// here.
  static List<_Key> takeHeld() {
    final held = _held ?? const <_Key>[];
    _held = null;
    _claimed = null;
    final released = {
      for (final k in held)
        if (k.event is KeyUpEvent) k.physical,
    };
    final presses = [
      for (final k in held)
        if (k.event is! KeyUpEvent) k,
    ];
    for (final k in presses) {
      if (!released.contains(k.physical)) _kept.add(k.physical);
    }
    return presses;
  }

  /// Called for the spinner of a page that opened while the door held keys:
  /// they belong to that page, after the frame that built it.
  static void claim(TypedWhileLoading page) {
    if (_held == null) return;
    _claimed = page;
    // A command is still running ([holdWhile]) and [_tick] has stopped
    // counting: the page takes the keys after its frame, not when the command
    // is done. Otherwise a card that the list awaits until it closes gives them
    // to the list under it.
    if (_running) {
      WidgetsBinding.instance.addPostFrameCallback(_tick);
      WidgetsBinding.instance.scheduleFrame();
    }
  }

  /// The held keys belong to [page]: they were typed for it, so none goes to
  /// the page it came from. Their releases stay here too.
  static void _handTo(TypedWhileLoading page) {
    final held = _held!;
    _held = null;
    _claimed = null;
    if (!page._loading) {
      _inTurn([for (final k in held) k.event]);
      return;
    }
    for (final key in held) {
      if (key.event is KeyUpEvent) continue;
      page._onKey(key);
    }
  }

  /// Presses and releases [key] as the keyboard would: the focus tree gets it
  /// first, and an Enter no widget took goes to the focused text field as its
  /// action (`onSubmitted`: «Enter — наступне поле»), as the input method sends
  /// it.
  static void press(LogicalKeyboardKey key) {
    final physical = switch (key) {
      LogicalKeyboardKey.tab => PhysicalKeyboardKey.tab,
      LogicalKeyboardKey.space => PhysicalKeyboardKey.space,
      _ => PhysicalKeyboardKey.enter,
    };
    const now = Duration.zero;
    final down = KeyDownEvent(
      physicalKey: physical,
      logicalKey: key,
      character: key == LogicalKeyboardKey.space ? ' ' : null,
      timeStamp: now,
    );
    final handled = _toFocus(down);
    _toFocus(
      KeyUpEvent(physicalKey: physical, logicalKey: key, timeStamp: now),
    );
    if (!handled) _submitUnhandled(down);
  }
}

/// Keeps an opening page from taking the keyboard from a text field outside the
/// pages. The navigator gives a page it pushes the focus of its scope, so a
/// form that a module opens while the user types in its panel would take the
/// keyboard from there. The focus goes back to that field unless the user
/// clicked; the page gets the keyboard when the user comes back to it (Esc in
/// the panel), its autofocus field with it (`PageKeyboard`).
///
/// The page may take the focus back every time the field gets it, because in a
/// browser the field's input gives the view's focus to the page. The field does
/// not fight for it endlessly: a tug-of-war in microtasks would let no frame
/// and no key in and hang the tab for good. So the field tries a few times in a
/// frame ([_mostInFrame]) and for a moment in all ([_keepFor]), and then the
/// page has the keyboard.
abstract final class _Keeper {
  static FocusManager? _manager;
  static FocusNode? _last;
  static bool _clicked = false;

  static void install() {
    final manager = FocusManager.instance;
    if (identical(_manager, manager)) return;
    _manager?.removeListener(_onFocus);
    if (_manager == null) {
      GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
    }
    _manager = manager;
    _last = null;
    _lastField = null;
    _kept = null;
    _inFrame = 0;
    manager.addListener(_onFocus);
  }

  static void _onPointer(PointerEvent event) {
    if (event is PointerDownEvent) {
      _clicked = true;
      _kept = null;
    }
  }

  /// Set while the user moves the keyboard with a key (Tab, Shift+Tab, Esc, an
  /// arrow, F6): the focus that key moves is theirs.
  static bool _moved = false;

  static void key(KeyEvent event) {
    if (event is! KeyDownEvent) return;
    final key = event.logicalKey;
    if (key != LogicalKeyboardKey.tab &&
        key != LogicalKeyboardKey.escape &&
        key != LogicalKeyboardKey.arrowUp &&
        key != LogicalKeyboardKey.arrowDown &&
        key != LogicalKeyboardKey.arrowLeft &&
        key != LogicalKeyboardKey.arrowRight &&
        key != LogicalKeyboardKey.f6) {
      return;
    }
    _moved = true;
    WidgetsBinding.instance.addPostFrameCallback((_) => _moved = false);
    WidgetsBinding.instance.scheduleFrame();
  }

  /// The text field of [_last] (read when it got the focus).
  static EditableTextState? _lastField;

  /// The field the keyboard was given back to, and until when that field also
  /// keeps it from a node of the pages that the web engine focuses afterwards
  /// (the first node of the new page in the semantics, «←» of the form).
  static FocusNode? _kept;
  static DateTime _keptUntil = DateTime(0);

  /// When the keyboard was last given back.
  static DateTime _givenAt = DateTime(0);

  /// How many times it was given back since the last frame.
  static int _inFrame = 0;

  /// In the frame where a page appears, it takes the focus a few times by its
  /// own means: its scope, an autofocus, the first node of its semantics.
  static const _mostInFrame = 4;

  /// Keeps the keyboard in [field] for a moment (`PageKeyboard.keptFrom`).
  static void keep(FocusNode field) {
    _kept = field;
    _keptUntil = DateTime.now().add(_keepFor);
  }

  /// How long a node of the pages that the user did not move to cannot take the
  /// keyboard from the field it was kept in.
  static const _keepFor = Duration(seconds: 1);

  static void _onFocus() {
    final now = FocusManager.instance.primaryFocus;
    final before = _last;
    final field = _lastField;
    _last = now;
    _lastField = now is FocusScopeNode ? null : EditorPause.editableOf(now);
    final clicked = _clicked;
    _clicked = false;
    if (clicked || now == null || before == null) return;
    if (field == null || !field.mounted) return;
    if (before.context == null || !before.canRequestFocus) return;
    final context = now.context;
    if (context == null) return;
    final pages = Navigator.maybeOf(context)?.focusNode;
    if (pages == null || !now.ancestors.contains(pages)) return;
    // The text field was a page's: the pages move the keyboard as they do.
    if (identical(before, pages) || before.ancestors.contains(pages)) return;
    // The scope of a page the navigator pushes or, right after the field got
    // the keyboard back, any node of the pages the user did not move to with
    // their own key.
    final time = DateTime.now();
    final same = identical(before, _kept);
    final within = same && time.isBefore(_keptUntil);
    if (now is! FocusScopeNode && (!within || _moved)) return;
    // Gives up if the moment is over and the page still takes the focus each
    // time the field gets it. A page that comes after a quiet moment is a
    // different one.
    if (same && !within && time.difference(_givenAt) < _keepFor) return;
    final kept = field.textEditingValue;
    scheduleMicrotask(() {
      if (!identical(FocusManager.instance.primaryFocus, now)) return;
      if (before.context == null || !before.canRequestFocus) return;
      if (_inFrame >= _mostInFrame) return;
      _inFrame++;
      // The moment is counted from its first time, not from each.
      if (!within) keep(before);
      _givenAt = time;
      before.requestFocus();
      // After the field took the focus (and selected all of itself).
      scheduleMicrotask(() => EditorPause.restoreCaret(before, kept));
      // With the semantics tree on, the web engine has let go of the browser's
      // input meanwhile: once the frame has its semantics, the field asks for
      // its input again (only a field with the focus).
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _inFrame = 0;
        if (!before.hasFocus) return;
        EditorPause.editableOf(before)?.requestKeyboard();
      });
      WidgetsBinding.instance.scheduleFrame();
    });
  }
}

/// A click (a tap) that moves the keyboard into a text field: on the web, what
/// is typed immediately after it goes into that field ([TypedIntoField])
/// («жодна набрана цифра не губиться»).
///
/// Flutter focuses the field at the click: at the release of the button or,
/// with the semantics tree on, at the press, when the browser focuses the
/// `input` of the field's node. But the browser types into that input only once
/// the engine has made it the input of the field, with a later frame. Without
/// this, a key typed in between reaches the field as a bare key. A field of the
/// client types such a key itself ([keepTypedKey]) after a task, unless its
/// text has changed meanwhile, and the key typed before it has changed it:
/// «01022026» typed immediately after a click into a date becomes «0», and
/// «361» in «Рахунок Дт» becomes «61». Any other text field types nothing for
/// it at all.
///
/// So a focus that comes to a text field while a pointer is down, or less than
/// a frame after it is up, begins [TypedIntoField] for that field: the keys
/// typed until the browser's input is the field's go in through the field, each
/// at its key. Not for a field that already had the keyboard (a click that
/// moves the caret), nor on the desktop (there the text comes as a platform
/// message and is not lost).
abstract final class _ClickInto {
  static FocusManager? _manager;

  /// The primary focus the last time it changed.
  static FocusNode? _last;

  /// A pointer is down, or was up less than a frame ago.
  static bool _clicking = false;

  /// Counts the presses, so that a release ends only the click it belongs to.
  static int _presses = 0;

  static void install() {
    final manager = FocusManager.instance;
    if (identical(_manager, manager)) return;
    _manager?.removeListener(_onFocus);
    if (_manager == null) {
      GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
    }
    _manager = manager;
    _last = manager.primaryFocus;
    _clicking = false;
    manager.addListener(_onFocus);
  }

  static void _onPointer(PointerEvent event) {
    if (event is PointerDownEvent) {
      _presses++;
      _clicking = true;
    } else if (event is PointerUpEvent || event is PointerCancelEvent) {
      // The field takes the focus at the release (a tap), in a microtask after
      // it, so the click is over a frame later.
      final press = _presses;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (press == _presses) _clicking = false;
      });
      WidgetsBinding.instance.scheduleFrame();
    }
  }

  static void _onFocus() {
    final now = FocusManager.instance.primaryFocus;
    final before = _last;
    _last = now;
    if (!_clicking || !refKeepsTypedKeys) return;
    if (now == null || identical(now, before) || !_Door._typesInto(now)) {
      return;
    }
    final into = _IntoField._current;
    // Already begun for this field, or for the field of an area that arrives
    // now ([TypedIntoField.beginIn]): what it kept belongs to this field.
    if (into != null &&
        (identical(into.target, now) ||
            (into.target == null && into._inArea(now)))) {
      return;
    }
    TypedIntoField.begin(now);
  }
}

/// The text of a key the door passes on, for the text field that has the
/// keyboard ([_Door._deliver]). It is typed there if no widget took the key and
/// nothing has typed it meanwhile (a field that types such a key immediately,
/// `keepTypedKey`), as the page's text input would have typed it had it got the
/// key. It goes through the field's own input formatters and `onChanged`
/// ([giveTyped]).
final class _Typing {
  _Typing._(this.field, this.text, this.before);

  final EditableTextState field;
  final String text;
  final TextEditingValue before;

  /// The text of [event] and the field it goes to; `null` if there is no text
  /// or the focus is not a text field one can type into.
  static _Typing? at(KeyEvent event) {
    final text = typedCharacter(event);
    if (text == null) return null;
    final focus = FocusManager.instance.primaryFocus;
    if (focus == null || !_Door._typesInto(focus)) return null;
    final field = EditorPause.editableOf(focus)!;
    return _Typing._(field, text, field.textEditingValue);
  }

  void typeUnlessTyped() {
    if (!field.mounted ||
        !field.widget.focusNode.hasPrimaryFocus ||
        field.textEditingValue != before) {
      return;
    }
    giveTyped(field, text);
  }
}
