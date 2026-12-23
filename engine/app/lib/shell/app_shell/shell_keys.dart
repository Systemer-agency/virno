import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/ui/actions/app_commands.dart';

/// The shell's keys, the same at any window width. `AppShell` binds them; the
/// top bar and the side menu show them in their tooltips
/// (`AppCommands.withKey`: not in touch mode).
abstract final class ShellKeys {
  /// «Пошук і команди»: Ctrl+K, ⌘K on a Mac (`AppCommands.palette`).
  static const palette = AppCommands.palette;

  /// «Пошук і команди» on ⌘K on every system (a Mac keyboard on Linux or
  /// Windows too).
  static const paletteMeta = SingleActivator(
    LogicalKeyboardKey.keyK,
    meta: true,
  );

  /// «Можливості програми» for the current place.
  static const help = SingleActivator(LogicalKeyboardKey.f1);

  /// The number of menu sections that have keys: the first nine.
  static const sectionKeys = 9;

  /// Alt+1…9: the section number [index] + 1 of the menu.
  static SingleActivator section(int index) => SingleActivator(
    LogicalKeyboardKey(LogicalKeyboardKey.digit1.keyId + index),
    alt: true,
  );

  /// Alt+Shift+← in a dock of a module (`ShellDockArea`): the panel wider.
  static const dockWider = SingleActivator(
    LogicalKeyboardKey.arrowLeft,
    alt: true,
    shift: true,
  );

  /// Alt+Shift+→ in a dock of a module: the panel narrower.
  static const dockNarrower = SingleActivator(
    LogicalKeyboardKey.arrowRight,
    alt: true,
    shift: true,
  );

  /// Whether [a] and [b] are the same chord: the key and every modifier.
  static bool same(SingleActivator a, SingleActivator b) =>
      a.trigger == b.trigger &&
      a.control == b.control &&
      a.shift == b.shift &&
      a.alt == b.alt &&
      a.meta == b.meta;

  /// Whether the program or the browser already uses [key] ([taken]).
  static bool isTaken(SingleActivator key) => taken.any((t) => same(t, key));

  /// Whether [event] is the chord [key], matched by the letter in the current
  /// layout or by the position of that letter on the keyboard (a Cyrillic
  /// layout types a different character: «ь» on M). The modifiers must be
  /// exactly those of [key].
  static bool acceptsByPlace(SingleActivator key, KeyEvent event) {
    if (event is! KeyDownEvent) return false;
    final keys = HardwareKeyboard.instance;
    if (keys.isControlPressed != key.control ||
        keys.isAltPressed != key.alt ||
        keys.isShiftPressed != key.shift ||
        keys.isMetaPressed != key.meta) {
      return false;
    }
    if (event.logicalKey == key.trigger) return true;
    final place = placeOf(key.trigger);
    return place != null && event.physicalKey == place;
  }

  /// The physical key of the letter [key] (US layout); `null` if [key] is not a
  /// letter.
  static PhysicalKeyboardKey? placeOf(LogicalKeyboardKey key) {
    final letter = key.keyId - LogicalKeyboardKey.keyA.keyId;
    if (letter < 0 || letter > 25) return null;
    return PhysicalKeyboardKey(PhysicalKeyboardKey.keyA.usbHidUsage + letter);
  }

