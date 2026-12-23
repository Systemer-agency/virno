/// Whether the user is at the window: calls the client makes while nobody has
/// touched the keyboard or the mouse are background calls, which do not keep
/// the login session alive.
library;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';

/// When the user last used the keyboard or the mouse in this window.
///
/// The client makes calls by itself: the poller (`changes.since`,
/// `presence.set`), «Хто працює» re-reading `session.list` on a timer, every
/// list that `reloadOnChanges` reads again after somebody else's change, the
/// organizations read again at midnight, the metadata read again after the
/// server changed. All of these happen without any user input, while a call of
/// the user (an opening, a save, Ctrl+…) always follows a key or a click. So
/// the client marks a call `background: true` when nothing was pressed, clicked
/// or scrolled for [quiet]: a tab forgotten on a journal or on «Хто працює»
/// ends after `idleHours` like any other.
///
/// [quiet] is how long after their last input a call of the user may still
/// arrive: the end of a long chain (a close of the month, a big report). It is
/// the pace at which the server writes `last_seen_at` (5 min), so a session
/// ends at most that much later than `idleHours` after the last input. Starting
/// the client counts as an input: its first calls are the user's.
///
/// The app listens with [instance], installed by `main` once the binding is up
/// (like `ClientDiagnostics.instance`); tests make their own.
///
/// It also knows what the last input was ([lastVia]: a key, the mouse, a
/// finger) and, for a key, its combination ([lastCombo]), by which the
/// interface events tell whether a command came from the keyboard
/// (`core/diagnostics/ui_events.dart`). A typed character is never kept.
class UserInputClock {
  UserInputClock({DateTime Function()? now, this.quiet = defaultQuiet})
    : _now = now ?? DateTime.now {
    _last = _now();
  }

  static const defaultQuiet = Duration(minutes: 5);

  /// The clock of this client.
  static final instance = UserInputClock();

  final Duration quiet;
  final DateTime Function() _now;
  late DateTime _last;
  bool _installed = false;

  /// The time of the last input.
  DateTime get lastInput => _last;

  /// What the last press was: a key, the mouse, a finger; `null` if there was
  /// none yet.
  InputVia? get lastVia => _via;
  InputVia? _via;

  /// The combination of the last key ([comboOf]: «Ctrl+Enter», «F2»); `null` if
  /// the last press was not a key, or was a typed character.
  String? get lastCombo => _combo;
  String? _combo;

  /// What the last press was, if it came within [within] before now; `null` if
  /// there was none that recent (a command run by a timer or by the program
  /// itself).
  InputVia? viaWithin(Duration within) =>
      _now().difference(_last) <= within ? _via : null;

  /// Records that the user pressed, clicked or scrolled just now.
  void touch() => _last = _now();

  /// Whether a call made now is made without user input.
  bool get isBackground => _now().difference(_last) > quiet;

  /// Listens to every key and pointer event of the app, without handling
  /// any of them.
  void install() {
    if (_installed) return;
    _installed = true;
    HardwareKeyboard.instance.addHandler(_onKey);
    GestureBinding.instance.pointerRouter.addGlobalRoute(_onPointer);
  }

  void uninstall() {
    if (!_installed) return;
    _installed = false;
    HardwareKeyboard.instance.removeHandler(_onKey);
    GestureBinding.instance.pointerRouter.removeGlobalRoute(_onPointer);
  }

  bool _onKey(KeyEvent event) {
    if (event is KeyDownEvent || event is KeyRepeatEvent) {
      touch();
      _via = InputVia.key;
      _combo = comboOf(event, HardwareKeyboard.instance);
    }
    return false;
  }

  /// A press, a scroll or a pinch; a mouse only passing over the window is
  /// not an input.
  void _onPointer(PointerEvent event) {
    if (event is PointerDownEvent ||
        event is PointerSignalEvent ||
        event is PointerPanZoomStartEvent) {
      touch();
    }
    if (event is PointerDownEvent) {
      _via = switch (event.kind) {
        PointerDeviceKind.touch ||
        PointerDeviceKind.stylus ||
        PointerDeviceKind.invertedStylus => InputVia.touch,
        _ => InputVia.mouse,
      };
      _combo = null;
    }
  }
}

/// What an input came from.
enum InputVia {
  key,
  mouse,
  touch;

  /// Its code (`key`, `mouse`, `touch`).
  String get wire => name;
}

/// The names of the keys that are not a letter or a digit, as the program
/// writes them in its labels: «Ins», «Del», «Esc».
const _keyNames = {
  'Insert': 'Ins',
  'Delete': 'Del',
  'Escape': 'Esc',
  'Arrow Up': 'Up',
  'Arrow Down': 'Down',
  'Arrow Left': 'Left',
  'Arrow Right': 'Right',
  'Page Up': 'PageUp',
  'Page Down': 'PageDown',
};

/// The key combination of [event] with its modifiers («Ctrl+Enter», «Shift+F4»,
/// «F2», «Ins»), made of letters, digits and `+` only. `null` for a character
/// typed without Ctrl, Alt or ⌘ (a letter, a digit, a space: what a user types
/// is never kept) and for a key without a name.
String? comboOf(KeyEvent event, HardwareKeyboard keyboard) {
  final command =
      keyboard.isControlPressed ||
      keyboard.isAltPressed ||
      keyboard.isMetaPressed;
  final char = event.character;
  final typed = char != null && char.isNotEmpty && char.codeUnitAt(0) >= 0x20;
  if (typed && !command) return null;
  final key = event.logicalKey;
  if (<LogicalKeyboardKey>{
    LogicalKeyboardKey.control,
    LogicalKeyboardKey.controlLeft,
    LogicalKeyboardKey.controlRight,
    LogicalKeyboardKey.shift,
    LogicalKeyboardKey.shiftLeft,
    LogicalKeyboardKey.shiftRight,
    LogicalKeyboardKey.alt,
    LogicalKeyboardKey.altLeft,
    LogicalKeyboardKey.altRight,
    LogicalKeyboardKey.meta,
    LogicalKeyboardKey.metaLeft,
    LogicalKeyboardKey.metaRight,
  }.contains(key)) {
    return null;
  }
  final label = key.keyLabel;
  final name = (_keyNames[label] ?? label).replaceAll(
    RegExp('[^A-Za-z0-9]'),
    '',
  );
  if (name.isEmpty) return null;
  final shown = name.length == 1 ? name.toUpperCase() : name;
  final combo = [
    if (keyboard.isControlPressed) 'Ctrl',
    if (keyboard.isAltPressed) 'Alt',
    if (keyboard.isShiftPressed) 'Shift',
    if (keyboard.isMetaPressed) 'Meta',
    shown,
  ].join('+');
  return combo.length > 32 ? null : combo;
}