  /// The chords with Ctrl, Alt or ⌘ that are already in use: by the program on
  /// some screen, by a text field, by the browser, or by the desktop (these
  /// never reach a window). A key that a module gives its dock or its top bar
  /// action (`ShellContributions.of`) is never one of them: the focused screen
  /// would handle it first, and the panel key would silently do nothing there.
  ///
  /// Every `SingleActivator(LogicalKeyboardKey.…)` with Ctrl, Alt or ⌘ in
  /// `lib/` is listed here (test/architecture/shell_keys_taken_test.dart): when
  /// a screen gets a new key, add it to this list.
  static final taken = <SingleActivator>[
    // ---- the shell ------------------------------------------------------
    const SingleActivator(LogicalKeyboardKey.keyK, control: true),
    const SingleActivator(LogicalKeyboardKey.keyK, meta: true),
    for (var i = 0; i < sectionKeys; i++) section(i),
    const SingleActivator(LogicalKeyboardKey.keyB, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true, shift: true),
    const SingleActivator(
      LogicalKeyboardKey.arrowRight,
      alt: true,
      shift: true,
    ),
    // ---- pages, forms, lists, reports (AppCommands and the screens) -----
    const SingleActivator(LogicalKeyboardKey.keyS, control: true),
    const SingleActivator(LogicalKeyboardKey.keyS, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.enter, control: true),
    const SingleActivator(LogicalKeyboardKey.enter, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.numpadEnter, control: true),
    const SingleActivator(LogicalKeyboardKey.keyP, control: true),
    const SingleActivator(LogicalKeyboardKey.keyP, control: true, alt: true),
    const SingleActivator(LogicalKeyboardKey.f5, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.f4, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyD, control: true),
    const SingleActivator(LogicalKeyboardKey.keyD, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyD, alt: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyE, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyC, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyF, control: true),
    const SingleActivator(LogicalKeyboardKey.keyF, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyH, control: true),
    const SingleActivator(LogicalKeyboardKey.keyO, control: true),
    const SingleActivator(LogicalKeyboardKey.insert, control: true),
    // The counterpart of Ins (`CreateActivator`).
    const SingleActivator(LogicalKeyboardKey.equal, alt: true),
    const SingleActivator(LogicalKeyboardKey.equal, alt: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyA, alt: true),
    const SingleActivator(LogicalKeyboardKey.keyB, alt: true),
    const SingleActivator(LogicalKeyboardKey.keyF, alt: true),
    const SingleActivator(LogicalKeyboardKey.keyN, alt: true),
    const SingleActivator(LogicalKeyboardKey.keyX, alt: true),
    const SingleActivator(LogicalKeyboardKey.arrowLeft, alt: true),
    const SingleActivator(LogicalKeyboardKey.arrowRight, alt: true),
    const SingleActivator(LogicalKeyboardKey.backspace, alt: true),
    const SingleActivator(LogicalKeyboardKey.arrowUp, control: true),
    const SingleActivator(LogicalKeyboardKey.arrowDown, control: true),
    const SingleActivator(LogicalKeyboardKey.arrowUp, alt: true),
    const SingleActivator(LogicalKeyboardKey.arrowDown, alt: true),
    const SingleActivator(LogicalKeyboardKey.pageUp, control: true),
    const SingleActivator(LogicalKeyboardKey.pageDown, control: true),
    const SingleActivator(LogicalKeyboardKey.pageUp, alt: true),
    const SingleActivator(LogicalKeyboardKey.pageDown, alt: true),
    const SingleActivator(LogicalKeyboardKey.home, control: true),
    const SingleActivator(LogicalKeyboardKey.end, control: true),
    // The actions at the two places of a form (`PlaceKeys`): beside a save
    // error and beside «Провести».
    const SingleActivator(LogicalKeyboardKey.f8, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.enter, alt: true),
    // ---- a text field ---------------------------------------------------
    const SingleActivator(LogicalKeyboardKey.keyA, control: true),
    const SingleActivator(LogicalKeyboardKey.keyC, control: true),
    const SingleActivator(LogicalKeyboardKey.keyV, control: true),
    const SingleActivator(LogicalKeyboardKey.keyX, control: true),
    const SingleActivator(LogicalKeyboardKey.keyZ, control: true),
    const SingleActivator(LogicalKeyboardKey.keyY, control: true),
    const SingleActivator(LogicalKeyboardKey.keyZ, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.keyV, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.arrowLeft, control: true),
    const SingleActivator(LogicalKeyboardKey.arrowRight, control: true),
    for (final key in [
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.arrowDown,
      LogicalKeyboardKey.home,
      LogicalKeyboardKey.end,
    ])
      SingleActivator(key, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.backspace, control: true),
    const SingleActivator(LogicalKeyboardKey.delete, control: true),
    // ---- the browser and its tools -------------------
    const SingleActivator(LogicalKeyboardKey.keyW, control: true),
    const SingleActivator(LogicalKeyboardKey.keyT, control: true),
    const SingleActivator(LogicalKeyboardKey.keyN, control: true),
    const SingleActivator(LogicalKeyboardKey.keyR, control: true),
    const SingleActivator(LogicalKeyboardKey.keyL, control: true),
    const SingleActivator(LogicalKeyboardKey.tab, control: true),
    const SingleActivator(LogicalKeyboardKey.tab, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.f4, control: true),
    const SingleActivator(LogicalKeyboardKey.f4, alt: true),
    // Chrome, Edge, Firefox: tab search (A), developer tools (I, J, K, where K
    // is the Firefox console; C belongs to the program), profiles (M),
    // incognito (N), bookmarks (O), the Firefox private window (P), quit (Q),
    // reload bypassing the cache (R), reopen a closed tab (T), close the window
    // (W), clear browsing data (Delete), find previous (G), Firefox history (H)
    // and downloads (Y), Edge collections (Y), Firefox text direction (X), Edge
    // vertical tabs (,).
    for (final key in [
      LogicalKeyboardKey.keyA,
      LogicalKeyboardKey.keyG,
      LogicalKeyboardKey.keyH,
      LogicalKeyboardKey.keyI,
      LogicalKeyboardKey.keyJ,
      LogicalKeyboardKey.keyK,
      LogicalKeyboardKey.keyM,
      LogicalKeyboardKey.keyN,
      LogicalKeyboardKey.keyO,
      LogicalKeyboardKey.keyP,
      LogicalKeyboardKey.keyQ,
      LogicalKeyboardKey.keyR,
      LogicalKeyboardKey.keyT,
      LogicalKeyboardKey.keyW,
      LogicalKeyboardKey.keyX,
      LogicalKeyboardKey.keyY,
      LogicalKeyboardKey.comma,
      LogicalKeyboardKey.delete,
    ])
      SingleActivator(key, control: true, shift: true),
    // Chrome and Edge on Windows and Linux: focus the first toolbar item
    // (Alt+Shift+T), send feedback (I), focus inactive dialogs (A). Alt+Shift+N
    // is the split view of Chrome (2025), but a module panel may still use it
    // inside itself. The program's page has no Firefox accesskeys
    // (Alt+Shift+<letter>).
    for (final key in [
      LogicalKeyboardKey.keyT,
      LogicalKeyboardKey.keyI,
      LogicalKeyboardKey.keyA,
    ])
      SingleActivator(key, alt: true, shift: true),
    // ---- the input methods of the system --------------------------------
    // IBus and GTK on Linux: a character by its Unicode code (Ctrl+Shift+U),
    // emoji (Ctrl+. and Ctrl+;); IBus and Windows: the input method on or
    // off (Ctrl+Space).
    const SingleActivator(LogicalKeyboardKey.keyU, control: true, shift: true),
    const SingleActivator(LogicalKeyboardKey.period, control: true),
    const SingleActivator(LogicalKeyboardKey.semicolon, control: true),
    const SingleActivator(LogicalKeyboardKey.space, control: true),
    // ---- the desktop: never reaches a window ----------------------------
    // Windows: the task manager (Ctrl+Shift+Esc), «Пуск» (Ctrl+Esc).
    const SingleActivator(
      LogicalKeyboardKey.escape,
      control: true,
      shift: true,
    ),
    const SingleActivator(LogicalKeyboardKey.escape, control: true),
    // Linux desktops: a terminal, the lock, the log-out, the workspaces.
    for (final key in [
      LogicalKeyboardKey.keyT,
      LogicalKeyboardKey.keyL,
      LogicalKeyboardKey.delete,
      LogicalKeyboardKey.arrowLeft,
      LogicalKeyboardKey.arrowRight,
      LogicalKeyboardKey.arrowUp,
      LogicalKeyboardKey.arrowDown,
    ])
      SingleActivator(key, control: true, alt: true),
  ];
}

/// [key] as an activator for `CallbackShortcuts` that also matches by the
/// position of its letter ([ShellKeys.acceptsByPlace]), so the chord works in a
/// Cyrillic layout.
final class KeyByPlace extends ShortcutActivator {
  const KeyByPlace(this.key);

  final SingleActivator key;

  // A Cyrillic layout produces a different logical key, so the shortcut cannot
  // be indexed by it.
  @override
  Iterable<LogicalKeyboardKey>? get triggers => null;

  @override
  bool accepts(KeyEvent event, HardwareKeyboard state) =>
      ShellKeys.acceptsByPlace(key, event);

  @override
  String debugDescribeKeys() => key.debugDescribeKeys();
}
